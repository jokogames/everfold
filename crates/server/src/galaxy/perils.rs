//! What befalls who goes under the ground of the worlds ([`perils`]): the suit that wears, the gas a
//! stroke lets out, the rock that comes down; and what they had dug, left at the bottom when
//! their suit gives out, until they fetch it.

use std::collections::{BTreeMap, HashMap};

use mmo_protocol::dig::{Plot, Stroke, Tool};
use mmo_protocol::market::Good;
use mmo_protocol::nav::{Frame, Site, conjugate, rotate};
use mmo_protocol::orbit::{self, V3};
use mmo_protocol::perils::{self, Cache, Peril};
use mmo_protocol::rules::distance;
use mmo_protocol::{Mode, Place, ServerMessage, minerals};

use super::Galaxy;

/// Longer than this without a word, one's time under the ground is not counted, seconds.
const SILENCE: f64 = 2.0;
/// A suit mended after it gave out: this much of it.
const MENDED: f64 = 0.6;

struct Suit {
    left: f64,
    /// When it was last looked at.
    seen: f64,
    under: bool,
    /// What was dug since the open air.
    haul: BTreeMap<Good, u64>,
    /// Where they last stood in the open.
    open: Option<Place>,
}

/// Rock about to fall: when, and from where, in its plot's frame.
struct Falling {
    due: f64,
    plot: Plot,
    at: V3,
}

#[derive(Default)]
pub struct Perils {
    suits: HashMap<String, Suit>,
    falling: Vec<Falling>,
    /// For everyone to hear.
    news: Vec<ServerMessage>,
}

impl Perils {
    pub(super) fn forget(&mut self, name: &str) {
        self.suits.remove(name);
    }
}

/// Where someone is under the ground.
struct Below {
    depth: f64,
    bearable: f64,
    by: Peril,
    /// How far the nearest thorium is, metres.
    thorium: Option<f64>,
}

impl Galaxy {
    /// Where a player stands, on foot on a world that can be dug, playing survival.
    fn below(&mut self, presence: u64, name: &str) -> Option<Below> {
        let here = self.present.get(&presence)?;
        if here.name != name
            || here.afloat
            || here.bot
            || self.mode(name) != Mode::Survival
            || self.pilots.values().any(|p| p == name)
        {
            return None;
        }
        let (frame, from) = (here.frame, here.from);
        let Frame::Ground { body, .. } = frame else {
            return None;
        };
        let makeup = minerals::makeup(&self.nav, body)?;
        let (_, _, terrain) = self.nav.body(body)?;
        let (foot, turn) = Site::new(terrain, frame).placed();
        let out = orbit::add(foot, rotate(turn, from.map(f64::from)));
        let far = orbit::length(out);
        let dir = orbit::scale(out, 1.0 / far);
        let depth = terrain.radius + terrain.top(dir) - far;
        let (bearable, by) = perils::bearable(&terrain, self.nav.beacons.get(body as usize)?.en);
        let plot = Plot::of(Site::new(terrain, frame).frame_under(from[0], from[2]))?;
        let thorium = if depth > perils::UNDER && plot.is_sound(&terrain) {
            let k = self.mining.warm(plot, &terrain, &makeup);
            let rock = &self.mining.warm[k].rock;
            let (foot, turn) = Site::new(terrain, plot.frame()).placed();
            rock.thorium(rotate(conjugate(turn), orbit::sub(out, foot)), depth)
        } else {
            None
        };
        Some(Below {
            depth,
            bearable,
            by,
            thorium,
        })
    }

