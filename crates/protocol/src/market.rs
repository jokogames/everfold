//! Money and trade. The money is the photon: light keeps, and weighs nothing. One star in four has
//! a trading post by its beacon, and the three great systems (the Sun's, Proxima's, TRAPPIST-1's)
//! always have one, with a rock to mine near it.
//!
//! What a thing is worth depends on the star and drifts with time, the same for the client and the
//! server: buying at one star to sell at another pays. The auctions are the same everywhere: what
//! one player offers at a post, any other may take at any post.

use serde::{Deserialize, Serialize};

use crate::caves;
use crate::minerals::{MINERALS, Mineral};
use crate::nav::{Frame, Nav, PROXIMA, SOL, Site};
use crate::powers;
use crate::procgen::Rng;
use crate::rules::{self, distance};
use crate::universe::stable_system;

/// The money's name (English, French), for more than one.
pub const PHOTONS: (&str, &str) = ("photons", "photons");

/// What is traded: raw ore (what ships mine and building takes), and the caves' minerals.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Good {
    Ore,
    Iron,
    Copper,
    Titanium,
    Cobalt,
    Gold,
    // What is dug (`minerals`), after the others: saves and prices know goods by their order.
    Ice,
    Salt,
    Sulfur,
    Gypsum,
    Graphite,
    Tholin,
    Phosphate,
    Galena,
    Nickel,
    Opal,
    Peridot,
    Thorium,
    Platinum,
    Iridium,
    Diamond,
    // What ships take in the clouds between the stars (`gas`).
    Hydrogen,
    Oxygen,
    Stardust,
    Organics,
}

pub const GOODS: [Good; 25] = [
    Good::Ore,
    Good::Iron,
    Good::Copper,
    Good::Titanium,
    Good::Cobalt,
    Good::Gold,
    Good::Ice,
    Good::Salt,
    Good::Sulfur,
    Good::Gypsum,
    Good::Graphite,
    Good::Tholin,
    Good::Phosphate,
    Good::Galena,
    Good::Nickel,
    Good::Opal,
    Good::Peridot,
    Good::Thorium,
    Good::Platinum,
    Good::Iridium,
    Good::Diamond,
    Good::Hydrogen,
    Good::Oxygen,
    Good::Stardust,
    Good::Organics,
];

impl Good {
    pub fn of(ore: caves::Ore) -> Good {
        match ore {
            caves::Ore::Iron => Good::Iron,
            caves::Ore::Copper => Good::Copper,
            caves::Ore::Titanium => Good::Titanium,
            caves::Ore::Cobalt => Good::Cobalt,
            caves::Ore::Gold => Good::Gold,
        }
    }

    pub fn mineral(self) -> Option<Mineral> {
        MINERALS.into_iter().find(|m| m.good() == self)
    }

    /// Of the gas between the stars: its two names and its colour.
    fn gas(self) -> Option<(&'static str, &'static str, [f32; 3])> {
        Some(match self {
            Good::Hydrogen => ("Hydrogen", "Hydrogène", [0.95, 0.35, 0.42]),
            Good::Oxygen => ("Oxygen", "Oxygène", [0.3, 0.85, 0.8]),
            Good::Stardust => ("Stardust", "Poussière d'étoiles", [0.85, 0.7, 0.5]),
            Good::Organics => (
                "Interstellar molecules",
                "Molécules interstellaires",
                [0.62, 0.45, 0.9],
            ),
            _ => return None,
        })
    }

    pub fn name(self, french: bool) -> &'static str {
        if let Some((en, fr, _)) = self.gas() {
            return if french { fr } else { en };
        }
        match self.mineral() {
            Some(mineral) => mineral.name(french),
            None if french => "Minerai brut",
            None => "Raw ore",
        }
    }

    pub fn color(self) -> [f32; 3] {
        if let Some((_, _, color)) = self.gas() {
            return color;
        }
        self.mineral().map_or([0.55, 0.45, 0.4], |m| m.look().color)
    }

    /// What one is worth on the whole, photons.
    pub fn worth(self) -> f64 {
        match self {
            Good::Ore => 1.0,
            Good::Iron => 8.0,
            Good::Copper => 14.0,
            Good::Titanium => 24.0,
            Good::Cobalt => 38.0,
            Good::Gold => 70.0,
            Good::Ice => 5.0,
            Good::Salt => 9.0,
            Good::Sulfur => 10.0,
            Good::Gypsum => 12.0,
            Good::Graphite => 13.0,
            Good::Tholin => 18.0,
            Good::Phosphate => 34.0,
            Good::Galena => 22.0,
            Good::Nickel => 26.0,
            Good::Opal => 85.0,
            Good::Peridot => 95.0,
            Good::Thorium => 80.0,
            Good::Platinum => 130.0,
            Good::Iridium => 170.0,
            Good::Diamond => 260.0,
            Good::Hydrogen => 3.0,
            Good::Oxygen => 11.0,
            Good::Stardust => 7.0,
            Good::Organics => 32.0,
        }
    }

    /// How many of it one can hold; buying stops there.
    pub fn most(self) -> u64 {
        match self {
            Good::Ore => 5_000,
            _ => 200,
        }
    }
}

