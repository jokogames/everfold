//! Weapons, shields and hulls: what a ship fights with, worked out from its blocks, what each shot
//! does, who may hurt whom and where. The server decides all of it (`galaxy/war.rs`); the pilots'
//! games and the bots know the same numbers, to show them and to aim.
//!
//! - A pilot says when they shoot, and what their bolts met: their game sees them fly. The server
//!   counts the shots, their energy, how far and how long, before it believes a hit.
//! - A shield takes everything while it lasts, and comes back after a while without being hit.
//! - Then the hull: each hit tears voxels off round where it lands. What is torn is only wounded:
//!   the ship keeps its plan, and is mended whole later. A weapon torn off shoots no more.
//! - A hull with nothing left is a wreck: part of the hold floats there for whoever takes it, and
//!   its pilot has the same ship again a little way off, after a moment.

use serde::{Deserialize, Serialize};

use crate::balance::{self, worth};
pub use crate::balance::{MEND, MEND_WAIT, MISSILE_SPEED, MOST_TORN, SHIELD_BACK, SHIELD_WAIT};
use crate::logic::{Cell, Kind, WAYS, way_of};
use crate::nav::{Frame, Nav};
use crate::powers;
use crate::shipyard::Design;

/// A kind of weapon.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Arm {
    Cannon,
    Lance,
    Missile,
    Turret,
}

pub const ARMS: [Arm; 4] = [Arm::Cannon, Arm::Lance, Arm::Missile, Arm::Turret];

/// What one weapon of a kind does each time it shoots.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shot {
    pub damage: f32,
    /// How much of it a shield feels, and a hull.
    pub on_shield: f32,
    pub on_hull: f32,
    /// How far it goes, metres, and how fast (metres a second; a beam is there at once).
    pub reach: f32,
    pub speed: Option<f32>,
    /// Seconds between two shots.
    pub pause: f32,
    /// The energy it takes.
    pub energy: f32,
}

impl Arm {
    pub fn index(self) -> usize {
        self as usize
    }

    pub fn of(kind: Kind) -> Option<Arm> {
        match kind {
            Kind::Cannon => Some(Arm::Cannon),
            Kind::Lance => Some(Arm::Lance),
            Kind::Launcher => Some(Arm::Missile),
            Kind::Turret => Some(Arm::Turret),
            _ => None,
        }
    }

    pub fn shot(self) -> Shot {
        balance::shot(self)
    }

    pub fn name(self, french: bool) -> &'static str {
        match (self, french) {
            (Arm::Cannon, false) => "Cannons",
            (Arm::Cannon, true) => "Canons",
            (Arm::Lance, false) => "Lances",
            (Arm::Lance, true) => "Lances",
            (Arm::Missile, _) => "Missiles",
            (Arm::Turret, false) => "Turrets",
            (Arm::Turret, true) => "Tourelles",
        }
    }
}

/// How quickly a missile turns, radians a second, and how near it bursts.
pub const MISSILE_TURN: f32 = 1.6;
pub const MISSILE_BURST: f32 = 9.0;
/// A foe within this of the way a ship's nose looks (the cosine) may have a missile sent after it.
pub const LOCK: f32 = 0.97;
/// How near a missile turrets shoot at it, metres, and how often one brings it down (each shot).
pub const FLAK_REACH: f32 = 450.0;
pub const FLAK_LUCK: f32 = 0.12;

/// Seconds between a ship's end and its pilot having it again, and how far off it is then.
pub const BACK: f64 = 6.0;
pub const BACK_OFF: f32 = 4_500.0;
/// Seconds nothing hurts a ship that has just come back.
pub const GRACE: f64 = 8.0;
/// The share of the hold that floats by the wreck, how near one takes it (metres), and how long it
/// stays there (seconds).
pub const SPILLED: f32 = 0.5;
pub const SALVAGE: f32 = 60.0;
pub const WRECK_LASTS: f64 = 600.0;

/// What a ship fights with.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Loadout {
    /// How many weapons of each kind, in the order of [`ARMS`]: those that look ahead, as the pilot
    /// aims with the ship's nose, and the turrets.
    pub arms: [u32; 4],
    pub shield: f32,
    pub energy: f32,
    /// Energy that comes back each second.
    pub charge: f32,
    pub hull: f32,
}

