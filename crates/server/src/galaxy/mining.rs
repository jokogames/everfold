//! Digging the ground of the worlds ([`dig`]): each stroke checked (who, from where, how fast, and
//! whether that ground may be taken at all), kept, and what was in the rock given to who dug it.

use std::collections::{BTreeMap, HashMap, HashSet};

use mmo_protocol::dig::{self, Dug, Plot, Rock, Stroke, Tile, Tool};
use mmo_protocol::market::Good;
use mmo_protocol::minerals::{self, Makeup, Mineral};
use mmo_protocol::nav::{Frame, Site};
use mmo_protocol::orbit;
use mmo_protocol::realm::What;
use mmo_protocol::terrain::Terrain;
use mmo_protocol::{Mode, ServerMessage, tester};

use super::Galaxy;

/// Plots kept worked out, the last ones dug.
const WARM: usize = 12;
/// Strokes one may be ahead of their tool's pace: the network's jitter.
const AHEAD: f64 = 3.0;
/// A plot dug more than this is not looked through all at once for what nothing holds.
const SWEPT: usize = 600;

/// What is dug, and by whom lately.
#[derive(Default)]
pub struct Mining {
    dug: HashMap<Plot, Vec<Stroke>>,
    /// The plots looked through for what nothing holds, dug before that was looked for.
    swept: HashSet<Plot>,
    /// The plots dug last, the latest at the end.
    pub(super) warm: Vec<Dug>,
    /// When each connection's next stroke is due.
    due: HashMap<u64, f64>,
    /// What each player has of a mineral (none: of plain rock) that does not make one yet, in points of
    /// the lattice.
    crumbs: HashMap<String, BTreeMap<Option<Mineral>, u32>>,
    /// The strokes of those kept for trying the game: taken back when they go.
    borrowed: HashMap<String, Vec<(Plot, Stroke)>>,
}

impl Mining {
    /// The plot worked out, dug as it is: where it is among the last ones.
    pub(super) fn warm(&mut self, plot: Plot, terrain: &Terrain, makeup: &Makeup) -> usize {
        if let Some(k) = self.warm.iter().position(|d| d.rock.plot == plot) {
            return k;
        }
        if self.warm.len() >= WARM {
            self.warm.remove(0);
        }
        let rock = Rock::new(terrain, makeup, plot);
        let dug = Dug::new(rock, |p| self.dug.get(&p).map(Vec::as_slice));
        self.warm.push(dug);
        self.warm.len() - 1
    }

    /// Rock that comes down by itself, from a plot someone just dug: whether there was any.
    pub(super) fn falls(&mut self, plot: Plot, stroke: Stroke) -> bool {
        let full = self.dug.get(&plot).map_or(0, Vec::len) >= dig::MOST_STROKES;
        let Some(warm) = self.warm.iter_mut().find(|d| d.rock.plot == plot) else {
            return false;
        };
        if full || warm.rock.plot_under(stroke.at()) != plot || warm.strike(stroke).is_none() {
            return false;
        }
        self.keep(plot, stroke);
        // (Kept no longer than what whoever tries the game dug right there.)
        for theirs in self.borrowed.values_mut() {
            if theirs.iter().rev().take(20).any(|(p, _)| *p == plot) {
                theirs.push((plot, stroke));
                break;
            }
        }
        true
    }

    /// What nothing holds any more about some strokes of a plot comes down: each of the strokes
    /// that take it away, and what was in it. (A bite may let go of a little more: looked at again.)
    pub(super) fn crumble(
        &mut self,
        plot: Plot,
        strokes: &[Stroke],
        (terrain, makeup): (&Terrain, &Makeup),
    ) -> Vec<(Plot, Stroke, dig::Taken)> {
        let mut gone = Vec::new();
        let mut about = strokes.to_vec();
        for _ in 0..4 {
            let k = self.warm(plot, terrain, makeup);
            let loose = self.warm[k].loose(&about);
            about.clear();
            for (of, stroke) in loose {
                if !of.is_sound(terrain)
                    || self.dug.get(&of).map_or(0, Vec::len) >= dig::MOST_STROKES
                {
                    continue;
                }
                let k = self.warm(of, terrain, makeup);
                if self.warm[k].rock.plot_under(stroke.at()) != of {
                    continue;
                }
                let Some(taken) = self.warm[k].strike(stroke) else {
                    continue;
                };
                self.keep(of, stroke);
                if of == plot {
                    about.push(stroke);
                }
                gone.push((of, stroke, taken));
            }
            if about.is_empty() {
                break;
            }
        }
        gone
    }