/// How much dearer one buys than one sells.
const MARGIN: f64 = 1.15;
/// Everything's price goes up and down within so long, seconds.
const TIDE: f64 = 5_400.0;

/// Whether a system has a trading post: the three great ones, and one other in four.
pub fn has_market(system: usize) -> bool {
    is_great(system)
        || Rng::new(stable_system(system) ^ 0x6d61_726b_6574)
            .next_u64()
            .is_multiple_of(4)
}

/// The three great systems, which have everything there is to do.
pub fn is_great(system: usize) -> bool {
    system == SOL || system == PROXIMA || system == powers::merry()
}

/// What a post gives for one, photons, at that time (universe clock).
pub fn price(system: usize, good: Good, t: f64) -> f64 {
    let mut rng = Rng::new(stable_system(system) << 8 ^ good as u64 ^ 0x0070_7269_6365);
    let here = rng.range64(0.7, 1.4);
    let phase = rng.range64(0.0, std::f64::consts::TAU);
    let tide = 1.0 + 0.14 * (t / TIDE * std::f64::consts::TAU + phase).sin();
    good.worth() * here * tide
}

/// What it asks for one.
pub fn asked(system: usize, good: Good, t: f64) -> f64 {
    price(system, good, t) * MARGIN
}

/// What one gets for so many, and what they cost.
pub fn sold_for(system: usize, good: Good, count: u64, t: f64) -> u64 {
    (price(system, good, t) * count as f64).floor() as u64
}

pub fn bought_for(system: usize, good: Good, count: u64, t: f64) -> u64 {
    (asked(system, good, t) * count as f64).ceil() as u64
}

/// How big a post is, metres from its middle, and from how far a ship trades with it.
pub const POST_SIZE: f32 = 190.0;
pub const POST_REACH: f32 = 900.0;
/// From how far one does on foot, at a counter.
pub const COUNTER_REACH: f32 = 3.5;

/// Where a system's trading post is, if it has one.
pub fn post(nav: &Nav, system: usize) -> Option<(Frame, [f32; 3])> {
    if system == SOL {
        // Seen on the right as one leaves the hangar.
        return Some((Frame::Station, [1_500.0, 240.0, -2_100.0]));
    }
    has_market(system).then_some(())?;
    let star = nav.star_beacon(system)?;
    // (Well aside of the star, which one faces on arriving: against it nothing is seen.)
    Some((Frame::Beacon(star), [1_900.0, 60.0, -800.0]))
}

/// The rock to mine by the trading posts of the great systems (the Sun's has the great asteroid,
/// by the station): where, and its radius.
pub fn rock(nav: &Nav, system: usize) -> Option<(Frame, [f32; 3], f32)> {
    if system == SOL || !is_great(system) {
        return None;
    }
    let star = nav.star_beacon(system)?;
    Some((Frame::Beacon(star), [-2_100.0, 220.0, -900.0], 210.0))
}

/// Whether a ship there can mine it.
pub fn may_mine(nav: &Nav, frame: Frame, at: [f32; 3]) -> bool {
    rock(nav, nav.system_of(frame)).is_some_and(|(there, rock, radius)| {
        there == frame && distance(rock, at) <= radius + rules::MINING_RANGE
    })
}

/// The counters where one trades on foot aboard the station: before the Promenade's kiosks.
pub const COUNTERS: [[f32; 3]; 4] = [
    [-15.4, 0.0, -47.5],
    [-15.4, 0.0, -28.5],
    [27.4, 0.0, -47.5],
    [27.4, 0.0, -28.5],
];
/// On Special's platform, and in Merrynight (in the city's own frame).
pub const PLATFORM_COUNTER: [f32; 3] = [-12.0, 0.0, 27.0];
pub const TOWN_COUNTER: [f32; 3] = [6.0, 0.0, 24.0];

/// The counter within reach of who stands there, if any.
pub fn counter(nav: &Nav, frame: Frame, at: [f32; 3]) -> Option<[f32; 3]> {
    let near = |c: &[f32; 3]| distance(*c, at) <= COUNTER_REACH;
    match frame {
        Frame::Station => COUNTERS.into_iter().find(near),
        Frame::Ground { body, .. } => {
            let town = crate::town::placed();
            if body != town.planet {
                return None;
            }
            let (_, _, terrain) = nav.body(body)?;
            let (there, _) = Site::new(terrain, frame).point_of(town.frame, TOWN_COUNTER)?;
            // (One stands on the ground as the city's floor is: near enough.)
            let flat = [there[0], at[1], there[2]];
            (near(&flat) && (there[1] - at[1]).abs() < 4.0).then_some(there)
        }
        frame if frame == Frame::platform() => Some(PLATFORM_COUNTER).filter(near),
        _ => None,
    }
}

