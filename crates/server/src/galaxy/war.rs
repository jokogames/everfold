//! The war: who shoots at whom, what it does to them, and the fronts ([`mmo_protocol::arms`],
//! [`mmo_protocol::fronts`]).
//!
//! A pilot's game says when it shoots and what its bolts met; here the shots are counted, and a hit
//! believed only if so many were under way, from near enough, on a ship that is about there.
//! Missiles, turrets, the ships of the war and those that fly by their logic are worked out here.
//!
//! The ships of the war are there only while a player is on their front. Elsewhere the war is a
//! line for each front, that the tide moves: it costs nothing.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use mmo_protocol::arms::{self, Arm, Loadout, Side, Vitals, Zone};
use mmo_protocol::balance::{self, Build};
use mmo_protocol::fronts::{self, FRONTS, Line};
use mmo_protocol::logic::{Cell, Kind, RATE, Spot, way_of};
use mmo_protocol::nav::{Frame, look_rotation};
use mmo_protocol::procgen::Rng;
use mmo_protocol::rules::{self, distance};
use mmo_protocol::small::SPLIT;
use mmo_protocol::{Mode, ServerMessage, Service, ShipPlace, Wreck};

use super::tractor::{cell_of, into, out_of, turn, turn_back};
use super::{Flight, Galaxy, ShipRecord};

type V3 = [f32; 3];

const VOXEL: f32 = 0.25;
/// The ships of the war have numbers of their own, from here on: none is ever saved.
const FIRST_NPC: u64 = 1 << 40;
/// How long a front goes on with nobody there, seconds, and how long before a ship shot down there
/// is replaced.
const DESERTED: f64 = 30.0;
const REINFORCED: f64 = 9.0;
/// Those of the war who go after one player at once.
const HUNTERS: usize = 2;
/// Late and bunched messages are let through by this much, seconds.
const JITTER: f64 = 0.15;
/// What was shot is waited for this long after it should have landed, seconds.
const LATE: f64 = 1.2;
/// Who struck someone may be shot back at by what aims by itself for this long, seconds.
const GRUDGE: f64 = 60.0;
/// Who struck a ship so many seconds before it goes has a part in it, whoever strikes last.
const HELPED: f64 = 20.0;

/// How the ships of the war fly: their speed, and how near they come before they break away. How
/// quickly they gather it and how fast they turn is their build's, as for anyone.
const SPEED: f32 = 115.0;
/// The share of what their ships can turn ([`balance`]) they dare to, and the most.
const DARE: f32 = 0.55;
const MOST_TURN: f32 = 1.2;
const TOO_NEAR: f32 = 140.0;
/// Seconds between two of their volleys, and how well they aim.
const VOLLEY: f64 = 0.7;
const AIM: f32 = 0.5;
/// Against one another they hit less: a battle lasts.
const AMONG_THEM: f32 = 0.35;

/// How a ship that fights is.
struct Fight {
    of: Loadout,
    now: Vitals,
    /// Its voxels torn off.
    torn: BTreeSet<Cell>,
    /// When it was last hit, and when its blocks were last counted.
    hit: f64,
    counted: f64,
    /// When each kind of weapon may shoot again.
    ready: [f64; 4],
    /// Its bolts under way, for each kind: how many, and until when they may land.
    aloft: [(u32, f64); 4],
    /// The players who struck it, and when last: all of them brought it down.
    by: Vec<(String, f64)>,
    /// Destroyed: when its pilot has it again.
    dead: Option<f64>,
    /// Nothing hurts it before.
    spared: f64,
    /// What the others were last told of it.
    told: Vitals,
}

/// A ship of the war.
struct Npc {
    side: Side,
    front: usize,
    speed: V3,
    /// How quickly it gathers speed, metres a second squared, and turns, radians a second.
    gathers: f32,
    turns: f32,
    target: Option<u64>,
    /// Breaking away toward there, until then.
    away: Option<(V3, f64)>,
    /// When it next shoots, and looks for someone else.
    shoots: f64,
    looks: f64,
}

struct Missile {
    of: u64,
    target: u64,
    frame: Frame,
    at: V3,
    way: V3,
    until: f64,
}

#[derive(Default)]
struct Battle {
    /// When a player was last there.
    seen: f64,
    /// When each side's next ship comes.
    next: HashMap<Side, f64>,
}

pub struct War {
    pub(super) lines: Vec<Line>,
    told_lines: Vec<f32>,
    fights: HashMap<u64, Fight>,
    npcs: BTreeMap<u64, Npc>,
    missiles: Vec<Missile>,
    pub(super) wrecks: Vec<(Wreck, f64)>,
    battles: BTreeMap<usize, Battle>,
    /// Who struck whom, and until when it is held against them.
    grudges: HashMap<(String, String), f64>,
    /// Who shot down whom, and when.
    felled: HashMap<(String, String), f64>,
    next: u64,
    tick: u64,
    rng: Rng,
}

impl War {
    pub(super) fn new(mut lines: Vec<Line>, seed: u64) -> Self {
        lines.resize(FRONTS.len(), Line::default());
        War {
            told_lines: lines.iter().map(|l| l.held).collect(),
            lines,
            fights: HashMap::new(),
            npcs: BTreeMap::new(),
            missiles: Vec::new(),
            wrecks: Vec::new(),
            battles: BTreeMap::new(),
            grudges: HashMap::new(),
            felled: HashMap::new(),
            next: FIRST_NPC,
            tick: 0,
            rng: Rng::new(seed),
        }
    }

    /// The side of a ship of the war; none for any other.
    pub(super) fn side(&self, id: u64) -> Option<Side> {
        self.npcs.get(&id).map(|n| n.side)
    }

    pub(super) fn torn(&self, id: u64) -> Vec<Cell> {
        (self.fights.get(&id)).map_or_else(Vec::new, |f| f.torn.iter().copied().collect())
    }

    pub(super) fn is_torn(&self, id: u64, at: Cell) -> bool {
        self.fights.get(&id).is_some_and(|f| f.torn.contains(&at))
    }

    /// Its blocks changed: they are to be counted again, and what is set there anew is whole.
    pub(super) fn rebuilt(&mut self, id: u64, at: Cell) {
        if let Some(fight) = self.fights.get_mut(&id) {
            fight.torn.remove(&at);
            fight.counted = f64::NEG_INFINITY;
        }
    }

    fn fronts(&self, taken: Option<usize>) -> ServerMessage {
        ServerMessage::Fronts {
            lines: self.lines.clone(),
            taken: taken.map(|f| f as u8),
        }
    }
}

fn sub(a: V3, b: V3) -> V3 {
    [0, 1, 2].map(|i| a[i] - b[i])
}

fn along(a: V3, b: V3, much: f32) -> V3 {
    [0, 1, 2].map(|i| a[i] + b[i] * much)
}

fn dot(a: V3, b: V3) -> f32 {
    (0..3).map(|i| a[i] * b[i]).sum()
}

fn length(a: V3) -> f32 {
    dot(a, a).sqrt()
}

/// Of length one; ahead when it is nothing.
fn way(a: V3) -> V3 {
    let l = length(a);
    if l > 1e-6 && l.is_finite() {
        a.map(|c| c / l)
    } else {
        [0.0, 0.0, -1.0]
    }
}

/// A way turned toward another, by so many radians at most.
fn turned_to(from: V3, to: V3, most: f32) -> V3 {
    let angle = dot(from, to).clamp(-1.0, 1.0).acos();
    if angle <= most {
        return to;
    }
    // (Right behind: any way round will do.)
    let aside = sub(to, from.map(|c| c * dot(from, to)));
    let aside = if length(aside) < 1e-3 {
        way([from[1], -from[0], from[2] * 0.1])
    } else {
        way(aside)
    };
    way(along(from.map(|c| c * most.cos()), aside, most.sin()))
}