/// The way ahead of a ship.
pub const AHEAD: Cell = [0, 0, -1];

impl Loadout {
    /// From a ship's blocks. (Its hull holds a little longer the larger it is.)
    pub fn of(voxels: impl IntoIterator<Item = (Cell, u8)>) -> Loadout {
        let mut arms = [0; 4];
        let [mut shields, mut reactors, mut armour, mut engines] = [0u32; 4];
        let mut size = 0u32;
        for (_, paint) in voxels {
            size += 1;
            let Some(kind) = Kind::of(paint) else {
                continue;
            };
            match kind {
                Kind::Shield => shields += 1,
                Kind::Reactor => reactors += 1,
                Kind::Armour => armour += 1,
                Kind::Thruster => engines += 1,
                _ => {}
            }
            if let Some(arm) = Arm::of(kind)
                && way_of(paint).is_none_or(|way| way == AHEAD)
            {
                arms[arm.index()] += 1;
            }
        }
        Loadout::with(arms, [shields, reactors, armour], engines, size)
    }

    fn with(arms: [u32; 4], fittings: [u32; 3], engines: u32, size: u32) -> Loadout {
        let [shields, reactors, armour] = fittings.map(worth);
        let charge = balance::CHARGE + balance::CHARGE_EACH * reactors;
        let mut counted = arms;
        for (n, most) in counted.iter_mut().zip(balance::MOST) {
            *n = (*n).min(most);
        }
        Loadout {
            arms: counted,
            shield: balance::SHIELD + balance::SHIELD_EACH * shields,
            energy: balance::ENERGY + balance::ENERGY_EACH * reactors,
            charge: (charge - balance::UPKEEP * engines as f32).max(balance::LEAST_CHARGE),
            hull: balance::HULL
                + balance::HULL_EACH * armour
                + 2.0 * (size.min(6_000) as f32).sqrt(),
        }
    }

    /// What a ship that is given comes with, by its model: there is no block for it on its hull.
    pub fn given(design: Option<Design>, size: usize) -> Loadout {
        let (arms, fittings) = gifts(design);
        let engines = engines(design, size).pushing.iter().sum();
        Loadout::with(arms, fittings, engines, size as u32)
    }

    pub fn has(&self, arm: Arm) -> u32 {
        self.arms[arm.index()]
    }

    pub fn is_armed(&self) -> bool {
        self.arms.iter().any(|n| *n > 0)
    }

    /// What its weapons do together in a second, against a hull.
    pub fn strength(&self) -> f32 {
        ARMS.iter()
            .map(|arm| {
                let shot = arm.shot();
                self.has(*arm) as f32 * shot.damage * shot.on_hull / shot.pause
            })
            .sum()
    }

    /// How long it can go on shooting everything, seconds; none when it never runs out.
    pub fn lasts(&self) -> Option<f32> {
        let spent = balance::thirst(self);
        (spent > self.charge).then(|| self.energy / (spent - self.charge))
    }
}

/// The weapons, and the shields, reactors and armour, of a model given.
fn gifts(design: Option<Design>) -> ([u32; 4], [u32; 3]) {
    match design.map_or(0, |d| d.model) {
        // The dart, the dragonfly: quick to shoot.
        1 => ([3, 0, 0, 0], [0, 1, 0]),
        10 => ([2, 1, 0, 0], [0, 1, 0]),
        // The manta and the halo burn.
        2 | 7 => ([1, 2, 0, 0], [1, 1, 0]),
        // The hammerhead and the trident send missiles.
        3 | 9 => ([2, 0, 2, 0], [0, 0, 1]),
        // The large ones have turrets, and hold.
        4 | 11 | 13 => ([1, 0, 0, 2], [2, 0, 2]),
        5 => ([0, 1, 0, 2], [2, 1, 0]),
        // The lone wolf: a little of everything.
        12 => ([2, 1, 1, 0], [0, 1, 0]),
        _ => ([2, 0, 1, 0], [1, 0, 0]),
    }
}

/// The engines of a model given.
struct Engines {
    /// How many thrusters push toward each of [`WAYS`].
    pushing: [u32; 6],
    gyros: u32,
}

