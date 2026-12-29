//! What there is to fear under the ground, and what one's suit bears of it. The deeper, the
//! hotter (or, in ice, the colder); some rock gives off rays; gas waits in pockets
//! ([`crate::dig::Rock::pocket`]); and what is dug overhead may come down. A suit gone, one is
//! brought back up, and what was dug on that descent stays down there, to be fetched.

use serde::{Deserialize, Serialize};

use crate::PlanetKind;
use crate::market::Good;
use crate::nav::Frame;
use crate::terrain::Terrain;

/// What wears a suit.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Peril {
    Heat,
    Cold,
    Rays,
    Gas,
    Rocks,
}

impl Peril {
    pub fn name(self, french: bool) -> &'static str {
        let (en, fr) = match self {
            Peril::Heat => ("Heat", "Chaleur"),
            Peril::Cold => ("Deep cold", "Grand froid"),
            Peril::Rays => ("Radiation", "Radiations"),
            Peril::Gas => ("Gas", "Gaz"),
            Peril::Rocks => ("Falling rock", "Éboulement"),
        };
        if french { fr } else { en }
    }
}

/// What someone left at the bottom.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Cache {
    pub frame: Frame,
    pub position: [f32; 3],
    pub goods: Vec<(Good, u64)>,
}

/// So many of a player's are kept: the oldest is lost.
pub const CACHES: usize = 6;
/// How near one takes one's own up again, metres.
pub const CACHE_REACH: f32 = 2.4;

/// A game in which someone may be under the ground says so every so many seconds.
pub const BREATH: f64 = 0.5;
/// Under this depth, metres, one is under the ground; above it, one's suit mends.
pub const UNDER: f64 = 1.5;
/// What a suit mends in a second: in the open, and deep down where nothing wears it.
pub const MENDS: f64 = 0.2;
pub const MENDS_BELOW: f64 = 0.02;

/// What a pocket of gas takes of it, to who is this near (metres), and rock falling.
pub const GAS: f64 = 0.3;
pub const GAS_REACH: f32 = 3.2;
pub const ROCKS: f64 = 0.24;
pub const ROCKS_REACH: f32 = 1.3;
/// Rock cracks for so many seconds before it falls: time to step back.
pub const CRACKS: f64 = 1.4;
/// Of so many strokes overhead, one brings some down.
pub const LOOSE: u64 = 9;
/// How deep it may begin, metres.
pub const LOOSE_UNDER: f64 = 4.0;

/// How deep one goes on a world before its rock is too much, and what it is there.
pub fn bearable(terrain: &Terrain, name: &str) -> (f64, Peril) {
    match (name, terrain.kind) {
        ("Mercury" | "Venus" | "Io", _) => (12.0, Peril::Heat),
        (_, PlanetKind::Molten) => (8.0, Peril::Heat),
        (_, PlanetKind::Ice) => (24.0, Peril::Cold),
        ("Europa" | "Enceladus" | "Titan" | "Triton" | "Pluto" | "Ceres", _) => (24.0, Peril::Cold),
        _ if terrain.small => (28.0, Peril::Cold),
        _ => (18.0, Peril::Heat),
    }
}

/// What the rock takes of a suit in a second, so deep.
pub fn wear(depth: f64, bearable: f64) -> f64 {
    ((depth - bearable) / 45.0).clamp(0.0, 1.0) * 0.024
}

/// What the rays of a vein of thorium take of it, this near (metres).
pub fn rays(far: f64) -> f64 {
    (1.0 - far / RAYS_REACH).clamp(0.0, 1.0) * 0.022
}

pub const RAYS_REACH: f64 = 7.0;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nav::Nav;

    #[test]
    fn a_suit_lasts_long_enough_at_the_bottom_and_for_ever_near_the_top() {
        let nav = Nav::new();
        for (id, beacon) in nav.beacons.iter().enumerate() {
            let Some((_, _, terrain)) = nav.body(id as u32) else {
                continue;
            };
            let (safe, _) = bearable(&terrain, beacon.en);
            assert!((5.0..40.0).contains(&safe), "{}", beacon.en);
            assert_eq!(wear(safe - 1.0, safe), 0.0);
            let lasts = 1.0 / wear(crate::dig::DEEPEST, safe);
            assert!((40.0..120.0).contains(&lasts), "{} {lasts}", beacon.en);
        }
    }
}