/// Turned to look that way, its head up.
fn looking(to: V3) -> [f32; 4] {
    look_rotation(to.map(f64::from), [0.0, 1.0, 0.0]).map(|c| c as f32)
}

impl Galaxy {
    /// What a ship fights with, its blocks torn off aside; and how it is.
    fn fight(&mut self, id: u64) -> Option<&mut Fight> {
        let now = self.time();
        let ship = self.ships.get(&id).filter(|s| !s.base)?;
        let fight = self.war.fights.get(&id);
        // (Counted again now and then: it may have been built on.)
        if fight.is_none_or(|f| now - f.counted > 5.0) {
            let torn = fight.map(|f| &f.torn);
            let whole = |at: &Cell| torn.is_none_or(|t| !t.contains(at));
            let of = if ship.starter {
                Loadout::given(ship.design, ship.voxels.len())
            } else {
                let left = ship.voxels.iter().filter(|(at, _)| whole(at));
                Loadout::of(left.map(|(at, v)| (*at, *v)))
            };
            let fight = self.war.fights.entry(id).or_insert_with(|| Fight {
                of,
                now: Vitals::full(&of),
                torn: BTreeSet::new(),
                hit: f64::NEG_INFINITY,
                counted: now,
                ready: [0.0; 4],
                aloft: [(0, 0.0); 4],
                by: Vec::new(),
                dead: None,
                spared: 0.0,
                told: Vitals::full(&of),
            });
            fight.of = of;
            fight.counted = now;
        }
        self.war.fights.get_mut(&id)
    }

    /// Who answers for a ship: at its controls, or its owner; nobody for one of the war.
    fn answers(&self, id: u64) -> Option<&str> {
        if self.war.npcs.contains_key(&id) {
            return None;
        }
        let pilot = self.pilots.get(&id);
        pilot
            .or_else(|| self.ships.get(&id).map(|s| &s.owner))
            .map(String::as_str)
    }

    fn side_of(&self, id: u64) -> Option<Side> {
        self.war.side(id).or_else(|| {
            let name = self.answers(id)?;
            self.players.get(name)?.side
        })
    }

    /// Whether a ship is somewhere it can shoot or be shot at.
    fn in_play(&self, id: u64) -> bool {
        self.adrift(id)
            && self.seen(id)
            && (self.war.fights.get(&id)).is_none_or(|f| f.dead.is_none())
    }

    /// Whether what a ship shoots hurts another.
    fn may_hurt(&self, by: u64, target: u64) -> bool {
        if by == target || !self.in_play(target) {
            return false;
        }
        let (Some(a), Some(b)) = (self.ships.get(&by), self.ships.get(&target)) else {
            return false;
        };
        let spared = (self.war.fights.get(&target)).is_some_and(|f| self.time() < f.spared);
        if a.place.frame != b.place.frame || spared {
            return false;
        }
        let front = fronts::at(&self.nav, b.place.frame);
        let survives = |id| (self.answers(id)).is_some_and(|n| self.mode(n) == Mode::Survival);
        match (self.war.side(by), self.war.side(target)) {
            (Some(side), Some(other)) => fronts::foes(side, Some(other), front),
            (Some(side), None) => {
                survives(target)
                    && (fronts::foes(side, self.side_of(target), front)
                        || self.held_against(target, side.owner()))
            }
            (None, Some(side)) => fronts::foes(side, self.side_of(by), front),
            // Two players: where there is no law, or on a front, but not two of one side, nor
            // one who plays without risk.
            (None, None) => {
                let same = self.side_of(by).is_some() && self.side_of(by) == self.side_of(target);
                arms::zone(&self.nav, b.place.frame) != Zone::Peace
                    && self.answers(by) != self.answers(target)
                    && !same
                    && survives(by)
                    && survives(target)
            }
        }
    }

    /// Whether someone struck those of that name not long ago.
    fn held_against(&self, by: u64, whose: &str) -> bool {
        self.answers(by).is_some_and(|name| {
            (self.war.grudges.get(&(name.to_string(), whose.to_string())))
                .is_some_and(|until| self.time() < *until)
        })
    }

    /// Whether what aims by itself on a ship shoots at another: not at a player who did nothing.
    fn is_foe(&self, of: u64, other: u64) -> bool {
        self.may_hurt(of, other)
            && match (self.war.side(of), self.war.side(other)) {
                (None, None) => {
                    let (a, b) = (self.side_of(of), self.side_of(other));
                    (a.is_some() && b.is_some() && a != b)
                        || (self.answers(of)).is_some_and(|name| self.held_against(other, name))
                }
                _ => true,
            }
    }

    /// The nearest foe of a ship within so many metres.
    pub(super) fn nearest_foe(&self, id: u64, reach: f32) -> Option<(u64, V3)> {
        let place = self.ships.get(&id)?.place;
        self.ships
            .iter()
            .filter(|(_, s)| s.place.frame == place.frame && !s.base)
            .map(|(other, s)| (*other, s.place.position))
            .filter(|(_, at)| distance(*at, place.position) <= reach)
            .filter(|(other, _)| self.is_foe(id, *other))
            .min_by(|(_, a), (_, b)| {
                distance(*a, place.position).total_cmp(&distance(*b, place.position))
            })
    }

    /// How fast a ship goes, metres a second.
    fn speed_of(&self, id: u64) -> f32 {
        if let Some(npc) = self.war.npcs.get(&id) {
            return length(npc.speed);
        }
        let flown = self.flights.get(&id).map(|f| f.speed);
        flown.unwrap_or_else(|| self.drifts.get(&id).map_or(0.0, |v| length(*v)))
    }

    /// So many of a ship's weapons of a kind shoot, as far as they are ready and have the energy:
    /// how many do.
    fn shoots(&mut self, id: u64, arm: Arm, late: f64) -> u32 {
        let now = self.time();
        let shot = arm.shot();
        let Some(fight) = self.fight(id).filter(|f| f.dead.is_none()) else {
            return 0;
        };
        let ready = &mut fight.ready[arm.index()];
        let fed = (fight.now.energy / shot.energy) as u32;
        let shots = fight.of.has(arm).min(fed);
        if shots == 0 || now + late < *ready {
            return 0;
        }
        *ready = ready.max(now - late) + f64::from(shot.pause);
        fight.now.energy -= shots as f32 * shot.energy;
        fight.spared = 0.0;
        shots
    }

    /// The weapons of a kind of the ship someone pilots shoot, `way` in its place's frame.
    pub fn fire(
        &mut self,
        name: &str,
        id: u64,
        arm: Arm,
        to: V3,
        target: Option<u64>,
    ) -> Vec<ServerMessage> {
        let theirs = self.pilots.get(&id).is_some_and(|p| p == name);
        let Some(place) = self.ships.get(&id).map(|s| s.place) else {
            return Vec::new();
        };
        let aboard = place.frame == Frame::Station && rules::in_hangar(place.position);
        let sane = to.iter().all(|c| c.is_finite()) && (length(to) - 1.0).abs() < 0.05;
        // (Turrets shoot by themselves.)
        if !theirs || !self.in_play(id) || aboard || !sane || arm == Arm::Turret {
            return Vec::new();
        }
        let now = self.time();
        let shot = arm.shot();
        if arm == Arm::Missile {
            let Some(target) = target.filter(|t| self.may_hurt(id, *t)) else {
                return Vec::new();
            };
            let there = sub(self.ships[&target].place.position, place.position);
            let nose = turn(place.rotation, [0.0, 0.0, -1.0]);
            if length(there) > shot.reach || dot(nose, way(there)) < arms::LOCK - 0.05 {
                return Vec::new();
            }
        }
        let shots = self.shoots(id, arm, JITTER);
        if shots == 0 {
            return Vec::new();
        }
        if let (Arm::Missile, Some(target)) = (arm, target) {
            self.send_missiles(id, target, shots, to);
        } else if let Some(fight) = self.war.fights.get_mut(&id) {
            let fly = shot.speed.map_or(0.0, |v| shot.reach / v);
            let (left, until) = &mut fight.aloft[arm.index()];
            *left = if now > *until { shots } else { *left + shots };
            *until = now + f64::from(fly) + LATE;
        }
        vec![ServerMessage::Shot {
            ship: id,
            arm,
            shots,
            way: to,
            target,
        }]
    }

