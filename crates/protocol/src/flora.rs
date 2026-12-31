//! What grows on the worlds beyond the solar system: which kind of life covers each, and where on
//! it. The same for the server, the game and the bots, from the world's seed; nothing of it is
//! stored or sent. (What the plants look like is the client's, `flora/`.)
//!
//! No plant has been seen anywhere but on the Earth: all this is made up. The worlds are real
//! where the catalogues know them ([`KNOWN`] gives nine of these a life of their own, one of each
//! kind), and the solar system is left as it is: no life there but what is known.

use crate::PlanetKind;
use crate::orbit::V3;
use crate::procgen::Rng;
use crate::terrain::{Terrain, noise};

/// The kind of life a world is covered with. Each world has one, and borrows from a second.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Life {
    /// Jungle: giants, lianas, palms, great flowers.
    Lush,
    /// Dry grass, trees like parasols, thickets by the water.
    Savanna,
    /// Leaves nearly black, to drink a red star's light.
    Dark,
    /// Forests of mushrooms.
    Fungal,
    /// Leaves that give light.
    Glow,
    /// Spines, barrels and columns that keep their water.
    Thorn,
    /// Plants that grow glass.
    Crystal,
    /// Feathers of ice, blue ferns.
    Frost,
    /// Black stems by the lava, their veins on fire.
    Ember,
}

pub const LIVES: [Life; 9] = [
    Life::Lush,
    Life::Savanna,
    Life::Dark,
    Life::Fungal,
    Life::Glow,
    Life::Thorn,
    Life::Crystal,
    Life::Frost,
    Life::Ember,
];

/// Real worlds, one for each kind of life.
pub const KNOWN: [(&str, Life); 9] = [
    ("Teegarden's Star b", Life::Lush),
    ("Ross 128 b", Life::Savanna),
    ("Proxima b", Life::Dark),
    ("Teegarden's Star c", Life::Fungal),
    ("GJ 273 b", Life::Glow),
    ("Barnard e", Life::Thorn),
    ("Barnard c", Life::Crystal),
    // (Not confirmed yet, and its beacon says so.)
    ("Proxima c (candidate)", Life::Frost),
    ("Proxima d", Life::Ember),
];

impl Life {
    pub fn name(self, french: bool) -> &'static str {
        match (self, french) {
            (Life::Lush, false) => "Jungle",
            (Life::Lush, true) => "Jungle luxuriante",
            (Life::Savanna, false) => "Savanna",
            (Life::Savanna, true) => "Savane",
            (Life::Dark, false) => "Black forest",
            (Life::Dark, true) => "Forêt noire",
            (Life::Fungal, false) => "Mushroom forest",
            (Life::Fungal, true) => "Forêt de champignons",
            (Life::Glow, false) => "Glowing forest",
            (Life::Glow, true) => "Forêt lumineuse",
            (Life::Thorn, false) => "Spines and barrels",
            (Life::Thorn, true) => "Désert d'épineux",
            (Life::Crystal, false) => "Glass gardens",
            (Life::Crystal, true) => "Jardins de verre",
            (Life::Frost, false) => "Ice ferns",
            (Life::Frost, true) => "Fougères de givre",
            (Life::Ember, false) => "Ember stems",
            (Life::Ember, true) => "Tiges de braise",
        }
    }

    /// How much of its ground is grown over, and how thickly, against a jungle's.
    pub fn thickness(self) -> f32 {
        match self {
            Life::Lush => 1.0,
            Life::Glow => 0.85,
            Life::Dark | Life::Fungal => 0.75,
            Life::Savanna => 0.55,
            Life::Frost | Life::Crystal => 0.45,
            Life::Thorn | Life::Ember => 0.35,
        }
    }
}

/// The life of a world, by its name and its ground; none in the solar system (`sol`), on a gas
/// giant, or on an asteroid.
pub fn life_of(sol: bool, name: &str, terrain: &Terrain) -> Option<Life> {
    if sol || terrain.small || !terrain.landable() {
        return None;
    }
    if let Some((_, life)) = KNOWN.iter().find(|(known, _)| {
        known.trim_end_matches(" (candidate)") == name.trim_end_matches(" (candidate)")
    }) {
        return Some(*life);
    }
    let mut rng = Rng::new(seed_of(terrain) ^ 0x11FE);
    // (More than once in the list: more often.)
    let some: &[Life] = match terrain.kind {
        PlanetKind::Viable => &[
            Life::Lush,
            Life::Lush,
            Life::Savanna,
            Life::Savanna,
            Life::Glow,
            Life::Dark,
            Life::Fungal,
        ],
        PlanetKind::Rocky => &[
            Life::Thorn,
            Life::Thorn,
            Life::Crystal,
            Life::Fungal,
            Life::Dark,
            Life::Glow,
        ],
        PlanetKind::Ice => &[Life::Frost, Life::Frost, Life::Frost, Life::Crystal],
        PlanetKind::Molten => &[Life::Ember, Life::Ember, Life::Ember, Life::Crystal],
        PlanetKind::GasGiant => return None,
    };
    Some(*rng.pick(some))
}

