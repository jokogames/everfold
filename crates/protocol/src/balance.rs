//! What makes a ship: its build, and nothing else. No class is imposed; every number that balances
//! ships against each other is here, to be changed in one place.
//!
//! - Mass: each block weighs, armour the most, and so does what is in the hold. The same engines
//!   push a full freighter less than an empty one.
//! - Thrusters push one way each: many behind do nothing to brake, nor to go aside.
//! - Turning: the farther from the core its weight is, the slower a ship turns; gyroscopes help.
//! - Energy: one reserve for the weapons, the shield that comes back and the boost; engines keep a
//!   little of what the reactors give, always.
//! - Power grows less than size: shields, armour and reactors add up ever less, and weapons count
//!   only so many ([`MOST`]). Three fighters well flown are to beat a cruiser alone (see the tests).
//! - Whatever its build, a ship flies: [`FLOOR`], [`FLOOR_TURN`].

use crate::arms::{ARMS, Arm, Loadout, Shot};
use crate::gear::{self, Ask};
use crate::logic::{Cell, Kind, WAYS, way_of};
use crate::market::Good;
use crate::rules;

// ---- Weight ----

/// What a block weighs; a plain voxel is 1.
pub fn weight(kind: Option<Kind>) -> f32 {
    match kind {
        Some(Kind::Armour) => 40.0,
        Some(Kind::Reactor) => 30.0,
        Some(Kind::Shield) => 20.0,
        Some(kind) if kind.is_weapon() => 15.0,
        Some(Kind::Thruster | Kind::Gyro) => 8.0,
        Some(Kind::Crate) => 4.0,
        _ => 1.0,
    }
}

/// What an ore in the hold weighs, and how much more a cargo block holds.
pub const ORE_WEIGHT: f32 = 2.0;
pub const CRATE_ROOM: u32 = 60;
/// The most cargo blocks that count.
pub const MOST_CRATES: u32 = 100;

// ---- Engines ----

/// What a thruster pushes, in voxels at a metre a second squared; and the core by itself, ahead and
/// the other ways.
pub const THRUST: f32 = 12_000.0;
pub const CORE_AHEAD: f32 = 24_000.0;
pub const CORE_ASIDE: f32 = 15_000.0;
/// No ship gathers speed faster than this, metres a second squared, and it is hard to come near it.
pub const MOST_PUSH: f32 = 90.0;
/// What any ship has, however heavy: ahead, and the other ways.
pub const FLOOR: [f32; 2] = [8.0, 6.0];
/// How much harder a ship brakes than it gathers speed the same way.
pub const BRAKE_HELP: f32 = 2.5;
/// How much harder it pushes ahead while it boosts.
pub const BOOST_HELP: f32 = 1.9;

/// How a ship turns: what its core does, what each gyroscope adds to it (shares of the core's),
/// and the least and the most, radians a second.
pub const CORE_TURN: f32 = 27_000.0;
pub const GYRO_TURN: f32 = 0.5;
pub const FLOOR_TURN: f32 = 0.45;
pub const MOST_TURN: f32 = 2.6;

// ---- Energy, shields, hulls ----

/// How many weapons of each kind count at most, in the order of [`ARMS`], and other fittings.
pub const MOST: [u32; 4] = [12, 8, 6, 10];
pub const MOST_FITTINGS: u32 = 24;

/// What any hull has without a block for it, and what the first block of each adds.
pub const SHIELD: f32 = 200.0;
pub const SHIELD_EACH: f32 = 130.0;
pub const ENERGY: f32 = 100.0;
pub const ENERGY_EACH: f32 = 45.0;
pub const CHARGE: f32 = 16.0;
pub const CHARGE_EACH: f32 = 7.0;
pub const HULL: f32 = 200.0;
pub const HULL_EACH: f32 = 80.0;
/// Fittings of a kind count as their number to this power.
pub const FEWER: f32 = 0.85;
/// What each thruster keeps of the energy that comes back, a second, and the least that is left.
pub const UPKEEP: f32 = 0.25;
pub const LEAST_CHARGE: f32 = 8.0;
/// The energy a boost takes each second, and what a point of shield that comes back takes.
pub const BOOST_DRAW: f32 = 22.0;
pub const SHIELD_DRAW: f32 = 0.25;
/// A reactor torn off bursts: what it takes from the hull.
pub const REACTOR_BURST: f32 = 70.0;