    /// Time passed for a player's suit, wherever they are. What there is to tell the others.
    pub fn breathe(&mut self, presence: u64, name: &str) -> Vec<ServerMessage> {
        let now = self.time();
        let below = self.below(presence, name);
        let gear = self.gear(name);
        let place = self.present.get(&presence).and_then(|p| p.place);
        let suits = &mut self.perils.suits;
        let suit = suits.entry(name.to_string()).or_insert(Suit {
            left: 1.0,
            seen: now,
            under: false,
            haul: BTreeMap::new(),
            open: None,
        });
        let dt = (now - suit.seen).clamp(0.0, SILENCE);
        suit.seen = now;
        let under = below.as_ref().is_some_and(|b| b.depth > perils::UNDER);
        suit.under = under;
        let mut by = None;
        match below.filter(|_| under) {
            Some(b) => {
                let worn = perils::wear(b.depth, b.bearable + gear.deeper()) * gear.spared();
                let rays = b.thorium.map_or(0.0, perils::rays) * gear.spared();
                suit.left -= (worn + rays) * dt;
                if rays > worn {
                    by = Some(Peril::Rays);
                } else if worn > 0.0 {
                    by = Some(b.by);
                } else {
                    suit.left += perils::MENDS_BELOW * dt;
                }
            }
            None => {
                suit.left += perils::MENDS * dt;
                // What one has brought up is one's own for good.
                suit.haul.clear();
                suit.open = place.filter(|p| matches!(p.frame, Frame::Ground { .. }));
            }
        }
        suit.left = suit.left.clamp(0.0, 1.0);
        let left = suit.left;
        if left <= 0.0 {
            return self.faint(presence, name);
        }
        self.fetch(presence, name);
        let left = left as f32;
        self.tell(
            name,
            ServerMessage::Suit {
                left,
                by,
                hit: None,
            },
        );
        Vec::new()
    }

    /// Whether a player's game has said nothing of their suit for too long.
    pub fn holds_breath(&self, name: &str) -> bool {
        let seen = self.perils.suits.get(name).map(|s| s.seen);
        seen.is_none_or(|seen| self.time() - seen > SILENCE)
    }

    /// Something hits everyone this near a point of a plot: worth so much of their suit.
    fn hit(&mut self, plot: Plot, peril: Peril, near: impl Fn(V3) -> bool, worth: f64) {
        let Some((_, _, terrain)) = self.nav.body(plot.body) else {
            return;
        };
        let site = Site::new(terrain, plot.frame());
        let hurt: Vec<String> = self
            .present
            .values()
            .filter(|p| !p.bot && !p.ghost)
            .filter(|p| {
                site.point_of(p.frame, p.from)
                    .is_some_and(|(at, _)| near(at.map(f64::from)))
            })
            .map(|p| p.name.clone())
            .collect();
        for name in hurt {
            let Some(suit) = self.perils.suits.get_mut(&name).filter(|s| s.under) else {
                continue;
            };
            suit.left = (suit.left - worth).max(0.0);
            let left = suit.left as f32;
            let hit = Some(peril);
            self.tell(
                &name,
                ServerMessage::Suit {
                    left,
                    by: None,
                    hit,
                },
            );
        }
    }

    /// What a stroke of someone's lets loose: the pockets of gas it opened, and rock overhead.
    /// `above`: how high the stroke is over their feet; `depth`: how deep under the ground.
    pub(super) fn let_loose(
        &mut self,
        plot: Plot,
        stroke: Stroke,
        opened: &[(V3, f64)],
        above: f32,
        depth: f64,
    ) {
        for (at, wide) in opened {
            self.perils.news.push(ServerMessage::Burst {
                plot,
                at: at.map(|v| v as f32),
                wide: *wide as f32,
            });
            let reach = f64::from(perils::GAS_REACH) + wide;
            let near = |feet: V3| {
                orbit::length(orbit::sub(orbit::add(feet, [0.0, 1.0, 0.0]), *at)) < reach
            };
            self.hit(plot, Peril::Gas, near, perils::GAS);
        }
        let dice = [stroke.0, stroke.1, stroke.2]
            .iter()
            .fold(u64::from(plot.x) ^ u64::from(plot.y) << 20, |h, v| {
                (h ^ (*v as u16 as u64)).wrapping_mul(0x9FB2_1C65_1E98_DF25)
            })
            >> 40;
        if stroke.3 == Tool::Ship
            || above < 1.6
            || depth < perils::LOOSE_UNDER
            || !dice.is_multiple_of(perils::LOOSE)
        {
            return;
        }
        let at = stroke.at();
        self.perils.news.push(ServerMessage::Cracks {
            plot,
            at: at.map(|v| v as f32),
        });
        let due = self.time() + perils::CRACKS;
        self.perils.falling.push(Falling { due, plot, at });
    }