/// Enough for a ship of its size to be flown as its model promises.
fn engines(design: Option<Design>, size: usize) -> Engines {
    // How hard it is to go ahead, metres a second squared, and how many gyroscopes help it.
    let (wanted, gyros) = match design.map_or(0, |d| d.model) {
        1 | 10 => (62.0, 6),
        4 | 5 | 11 | 13 => (24.0, 3),
        _ => (45.0, 4),
    };
    let push = wanted * size as f32 * 1.15 - balance::CORE_AHEAD;
    let ahead = (push / balance::THRUST).ceil().max(1.0) as u32;
    let aside = ahead.div_ceil(4);
    Engines {
        pushing: [aside, aside, aside, aside, ahead, ahead.div_ceil(2)],
        gyros: gyros + size as u32 / 1_000,
    }
}

/// Thrusters set on a hull, on its outermost voxels that way, the nearest to its middle first.
fn mount(hull: &mut std::collections::BTreeMap<Cell, u8>, flame: Cell, count: u32) {
    use std::collections::BTreeMap;
    let axis = flame.iter().position(|c| *c != 0).unwrap_or(2);
    let (a, b) = ((axis + 1) % 3, (axis + 2) % 3);
    let lowest = hull.keys().map(|at| at[1]).min().unwrap_or(0);
    let mut outer: BTreeMap<(i32, i32), Cell> = BTreeMap::new();
    for at in hull.keys().copied() {
        let most = outer.entry((at[a], at[b])).or_insert(at);
        if (at[axis] - most[axis]) * flame[axis] > 0 {
            *most = at;
        }
    }
    let mut places: Vec<Cell> = outer
        .into_values()
        .filter(|at| Kind::of(hull[at]).is_none())
        // (Never under its feet: it stands on them.)
        .filter(|at| flame != [0, -1, 0] || at[1] > lowest + 1)
        .collect();
    places.sort_by_key(|at| (at[a].abs() + at[b].abs(), *at));
    for at in places.into_iter().take(count as usize) {
        let there = [0, 1, 2].map(|i| at[i] + flame[i]);
        hull.insert(there, Kind::Thruster.facing(flame));
    }
}

/// A ship given, made of blocks one can change: its hull, and in blocks what it fights with and
/// what it flies with. The guns go by twos before its foremost voxels, the turrets on its back, the
/// thrusters all round, the rest deep in its hull.
pub fn fitted(design: Option<Design>) -> Vec<(Cell, u8)> {
    use std::cmp::Reverse;
    use std::collections::BTreeMap;
    let mut hull: BTreeMap<Cell, u8> = crate::shipyard::given(design).into_iter().collect();
    let (arms, fittings) = gifts(design);
    let next = |at: Cell, way: Cell| [0, 1, 2].map(|i| at[i] + way[i]);
    // Deep within: the most voxels round it, the nearest to the core.
    let mut within: Vec<Cell> = hull.keys().copied().filter(|at| *at != [0; 3]).collect();
    within.sort_by_key(|at| {
        let round = crate::logic::WAYS.iter();
        let round = round.filter(|way| hull.contains_key(&next(*at, **way)));
        let far: i32 = at.iter().map(|c| c.abs()).sum();
        (Reverse(round.count()), far, *at)
    });
    let engines = engines(design, hull.len());
    let kinds = [Kind::Shield, Kind::Reactor, Kind::Armour, Kind::Gyro];
    let [shields, reactors, armour] = fittings;
    let wanted = (kinds.into_iter())
        .zip([shields, reactors, armour, engines.gyros])
        .flat_map(|(kind, n)| std::iter::repeat_n(kind, n as usize));
    for (at, kind) in within.into_iter().zip(wanted) {
        hull.insert(at, kind.paint());
    }
    // The foremost voxel of each column, and the topmost.
    let mut noses: BTreeMap<(i32, i32), i32> = BTreeMap::new();
    let mut backs: BTreeMap<(i32, i32), i32> = BTreeMap::new();
    for [x, y, z] in hull.keys().copied() {
        let nose = noses.entry((x, y)).or_insert(z);
        *nose = z.min(*nose);
        let back = backs.entry((x, z)).or_insert(y);
        *back = y.max(*back);
    }
    for (kind, n) in [
        (Kind::Launcher, arms[Arm::Missile.index()]),
        (Kind::Lance, arms[Arm::Lance.index()]),
        (Kind::Cannon, arms[Arm::Cannon.index()]),
    ] {
        let paint = kind.facing(AHEAD);
        let mut left = n;
        while left > 0 {
            let pair = (noses.keys().copied())
                .filter(|(x, y)| left >= 2 && *x > 1 && noses.contains_key(&(-x, *y)))
                .min_by_key(|(x, y)| ((y + 2).abs() * 2 + (x - 5).abs(), *x, *y));
            let alone =
                || (noses.keys().copied()).min_by_key(|(x, y)| (x.abs() * 2 + (y + 1).abs(), *x));
            let columns = match (pair, alone()) {
                (Some((x, y)), _) => vec![(x, y), (-x, y)],
                (None, Some(one)) => vec![one],
                _ => break,
            };
            for (x, y) in columns {
                if let Some(z) = noses.remove(&(x, y)) {
                    hull.insert([x, y, z - 1], paint);
                    left -= 1;
                }
            }
        }
    }
    for k in 0..arms[Arm::Turret.index()] {
        let along = [-6, 8, 1, 14][k as usize % 4];
        let place =
            (backs.keys().copied()).min_by_key(|(x, z)| (x.abs() * 3 + (z - along).abs(), *x, *z));
        if let Some((x, z)) = place
            && let Some(y) = backs.remove(&(x, z))
        {
            hull.insert([x, y + 1, z], Kind::Turret.facing(AHEAD));
        }
    }
    for (way, count) in WAYS.into_iter().zip(engines.pushing) {
        mount(&mut hull, way.map(|c| -c), count);
    }
    hull.into_iter().collect()
}