/// Seconds without a hit before a shield comes back, and how much of it does each second.
pub const SHIELD_WAIT: f32 = 6.0;
pub const SHIELD_BACK: f32 = 0.09;
/// Seconds without a hit before what is torn begins to be mended by itself, and the share of the
/// hull mended each second then.
pub const MEND_WAIT: f32 = 20.0;
pub const MEND: f32 = 0.05;
/// The most of its voxels a ship may lose before it is a wreck, whatever its hull.
pub const MOST_TORN: f32 = 0.45;

/// How much so many blocks of a kind count for.
pub fn worth(count: u32) -> f32 {
    (count.min(MOST_FITTINGS) as f32).powf(FEWER)
}

// ---- Weapons ----

/// How fast a missile goes, metres a second (a ship that boosts leaves it behind).
pub const MISSILE_SPEED: f32 = 330.0;

/// What one weapon of a kind does each time it shoots.
pub fn shot(arm: Arm) -> Shot {
    match arm {
        Arm::Cannon => Shot {
            damage: 14.0,
            on_shield: 0.9,
            on_hull: 1.1,
            reach: 1_300.0,
            speed: Some(1_000.0),
            pause: 0.25,
            energy: 3.0,
        },
        Arm::Lance => Shot {
            damage: 9.0,
            on_shield: 1.6,
            on_hull: 0.6,
            reach: 700.0,
            speed: None,
            pause: 0.2,
            energy: 4.5,
        },
        Arm::Missile => Shot {
            damage: 110.0,
            on_shield: 0.6,
            on_hull: 1.3,
            reach: 3_500.0,
            speed: Some(MISSILE_SPEED),
            pause: 4.0,
            energy: 12.0,
        },
        Arm::Turret => Shot {
            damage: 6.0,
            on_shield: 1.0,
            on_hull: 1.0,
            reach: 900.0,
            speed: Some(1_000.0),
            pause: 0.4,
            energy: 1.5,
        },
    }
}

// ---- Costs ----

/// The raw ore a block costs in survival.
pub fn ore(kind: Option<Kind>) -> u64 {
    match kind {
        None => 1,
        Some(kind) if goods(kind).is_some() => 20,
        Some(_) => 5,
    }
}

/// The minerals a good module asks for on top, any of those named: the hull and the engines are
/// made of raw ore, what makes a warship lies deeper.
pub fn goods(kind: Kind) -> Option<Ask> {
    const HARD: &[Good] = &[Good::Iron, Good::Nickel, Good::Titanium];
    const FINE: &[Good] = &[Good::Titanium, Good::Cobalt, Good::Copper, Good::Galena];
    const CLEAR: &[Good] = &[Good::Opal, Good::Peridot, Good::Cobalt, Good::Diamond];
    const HOT: &[Good] = &[Good::Thorium, Good::Platinum, Good::Iridium, Good::Gold];
    let (sort, any, count) = match kind {
        Kind::Cannon => (gear::Kind::Metal, HARD, 2),
        Kind::Armour => (gear::Kind::Metal, HARD, 3),
        Kind::Turret => (gear::Kind::Metal, FINE, 3),
        Kind::Launcher => (gear::Kind::Metal, FINE, 4),
        Kind::Lance => (gear::Kind::Crystal, CLEAR, 2),
        Kind::Shield => (gear::Kind::Crystal, CLEAR, 2),
        Kind::Reactor => (gear::Kind::Rare, HOT, 2),
        _ => return None,
    };
    Some(Ask {
        kind: sort,
        any,
        count,
    })
}