    fn send_missiles(&mut self, of: u64, target: u64, shots: u32, to: V3) {
        let Some(place) = self.ships.get(&of).map(|s| s.place) else {
            return;
        };
        let now = self.time();
        let life = Arm::Missile.shot().reach / arms::MISSILE_SPEED;
        for k in 0..shots {
            // (They leave a little apart, and close in.)
            let apart = 0.12 * (k as f32 - (shots - 1) as f32 / 2.0);
            let aside = turn(place.rotation, [1.0, 0.3, 0.0]);
            self.war.missiles.push(Missile {
                of,
                target,
                frame: place.frame,
                at: along(place.position, to, 8.0),
                way: way(along(to, aside, apart)),
                until: now + f64::from(life),
            });
        }
    }

    /// What someone's game saw of their shots land on a ship.
    pub fn shot_landed(
        &mut self,
        name: &str,
        id: u64,
        arm: Arm,
        target: u64,
        at: V3,
        shots: u32,
    ) -> Vec<ServerMessage> {
        let theirs = self.pilots.get(&id).is_some_and(|p| p == name);
        if !theirs || !matches!(arm, Arm::Cannon | Arm::Lance) || !self.may_hurt(id, target) {
            return Vec::new();
        }
        let now = self.time();
        let from = self.ships[&id].place.position;
        let there = self.ships[&target].place.position;
        let Some(radius) = self.hull(target).map(|h| h.radius) else {
            return Vec::new();
        };
        // (Both moved while it flew.)
        let room = arm.shot().reach + radius + 500.0;
        let on_it = at.iter().all(|c| c.is_finite()) && length(at) <= radius + 2.0;
        if !on_it || distance(from, there) > room {
            return Vec::new();
        }
        let Some(fight) = self.war.fights.get_mut(&id) else {
            return Vec::new();
        };
        let (left, until) = &mut fight.aloft[arm.index()];
        let landed = if now > *until { 0 } else { shots.min(*left) };
        *left -= landed.min(*left);
        if landed == 0 {
            return Vec::new();
        }
        self.strike(Some(id), target, arm, landed, at)
    }

    /// So many shots land on a ship, there on it.
    fn strike(
        &mut self,
        by: Option<u64>,
        target: u64,
        arm: Arm,
        shots: u32,
        at: V3,
    ) -> Vec<ServerMessage> {
        let now = self.time();
        if let Some(by) = by {
            self.remember(by, target, now);
            self.turn_on(target, by, now);
        }
        let player = by.and_then(|by| self.answers(by)).map(str::to_string);
        let Some(fight) = self.fight(target).filter(|f| f.dead.is_none()) else {
            return Vec::new();
        };
        fight.hit = now;
        if let Some(name) = player {
            fight.by.retain(|(n, _)| *n != name);
            fight.by.push((name, now));
        }
        let through = fight.now.take(arm, shots);
        let torn = self.tear(target, at, through);
        let Some(ship) = self.ships.get(&target) else {
            return Vec::new();
        };
        let size = ship.voxels.len() as f32;
        // (A reactor torn off bursts.)
        let burst = (torn.iter())
            .filter(|at| ship.voxels.get(*at).copied().and_then(Kind::of) == Some(Kind::Reactor))
            .count() as f32
            * balance::REACTOR_BURST;
        let Some(fight) = self.war.fights.get_mut(&target) else {
            return Vec::new();
        };
        fight.now.hull = (fight.now.hull - burst).max(0.0);
        if !torn.is_empty() {
            // (Its weapons may be among them.)
            fight.counted = f64::NEG_INFINITY;
        }
        if fight.torn.len() as f32 > size * arms::MOST_TORN {
            fight.now.hull = 0.0;
        }
        fight.told = fight.now;
        let vitals = fight.now;
        let mut told = vec![ServerMessage::Struck {
            ship: target,
            by,
            arm,
            at,
            vitals,
            torn,
        }];
        if vitals.is_dead() {
            told.extend(self.wreck(target, by));
        }
        told
    }

    /// A ship of the war a player strikes turns on them, unless enough others are after them.
    fn turn_on(&mut self, id: u64, by: u64, now: f64) {
        if self.war.npcs.contains_key(&by) || !self.may_hurt(id, by) {
            return;
        }
        let after = |(other, n): &(&u64, &Npc)| **other != id && n.target == Some(by);
        if self.war.npcs.iter().filter(after).count() < HUNTERS
            && let Some(npc) = self.war.npcs.get_mut(&id)
        {
            npc.target = Some(by);
            npc.looks = now + 8.0;
        }
    }

    /// Holds against who struck it that they did.
    fn remember(&mut self, by: u64, target: u64, now: f64) {
        let Some(name) = self.answers(by).map(str::to_string) else {
            return;
        };
        let whose = match self.war.side(target) {
            Some(side) => Some(side.owner().to_string()),
            None => self.answers(target).map(str::to_string),
        };
        if let Some(whose) = whose {
            self.war.grudges.insert((name, whose), now + GRUDGE);
        }
    }

    /// Voxels torn off a ship round there: which.
    fn tear(&mut self, id: u64, at: V3, damage: f32) -> Vec<Cell> {
        let wide = arms::hole(damage);
        let (Some(ship), Some(fight)) = (self.ships.get(&id), self.war.fights.get_mut(&id)) else {
            return Vec::new();
        };
        if wide <= 0.0 {
            return Vec::new();
        }
        let middle = cell_of(at);
        let reach = wide.ceil() as i32;
        let mut gone = Vec::new();
        for x in -reach..=reach {
            for y in -reach..=reach {
                for z in -reach..=reach {
                    let cell = [middle[0] + x, middle[1] + y, middle[2] + z];
                    let near = ((x * x + y * y + z * z) as f32).sqrt() <= wide;
                    // Its post and what is right round it hold to the end.
                    let post = cell.iter().all(|c| c.abs() <= 1);
                    let there = ship.voxels.get(&cell).is_some_and(|v| *v != SPLIT);
                    if near && !post && there && fight.torn.insert(cell) {
                        gone.push(cell);
                    }
                }
            }
        }
        if !gone.is_empty() {
            self.hulls.remove(&id);
        }
        gone
    }