    /// Everyone hears of rock that came down for want of anything under it.
    pub(super) fn fell(&mut self, plot: Plot, stroke: Stroke) {
        let by = 0;
        self.perils
            .news
            .push(ServerMessage::Dug { plot, stroke, by });
    }

    /// What everyone hears of what was let loose.
    pub fn take_news(&mut self) -> Vec<ServerMessage> {
        std::mem::take(&mut self.perils.news)
    }

    /// The rock that comes down now: a hollow where it was, and who stood under it hit.
    pub fn tick_perils(&mut self) -> Vec<ServerMessage> {
        if self.perils.falling.is_empty() {
            return Vec::new();
        }
        let now = self.time();
        let falling = std::mem::take(&mut self.perils.falling);
        let (now_falls, later) = falling.into_iter().partition(|f| f.due <= now);
        self.perils.falling = later;
        let falls: Vec<Falling> = now_falls;
        let mut told = Vec::new();
        for Falling { plot, at, .. } in falls {
            let near = |feet: V3| {
                let across = (feet[0] - at[0]).hypot(feet[2] - at[2]);
                across < f64::from(perils::ROCKS_REACH) && (0.0..14.0).contains(&(at[1] - feet[1]))
            };
            self.hit(plot, Peril::Rocks, near, perils::ROCKS);
            let up = orbit::add(at, [0.0, 0.35, 0.0]);
            if let Some(stroke) = Stroke::new(up, Tool::Pick)
                && self.mining.falls(plot, stroke)
            {
                self.dirty = true;
                told.push(ServerMessage::Dug {
                    plot,
                    stroke,
                    by: 0,
                });
                let world = self.nav.body(plot.body).map(|(_, _, terrain)| terrain);
                if let (Some(terrain), Some(makeup)) =
                    (world, minerals::makeup(&self.nav, plot.body))
                {
                    let fallen = self.mining.crumble(plot, &[stroke], (&terrain, &makeup));
                    for (plot, stroke, _) in fallen {
                        let by = 0;
                        told.push(ServerMessage::Dug { plot, stroke, by });
                    }
                }
            }
        }
        told
    }

    /// What was dug is one's haul, until one is back in the open.
    pub(super) fn hauls(&mut self, name: &str, got: &[(Good, u64)]) {
        if let Some(suit) = self.perils.suits.get_mut(name).filter(|s| s.under) {
            for (good, n) in got {
                *suit.haul.entry(*good).or_default() += n;
            }
        }
    }

    /// A suit gone: its wearer is brought back up, what they had dug left where they were.
    fn faint(&mut self, presence: u64, name: &str) -> Vec<ServerMessage> {
        let now = self.time();
        let Some(suit) = self.perils.suits.get_mut(name) else {
            return Vec::new();
        };
        suit.left = MENDED;
        suit.under = false;
        let haul = std::mem::take(&mut suit.haul);
        let open = suit.open;
        let Some(here) = self.present.get(&presence) else {
            return Vec::new();
        };
        let (frame, from) = (here.frame, here.from);
        let Some(place) = self.back_up(name, frame, from, open) else {
            return Vec::new();
        };
        let Some(record) = self.players.get_mut(name) else {
            return Vec::new();
        };
        let mut goods = Vec::new();
        for (good, n) in haul {
            let held = match good {
                Good::Ore => &mut record.ore,
                good => record.goods.entry(good).or_default(),
            };
            let n = n.min(*held);
            *held -= n;
            if n > 0 {
                goods.push((good, n));
            }
        }
        record.goods.retain(|_, n| *n > 0);
        if !goods.is_empty() {
            if record.caches.len() >= perils::CACHES {
                record.caches.remove(0);
            }
            record.caches.push(Cache {
                frame,
                position: from,
                goods,
            });
        }
        record.place = Some(place);
        let caches = record.caches.clone();
        self.dirty = true;
        if let Some(here) = self.present.get_mut(&presence) {
            here.place = Some(place);
            here.frame = place.frame;
            here.from = place.position;
            here.since = now;
            here.leeway = 6.0;
        }
        self.tell_purse(name);
        self.tell(name, ServerMessage::Caches { caches });
        self.tell(name, ServerMessage::Fainted { place });
        self.tell(
            name,
            ServerMessage::Suit {
                left: MENDED as f32,
                by: None,
                hit: None,
            },
        );
        vec![ServerMessage::Walked { presence, place }]
    }