    /// A stroke kept, felt in the plots round its own.
    fn keep(&mut self, plot: Plot, stroke: Stroke) {
        for other in &mut self.warm {
            if other.rock.plot != plot && other.rock.plot.around().any(|p| p == plot) {
                other.add(plot, &[stroke]);
            }
        }
        self.dug.entry(plot).or_default().push(stroke);
    }

    pub fn load(saved: Vec<(Plot, Vec<Stroke>)>) -> Self {
        Mining {
            dug: saved.into_iter().collect(),
            ..Default::default()
        }
    }

    /// What is kept of it: all but what was only tried.
    pub fn save(&self) -> Vec<(Plot, Vec<Stroke>)> {
        let mut all: Vec<_> = self
            .dug
            .iter()
            .map(|(plot, strokes)| {
                let tried = |s: &Stroke| {
                    self.borrowed
                        .values()
                        .flatten()
                        .any(|(p, b)| p == plot && b == s)
                };
                (
                    *plot,
                    strokes.iter().filter(|s| !tried(s)).copied().collect(),
                )
            })
            .filter(|(_, strokes): &(Plot, Vec<Stroke>)| !strokes.is_empty())
            .collect();
        all.sort_by_key(|(plot, _)| *plot);
        all
    }

    /// What was left in the air in a tile's plots before anything came down by itself.
    fn sweep(&mut self, tile: Tile, terrain: &Terrain, makeup: &Makeup) -> bool {
        let mut swept = false;
        for (plot, strokes) in self.holes(tile) {
            if self.swept.insert(plot) && strokes.len() <= SWEPT {
                swept |= !self.crumble(plot, &strokes, (terrain, makeup)).is_empty();
            }
        }
        swept
    }

    /// The strokes of a tile's plots.
    pub fn holes(&self, tile: Tile) -> Vec<(Plot, Vec<Stroke>)> {
        (0..64u32)
            .filter_map(|k| {
                let plot = Plot {
                    body: tile.body,
                    face: tile.face,
                    x: tile.x.checked_mul(8)?.checked_add(k % 8)?,
                    y: tile.y.checked_mul(8)?.checked_add(k / 8)?,
                };
                self.dug.get(&plot).map(|s| (plot, s.clone()))
            })
            .collect()
    }
}