/// What a whole ship costs: its raw ore, and what its modules ask for, one line for each kind.
pub fn price(paints: impl IntoIterator<Item = u8>) -> (u64, Vec<Ask>) {
    let mut raw = 0;
    let mut asks: Vec<Ask> = Vec::new();
    for paint in paints.into_iter().filter(|p| *p != 0) {
        let kind = Kind::of(paint);
        raw += ore(kind);
        let Some(ask) = kind.and_then(goods) else {
            continue;
        };
        match asks.iter_mut().find(|a| a.any == ask.any) {
            Some(same) => same.count += ask.count,
            None => asks.push(ask),
        }
    }
    (raw, asks)
}

// ---- The build ----

/// How a ship flies, from its blocks alone.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Build {
    /// Its weight, its hold empty.
    pub mass: f32,
    /// How hard it is pushed toward each of [`WAYS`].
    pub push: [f32; 6],
    /// How its weight is spread about each of its axes (x, y, z), and how hard it turns.
    pub spread: [f32; 3],
    pub torque: f32,
    /// What its hold takes.
    pub room: u32,
}

/// The side of a voxel, metres.
const CELL: f32 = 0.25;
/// A cargo is stowed within this of the core, metres (squared).
const STOWED: f32 = 4.0;

/// The room of a ship with so many cargo blocks.
pub fn room(crates: usize) -> u32 {
    rules::HOLD + CRATE_ROOM * (crates as u32).min(MOST_CRATES)
}

/// What blocks weigh together.
pub fn mass(paints: impl IntoIterator<Item = u8>) -> f32 {
    paints.into_iter().map(|p| weight(Kind::of(p))).sum()
}

impl Build {
    pub fn of(voxels: impl IntoIterator<Item = (Cell, u8)>) -> Build {
        let mut build = Build {
            push: [CORE_ASIDE; 6],
            ..Build::default()
        };
        build.push[4] = CORE_AHEAD;
        let (mut gyros, mut crates) = (0u32, 0usize);
        for (at, paint) in voxels {
            let kind = Kind::of(paint);
            let weight = weight(kind);
            build.mass += weight;
            let [x, y, z] = at.map(|c| (c as f32 * CELL).powi(2) * weight);
            for (spread, more) in build.spread.iter_mut().zip([y + z, x + z, x + y]) {
                *spread += more;
            }
            match kind {
                Some(Kind::Gyro) => gyros += 1,
                Some(Kind::Crate) => crates += 1,
                Some(Kind::Thruster) => {
                    // (Away from where it looks.)
                    let away = way_of(paint).map(|way| way.map(|c| -c));
                    if let Some(i) = WAYS.iter().position(|way| Some(*way) == away) {
                        build.push[i] += THRUST;
                    }
                }
                _ => {}
            }
        }
        build.room = room(crates);
        build.torque = CORE_TURN * (1.0 + GYRO_TURN * gyros.min(MOST_FITTINGS) as f32);
        build
    }

    /// How quickly it gathers speed toward one of [`WAYS`] with so much ore aboard, metres a second
    /// squared.
    pub fn gathers(&self, way: usize, load: f32) -> f32 {
        let least = FLOOR[usize::from(way != 4)];
        let raw = self.push[way] / (self.mass + load * ORE_WEIGHT).max(1.0);
        (MOST_PUSH * (1.0 - (-raw / MOST_PUSH).exp())).max(least)
    }

    /// How quickly it loses speed, pushed toward one of [`WAYS`].
    pub fn brakes(&self, way: usize, load: f32) -> f32 {
        self.gathers(way, load) * BRAKE_HELP
    }

    /// Ahead, and stopping from there.
    pub fn ahead(&self, load: f32) -> f32 {
        self.gathers(4, load)
    }

    pub fn stops(&self, load: f32) -> f32 {
        self.brakes(5, load)
    }

    /// How fast it turns about each of its axes (pitch, yaw, roll), radians a second.
    pub fn turns(&self, load: f32) -> [f32; 3] {
        self.spread.map(|spread| {
            let spread = spread + load * ORE_WEIGHT * STOWED;
            (self.torque / spread.max(1.0))
                .sqrt()
                .clamp(FLOOR_TURN, MOST_TURN)
        })
    }
}