/// A world's own seed for what lives on it. (Moons of two systems may share their ground's.)
pub fn seed_of(terrain: &Terrain) -> u64 {
    terrain.seed ^ terrain.radius.to_bits().rotate_left(17)
}

/// What a place is like for what grows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Climate {
    /// How thickly things grow there, 0 (bare) to 1.
    pub lush: f32,
    /// Which of the world's families is at home there: goes from 0 to 1 over some hundreds of
    /// metres, so that a walk goes from one wood to another.
    pub grove: f32,
    /// A second one, over a few tens of metres: thickets and clearings.
    pub patch: f32,
}

/// The climate of a place (a direction from the world's centre) whose rock is `elevation` high
/// and slopes so (`slope`: 1 on the flat, less on a slope).
pub fn climate(terrain: &Terrain, life: Life, dir: V3, elevation: f64, slope: f64) -> Climate {
    let s = seed_of(terrain) ^ 0xC11_7A7E;
    let at = |wave: f64| dir.map(|c| c * terrain.radius / wave);
    let n = |k: u64, wave: f64| noise(s.wrapping_add(k), at(wave)) as f32;
    // Wide regions, woods within them, thickets within those.
    let region = n(1, 9_000.0);
    let wood = n(2, 700.0);
    let patch = (n(3, 75.0) * 1.2 + 0.5).clamp(0.0, 1.0);
    let base = 0.35 + 0.5 * life.thickness();
    let mut lush = base + region * 0.55 + wood * 0.75;
    let ramp = |x: f64, low: f64, high: f64| ((x - low) / (high - low)).clamp(0.0, 1.0) as f32;
    // Not on cliffs, nor on the peaks.
    lush *= ramp(slope, 0.72, 0.9);
    lush *= 1.0 - ramp(elevation / terrain.relief, 0.4, 0.62);
    if terrain.ocean {
        lush *= ramp(elevation, 1.0, 9.0);
        // The poles are white.
        lush *= 1.0 - ramp(dir[1].abs(), 0.72, 0.86);
    }
    if terrain.kind == PlanetKind::Molten {
        // Off the lava.
        lush *= ramp(elevation / terrain.relief, -0.3, -0.2);
    }
    Climate {
        lush: lush.clamp(0.0, 1.0),
        grove: (n(4, 420.0) * 0.9 + 0.5).clamp(0.0, 0.999),
        patch,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nav::Nav;

    /// The worlds the player is told to go to are there, one can land on each, and each has the
    /// life it is said to have.
    #[test]
    fn known_worlds_are_there_and_alive() {
        let nav = Nav::new();
        for (name, life) in KNOWN {
            let id = nav
                .beacons
                .iter()
                .position(|b| b.en == name)
                .unwrap_or_else(|| panic!("no beacon {name}")) as u32;
            let (system, _, terrain) = nav.body(id).expect("a body");
            assert_ne!(system, crate::nav::SOL);
            assert!(terrain.landable(), "{name}");
            assert_eq!(terrain.life, Some(life), "{name}");
        }
        for life in LIVES {
            assert!(KNOWN.iter().any(|(_, l)| *l == life), "{life:?}");
        }
    }

    #[test]
    fn nothing_grows_in_the_solar_system() {
        let nav = Nav::new();
        for id in 0..nav.beacons.len() as u32 {
            if let Some((crate::nav::SOL, _, terrain)) = nav.body(id) {
                assert_eq!(terrain.life, None, "{}", nav.beacons[id as usize].en);
            }
        }
    }

    /// A jungle is thick in many places, and has clearings; nothing grows under the sea.
    #[test]
    fn climates_vary_from_place_to_place() {
        let nav = Nav::new();
        let id = (nav.beacons.iter())
            .position(|b| b.en == KNOWN[0].0)
            .unwrap() as u32;
        let (_, _, terrain) = nav.body(id).unwrap();
        let (mut thick, mut bare, mut land) = (0, 0, 0);
        for k in 0..4_000 {
            let y = (k as f64 / 4_000.0 - 0.5) * 1.3;
            let a = k as f64 * 2.399_963;
            let r = (1.0 - y * y).sqrt();
            let dir = [r * a.cos(), y, r * a.sin()];
            let high = terrain.elevation(dir);
            let c = climate(&terrain, Life::Lush, dir, high, 1.0);
            if high < 0.0 {
                assert_eq!(c.lush, 0.0);
                continue;
            }
            land += 1;
            thick += i32::from(c.lush > 0.65);
            bare += i32::from(c.lush < 0.2);
        }
        assert!(land > 300 && thick * 3 > land, "{thick} of {land}");
        assert!(bare > 0);
    }
}