    /// A ship is destroyed.
    fn wreck(&mut self, id: u64, by: Option<u64>) -> Vec<ServerMessage> {
        let now = self.time();
        let Some(place) = self.ships.get(&id).map(|s| s.place) else {
            return Vec::new();
        };
        let front = fronts::at(&self.nav, place.frame);
        let npc = self.war.side(id);
        let killer = by.and_then(|by| self.answers(by)).map(str::to_string);
        // (Whoever struck it last, those who wore it down are paid too.)
        let mut winners: Vec<String> = Vec::new();
        if let Some(fight) = self.war.fights.get_mut(&id) {
            let struck = std::mem::take(&mut fight.by).into_iter();
            winners.extend(struck.filter(|(_, t)| now - t < HELPED).map(|(n, _)| n));
        }
        winners.extend(killer.clone().filter(|k| !winners.contains(k)));
        let called = match by.and_then(|by| self.war.side(by)) {
            Some(side) => Some(side.owner().to_string()),
            None => killer.clone(),
        };
        let mut told = vec![ServerMessage::Wrecked {
            ship: id,
            by: called,
            place,
            back: npc.is_none().then_some(arms::BACK),
        }];
        // The line of the front.
        if let (Some(front), Some(side)) = (front, by.and_then(|by| self.side_of(by))) {
            let push = if !winners.is_empty() {
                fronts::PUSH_BY_PLAYER
            } else {
                fronts::PUSH
            };
            if self.war.lines[front].push(front, side, push) {
                told.push(self.war.fronts(Some(front)));
            }
            self.dirty = true;
        }
        for winner in winners {
            self.reward(&winner, id, now);
        }
        let ore = if npc.is_some() {
            self.war.npcs.remove(&id);
            self.war.fights.remove(&id);
            self.ships.remove(&id);
            self.hulls.remove(&id);
            told.push(ServerMessage::ShipRemoved { ship: id });
            8.0 + 22.0 * self.war.rng.unit()
        } else {
            if let Some(fight) = self.war.fights.get_mut(&id) {
                fight.dead = Some(now + arms::BACK);
            }
            // Nothing it does counts until then.
            if let Some(flight) = self.flights.get_mut(&id) {
                flight.arrives = now + arms::BACK;
                flight.warp = None;
                flight.speed = 0.0;
            }
            self.drifts.remove(&id);
            self.spins.remove(&id);
            self.ships.get_mut(&id).map_or(0.0, spill)
        };
        if ore >= 1.0 {
            let wreck = Wreck {
                id: self.war.next,
                frame: place.frame,
                at: place.position,
                ore: ore as u32,
            };
            self.war.next += 1;
            self.war.wrecks.push((wreck, now + arms::WRECK_LASTS));
            told.push(ServerMessage::Wreck { wreck });
        }
        told
    }

    /// What shooting down a ship brings a player.
    fn reward(&mut self, name: &str, target: u64, now: f64) {
        if self.mode(name) != Mode::Survival {
            return;
        }
        let victim = self.answers(target).map(str::to_string);
        if let Some(victim) = &victim {
            let pair = (name.to_string(), victim.clone());
            let before = self.war.felled.insert(pair, now);
            // Shot down again and again, the same one is worth nothing.
            if before.is_some_and(|t| now - t < fronts::SAME_AGAIN) {
                return;
            }
        }
        let Some(record) = self.players.get_mut(name) else {
            return;
        };
        let paid = match (&victim, record.side) {
            // (A player's side pays for a foe's, and nobody else does: no bounty on the peaceful.)
            (Some(_), None) => 0,
            (_, side) => fronts::pay(side.map(|_| record.merit)),
        };
        if record.side.is_some() {
            record.merit += match victim {
                Some(_) => fronts::MERIT_FOR_PLAYER,
                None => fronts::MERIT,
            };
        }
        record.photons += paid;
        let service = Service {
            side: record.side,
            merit: record.merit,
        };
        self.dirty = true;
        self.tell(
            name,
            ServerMessage::Service {
                service,
                paid: Some(paid),
            },
        );
        self.tell_purse(name);
    }

    pub(super) fn service(&self, name: &str) -> Service {
        self.players
            .get(name)
            .map_or_else(Service::default, |r| Service {
                side: r.side,
                merit: r.merit,
            })
    }

    /// A player fights for a side from now on. The Torn take no one; who changes sides starts
    /// again from the bottom.
    pub fn enlist(&mut self, name: &str, side: Option<Side>) -> Service {
        if side != Some(Side::Torn)
            && let Some(record) = self.players.get_mut(name).filter(|r| r.side != side)
        {
            record.side = side;
            record.merit = 0;
            self.dirty = true;
        }
        self.service(name)
    }

    /// How the fronts are, and what floats about.
    pub(super) fn war_news(&self) -> (Vec<Line>, Vec<Wreck>) {
        let wrecks = self.war.wrecks.iter().map(|(w, _)| *w).collect();
        (self.war.lines.clone(), wrecks)
    }

    /// A tick of the war: what there is to tell everyone.
    pub fn tick_war(&mut self) -> Vec<ServerMessage> {
        let dt = (1.0 / RATE) as f32;
        let now = self.time();
        self.war.tick += 1;
        let mut told = self.tick_lines(now, dt);
        told.extend(self.tick_fights(now, dt));
        told.extend(self.tick_missiles(now, dt));
        told.extend(self.tick_fronts(now));
        told.extend(self.tick_npcs(now, dt));
        told.extend(self.tick_turrets());
        told.extend(self.tick_blocks());
        if self.war.tick.is_multiple_of(5) {
            told.extend(self.tick_wrecks(now));
        }
        told
    }

    fn tick_lines(&mut self, now: f64, dt: f32) -> Vec<ServerMessage> {
        let mut told = Vec::new();
        let mut moved = false;
        for front in 0..FRONTS.len() {
            let push = fronts::tide(front, now) * dt;
            let side = FRONTS[front].sides[usize::from(push < 0.0)];
            if self.war.lines[front].push(front, side, push.abs()) {
                told.push(self.war.fronts(Some(front)));
                self.dirty = true;
            }
            moved |= (self.war.lines[front].held - self.war.told_lines[front]).abs() > 0.01;
        }
        if moved && self.war.tick.is_multiple_of(50) {
            self.war.told_lines = self.war.lines.iter().map(|l| l.held).collect();
            told.push(self.war.fronts(None));
        }
        told
    }

    /// The fighters get their breath back, and those destroyed their ship.
    fn tick_fights(&mut self, now: f64, dt: f32) -> Vec<ServerMessage> {
        let mut told = Vec::new();
        let tell = self.war.tick.is_multiple_of(5);
        let mut whole = Vec::new();
        let mut back = Vec::new();
        for (id, fight) in &mut self.war.fights {
            if let Some(until) = fight.dead {
                if now >= until {
                    back.push(*id);
                }
                continue;
            }
            let speed = self.flights.get(id).map_or(0.0, |f| f.speed);
            let boosting = speed > rules::CRUISE_SPEED * rules::BOOSTING_ABOVE;
            fight
                .now
                .rest(&fight.of, (now - fight.hit) as f32, boosting, dt);
            let (is, was) = (&fight.now, &fight.told);
            let far = |a: f32, b: f32| (a - b).abs() > 1.0;
            let full = *is == Vitals::full(&fight.of);
            let news = far(is.shield, was.shield)
                || far(is.hull, was.hull)
                || far(is.energy, was.energy)
                || full && is != was;
            if tell && news {
                fight.told = fight.now;
                told.push(ServerMessage::Vitals {
                    ship: *id,
                    vitals: fight.now,
                });
            }
            // (Not on a trip's rails: a ship drawn anew is not on them.)
            let warps = (self.flights.get(id)).is_some_and(|f| f.warp.is_some());
            if full && !fight.torn.is_empty() && !warps {
                whole.push(*id);
            }
        }
        // Mended: whole again, for everyone.
        for id in whole {
            if let Some(fight) = self.war.fights.get_mut(&id) {
                fight.torn.clear();
                fight.counted = f64::NEG_INFINITY;
            }
            self.hulls.remove(&id);
            told.extend(self.ship(id).map(|ship| ServerMessage::Redrawn {
                ship: Box::new(ship),
            }));
        }
        for id in back {
            told.extend(self.come_back(id, now));
        }
        // Who has had nothing to do with it for long is forgotten.
        if self.war.tick.is_multiple_of(100) {
            let ships = &self.ships;
            self.war.fights.retain(|id, f| {
                ships.contains_key(id)
                    && (f.dead.is_some()
                        || now < f.spared
                        || !f.torn.is_empty()
                        || f.now != Vitals::full(&f.of)
                        || now - f.hit < 60.0)
            });
            self.war.grudges.retain(|_, until| now < *until);
            let again = fronts::SAME_AGAIN;
            self.war.felled.retain(|_, t| now - *t < again);
        }
        told
    }