/// What a ship looks like, by what it does best: a word for it, nothing more.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Profile {
    Fighter,
    Gunship,
    Cruiser,
    Fortress,
    Freighter,
    Scout,
    Shuttle,
}

impl Profile {
    pub fn of(build: &Build, arms: &Loadout) -> Profile {
        let holds = arms.shield + arms.hull;
        if build.room >= rules::HOLD * 3 {
            Profile::Freighter
        } else if holds >= 1_500.0 && arms.strength() >= 300.0 {
            Profile::Cruiser
        } else if holds >= 1_500.0 {
            Profile::Fortress
        } else if arms.is_armed() {
            if build.turns(0.0)[1] >= 1.1 && build.ahead(0.0) >= 25.0 {
                Profile::Fighter
            } else {
                Profile::Gunship
            }
        } else if build.ahead(0.0) >= 30.0 {
            Profile::Scout
        } else {
            Profile::Shuttle
        }
    }

    pub fn name(self, french: bool) -> &'static str {
        match (self, french) {
            (Profile::Fighter, false) => "Fighter",
            (Profile::Fighter, true) => "Chasseur",
            (Profile::Gunship, false) => "Gunship",
            (Profile::Gunship, true) => "Canonnière",
            (Profile::Cruiser, false) => "Cruiser",
            (Profile::Cruiser, true) => "Croiseur",
            (Profile::Fortress, false) => "Fortress",
            (Profile::Fortress, true) => "Forteresse",
            (Profile::Freighter, false) => "Freighter",
            (Profile::Freighter, true) => "Cargo",
            (Profile::Scout, false) => "Scout",
            (Profile::Scout, true) => "Éclaireur",
            (Profile::Shuttle, false) => "Shuttle",
            (Profile::Shuttle, true) => "Navette",
        }
    }
}