impl Galaxy {
    /// A stroke given to the ground: who gets what of it, or none when it was refused or met no
    /// rock.
    pub fn dig(
        &mut self,
        presence: u64,
        name: &str,
        plot: Plot,
        stroke: Stroke,
    ) -> Option<Vec<(Good, u64)>> {
        if self.is_kept_from(name, What::Dig, plot.body) {
            return None;
        }
        let now = self.time();
        let here = self.present.get(&presence)?;
        if here.name != name {
            return None;
        }
        // (None for the Earth and the Moon.)
        let makeup = minerals::makeup(&self.nav, plot.body)?;
        let (system, _, terrain) = self.nav.body(plot.body)?;
        if !plot.is_sound(&terrain) {
            return None;
        }
        let tool = stroke.3;
        if tool == Tool::Fallen {
            return None;
        }
        let at = stroke.at();
        let flown = self.pilots.iter().find(|(_, p)| *p == name);
        let mut above = 0.0;
        if tool == Tool::Ship {
            // From a ship flying over an asteroid or a comet.
            let id = flown?.0;
            let ship = self.ships.get(id)?;
            let frame = ship.place.frame;
            if !terrain.small
                || self.flights.get(id).is_some_and(|f| f.arrives > now)
                || !matches!(frame, Frame::Beacon(_) | Frame::Open { .. })
                || self.nav.system_of(frame) != system
            {
                return None;
            }
            let from = self.nav.world(frame, ship.place.position, now);
            let there = self.nav.world(plot.frame(), at.map(|v| v as f32), now);
            // (It flies on between two words of its pilot.)
            if orbit::length(orbit::sub(there, from)) > f64::from(tool.reach()) * 1.3 {
                return None;
            }
        } else {
            let Frame::Ground { body, .. } = here.frame else {
                return None;
            };
            if body != plot.body || flown.is_some() {
                return None;
            }
            let (there, _) =
                Site::new(terrain, here.frame).point_of(plot.frame(), at.map(|v| v as f32))?;
            above = there[1] - here.from[1];
            let eye = [here.from[0], here.from[1] + 1.5, here.from[2]];
            if mmo_protocol::rules::distance(there, eye) > tool.reach() + 1.0 {
                return None;
            }
        }
        let pace = self.gear(name).pace(tool);
        let due = self.mining.due.get(&presence).copied().unwrap_or(0.0);
        if due > now + AHEAD * pace {
            return None;
        }
        let strokes = self.mining.dug.get(&plot).map_or(0, Vec::len);
        if strokes >= dig::MOST_STROKES {
            return None;
        }
        let mining = &mut self.mining;
        let k = mining.warm(plot, &terrain, &makeup);
        let warm = &mut mining.warm[k];
        // The stroke is of the plot it is in, not too deep, and not on a city's ground.
        let point = warm.rock.locate(at);
        let up = Site::new(terrain, plot.frame()).up();
        let depth = warm.top(point.fine) - point.height;
        if warm.rock.plot_under(at) != plot
            || depth > dig::DEEPEST
            || mmo_protocol::town::away(&terrain, up).is_some_and(|far| far < dig::TOWN)
        {
            return None;
        }
        let mut taken = warm.strike(stroke)?;
        // (The last one dug, at the end.)
        let warm = mining.warm.remove(k);
        mining.warm.push(warm);
        mining.keep(plot, stroke);
        mining.due.insert(presence, due.max(now) + pace);
        // What it held up comes down, and is theirs too.
        let fallen = mining.crumble(plot, &[stroke], (&terrain, &makeup));
        if tester(name).is_some() {
            let theirs = mining.borrowed.entry(name.to_string()).or_default();
            theirs.push((plot, stroke));
            theirs.extend(fallen.iter().map(|(plot, stroke, _)| (*plot, *stroke)));
        }
        for (plot, stroke, more) in fallen {
            taken.rock += more.rock;
            for (mineral, points) in more.minerals {
                *taken.minerals.entry(mineral).or_default() += points;
            }
            self.fell(plot, stroke);
        }
        self.dirty = true;
        self.let_loose(plot, stroke, &taken.opened, above, depth);
        // Who does not play survival digs for the pleasure of it.
        if self.mode(name) != Mode::Survival {
            return Some(Vec::new());
        }
        let crumbs = self.mining.crumbs.entry(name.to_string()).or_default();
        let mut whole = |of: Option<Mineral>, points: u32, one: u32| {
            let held = crumbs.entry(of).or_default();
            *held += points.div_ceil(tool.waste());
            let made = *held / one;
            *held %= one;
            u64::from(made)
        };
        let mut got: Vec<(Good, u64)> = taken
            .minerals
            .iter()
            .map(|(m, points)| (m.good(), whole(Some(*m), *points, dig::POINTS)))
            .collect();
        got.push((Good::Ore, whole(None, taken.rock, dig::ROCK_POINTS)));
        got.retain(|(_, n)| *n > 0);
        if !got.is_empty() {
            let record = self.players.get_mut(name)?;
            for (good, n) in &mut got {
                let most = good.most();
                // (One carries only so many: the rest is left there.)
                let held = match good {
                    Good::Ore => &mut record.ore,
                    good => record.goods.entry(*good).or_default(),
                };
                let more = (*n).min(most.saturating_sub(*held));
                *held += more;
                *n = more;
            }
            self.tell_purse(name);
            self.hauls(name, &got);
        }
        Some(got)
    }

    pub fn holes(&self, tile: Tile) -> Vec<(Plot, Vec<Stroke>)> {
        self.mining.holes(tile)
    }

    /// The same for who comes near: nothing is left hanging there.
    pub fn holes_swept(&mut self, tile: Tile) -> Vec<(Plot, Vec<Stroke>)> {
        let world = self.nav.body(tile.body).map(|(_, _, terrain)| terrain);
        if let (Some(terrain), Some(makeup)) = (world, minerals::makeup(&self.nav, tile.body)) {
            self.dirty |= self.mining.sweep(tile, &terrain, &makeup);
        }
        self.holes(tile)
    }