    /// A ship destroyed is there again, whole, a way off from where it was.
    fn come_back(&mut self, id: u64, now: f64) -> Vec<ServerMessage> {
        self.war.fights.remove(&id);
        self.hulls.remove(&id);
        let turn = self.war.rng.range(0.0, std::f32::consts::TAU);
        let Some(ship) = self.ships.get_mut(&id) else {
            return Vec::new();
        };
        let was = ship.place.position;
        let aside = [turn.cos(), 0.25, turn.sin()].map(|c| c * arms::BACK_OFF);
        // (On a front, back toward where ships arrive; never past where a ship may be.)
        let there = if fronts::at(&self.nav, ship.place.frame).is_some() {
            [aside[0] * 0.2, 0.0, 600.0]
        } else {
            [0, 1, 2].map(|i| (was[i] + aside[i]).clamp(-90_000.0, 90_000.0))
        };
        ship.place.position = there;
        ship.place.rotation = looking(way(sub(was, there)));
        let place = ship.place;
        if let Some(flight) = self.flights.get_mut(&id) {
            *flight = Flight::from(&place, now);
        }
        self.dirty = true;
        if let Some(fight) = self.fight(id) {
            fight.spared = now + arms::GRACE;
        }
        let mut told = vec![ServerMessage::ShipPlaced { ship: id, place }];
        told.extend(self.ship(id).map(|ship| ServerMessage::Redrawn {
            ship: Box::new(ship),
        }));
        told
    }

    fn tick_missiles(&mut self, now: f64, dt: f32) -> Vec<ServerMessage> {
        let mut told = Vec::new();
        for mut m in std::mem::take(&mut self.war.missiles) {
            if now > m.until || !self.may_hurt(m.of, m.target) {
                continue;
            }
            let there = self.ships[&m.target].place;
            let Some(radius) = self.hull(m.target).map(|h| h.radius) else {
                continue;
            };
            let step = arms::MISSILE_SPEED * dt;
            m.way = turned_to(
                m.way,
                way(sub(there.position, m.at)),
                arms::MISSILE_TURN * dt,
            );
            let to = sub(there.position, m.at);
            // (The nearest it comes in this step.)
            let foot = dot(to, m.way).clamp(0.0, step);
            let near = distance(there.position, along(m.at, m.way, foot));
            m.at = along(m.at, m.way, step);
            if m.frame != there.frame {
                continue;
            }
            if near <= radius * 0.6 + arms::MISSILE_BURST {
                let from = into(&there, along(m.at, m.way, foot - step));
                let at = self.nearest_voxel(m.target, from);
                told.extend(self.strike(Some(m.of), m.target, Arm::Missile, 1, at));
                continue;
            }
            // The turrets of who it goes after may bring it down.
            if near < arms::FLAK_REACH && self.war.tick.is_multiple_of(4) {
                let guns = self.fight(m.target).map_or(0, |f| f.of.has(Arm::Turret));
                if self.war.rng.unit() < arms::FLAK_LUCK * guns as f32 {
                    let to = way(sub(m.at, there.position));
                    told.push(ServerMessage::Shot {
                        ship: m.target,
                        arm: Arm::Turret,
                        shots: guns,
                        way: to,
                        target: None,
                    });
                    continue;
                }
            }
            self.war.missiles.push(m);
        }
        told
    }

    /// The voxel of a ship nearest to a point, in its own frame: where what comes from there lands.
    fn nearest_voxel(&mut self, id: u64, from: V3) -> V3 {
        let near = |a: &&V3, b: &&V3| distance(**a, from).total_cmp(&distance(**b, from));
        self.hull(id)
            .and_then(|h| h.probes.iter().min_by(near).copied())
            .unwrap_or_default()
    }

    /// Somewhere on the side of a ship that is toward a point.
    fn somewhere_on(&mut self, id: u64, from: V3) -> V3 {
        let pick = self.war.rng.next_u64() as usize;
        let to = way(from);
        let Some(hull) = self.hull(id) else {
            return [0.0; 3];
        };
        let n = hull.probes.len().max(1);
        // The nearest of a few taken at random.
        let few = (0..6).map(|k| hull.probes[(pick.wrapping_mul(k + 1) + k) % n]);
        few.max_by(|a, b| dot(*a, to).total_cmp(&dot(*b, to)))
            .unwrap_or_default()
    }

    /// The ships of the war come where a player is, and go when nobody is there any more.
    fn tick_fronts(&mut self, now: f64) -> Vec<ServerMessage> {
        if !self.war.tick.is_multiple_of(10) {
            return Vec::new();
        }
        let mut told = Vec::new();
        let bots: HashSet<&str> = (self.present.values().filter(|p| p.bot))
            .map(|p| p.name.as_str())
            .collect();
        let mut there: BTreeMap<usize, usize> = BTreeMap::new();
        for (id, name) in &self.pilots {
            if bots.contains(name.as_str()) || !self.adrift(*id) {
                continue;
            }
            if let Some(front) =
                (self.ships.get(id)).and_then(|s| fronts::at(&self.nav, s.place.frame))
            {
                *there.entry(front).or_default() += 1;
            }
        }
        for front in there.keys() {
            self.war.battles.entry(*front).or_default().seen = now;
        }
        let over: Vec<usize> = (self.war.battles.iter())
            .filter(|(_, b)| now - b.seen > DESERTED)
            .map(|(front, _)| *front)
            .collect();
        for front in over {
            self.war.battles.remove(&front);
            let gone: Vec<u64> = (self.war.npcs.iter())
                .filter(|(_, n)| n.front == front)
                .map(|(id, _)| *id)
                .collect();
            for id in gone {
                self.war.npcs.remove(&id);
                self.war.fights.remove(&id);
                self.ships.remove(&id);
                self.hulls.remove(&id);
                told.push(ServerMessage::ShipRemoved { ship: id });
            }
        }
        let fronts: Vec<usize> = self.war.battles.keys().copied().collect();
        for front in fronts {
            let line = self.war.lines[front];
            let players = there.get(&front).copied().unwrap_or(0);
            for (side, share) in [
                (line.holder(front), line.held),
                (line.attacker(front), 1.0 - line.held),
            ] {
                let wanted = 3 + (share * 2.0).round() as usize + players.saturating_sub(1).min(3);
                let has = |n: &&Npc| n.front == front && n.side == side;
                let count = self.war.npcs.values().filter(has).count();
                let Some(battle) = self.war.battles.get_mut(&front) else {
                    continue;
                };
                // (The first of them are there at once.)
                let first = !battle.next.contains_key(&side);
                let next = battle.next.entry(side).or_insert(now);
                if count >= wanted || now < *next {
                    continue;
                }
                *next = now + REINFORCED;
                for _ in 0..if first { wanted } else { 1 } {
                    let id = self.new_fighter(front, side, now);
                    told.extend(self.ship(id).map(|ship| ServerMessage::ShipAdded {
                        ship: Box::new(ship),
                    }));
                }
            }
        }
        told
    }