/// The energy every weapon of a ship takes in a second, shooting without a pause.
pub fn thirst(arms: &Loadout) -> f32 {
    ARMS.iter()
        .map(|arm| arms.has(*arm) as f32 * shot(*arm).energy / shot(*arm).pause)
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::arms::{AHEAD, Vitals};

    /// A box of a hull about the core, and what is fitted, all of it within.
    fn ship(half: Cell, fittings: &[(Kind, Cell, u32)]) -> Vec<(Cell, u8)> {
        let [x, y, z] = half;
        let mut cells: Vec<Cell> = (-x..=x)
            .flat_map(|a| (-y..=y).flat_map(move |b| (-z..=z).map(move |c| [a, b, c])))
            .filter(|at| *at != [0; 3])
            .collect();
        cells.sort_by_key(|at| (at.iter().map(|c| c.abs()).sum::<i32>(), *at));
        let fitted = (fittings.iter())
            .flat_map(|(kind, way, n)| std::iter::repeat_n(kind.facing(*way), *n as usize));
        let mut voxels: Vec<(Cell, u8)> = cells.into_iter().map(|at| (at, 1)).collect();
        for (voxel, paint) in voxels.iter_mut().zip(fitted) {
            voxel.1 = paint;
        }
        voxels
    }

    /// Thrusters: so many that push ahead, that brake, and each of the four ways aside.
    fn engines(ahead: u32, brake: u32, aside: u32) -> Vec<(Kind, Cell, u32)> {
        WAYS.iter()
            .map(|way| {
                let n = match way {
                    [0, 0, 1] => ahead,
                    [0, 0, -1] => brake,
                    _ => aside,
                };
                (Kind::Thruster, *way, n)
            })
            .collect()
    }

    fn fighter() -> Vec<(Cell, u8)> {
        let mut fit = engines(4, 2, 1);
        fit.extend([
            (Kind::Gyro, AHEAD, 2),
            (Kind::Cannon, AHEAD, 4),
            (Kind::Reactor, AHEAD, 2),
            (Kind::Shield, AHEAD, 1),
        ]);
        ship([4, 2, 9], &fit)
    }

    fn freighter() -> Vec<(Cell, u8)> {
        let mut fit = engines(8, 4, 1);
        fit.extend([(Kind::Gyro, AHEAD, 3), (Kind::Crate, AHEAD, 30)]);
        ship([6, 5, 14], &fit)
    }

    fn cruiser() -> Vec<(Cell, u8)> {
        let mut fit = engines(16, 8, 3);
        fit.extend([
            (Kind::Gyro, AHEAD, 10),
            (Kind::Cannon, AHEAD, 10),
            (Kind::Turret, AHEAD, 8),
            (Kind::Reactor, AHEAD, 14),
            (Kind::Shield, AHEAD, 14),
            (Kind::Armour, AHEAD, 14),
        ]);
        ship([9, 6, 26], &fit)
    }

    fn both(voxels: &[(Cell, u8)]) -> (Build, Loadout) {
        let voxels = || voxels.iter().copied();
        (Build::of(voxels()), Loadout::of(voxels()))
    }

    #[test]
    fn a_ship_is_named_by_its_build() {
        for (voxels, profile) in [
            (fighter(), Profile::Fighter),
            (freighter(), Profile::Freighter),
            (cruiser(), Profile::Cruiser),
        ] {
            let (build, arms) = both(&voxels);
            println!(
                "{profile:?}: {:.0} heavy, ahead {:.1}, stops {:.1}, turns {:.2?}, {arms:?}",
                build.mass,
                build.ahead(0.0),
                build.stops(0.0),
                build.turns(0.0),
            );
            assert_eq!(Profile::of(&build, &arms), profile);
        }
    }

    #[test]
    fn a_full_freighter_is_slow_to_go_and_to_stop() {
        let (build, _) = both(&freighter());
        let full = build.room as f32;
        assert!(build.room > 1_000, "{}", build.room);
        for of in [Build::ahead, Build::stops] {
            assert!(of(&build, full) < of(&build, 0.0) * 0.75);
        }
        let (quick, _) = both(&fighter());
        assert!(quick.ahead(0.0) > 1.5 * build.ahead(full));
        assert!(quick.turns(0.0)[1] > 1.5 * build.turns(full)[1]);
        // Twice the engines help, and only the way they push.
        let mut fit = engines(24, 4, 1);
        fit.extend([(Kind::Gyro, AHEAD, 3), (Kind::Crate, AHEAD, 30)]);
        let (pushed, _) = both(&ship([6, 5, 14], &fit));
        assert!(pushed.ahead(full) > 1.4 * build.ahead(full));
        assert!(pushed.stops(full) <= build.stops(full) * 1.01);
    }

    #[test]
    fn whatever_its_build_a_ship_flies() {
        let hulk = ship([20, 10, 40], &[(Kind::Armour, AHEAD, 24)]);
        let build = Build::of(hulk);
        for way in 0..WAYS.len() {
            assert!(build.gathers(way, 5_000.0) >= FLOOR[1]);
        }
        assert!(build.turns(5_000.0).iter().all(|t| *t >= FLOOR_TURN));
        // And a small one built before there were engines is as quick as it was.
        let bare = Build::of(ship([3, 2, 7], &[]));
        assert!(bare.ahead(0.0) > 30.0, "{}", bare.ahead(0.0));
    }

    #[test]
    fn length_and_weight_make_a_ship_turn_badly() {
        let (short, long) = (ship([5, 3, 5], &[]), ship([2, 2, 24], &[]));
        assert!(short.len() > long.len() - 400);
        let (short, long) = (Build::of(short), Build::of(long));
        assert!(short.turns(0.0)[1] > 1.3 * long.turns(0.0)[1]);
        // (It rolls well, all the same.)
        assert!(long.turns(0.0)[2] > long.turns(0.0)[1]);
    }

    /// So many of the first against one of the second, each shooting whenever it has the energy:
    /// who is left, and after how long.
    fn battle(few: &[(Cell, u8)], count: usize, one: &[(Cell, u8)]) -> (usize, bool, f32) {
        let ((quick, small), (heavy, big)) = (both(few), both(one));
        let (mut theirs, mut its) = (vec![Vitals::full(&small); count], Vitals::full(&big));
        // How often a gun that looks ahead bears on the other: as well as it turns.
        let bears = |by: &Build, on: &Build| {
            (0.45 * by.turns(0.0)[1] / on.turns(0.0)[1]).clamp(0.05, 0.45)
        };
        let dt = 0.1;
        let mut owed = [0.0f32; 4];
        let mut time = 0.0;
        let volley = |now: &mut Vitals, of: &Loadout, arm: Arm, aim: f32| {
            let shot = shot(arm);
            let shots = of.has(arm) as f32 * dt / shot.pause;
            let fed = (now.energy / (shots * shot.energy).max(1e-3)).min(1.0);
            now.energy -= shots * shot.energy * fed;
            shots * fed * aim
        };
        while time < 600.0 && !its.is_dead() && theirs.iter().any(|v| !v.is_dead()) {
            time += dt;
            let mut on_it = 0.0;
            for now in theirs.iter_mut().filter(|v| !v.is_dead()) {
                on_it += volley(now, &small, Arm::Cannon, bears(&quick, &heavy));
                now.rest(&small, 0.0, false, dt);
            }
            owed[0] += on_it;
            its.take(Arm::Cannon, owed[0] as u32);
            owed[0] = owed[0].fract();
            let aim = bears(&heavy, &quick);
            owed[1] += volley(&mut its, &big, Arm::Cannon, aim);
            owed[2] += volley(&mut its, &big, Arm::Turret, 0.35);
            its.rest(&big, 0.0, false, dt);
            if let Some(prey) = theirs.iter_mut().find(|v| !v.is_dead()) {
                prey.take(Arm::Cannon, owed[1] as u32);
                prey.take(Arm::Turret, owed[2] as u32);
            }
            owed[1] = owed[1].fract();
            owed[2] = owed[2].fract();
        }
        let left = theirs.iter().filter(|v| !v.is_dead()).count();
        (left, !its.is_dead(), time)
    }

    #[test]
    fn three_fighters_beat_a_cruiser_and_one_does_not() {
        let (few, one) = (fighter(), cruiser());
        let three = battle(&few, 3, &one);
        let alone = battle(&few, 1, &one);
        println!("three: {three:?}, alone: {alone:?}");
        assert!(three.0 >= 1 && !three.1, "{three:?}");
        assert!(alone.0 == 0 && alone.1, "{alone:?}");
        // Neither is over at once.
        assert!(three.2 > 8.0, "{three:?}");
    }

    #[test]
    fn energy_is_shared() {
        let (_, arms) = both(&fighter());
        let mut boosts = Vitals::full(&arms);
        let mut rests = boosts;
        for v in [&mut boosts, &mut rests] {
            v.energy = 50.0;
            v.shield = 0.0;
        }
        boosts.rest(&arms, 10.0, true, 1.0);
        rests.rest(&arms, 10.0, false, 1.0);
        assert!(boosts.energy < 50.0 && rests.energy > boosts.energy);
        // A shield does not come back on an empty reserve.
        let mut dry = Vitals {
            shield: 0.0,
            energy: 0.0,
            ..Vitals::full(&arms)
        };
        let least = Loadout {
            charge: 0.0,
            ..arms
        };
        dry.rest(&least, 10.0, false, 1.0);
        assert_eq!(dry.shield, 0.0);
    }

    #[test]
    fn a_hull_is_cheap_and_a_warship_is_not() {
        let (raw, asks) = price(ship([4, 2, 9], &[]).into_iter().map(|(_, v)| v));
        assert!(raw > 500 && asks.is_empty());
        let (_, few) = price(fighter().into_iter().map(|(_, v)| v));
        let (_, many) = price(cruiser().into_iter().map(|(_, v)| v));
        let sum = |asks: &[Ask]| asks.iter().map(|a| a.count).sum::<u64>();
        assert!(sum(&few) >= 10 && sum(&many) > 4 * sum(&few));
    }
}