    /// Where one is brought back up: beside one's ship when it is on that ground, else where one
    /// last stood in the open, else right above.
    fn back_up(
        &self,
        name: &str,
        frame: Frame,
        from: [f32; 3],
        open: Option<Place>,
    ) -> Option<Place> {
        let Frame::Ground { body, .. } = frame else {
            return None;
        };
        let (_, _, terrain) = self.nav.body(body)?;
        let here = Site::new(terrain, frame);
        let stand = |x: f32, z: f32, heading: f32| Place {
            position: [x, here.height(x, z) + 0.05, z],
            heading,
            frame,
            drift: None,
        };
        let ship = self.ships.values().find_map(|s| {
            let close = distance(s.place.position, from) < 2_000.0;
            (s.owner == name && !s.base && s.place.frame == frame && close).then(|| {
                let [x, _, z] = s.place.position;
                // (A step beyond its hull.)
                stand(x + s.hull() + 2.0, z, std::f32::consts::FRAC_PI_2)
            })
        });
        ship.or(open.filter(|p| p.frame == frame))
            .or_else(|| Some(stand(from[0] + 6.0, from[2], 0.0)))
    }

    /// What one left at the bottom, taken up again by who stands by it.
    fn fetch(&mut self, presence: u64, name: &str) {
        let Some(here) = self.present.get(&presence).filter(|p| !p.afloat) else {
            return;
        };
        let Frame::Ground { body, .. } = here.frame else {
            return;
        };
        let (frame, from) = (here.frame, here.from);
        let Some(record) = self.players.get(name).filter(|r| !r.caches.is_empty()) else {
            return;
        };
        let Some((_, _, terrain)) = self.nav.body(body) else {
            return;
        };
        let site = Site::new(terrain, frame);
        let by = record.caches.iter().position(|c| {
            let there = site.point_of(c.frame, c.position);
            there.is_some_and(|(at, _)| distance(at, from) < perils::CACHE_REACH)
        });
        let (Some(k), Some(record)) = (by, self.players.get_mut(name)) else {
            return;
        };
        let mut got = record.caches.remove(k).goods;
        for (good, n) in &mut got {
            let most = good.most();
            let held = match good {
                Good::Ore => &mut record.ore,
                good => record.goods.entry(*good).or_default(),
            };
            *n = (*n).min(most.saturating_sub(*held));
            *held += *n;
        }
        got.retain(|(_, n)| *n > 0);
        let caches = record.caches.clone();
        self.dirty = true;
        self.hauls(name, &got);
        self.tell_purse(name);
        self.tell(name, ServerMessage::Caches { caches });
        self.tell(name, ServerMessage::Haul { got });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mmo_protocol::dig::{Dug, Rock, lodes_near};

    /// Someone on foot on a world, over a lode; what is so deep under them.
    fn on(name: &str, world: &str) -> (std::path::PathBuf, Galaxy, u64, Plot) {
        let dir = std::env::temp_dir().join(format!("mmo-perils-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        let mut galaxy = Galaxy::load_or_create(&dir, "test", 1).unwrap();
        galaxy.arrive("Miner", false);
        let (presence, _) = galaxy.come_aboard("Miner", false);
        let body = galaxy.nav.beacons.iter().position(|b| b.en == world);
        let body = body.unwrap() as u32;
        let (_, _, terrain) = galaxy.nav.body(body).unwrap();
        let makeup = minerals::makeup(&galaxy.nav, body).unwrap();
        let lode = lodes_near(&terrain, &makeup, body, [0.6, 0.0, 0.8], 800.0)[0];
        let plot = Plot::of(lode.frame).unwrap();
        (dir, galaxy, presence, plot)
    }

    fn stand(galaxy: &mut Galaxy, presence: u64, plot: Plot, at: [f32; 3]) {
        let place = Place {
            position: at,
            heading: 0.0,
            frame: plot.frame(),
            drift: None,
        };
        let here = galaxy.present.get_mut(&presence).unwrap();
        here.frame = plot.frame();
        here.from = at;
        here.place = Some(place);
    }

    /// Puts a player of a save, on foot on a world, in a hollow deep under the ground beside a pocket
    /// of gas, for the captures: `SAVE=<folder> WHO=<name>` (its galaxy is `essai`).
    #[test]
    #[ignore = "changes a save, for the captures"]
    fn a_hollow_to_try() {
        let var = |name| std::env::var(name).unwrap();
        let mut galaxy = Galaxy::load_or_create(var("SAVE").as_ref(), "essai", 1234).unwrap();
        let place = galaxy.players[&var("WHO")].place.unwrap();
        let first = Plot::of(place.frame).unwrap();
        let (_, _, terrain) = galaxy.nav.body(first.body).unwrap();
        let makeup = minerals::makeup(&galaxy.nav, first.body).unwrap();
        let (plot, at, wide) = first
            .around()
            .find_map(|plot| {
                let rock = Rock::new(&terrain, &makeup, plot);
                let deep = |k: i32| rock.pockets_near([0.0, f64::from(k) * -4.0, 0.0], 4.0);
                let (at, _, wide) = (10..13).flat_map(deep).find(|p| p.0[0] < 0.0)?;
                Some((plot, at, wide))
            })
            .unwrap();
        let strokes = galaxy.mining.warm(plot, &terrain, &makeup);
        assert!(galaxy.mining.warm[strokes].rock.plot == plot);
        for k in 0..9 {
            let off = [f64::from(k % 3) - 1.0, f64::from(k / 3) * 0.9, 0.0];
            let from = orbit::add(at, [wide + 3.3, -0.4, 0.0]);
            let stroke = Stroke::new(orbit::add(from, off), Tool::Ship).unwrap();
            galaxy.mining.falls(plot, stroke);
        }
        let site = Site::new(terrain, place.frame);
        let feet = orbit::add(at, [wide + 3.3, -1.4, 0.0]).map(|v| v as f32);
        let (position, turn) = site.point_of(plot.frame(), feet).unwrap();
        println!("{plot:?}: gas at {at:?}, {wide} wide; standing at {position:?}");
        let record = galaxy.players.get_mut(&var("WHO")).unwrap();
        record.place = Some(Place {
            position,
            heading: turn + std::f32::consts::FRAC_PI_2,
            ..place
        });
        galaxy.save().unwrap();
    }

    /// The same, of WHO and WITH in the nearest cave of crystals: WHO sees WITH from the side.
    #[test]
    #[ignore = "makes a save to try the game in"]
    fn a_cave_to_try() {
        let var = |name| std::env::var(name).unwrap();
        let mut galaxy = Galaxy::load_or_create(var("SAVE").as_ref(), "essai", 1234).unwrap();
        let place = galaxy.players[&var("WHO")].place.unwrap();
        let first = Plot::of(place.frame).unwrap();
        let (_, _, terrain) = galaxy.nav.body(first.body).unwrap();
        let makeup = minerals::makeup(&galaxy.nav, first.body).unwrap();
        let around = |k: u32| Plot {
            x: first.x + k % 12,
            y: first.y + k / 12,
            ..first
        };
        let rock = (0..144)
            .map(|k| Rock::new(&terrain, &makeup, around(k)))
            .find(|rock| rock.geodes().iter().any(|g| g.is_cave()))
            .unwrap();
        let geode = rock.geodes().iter().find(|g| g.is_cave()).unwrap().clone();
        // (Opened on one side, or nobody would know of it.)
        let door = orbit::add(geode.at, [geode.wide + 0.6, 0.0, 0.0]);
        let plot = rock.plot;
        let warm = galaxy.mining.warm(plot, &terrain, &makeup);
        assert!(galaxy.mining.warm[warm].rock.plot == plot);
        assert!(
            galaxy
                .mining
                .falls(plot, Stroke::new(door, Tool::Ship).unwrap())
        );
        let dug = Dug::new(rock, |_| None);
        let frame = dug.rock.plot.frame();
        let stand = |x: f64, z: f64| {
            let at = orbit::add(geode.at, [x * geode.wide, 0.0, z * geode.wide]);
            let down = |k: i32| orbit::add(at, [0.0, f64::from(k) * -0.1, 0.0]);
            let floor = (0..80)
                .find(|k| dug.density_at(down(*k)) > 0.0)
                .unwrap_or(0);
            down(floor - 1).map(|v| v as f32)
        };
        println!(
            "{:?} of {} m, {frame:?}, at {:?}",
            geode.mineral, geode.wide, geode.at
        );
        for (who, at, heading) in [
            (var("WHO"), stand(0.05, 0.6), 0.12),
            (
                var("WITH"),
                stand(-0.35, -0.15),
                std::f32::consts::FRAC_PI_2,
            ),
        ] {
            println!("{who} at {at:?}");
            let site = Site::new(terrain, place.frame);
            let (position, turn) = site.point_of(frame, at).unwrap();
            let record = galaxy.players.get_mut(&who).unwrap();
            record.ore = record.ore.max(500);
            record.place = Some(Place {
                position,
                heading: heading + turn,
                ..place
            });
            // (One comes back where one's ship waits.)
            if let Some(ship) = record.starter {
                galaxy.ships.get_mut(&ship).unwrap().place.frame = place.frame;
            }
        }
        galaxy.save().unwrap();
    }

    /// So many seconds go by for them, there.
    fn wait(galaxy: &mut Galaxy, presence: u64, seconds: f64) -> Vec<ServerMessage> {
        let mut told = Vec::new();
        for _ in 0..(seconds / 0.5) as usize {
            if let Some(suit) = galaxy.perils.suits.get_mut("Miner") {
                suit.seen -= 0.5;
            }
            galaxy.breathe(presence, "Miner");
            told.extend(galaxy.take_told("Miner"));
        }
        told
    }

    fn left(galaxy: &Galaxy) -> f64 {
        galaxy.perils.suits["Miner"].left
    }

    #[test]
    fn who_stays_too_deep_leaves_their_haul_and_fetches_it() {
        let (dir, mut galaxy, who, plot) = on("deep", "Mars");
        stand(&mut galaxy, who, plot, [0.0, 0.5, 0.0]);
        wait(&mut galaxy, who, 2.0);
        assert_eq!(left(&galaxy), 1.0);
        // Not deep: nothing wears it.
        stand(&mut galaxy, who, plot, [0.0, -8.0, 0.0]);
        wait(&mut galaxy, who, 30.0);
        assert!(left(&galaxy) > 0.5);
        let bottom = [0.0, -55.0, 0.0];
        stand(&mut galaxy, who, plot, bottom);
        wait(&mut galaxy, who, 5.0);
        galaxy.players.get_mut("Miner").unwrap().goods = [(Good::Sulfur, 7)].into();
        galaxy.hauls("Miner", &[(Good::Sulfur, 5)]);
        let told = wait(&mut galaxy, who, 200.0);
        let up = told.iter().find_map(|m| match m {
            ServerMessage::Fainted { place } => Some(*place),
            _ => None,
        });
        // Back in the open; the two they came with are still theirs.
        assert!(up.unwrap().position[1] > -5.0);
        let record = &galaxy.players["Miner"];
        assert_eq!(record.goods[&Good::Sulfur], 2);
        assert_eq!(record.caches.len(), 1);
        assert_eq!(record.caches[0].goods, vec![(Good::Sulfur, 5)]);
        assert_eq!(record.place, up);
        galaxy.save().unwrap();
        assert!(left(&galaxy) > 0.9);
        stand(&mut galaxy, who, plot, bottom);
        let told = wait(&mut galaxy, who, 1.0);
        let got = vec![(Good::Sulfur, 5)];
        assert!(told.contains(&ServerMessage::Haul { got }));
        assert!(galaxy.players["Miner"].caches.is_empty());
        assert_eq!(galaxy.players["Miner"].goods[&Good::Sulfur], 7);
        // Brought up, it is theirs for good.
        stand(&mut galaxy, who, plot, [0.0, 0.5, 0.0]);
        wait(&mut galaxy, who, 1.0);
        assert!(galaxy.perils.suits["Miner"].haul.is_empty());
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn gas_and_rock_hit_who_is_near_and_nobody_else() {
        let (dir, mut galaxy, who, plot) = on("gas", "Mars");
        let (_, _, terrain) = galaxy.nav.body(plot.body).unwrap();
        let makeup = minerals::makeup(&galaxy.nav, plot.body).unwrap();
        let rock = Rock::new(&terrain, &makeup, plot);
        let (at, _, wide) = (3..13)
            .flat_map(|k| rock.pockets_near([0.0, -4.0 * f64::from(k), 0.0], 6.0))
            .find(|(at, _, _)| at[1] < -10.0)
            .unwrap();
        // A laser reaches it from afar, and one is none the worse for it.
        let far = |k: f64| [at[0], at[1] + wide + k, at[2]].map(|v| v as f32);
        let stroke = Stroke::new(far(0.1).map(f64::from), Tool::Laser).unwrap();
        for (feet, worth) in [(6.0, 0.0), (0.5, perils::GAS)] {
            stand(&mut galaxy, who, plot, far(feet));
            wait(&mut galaxy, who, 1.0);
            galaxy.perils.suits.get_mut("Miner").unwrap().left = 0.9;
            galaxy.dig(who, "Miner", plot, stroke);
            assert_eq!(galaxy.take_news().len(), 1, "{feet}");
            assert!((left(&galaxy) - (0.9 - worth)).abs() < 1e-6);
            galaxy.mining = Default::default();
        }
        // Rock overhead: some strokes bring some down, after a while.
        stand(&mut galaxy, who, plot, [0.0, -12.0, 0.0]);
        wait(&mut galaxy, who, 1.0);
        galaxy.perils.suits.get_mut("Miner").unwrap().left = 0.9;
        let mut cracks = 0;
        for k in 0..90 {
            galaxy.mining = Default::default();
            let at = [0.3, -9.9 + 0.01 * f64::from(k), 0.2];
            galaxy.dig(who, "Miner", plot, Stroke::new(at, Tool::Pick).unwrap());
            let news = galaxy.take_news();
            cracks += news
                .iter()
                .filter(|m| matches!(m, ServerMessage::Cracks { .. }))
                .count();
            assert!(galaxy.tick_perils().is_empty());
        }
        assert!((1..30).contains(&cracks), "{cracks}");
        for falling in &mut galaxy.perils.falling {
            falling.due = 0.0;
        }
        galaxy.perils.falling.truncate(1);
        assert_eq!(galaxy.tick_perils().len(), 1);
        assert!((left(&galaxy) - (0.9 - perils::ROCKS)).abs() < 1e-6);
        std::fs::remove_dir_all(dir).ok();
    }
}