    fn new_fighter(&mut self, front: usize, side: Side, now: f64) -> u64 {
        let id = self.war.next;
        self.war.next += 1;
        let rng = &mut self.war.rng;
        let design = side.design(rng.next_u64());
        let build = Build::of(arms::fitted(Some(design)));
        let mut near = |wide: f32| rng.range(-wide, wide);
        let to = if side == FRONTS[front].sides[0] {
            1.0
        } else {
            -1.0
        };
        let from = [
            fronts::MIDDLE[0] + to * fronts::WIDE * 0.75 + near(300.0),
            fronts::MIDDLE[1] + near(400.0),
            fronts::MIDDLE[2] + near(900.0),
        ];
        let ahead = [-to, 0.0, 0.0];
        let frame = fronts::beacons(&self.nav)[front].map_or(Frame::Station, Frame::Beacon);
        self.ships.insert(
            id,
            ShipRecord {
                name: side.call(id),
                owner: side.owner().to_string(),
                place: ShipPlace {
                    position: from,
                    rotation: looking(ahead),
                    frame,
                },
                voxels: design.voxels().into_iter().collect(),
                starter: true,
                design: Some(design),
                fresh: false,
                hold: 0.0,
                gas: BTreeMap::new(),
                base: false,
                tree: false,
                small: Default::default(),
            },
        );
        self.war.npcs.insert(
            id,
            Npc {
                side,
                front,
                speed: ahead.map(|c| c * SPEED),
                gathers: build.ahead(0.0),
                turns: (build.turns(0.0)[1] * DARE).min(MOST_TURN),
                target: None,
                away: None,
                shoots: now + 2.0,
                looks: now,
            },
        );
        id
    }

    /// Whom a ship of the war goes after: the nearest foe in the battle, but not a player whom
    /// enough of them hunt already.
    fn prey(&self, id: u64) -> Option<u64> {
        let place = self.ships.get(&id)?.place;
        let hunted = |target: u64| {
            (self.war.npcs.iter())
                .filter(|(other, n)| **other != id && n.target == Some(target))
                .count()
        };
        self.ships
            .iter()
            .filter(|(_, s)| s.place.frame == place.frame && !s.base)
            .filter(|(other, s)| {
                let ours = self.war.npcs.contains_key(other);
                let in_it = distance(s.place.position, fronts::MIDDLE) < fronts::WIDE * 1.2;
                (ours || in_it && hunted(**other) < HUNTERS) && self.may_hurt(id, **other)
            })
            .map(|(other, s)| {
                // (Spread out: not all on the same one.)
                let far = distance(s.place.position, place.position);
                (*other, far + 500.0 * hunted(*other) as f32)
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(other, _)| other)
    }

    fn tick_npcs(&mut self, now: f64, dt: f32) -> Vec<ServerMessage> {
        let mut told = Vec::new();
        let ids: Vec<u64> = self.war.npcs.keys().copied().collect();
        for id in ids {
            let Some(npc) = self.war.npcs.get(&id) else {
                continue;
            };
            let lost = npc.target.is_none_or(|t| !self.may_hurt(id, t));
            if lost || now >= npc.looks {
                let target = self.prey(id);
                if let Some(npc) = self.war.npcs.get_mut(&id) {
                    npc.target = target;
                    npc.looks = now + 6.0;
                }
            }
            let (Some(place), Some(npc)) =
                (self.ships.get(&id).map(|s| s.place), self.war.npcs.get(&id))
            else {
                continue;
            };
            let here = place.position;
            let target = npc
                .target
                .and_then(|t| Some((t, self.ships.get(&t)?.place.position)));
            let mut away = npc.away.filter(|(_, until)| now < *until);
            // Round the battle when there is nobody to shoot at.
            let wander = {
                let a = (now * 0.05) as f32 + id as f32;
                along(
                    fronts::MIDDLE,
                    [a.cos(), 0.2 * (a * 1.7).sin(), a.sin()],
                    1_200.0,
                )
            };
            let goal = match (away, target) {
                (Some((there, _)), _) => there,
                (None, Some((_, there))) if distance(there, here) < TOO_NEAR => {
                    let rng = &mut self.war.rng;
                    let aside = way([0; 3].map(|_| rng.range(-1.0, 1.0)));
                    let past = along(along(here, way(npc.speed), 500.0), aside, 420.0);
                    away = Some((past, now + 4.0));
                    past
                }
                (None, Some((_, there))) => there,
                (None, None) => wander,
            };
            let to = way(sub(goal, here));
            let ahead = turned_to(way(npc.speed), to, npc.turns * dt);
            let speed = (length(npc.speed) + npc.gathers * dt).min(SPEED);
            let speed = ahead.map(|c| c * speed);
            let shoots = target.filter(|(_, there)| {
                now >= npc.shoots
                    && away.is_none()
                    && dot(ahead, way(sub(*there, here))) > 0.985
                    && distance(*there, here) < 1_000.0
            });
            let place = ShipPlace {
                position: along(here, speed, dt),
                rotation: looking(ahead),
                frame: place.frame,
            };
            if let Some(npc) = self.war.npcs.get_mut(&id) {
                npc.speed = speed;
                npc.away = away;
                if shoots.is_some() {
                    npc.shoots = now + VOLLEY;
                }
            }
            if let Some(ship) = self.ships.get_mut(&id) {
                ship.place = place;
            }
            // (Five times a second: the games fill in.)
            if (self.war.tick + id).is_multiple_of(2) {
                told.push(ServerMessage::ShipMoved { ship: id, place });
            }
            if let Some((target, _)) = shoots {
                told.extend(self.volley(id, target));
            }
        }
        told
    }

    /// A ship of the war shoots at another: now and then a missile, else what it has.
    fn volley(&mut self, id: u64, target: u64) -> Vec<ServerMessage> {
        let Some(of) = self.fight(id).map(|f| f.of) else {
            return Vec::new();
        };
        let missile = of.has(Arm::Missile) > 0 && self.war.rng.unit() < 0.06;
        let arm = if missile {
            Arm::Missile
        } else if of.has(Arm::Lance) > of.has(Arm::Cannon) {
            Arm::Lance
        } else {
            Arm::Cannon
        };
        self.shoot_at(id, target, arm, AIM)
    }

    /// Weapons nobody aims shoot at a ship: how many land follows from how far it is and how fast
    /// it goes.
    fn shoot_at(&mut self, id: u64, target: u64, arm: Arm, aim: f32) -> Vec<ServerMessage> {
        let shots = self.shoots(id, arm, 0.0);
        let (Some(from), Some(there)) = (
            self.ships.get(&id).map(|s| s.place),
            self.ships.get(&target).map(|s| s.place),
        ) else {
            return Vec::new();
        };
        if shots == 0 {
            return Vec::new();
        }
        let to = way(sub(there.position, from.position));
        let mut told = vec![ServerMessage::Shot {
            ship: id,
            arm,
            shots,
            way: to,
            target: Some(target),
        }];
        if arm == Arm::Missile {
            self.send_missiles(id, target, shots, to);
            return told;
        }
        let far = distance(there.position, from.position) / arm.shot().reach;
        let quick = (1.0 - self.speed_of(target) / 450.0).clamp(0.15, 1.0);
        let both = self.war.side(id).is_some() && self.war.side(target).is_some();
        let among = if both { AMONG_THEM } else { 1.0 };
        let luck = aim * (1.0 - 0.7 * far).max(0.0) * quick * among;
        let mut landed = 0;
        for _ in 0..shots {
            landed += u32::from(self.war.rng.unit() < luck);
        }
        if landed > 0 {
            let from = into(&there, from.position);
            let at = self.somewhere_on(target, from);
            told.extend(self.strike(Some(id), target, arm, landed, at));
        }
        told
    }

    /// The turrets of the ships that have some shoot at the nearest foe.
    fn tick_turrets(&mut self) -> Vec<ServerMessage> {
        let mut told = Vec::new();
        if !self.war.tick.is_multiple_of(2) {
            return told;
        }
        // (Only where there is someone to fight: on the fronts, and round those in a fight.)
        let busy: BTreeSet<u64> = (self.ships.iter())
            .filter(|(id, s)| {
                !s.base
                    && (fronts::at(&self.nav, s.place.frame).is_some()
                        || self.war.fights.contains_key(id))
            })
            .map(|(id, _)| *id)
            .collect();
        for id in busy {
            if !self.in_play(id) {
                continue;
            }
            let armed = self.fight(id).is_some_and(|f| f.of.has(Arm::Turret) > 0);
            if !armed || !self.turrets_told(id) {
                continue;
            }
            if let Some((target, _)) = self.nearest_foe(id, Arm::Turret.shot().reach) {
                told.extend(self.shoot_at(id, target, Arm::Turret, 0.6));
            }
        }
        told
    }

    /// Whether the turrets of a ship may shoot: with a pilot always, without as its logic says.
    fn turrets_told(&self, id: u64) -> bool {
        let Some(ship) = self.ships.get(&id) else {
            return false;
        };
        if ship.starter || self.pilots.contains_key(&id) {
            return true;
        }
        let Some(circuit) = self.circuits.get(&Some(id)) else {
            return true;
        };
        (ship.voxels.iter())
            .filter(|(_, v)| Kind::of(**v) == Some(Kind::Turret))
            .any(|(at, _)| circuit.asked(Spot::from(*at)))
    }

    /// The weapons a ship's own logic turns on shoot, while nobody is at its controls.
    fn tick_blocks(&mut self) -> Vec<ServerMessage> {
        let resting = self.resting();
        let on: Vec<(u64, Cell, Kind)> = (self.circuits.iter())
            .filter(|(of, _)| !resting.contains(of))
            .filter_map(|(of, c)| Some(((*of)?, c)))
            .filter(|(id, _)| !self.pilots.contains_key(id))
            .flat_map(|(id, c)| {
                c.working(|k| k.is_weapon() && k != Kind::Turret)
                    .map(move |(at, kind)| (id, at, kind))
            })
            .collect();
        let mut told = Vec::new();
        // One volley for each kind and each way they look.
        let mut done = HashSet::new();
        for (id, at, kind) in on {
            let looks = (self.ships.get(&id)).and_then(|s| way_of(*s.voxels.get(&at)?));
            let (Some(looks), Some(arm)) = (looks, Arm::of(kind)) else {
                continue;
            };
            if !done.insert((id, arm, looks)) || !self.in_play(id) || self.war.is_torn(id, at) {
                continue;
            }
            if arm == Arm::Missile {
                if let Some((target, _)) = self.nearest_foe(id, arm.shot().reach) {
                    told.extend(self.shoot_at(id, target, arm, 1.0));
                }
                continue;
            }
            // Straight ahead: what is there takes it, if it is a foe.
            let Some(beam) = self.ahead(Some(id), at, arm.shot().reach) else {
                continue;
            };
            let to = beam.way;
            let met = self.met(&beam);
            let shots = self.shoots(id, arm, 0.0);
            if shots == 0 {
                continue;
            }
            told.push(ServerMessage::Shot {
                ship: id,
                arm,
                shots,
                way: to,
                target: None,
            });
            let Some((target, far)) = met.filter(|(t, _)| self.may_hurt(id, *t)) else {
                continue;
            };
            let place = self.ships[&id].place;
            let start = out_of(&place, at.map(|c| c as f32 * VOXEL));
            let there = self.ships[&target].place;
            let hit = into(&there, along(start, to, far));
            // (A little further in, on the voxel met.)
            let hit = along(hit, turn_back(there.rotation, to), VOXEL * 0.5);
            told.extend(self.strike(Some(id), target, arm, shots, hit));
        }
        told
    }

    /// What floats by the wrecks, taken by who flies by.
    fn tick_wrecks(&mut self, now: f64) -> Vec<ServerMessage> {
        let mut told = Vec::new();
        for (wreck, until) in std::mem::take(&mut self.war.wrecks) {
            if now > until {
                told.push(ServerMessage::WreckGone {
                    wreck: wreck.id,
                    by: None,
                });
                continue;
            }
            let taker = self.pilots.keys().copied().find(|id| {
                self.in_play(*id)
                    && self.ships.get(id).is_some_and(|s| {
                        s.place.frame == wreck.frame
                            && distance(s.place.position, wreck.at) <= arms::SALVAGE
                            && s.hold < s.holds()
                    })
            });
            let Some(ship) = taker.and_then(|id| self.ships.get_mut(&id)) else {
                self.war.wrecks.push((wreck, until));
                continue;
            };
            ship.hold = (ship.hold + wreck.ore as f32).min(ship.holds());
            let ore = ship.hold as u32;
            self.dirty = true;
            told.push(ServerMessage::WreckGone {
                wreck: wreck.id,
                by: taker,
            });
            told.extend(taker.map(|ship| ServerMessage::Hold {
                ship,
                ore,
                mining: false,
            }));
        }
        told
    }

    /// Whether a ship is of the war: never kept.
    pub(super) fn is_of_the_war(&self, id: u64) -> bool {
        id >= FIRST_NPC || self.war.npcs.contains_key(&id)
    }
}

/// Part of the ore of a destroyed ship's hold leaves it: how much.
fn spill(ship: &mut ShipRecord) -> f32 {
    let ore = (ship.hold - ship.gas.values().sum::<f32>()).max(0.0);
    let gone = (ore * arms::SPILLED).floor();
    ship.hold -= gone;
    gone
}

#[cfg(test)]
mod tests {
    use mmo_protocol::shipyard::Design;