/// How a ship is now: what is left of its shield, its hull and its energy.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Vitals {
    pub shield: f32,
    pub hull: f32,
    pub energy: f32,
}

impl Vitals {
    pub fn full(of: &Loadout) -> Vitals {
        Vitals {
            shield: of.shield,
            hull: of.hull,
            energy: of.energy,
        }
    }

    /// A while goes by, the last hit `since` seconds ago, the ship boosting or not: all draw on the
    /// same energy.
    pub fn rest(&mut self, of: &Loadout, since: f32, boosting: bool, dt: f32) {
        let draw = if boosting { balance::BOOST_DRAW } else { 0.0 };
        self.energy = (self.energy + (of.charge - draw) * dt).clamp(0.0, of.energy);
        if since >= SHIELD_WAIT {
            let back = (of.shield * SHIELD_BACK * dt)
                .min(of.shield - self.shield)
                .min(self.energy / balance::SHIELD_DRAW)
                .max(0.0);
            self.shield += back;
            self.energy -= back * balance::SHIELD_DRAW;
        }
        if since >= MEND_WAIT {
            self.hull = (self.hull + of.hull * MEND * dt).min(of.hull);
        }
    }

    /// So many shots taken: what of them went through to the hull.
    pub fn take(&mut self, arm: Arm, shots: u32) -> f32 {
        let shot = arm.shot();
        let damage = shot.damage * shots as f32;
        let on_shield = damage * shot.on_shield;
        if self.shield >= on_shield {
            self.shield -= on_shield;
            return 0.0;
        }
        let left = 1.0 - self.shield / on_shield;
        self.shield = 0.0;
        let through = damage * left * shot.on_hull;
        self.hull = (self.hull - through).max(0.0);
        through
    }

    pub fn is_dead(&self) -> bool {
        self.hull <= 0.0
    }
}

/// How far round where it lands so much damage tears voxels off, in voxels.
pub fn hole(damage: f32) -> f32 {
    (damage.max(0.0).cbrt() * 0.75).clamp(0.0, 6.0)
}

/// Those who fight: the three powers, and those who wait for the end.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Side {
    Sol,
    Proxima,
    Merry,
    Torn,
}

pub const SIDES: [Side; 4] = [Side::Sol, Side::Proxima, Side::Merry, Side::Torn];