/// The system whose market one can trade at from there, on foot or flying.
pub fn market_at(nav: &Nav, frame: Frame, at: [f32; 3], flying: bool) -> Option<usize> {
    let system = nav.system_of(frame);
    let here = if flying {
        post(nav, system)
            .is_some_and(|(there, post)| there == frame && distance(post, at) <= POST_REACH)
    } else {
        counter(nav, frame, at).is_some()
    };
    here.then_some(system)
}

/// So many of a good offered at the auctions, by a player, for so many photons in all.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Lot {
    pub id: u64,
    pub seller: String,
    pub good: Good,
    pub count: u64,
    pub price: u64,
}

/// Lots a player may offer at once, and the dearest one.
pub const MOST_LOTS: usize = 10;
pub const DEAREST: u64 = 1_000_000;

/// What is asked at a market.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq)]
pub enum Deal {
    /// To see it: what is offered.
    Look,
    Sell {
        good: Good,
        count: u64,
    },
    Buy {
        good: Good,
        count: u64,
    },
    /// A lot offered, for so much in all.
    Offer {
        good: Good,
        count: u64,
        price: u64,
    },
    /// One's own lot taken back.
    Withdraw {
        lot: u64,
    },
    /// Someone's lot bought.
    Take {
        lot: u64,
    },
}

/// What a player has: photons, raw ore, minerals.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
pub struct Purse {
    pub photons: u64,
    pub ore: u64,
    pub goods: Vec<(Good, u64)>,
}

impl Purse {
    pub fn has(&self, good: Good) -> u64 {
        if good == Good::Ore {
            return self.ore;
        }
        self.goods
            .iter()
            .find(|(g, _)| *g == good)
            .map_or(0, |(_, n)| *n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quarter_of_the_stars_trade_and_the_great_ones_always() {
        let nav = Nav::new();
        let all = nav.systems.len();
        let with = (0..all).filter(|s| has_market(*s)).count();
        let share = with as f64 / all as f64;
        assert!((0.17..0.35).contains(&share), "{with} of {all}");
        let far = (0..4_000).filter(|s| has_market(1_000_000 + s)).count();
        assert!((900..1_100).contains(&far), "{far}");
        for great in [SOL, PROXIMA, powers::merry()] {
            assert!(has_market(great));
            assert!(post(&nav, great).is_some());
            assert_eq!(rock(&nav, great).is_none(), great == SOL);
        }
    }

    #[test]
    fn trading_pays_only_from_one_star_to_another() {
        for good in GOODS {
            for t in [0.0, 1_234.0, 98_765.0] {
                for count in [1, 7, 200] {
                    assert!(bought_for(3, good, count, t) > sold_for(3, good, count, t));
                }
            }
            let prices: Vec<f64> = (0..60).map(|s| price(s, good, 0.0)).collect();
            let low = prices.iter().copied().fold(f64::MAX, f64::min);
            let high = prices.iter().copied().fold(0.0, f64::max);
            assert!(high > low * MARGIN * 1.2, "{good:?}: {low} {high}");
        }
    }

    #[test]
    fn one_trades_at_a_post_or_a_counter() {
        let nav = Nav::new();
        for system in [SOL, PROXIMA, powers::merry()] {
            let (frame, at) = post(&nav, system).unwrap();
            let near = [at[0], at[1], at[2] + 400.0];
            assert_eq!(market_at(&nav, frame, near, true), Some(system));
            assert_eq!(market_at(&nav, frame, near, false), None);
            let far = [at[0], at[1], at[2] + 2_000.0];
            assert_eq!(market_at(&nav, frame, far, true), None);
        }
        let deck = crate::deck::deck();
        for at in COUNTERS {
            assert!(deck.walkable(at[0], at[2], 0.3), "{at:?}");
            assert_eq!(deck.room_at(at[0], at[2]).unwrap().en, "Promenade");
            assert_eq!(market_at(&nav, Frame::Station, at, false), Some(SOL));
        }
        let town = crate::town::placed().frame;
        assert_eq!(
            market_at(&nav, town, TOWN_COUNTER, false),
            Some(powers::merry())
        );
        assert_eq!(market_at(&nav, town, [40.0, 0.0, 24.0], false), None);
        let platform = Frame::platform();
        assert_eq!(
            market_at(&nav, platform, PLATFORM_COUNTER, false),
            Some(powers::merry())
        );
        assert!(crate::platform::is_over(PLATFORM_COUNTER));
    }
}