    use super::*;

    fn galaxy(name: &str) -> Galaxy {
        let dir = std::env::temp_dir().join(format!("mmo-war-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        Galaxy::load_or_create(&dir, "war", 9).unwrap()
    }

    /// A player at the controls of their ship there: the ship.
    fn flying(galaxy: &mut Galaxy, name: &str, frame: Frame, at: V3) -> u64 {
        galaxy.arrive(name, false);
        galaxy.come_aboard(name, false);
        let id = galaxy.players[name].starter.unwrap();
        let place = ShipPlace {
            position: at,
            rotation: [0.0, 0.0, 0.0, 1.0],
            frame,
        };
        // (Always the same model: drawn at random, some have no cannon, some shoot missiles down.)
        let ship = galaxy.ships.get_mut(&id).unwrap();
        ship.design = Some(Design {
            model: 0,
            livery: 0,
            seed: 1,
        });
        ship.place = place;
        galaxy.pilots.insert(id, name.to_string());
        let now = galaxy.time();
        galaxy.flights.insert(id, Flight::from(&place, now));
        id
    }

    fn lawless(galaxy: &Galaxy) -> Frame {
        let system = mmo_protocol::nav::first_exotic();
        Frame::Beacon(galaxy.nav.star_beacon(system).unwrap())
    }

    /// Shoots until something is wrecked, its weapons always ready: all that was told.
    fn shoot_down(galaxy: &mut Galaxy, name: &str, by: u64, target: u64) -> Vec<ServerMessage> {
        let mut told = Vec::new();
        for _ in 0..400 {
            if let Some(f) = galaxy.war.fights.get_mut(&by) {
                f.ready = [0.0; 4];
                f.now.energy = f.of.energy;
            }
            galaxy.fire(name, by, Arm::Cannon, [0.0, 0.0, -1.0], None);
            told.extend(galaxy.shot_landed(name, by, Arm::Cannon, target, [0.0, 0.0, 2.0], 99));
            if (told.iter()).any(|m| matches!(m, ServerMessage::Wrecked { .. })) {
                break;
            }
        }
        told
    }

    #[test]
    fn a_duel_where_there_is_no_law() {
        let mut g = galaxy("duel");
        let there = lawless(&g);
        let a = flying(&mut g, "Alpha", there, [0.0; 3]);
        let b = flying(&mut g, "Beta", there, [0.0, 0.0, -400.0]);
        g.ships.get_mut(&b).unwrap().hold = 40.0;
        // A hit that was never shot is nothing, nor one from too far, nor beside the ship.
        assert!(
            g.shot_landed("Alpha", a, Arm::Cannon, b, [0.0; 3], 5)
                .is_empty()
        );
        assert_eq!(
            g.fire("Alpha", a, Arm::Cannon, [0.0, 0.0, -1.0], None)
                .len(),
            1
        );
        assert!(
            g.shot_landed("Alpha", a, Arm::Cannon, b, [90.0, 0.0, 0.0], 1)
                .is_empty()
        );
        assert!(
            g.shot_landed("Beta", a, Arm::Cannon, b, [0.0; 3], 1)
                .is_empty()
        );
        // Nor may one shoot faster than one's guns.
        assert!((0..20).all(|_| {
            g.fire("Alpha", a, Arm::Cannon, [0.0, 0.0, -1.0], None)
                .len()
                <= 1
        }));
        let told = shoot_down(&mut g, "Alpha", a, b);
        let Some(ServerMessage::Wrecked { by, back, .. }) = told
            .iter()
            .find(|m| matches!(m, ServerMessage::Wrecked { .. }))
        else {
            panic!("nobody was shot down");
        };
        assert_eq!((by.as_deref(), *back), (Some("Alpha"), Some(arms::BACK)));
        assert!(
            told.iter()
                .any(|m| matches!(m, ServerMessage::Struck { torn, .. } if !torn.is_empty()))
        );
        assert!(!g.ship(b).unwrap().torn.is_empty());
        // Half the hold is out there, for who comes.
        assert_eq!(g.war.wrecks[0].0.ore, 20);
        assert_eq!(g.ships[&b].hold, 20.0);
        g.ships.get_mut(&a).unwrap().place.position = [0.0, 0.0, -400.0];
        let now = g.time();
        assert_eq!(g.tick_wrecks(now).len(), 2);
        assert_eq!(g.ships[&a].hold, 20.0);
        // Nothing hurts nor moves a wreck; then it is there again, whole, farther.
        assert!(!g.may_hurt(a, b));
        g.war.fights.get_mut(&b).unwrap().dead = Some(now);
        let told = g.tick_fights(now, 0.1);
        assert!(
            told.iter()
                .any(|m| matches!(m, ServerMessage::ShipPlaced { ship, .. } if *ship == b))
        );
        assert!(g.ship(b).unwrap().torn.is_empty());
        assert!(distance(g.ships[&b].place.position, [0.0, 0.0, -400.0]) > 1_000.0);
        assert!(!g.may_hurt(a, b), "a moment of grace");
    }

    #[test]
    fn nobody_is_hurt_where_there_is_peace_nor_who_does_not_play_that() {
        let mut g = galaxy("peace");
        let home = Frame::Beacon(4);
        let a = flying(&mut g, "Alpha", home, [0.0; 3]);
        let b = flying(&mut g, "Beta", home, [0.0, 0.0, -300.0]);
        assert!(!g.may_hurt(a, b));
        let there = lawless(&g);
        for id in [a, b] {
            g.ships.get_mut(&id).unwrap().place.frame = there;
        }
        assert!(
            g.may_hurt(a, b) && !g.is_foe(a, b),
            "turrets leave the peaceful alone"
        );
        g.set_mode("Beta", Mode::Creative);
        assert!(!g.may_hurt(a, b) && !g.may_hurt(b, a));
        g.set_mode("Beta", Mode::Survival);
        g.enlist("Alpha", Some(Side::Sol));
        g.enlist("Beta", Some(Side::Sol));
        assert!(!g.may_hurt(a, b), "comrades");
        g.enlist("Beta", Some(Side::Proxima));
        assert!(g.is_foe(a, b));
        assert_eq!(g.enlist("Beta", Some(Side::Torn)).side, Some(Side::Proxima));
    }

    #[test]
    fn a_front_comes_alive_with_a_player_and_rests_without() {
        let mut g = galaxy("front");
        let frame = Frame::Beacon(fronts::beacons(&g.nav)[0].unwrap());
        let ships = g.ships.len();
        for _ in 0..20 {
            g.tick_war();
        }
        assert_eq!(g.ships.len(), ships, "nobody there");
        let a = flying(&mut g, "Alpha", frame, [0.0; 3]);
        let mut told = Vec::new();
        for _ in 0..20 {
            told.extend(g.tick_war());
        }
        let added = |m: &&ServerMessage| matches!(m, ServerMessage::ShipAdded { ship } if ship.side.is_some());
        assert!(told.iter().filter(added).count() >= 6);
        assert!(
            told.iter()
                .any(|m| matches!(m, ServerMessage::ShipMoved { .. }))
        );
        // The Torn shoot at anyone, the soldiers of Sol at none who did nothing to them.
        g.ships.get_mut(&a).unwrap().place.position = fronts::MIDDLE;
        let of =
            |g: &Galaxy, side: Side| *(g.war.npcs.iter().find(|(_, n)| n.side == side).unwrap().0);
        let (torn, sol) = (of(&g, Side::Torn), of(&g, Side::Sol));
        assert!(g.may_hurt(torn, a) && g.may_hurt(a, torn));
        assert!(!g.may_hurt(sol, a) && !g.may_hurt(a, sol));
        // One of them shot down pays, moves the line, and is gone.
        g.enlist("Alpha", Some(Side::Sol));
        let held = g.war.lines[0].held;
        let photons = g.players["Alpha"].photons;
        g.ships.get_mut(&torn).unwrap().place.position = fronts::MIDDLE;
        shoot_down(&mut g, "Alpha", a, torn);
        assert!(!g.ships.contains_key(&torn));
        assert!(g.war.lines[0].held > held && g.players["Alpha"].photons > photons);
        assert_eq!(g.players["Alpha"].merit, fronts::MERIT);
        // One they wore down pays them as well when a ship of their side strikes last, and what a
        // player strikes turns on them.
        let torn = of(&g, Side::Torn);
        g.ships.get_mut(&torn).unwrap().place.position = fronts::MIDDLE;
        g.war.npcs.get_mut(&torn).unwrap().target = None;
        g.strike(Some(a), torn, Arm::Cannon, 1, [0.0; 3]);
        assert_eq!(g.war.npcs[&torn].target, Some(a));
        g.strike(Some(sol), torn, Arm::Cannon, 9_999, [0.0; 3]);
        assert!(!g.ships.contains_key(&torn));
        assert_eq!(g.players["Alpha"].merit, 2 * fronts::MERIT);
        // Saved, none of them is.
        g.save().unwrap();
        // Nobody left: they go.
        g.pilots.remove(&a);
        for battle in g.war.battles.values_mut() {
            battle.seen -= 100.0;
        }
        for _ in 0..10 {
            g.tick_war();
        }
        assert!(g.war.npcs.is_empty());
        assert!(g.ships.keys().all(|id| !g.is_of_the_war(*id)));
    }

    #[test]
    fn a_missile_finds_who_flies_slowly_and_not_who_boosts() {
        for (speed, caught) in [(60.0f32, true), (400.0, false)] {
            let mut g = galaxy(&format!("missile-{speed}"));
            let there = lawless(&g);
            let a = flying(&mut g, "Alpha", there, [0.0; 3]);
            let b = flying(&mut g, "Beta", there, [0.0, 0.0, -600.0]);
            g.send_missiles(a, b, 1, [0.0, 0.0, -1.0]);
            let now = g.time();
            let mut told = Vec::new();
            for k in 0..100 {
                g.war.tick += 1;
                g.ships.get_mut(&b).unwrap().place.position[2] -= speed * 0.1;
                told.extend(g.tick_missiles(now + f64::from(k) * 0.1, 0.1));
            }
            let hit = told
                .iter()
                .any(|m| matches!(m, ServerMessage::Struck { .. }));
            assert_eq!(hit, caught, "{speed}");
        }
    }
}