pub const TORN: powers::Power = powers::Power {
    en: "The Torn",
    fr: "Les Déchirés",
    regime: ("Cult of the Big Rip", "Culte du Big Rip"),
    motto: ("Sooner is kinder.", "Plus tôt, c'est plus doux."),
    story: (
        "They read the proof and wept, then stopped weeping. Since everything will be torn apart, \
         they hold that tearing it now is a mercy. They fly wrecks sewn back together, fear \
         nothing, and take what they need from whoever still believes in tomorrow.",
        "Ils ont lu la preuve et pleuré, puis cessé de pleurer. Puisque tout sera déchiré, le faire \
         dès maintenant est pour eux une bonté. Ils volent dans des épaves recousues, ne craignent \
         rien, et prennent ce qu'il leur faut à qui croit encore à demain.",
    ),
    color: [0.72, 0.3, 0.85],
};

impl Side {
    pub fn power(self) -> &'static powers::Power {
        match self {
            Side::Sol => &powers::POWERS[0],
            Side::Proxima => &powers::POWERS[1],
            Side::Merry => &powers::POWERS[2],
            Side::Torn => &TORN,
        }
    }

    /// Who its ships belong to, on the server: no player may be called that.
    pub fn owner(self) -> &'static str {
        match self {
            Side::Sol => "@sol",
            Side::Proxima => "@proxima",
            Side::Merry => "@merry",
            Side::Torn => "@torn",
        }
    }

    /// What its fighters fly, and in what livery.
    pub fn design(self, seed: u64) -> Design {
        let (models, liveries): (&[u8], &[u8]) = match self {
            Side::Sol => (&[0, 9, 2, 11], &[0, 6]),
            Side::Proxima => (&[1, 3, 9], &[2, 6]),
            Side::Merry => (&[5, 10, 7], &[8, 10]),
            Side::Torn => (&[12, 8, 3], &[4, 1]),
        };
        let pick = |of: &[u8], n: u64| of[(n % of.len() as u64) as usize];
        Design {
            model: pick(models, seed),
            livery: pick(liveries, seed / 7),
            seed: (seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 32) as u32,
        }
    }

    /// What a pilot of theirs is called, on the radio.
    pub fn call(self, number: u64) -> String {
        let names: [&str; 6] = match self {
            Side::Sol => ["Garonne", "Ceres", "Amazon", "Danube", "Titan", "Mekong"],
            Side::Proxima => ["Anvil", "Bayonet", "Cutlass", "Drum", "Ensign", "Flint"],
            Side::Merry => ["Tankard", "Confetti", "Encore", "Barrel", "Polka", "Foam"],
            Side::Torn => ["Rend", "Shard", "Tatter", "Ash", "Seam", "Hollow"],
        };
        let name = names[(number % 6) as usize];
        format!("{name} {}", number / 6 % 9 + 1)
    }
}

/// What the law is there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Zone {
    /// Nobody shoots at a player: near the station, on the ground, at home with a power.
    Peace,
    /// Nobody's space: players may shoot at each other.
    Free,
    /// Where two sides fight.
    War,
}

impl Zone {
    pub fn name(self, french: bool) -> &'static str {
        match (self, french) {
            (Zone::Peace, false) => "Safe space",
            (Zone::Peace, true) => "Espace protégé",
            (Zone::Free, false) => "Lawless space",
            (Zone::Free, true) => "Espace sans loi",
            (Zone::War, false) => "Front line",
            (Zone::War, true) => "Ligne de front",
        }
    }
}