    /// What a player kept for trying the game dug is filled again.
    pub(super) fn fill_again(&mut self, name: &str) -> Vec<ServerMessage> {
        self.mining.crumbs.remove(name);
        self.perils.forget(name);
        let theirs = self.mining.borrowed.remove(name).unwrap_or_default();
        if theirs.is_empty() {
            return Vec::new();
        }
        let mut tiles = std::collections::BTreeSet::new();
        for (plot, stroke) in theirs {
            tiles.insert(plot.tile());
            if let Some(strokes) = self.mining.dug.get_mut(&plot) {
                strokes.retain(|s| *s != stroke);
                if strokes.is_empty() {
                    self.mining.dug.remove(&plot);
                }
            }
        }
        self.mining.warm.clear();
        tiles
            .into_iter()
            .map(|tile| ServerMessage::Holes {
                tile,
                plots: self.holes(tile),
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mmo_protocol::dig::lodes_near;
    use mmo_protocol::modes;

    fn galaxy(name: &str) -> (std::path::PathBuf, Galaxy) {
        let dir = std::env::temp_dir().join(format!("mmo-dig-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        let galaxy = Galaxy::load_or_create(&dir, "test", 1).unwrap();
        (dir, galaxy)
    }

    fn body(galaxy: &Galaxy, name: &str) -> u32 {
        let found = galaxy.nav.beacons.iter().position(|b| b.en == name);
        found.unwrap() as u32
    }

    /// Someone standing on a lode of a world: the plot, and where its mound is in it.
    fn on_a_lode(galaxy: &mut Galaxy, name: &str, world: &str) -> (u64, Plot, [f64; 3]) {
        galaxy.arrive(name, false);
        let (presence, _) = galaxy.come_aboard(name, false);
        let body = body(galaxy, world);
        let (_, _, terrain) = galaxy.nav.body(body).unwrap();
        let makeup = minerals::makeup(&galaxy.nav, body).unwrap();
        let lode = lodes_near(&terrain, &makeup, body, [0.6, 0.0, 0.8], 800.0)[0];
        let plot = Plot::of(lode.frame).unwrap();
        let site = Site::new(terrain, plot.frame());
        let (at, _) = site.seen_from_here(lode.frame).unwrap();
        let here = galaxy.present.get_mut(&presence).unwrap();
        here.frame = plot.frame();
        here.from = [at[0], at[1] + 1.0, at[2]];
        (presence, plot, at.map(f64::from))
    }

    #[test]
    fn one_digs_within_reach_at_the_tools_pace_and_keeps_what_was_there() {
        let (dir, mut galaxy) = galaxy("reach");
        let (who, plot, at) = on_a_lode(&mut galaxy, "Miner", "Mars");
        let stroke = |down: f64, tool| Stroke::new([at[0], at[1] - down, at[2]], tool).unwrap();
        // Out of reach of the pick, not of the laser.
        assert_eq!(
            galaxy.dig(who, "Miner", plot, stroke(3.6, Tool::Pick)),
            None
        );
        assert!(
            galaxy
                .dig(who, "Miner", plot, stroke(3.6, Tool::Laser))
                .is_some()
        );
        let mut taken = 0;
        for k in 0..10 {
            let down = -0.5 + 0.15 * f64::from(k);
            taken += u32::from(
                galaxy
                    .dig(who, "Miner", plot, stroke(down, Tool::Pick))
                    .is_some(),
            );
        }
        // Too fast: a few only.
        assert!((1..=4).contains(&taken), "{taken}");
        for k in 0..12 {
            galaxy.mining.due.clear();
            let down = 1.1 + 0.15 * f64::from(k);
            galaxy.dig(who, "Miner", plot, stroke(down, Tool::Pick));
        }
        let purse = galaxy.purse("Miner");
        assert!(
            purse.goods.iter().map(|(_, n)| n).sum::<u64>() > 3,
            "{purse:?}"
        );
        // Not from another plot's list, nor somewhere else.
        let beside = Plot {
            x: plot.x + 1,
            ..plot
        };
        galaxy.mining.due.clear();
        assert_eq!(
            galaxy.dig(who, "Miner", beside, stroke(1.0, Tool::Laser)),
            None
        );
        // Kept, and told to who asks.
        let strokes = galaxy.mining.dug[&plot].len();
        assert_eq!(
            galaxy.holes(plot.tile()),
            vec![(plot, galaxy.mining.dug[&plot].clone())]
        );
        galaxy.save().unwrap();
        drop(galaxy);
        let again = Galaxy::load_or_create(&dir, "test", 1).unwrap();
        assert_eq!(again.mining.dug[&plot].len(), strokes);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn what_nothing_holds_comes_down() {
        let (dir, mut galaxy) = galaxy("loose");
        let (who, plot, at) = on_a_lode(&mut galaxy, "Miner", "Mars");
        let body = plot.body;
        let (_, _, terrain) = galaxy.nav.body(body).unwrap();
        let makeup = minerals::makeup(&galaxy.nav, body).unwrap();
        let middle = [at[0], at[1] - 2.5, at[2]];
        // All round a ball of rock, from the top down.
        let mut round = Vec::new();
        for k in 0..260 {
            let up = 1.0 - (f64::from(k) + 0.5) / 130.0;
            let turn = f64::from(k) * 2.399_963;
            let flat = (1.0 - up * up).sqrt();
            let off = [turn.cos() * flat, up, turn.sin() * flat].map(|v| v * 1.1);
            round.push(Stroke::new(orbit::add(middle, off), Tool::Laser).unwrap());
        }
        let mut fell = Vec::new();
        let started = std::time::Instant::now();
        for stroke in &round {
            galaxy.mining.due.clear();
            galaxy.take_news();
            galaxy.dig(who, "Miner", plot, *stroke);
            let news = galaxy.take_news();
            fell.push(
                (news.iter())
                    .filter(|m| matches!(m, ServerMessage::Dug { by: 0, .. }))
                    .count(),
            );
        }
        let each = started.elapsed().as_secs_f64() * 1e3 / round.len() as f64;
        println!("{each:.2} ms a stroke, {fell:?}");
        assert!(fell.iter().sum::<usize>() > 5);
        let k = galaxy.mining.warm(plot, &terrain, &makeup);
        assert!(galaxy.mining.warm[k].density_at(middle) < 0.0);
        // Nothing more is left hanging, and the ground beside is as it was.
        assert!(galaxy.mining.warm[k].loose(&round).is_empty());
        let beside = [middle[0] + 2.0, middle[1], middle[2]];
        assert!(galaxy.mining.warm[k].density_at(beside) > 0.0);
        // Nobody brings it down by asking.
        let asked = Stroke::new(beside, Tool::Fallen).unwrap();
        galaxy.mining.due.clear();
        assert_eq!(galaxy.dig(who, "Miner", plot, asked), None);

        // What was left hanging in an older galaxy goes when someone comes near.
        galaxy.mining = Mining::load(vec![(plot, round.clone())]);
        let swept = galaxy.holes_swept(plot.tile());
        assert!(swept[0].1.len() > round.len());
        assert_eq!(galaxy.holes_swept(plot.tile()), swept);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn nobody_digs_the_earth_nor_the_moon() {
        let (dir, mut galaxy) = galaxy("kept");
        let (who, plot, _) = on_a_lode(&mut galaxy, "Miner", "Mars");
        for world in ["Earth", "Moon"] {
            let Some(body) = galaxy
                .nav
                .beacons
                .iter()
                .position(|b| b.en.trim_start_matches("The ") == world)
            else {
                panic!("no {world}");
            };
            let there = Plot {
                body: body as u32,
                x: 4_000,
                y: 4_000,
                ..plot
            };
            let here = galaxy.present.get_mut(&who).unwrap();
            here.frame = there.frame();
            here.from = [0.0, 0.0, 0.0];
            for k in 0..12 {
                galaxy.mining.due.clear();
                let at = [0.0, 0.6 - 0.2 * f64::from(k), 0.0];
                let stroke = Stroke::new(at, Tool::Laser).unwrap();
                assert_eq!(galaxy.dig(who, "Miner", there, stroke), None);
            }
        }
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn creative_digs_for_nothing_and_what_testers_dug_is_filled_again() {
        let (dir, mut galaxy) = galaxy("tried");
        let (who, plot, at) = on_a_lode(&mut galaxy, "Testing4", "Mars");
        let stroke = Stroke::new(at, Tool::Laser).unwrap();
        assert!(galaxy.dig(who, "Testing4", plot, stroke).is_some());
        assert!(galaxy.mining.save().is_empty());
        galaxy.leave(who);
        let told = galaxy.gone("Testing4");
        assert!(told.contains(&ServerMessage::Holes {
            tile: plot.tile(),
            plots: Vec::new()
        }));
        let (who, plot, at) = on_a_lode(&mut galaxy, "Maker", "Mars");
        galaxy.set_mode("Maker", Mode::Creative);
        for k in 0..10 {
            galaxy.mining.due.clear();
            let at = [at[0], at[1] - 0.2 * f64::from(k), at[2]];
            galaxy.dig(who, "Maker", plot, Stroke::new(at, Tool::Pick).unwrap());
        }
        assert!(galaxy.purse("Maker").goods.is_empty());
        assert_eq!(galaxy.purse("Maker").ore, modes::FIRST_ORE);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn a_ship_digs_the_asteroid_it_flies_over() {
        let (dir, mut galaxy) = galaxy("ship");
        let ship = galaxy.arrive("Pilot", false).1.unwrap().id;
        let (who, _) = galaxy.come_aboard("Pilot", false);
        let home = galaxy.ship(ship).unwrap().home.unwrap();
        galaxy.present.get_mut(&who).unwrap().from = mmo_protocol::rules::boarding_spot(home);
        galaxy.pilot(who, "Pilot", Some(ship));
        // A place on Eros under where ships come out, and the ship right over it.
        let body = body(&galaxy, "Eros");
        let (_, _, terrain) = galaxy.nav.body(body).unwrap();
        let makeup = minerals::makeup(&galaxy.nav, body).unwrap();
        let lode = lodes_near(&terrain, &makeup, body, [0.6, 0.0, 0.8], 800.0)[0];
        let plot = Plot::of(lode.frame).unwrap();
        let (at, _) = Site::new(terrain, plot.frame())
            .seen_from_here(lode.frame)
            .unwrap();
        let above = |galaxy: &mut Galaxy, high: f32| {
            let now = galaxy.time();
            let world = (galaxy.nav).world(plot.frame(), [at[0], at[1] + high, at[2]], now);
            let (origin, turn) = galaxy.nav.frame_at(Frame::Beacon(body), now);
            let back = mmo_protocol::nav::conjugate(turn);
            let local = mmo_protocol::nav::rotate(back, orbit::sub(world, origin));
            let place = &mut galaxy.ships.get_mut(&ship).unwrap().place;
            place.frame = Frame::Beacon(body);
            place.position = local.map(|v| v as f32);
            galaxy.mining.due.clear();
        };
        let at = at.map(f64::from);
        let stroke = |down: f64, tool| Stroke::new([at[0], at[1] - down, at[2]], tool).unwrap();
        // Too high; then near, but not with what is held in hand.
        above(&mut galaxy, 2_000.0);
        assert_eq!(
            galaxy.dig(who, "Pilot", plot, stroke(0.5, Tool::Ship)),
            None
        );
        above(&mut galaxy, 80.0);
        assert_eq!(
            galaxy.dig(who, "Pilot", plot, stroke(0.5, Tool::Pick)),
            None
        );
        for k in 0..14 {
            above(&mut galaxy, 80.0);
            let down = 0.5 + 0.7 * f64::from(k);
            assert!(
                galaxy
                    .dig(who, "Pilot", plot, stroke(down, Tool::Ship))
                    .is_some()
            );
        }
        let got: u64 = galaxy.purse("Pilot").goods.iter().map(|(_, n)| n).sum();
        assert!((3..400).contains(&got), "{got}");
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn what_the_station_was_built_of_stays() {
        let (dir, mut galaxy) = galaxy("lore");
        galaxy.arrive("Maker", false);
        galaxy.come_aboard("Maker", false);
        let edit = |voxel| mmo_protocol::VoxelEdit {
            at: [40, 6, -300],
            voxel,
            ship: None,
        };
        assert!(galaxy.edit_as("Maker", edit(0)).is_err());
        assert!(galaxy.edit_as("Maker", edit(3)).is_ok());
        assert!(galaxy.edit_as("Maker", edit(0)).is_ok());
        assert!(galaxy.edit_as("Maker", edit(0)).is_err());
        std::fs::remove_dir_all(dir).ok();
    }
}