/// The law where a ship is.
pub fn zone(nav: &Nav, frame: Frame) -> Zone {
    if crate::fronts::at(nav, frame).is_some() {
        return Zone::War;
    }
    if matches!(frame, Frame::Station | Frame::Ground { .. }) || frame.has_deck() {
        return Zone::Peace;
    }
    if powers::power_of(nav.system_of(frame)).is_some() {
        Zone::Peace
    } else {
        Zone::Free
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_make_a_ship_stronger_and_only_so_far() {
        let bare = Loadout::of([([1, 0, 0], 1), ([2, 0, 0], 1)]);
        assert!(!bare.is_armed());
        let ahead = Kind::Cannon.facing(AHEAD);
        // (And a ship given fights the same once it is made of blocks.)
        for model in 0..crate::shipyard::MODELS.len() as u8 {
            let design = Some(Design {
                model,
                livery: 0,
                seed: 7,
            });
            let blocks = fitted(design);
            let (of, given) = (
                Loadout::of(blocks.iter().copied()),
                Loadout::given(design, blocks.len()),
            );
            assert_eq!(of.arms, given.arms, "model {model}");
            assert_eq!((of.shield, of.energy), (given.shield, given.energy));
            assert!(blocks.iter().all(|(at, _)| *at != [0; 3]));
        }
        let armed = Loadout::of([
            ([1, 0, 0], ahead),
            ([2, 0, 0], Kind::Cannon.facing([0, 0, 1])),
            ([3, 0, 0], Kind::Shield.paint()),
            ([4, 0, 0], Kind::Reactor.paint()),
            ([5, 0, 0], Kind::Armour.paint()),
            ([6, 0, 0], Kind::Turret.paint()),
        ]);
        assert_eq!(armed.arms, [1, 0, 0, 1], "one looks behind");
        assert!(armed.shield > bare.shield && armed.energy > bare.energy);
        assert!(armed.hull > bare.hull + 20.0);
        let many = |n: i32| Loadout::of((0..n).map(|x| ([x, 0, 0], ahead)));
        assert_eq!(many(500).arms, many(12).arms);
        // A wall of guns runs out of breath.
        assert!(many(12).lasts().is_some_and(|s| s < 5.0));
        assert_eq!(armed.lasts(), None);
    }

    #[test]
    fn a_shield_takes_it_first_then_the_hull() {
        let of = Loadout::given(None, 900);
        let mut now = Vitals::full(&of);
        assert_eq!(now.take(Arm::Cannon, 2), 0.0);
        assert!(now.shield < of.shield && now.hull == of.hull);
        let mut through = 0.0;
        while now.shield > 0.0 {
            through = now.take(Arm::Cannon, 3);
        }
        assert!(through >= 0.0);
        assert!(now.take(Arm::Cannon, 1) > 14.0);
        // A lance is better against a shield, a missile against a hull.
        let hurt = |arm: Arm, shield: f32| {
            let mut v = Vitals {
                shield,
                ..Vitals::full(&of)
            };
            v.take(arm, 1);
            (shield - v.shield, of.hull - v.hull)
        };
        assert!(hurt(Arm::Lance, 500.0).0 > Arm::Lance.shot().damage);
        assert!(hurt(Arm::Missile, 0.0).1 > Arm::Missile.shot().damage);
        // It comes back after a while, not before.
        let low = now.shield;
        now.rest(&of, 1.0, false, 1.0);
        assert_eq!(now.shield, low);
        now.rest(&of, SHIELD_WAIT, false, 60.0);
        assert_eq!(now.shield, of.shield);
        assert!(now.hull < of.hull);
        now.rest(&of, MEND_WAIT, false, 60.0);
        assert_eq!(now, Vitals::full(&of));
    }

    #[test]
    fn a_duel_of_given_ships_lasts_neither_a_blink_nor_an_age() {
        for a in 0..14 {
            for b in 0..14 {
                let of = |model| {
                    let design = Design {
                        model,
                        livery: 0,
                        seed: 1,
                    };
                    Loadout::given(Some(design), design.voxels().len())
                };
                let (a, b) = (of(a), of(b));
                assert!(a.is_armed());
                // (Half the shots land.)
                let time = (b.shield + b.hull) / (a.strength() * 0.5);
                assert!((1.5..40.0).contains(&time), "{time} {a:?} {b:?}");
            }
        }
    }

    #[test]
    fn sides_fly_ships_that_exist_and_no_player_has_their_name() {
        for side in SIDES {
            assert!(!crate::is_valid_name(side.owner()));
            for seed in 0..40 {
                assert!(side.design(seed).is_sane());
                assert!(!side.call(seed).is_empty());
            }
        }
    }

    #[test]
    fn home_is_safe_and_the_void_is_not() {
        let nav = Nav::new();
        assert_eq!(zone(&nav, Frame::Station), Zone::Peace);
        assert_eq!(zone(&nav, Frame::Beacon(4)), Zone::Peace);
        let far = nav.star_beacon(crate::nav::first_exotic()).unwrap();
        assert_eq!(zone(&nav, Frame::Beacon(far)), Zone::Free);
    }
}
