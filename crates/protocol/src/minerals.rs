//! What the worlds are made of, as far as digging goes: the minerals, where each is found and how
//! deep. Where a world was measured, its list follows the measures (`WORLDS` says which); the
//! others follow from what kind of world they are. How deep each lies, how rich the veins are and
//! what is within reach at all are the game's: the deeper, the rarer.

use serde::{Deserialize, Serialize};

use crate::PlanetKind;
use crate::market::Good;
use crate::nav::{Body, Nav, SOL};
use crate::procgen::Rng;
use crate::terrain::Terrain;

/// What a vein is made of.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Mineral {
    Iron,
    Copper,
    Titanium,
    Cobalt,
    Gold,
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
}

pub const MINERALS: [Mineral; 20] = [
    Mineral::Iron,
    Mineral::Copper,
    Mineral::Titanium,
    Mineral::Cobalt,
    Mineral::Gold,
    Mineral::Ice,
    Mineral::Salt,
    Mineral::Sulfur,
    Mineral::Gypsum,
    Mineral::Graphite,
    Mineral::Tholin,
    Mineral::Phosphate,
    Mineral::Galena,
    Mineral::Nickel,
    Mineral::Opal,
    Mineral::Peridot,
    Mineral::Thorium,
    Mineral::Platinum,
    Mineral::Iridium,
    Mineral::Diamond,
];

/// How a mineral takes the light.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    /// Linear RGB, and a second hue it turns to in places.
    pub color: [f32; 3],
    pub second: [f32; 3],
    /// 0 for stone, 1 for bare metal.
    pub metal: f32,
    /// 0 for a mirror, 1 for chalk.
    pub rough: f32,
    /// How much light it gives of its own.
    pub glow: f32,
}

impl Mineral {
    pub fn index(self) -> usize {
        self as usize
    }

    pub fn name(self, french: bool) -> &'static str {
        let (en, fr) = match self {
            Mineral::Iron => ("Iron", "Fer"),
            Mineral::Copper => ("Copper", "Cuivre"),
            Mineral::Titanium => ("Titanium", "Titane"),
            Mineral::Cobalt => ("Cobalt", "Cobalt"),
            Mineral::Gold => ("Gold", "Or"),
            Mineral::Ice => ("Ice", "Glace"),
            Mineral::Salt => ("Salts", "Sels"),
            Mineral::Sulfur => ("Sulfur", "Soufre"),
            Mineral::Gypsum => ("Gypsum", "Gypse"),
            Mineral::Graphite => ("Graphite", "Graphite"),
            Mineral::Tholin => ("Frozen hydrocarbons", "Hydrocarbures gelés"),
            Mineral::Phosphate => ("Phosphates", "Phosphates"),
            Mineral::Galena => ("Lead and bismuth", "Plomb et bismuth"),
            Mineral::Nickel => ("Iron-nickel", "Fer-nickel"),
            Mineral::Opal => ("Opal", "Opale"),
            Mineral::Peridot => ("Peridot", "Péridot"),
            Mineral::Thorium => ("Thorium", "Thorium"),
            Mineral::Platinum => ("Platinum", "Platine"),
            Mineral::Iridium => ("Iridium", "Iridium"),
            Mineral::Diamond => ("Diamond", "Diamant"),
        };
        if french { fr } else { en }
    }

    /// What it is sold as.
    pub fn good(self) -> Good {
        match self {
            Mineral::Iron => Good::Iron,
            Mineral::Copper => Good::Copper,
            Mineral::Titanium => Good::Titanium,
            Mineral::Cobalt => Good::Cobalt,
            Mineral::Gold => Good::Gold,
            Mineral::Ice => Good::Ice,
            Mineral::Salt => Good::Salt,
            Mineral::Sulfur => Good::Sulfur,
            Mineral::Gypsum => Good::Gypsum,
            Mineral::Graphite => Good::Graphite,
            Mineral::Tholin => Good::Tholin,
            Mineral::Phosphate => Good::Phosphate,
            Mineral::Galena => Good::Galena,
            Mineral::Nickel => Good::Nickel,
            Mineral::Opal => Good::Opal,
            Mineral::Peridot => Good::Peridot,
            Mineral::Thorium => Good::Thorium,
            Mineral::Platinum => Good::Platinum,
            Mineral::Iridium => Good::Iridium,
            Mineral::Diamond => Good::Diamond,
        }
    }

    pub fn look(self) -> Look {
        let look = |color, second, metal, rough, glow| Look {
            color,
            second,
            metal,
            rough,
            glow,
        };
        match self {
            Mineral::Iron => look([0.36, 0.07, 0.03], [0.3, 0.29, 0.3], 0.45, 0.42, 0.0),
            Mineral::Copper => look([0.72, 0.25, 0.1], [0.04, 0.42, 0.3], 0.7, 0.34, 0.0),
            Mineral::Titanium => look([0.5, 0.55, 0.62], [0.28, 0.3, 0.42], 0.85, 0.3, 0.0),
            Mineral::Cobalt => look([0.03, 0.08, 0.62], [0.2, 0.05, 0.5], 0.35, 0.28, 0.05),
            Mineral::Gold => look([0.95, 0.58, 0.12], [1.0, 0.72, 0.3], 1.0, 0.22, 0.03),
            Mineral::Ice => look([0.42, 0.68, 0.88], [0.8, 0.92, 1.0], 0.0, 0.08, 0.05),
            Mineral::Salt => look([0.86, 0.84, 0.78], [0.85, 0.62, 0.3], 0.0, 0.4, 0.0),
            Mineral::Sulfur => look([0.86, 0.72, 0.04], [0.8, 0.36, 0.03], 0.0, 0.55, 0.04),
            Mineral::Gypsum => look([0.82, 0.8, 0.76], [0.9, 0.74, 0.62], 0.0, 0.25, 0.02),
            Mineral::Graphite => look([0.03, 0.03, 0.035], [0.12, 0.12, 0.14], 0.6, 0.3, 0.0),
            Mineral::Tholin => look([0.5, 0.17, 0.03], [0.22, 0.07, 0.03], 0.0, 0.3, 0.0),
            Mineral::Phosphate => look([0.16, 0.62, 0.42], [0.72, 0.68, 0.3], 0.0, 0.32, 0.06),
            Mineral::Galena => look([0.34, 0.36, 0.42], [0.55, 0.42, 0.6], 0.95, 0.16, 0.0),
            Mineral::Nickel => look([0.6, 0.57, 0.52], [0.42, 0.41, 0.42], 1.0, 0.24, 0.0),
            Mineral::Opal => look([0.5, 0.78, 0.86], [0.95, 0.45, 0.62], 0.0, 0.1, 0.22),
            Mineral::Peridot => look([0.3, 0.72, 0.08], [0.6, 0.85, 0.2], 0.0, 0.08, 0.16),
            Mineral::Thorium => look([0.1, 0.12, 0.09], [0.3, 0.95, 0.25], 0.2, 0.4, 0.35),
            Mineral::Platinum => look([0.8, 0.8, 0.78], [0.62, 0.68, 0.76], 1.0, 0.12, 0.0),
            Mineral::Iridium => look([0.7, 0.74, 0.85], [0.75, 0.5, 0.85], 1.0, 0.08, 0.08),
            Mineral::Diamond => look([0.8, 0.92, 1.0], [0.6, 0.75, 1.0], 0.0, 0.02, 0.3),
        }
    }
}

/// What is dug on a world, by how deep: near the ground, further down, and at the bottom. The
/// first of each is the commonest.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Makeup {
    pub near: &'static [Mineral],
    pub middle: &'static [Mineral],
    pub deep: &'static [Mineral],
}

use Mineral::*;

/// The worlds that were measured (from orbit, on the spot or by telescope).
const WORLDS: &[(&str, Makeup)] = &[
    // Graphite darkens it, sulfur is plentiful (MESSENGER). Its diamond is by the core, if
    // anywhere: here, shocks brought some up.
    (
        "Mercury",
        Makeup {
            near: &[Graphite, Sulfur],
            middle: &[Sulfur, Titanium, Graphite],
            deep: &[Diamond, Iron],
        },
    ),
    // Lead and bismuth sulfides are the likeliest frost of its heights; its basalts hold thorium
    // (Venera, Vega).
    (
        "Venus",
        Makeup {
            near: &[Galena, Iron],
            middle: &[Galena, Copper, Titanium],
            deep: &[Thorium, Gold],
        },
    ),
    // Haematite, calcium sulfates and opal (Curiosity).
    (
        "Mars",
        Makeup {
            near: &[Iron, Gypsum],
            middle: &[Gypsum, Opal, Iron],
            deep: &[Opal, Peridot, Gold],
        },
    ),
    (
        "Io",
        Makeup {
            near: &[Sulfur],
            middle: &[Sulfur, Iron],
            deep: &[Peridot, Platinum],
        },
    ),
    // Sodium chloride in its chaos regions (Hubble).
    (
        "Europa",
        Makeup {
            near: &[Ice, Salt],
            middle: &[Salt, Ice],
            deep: &[Phosphate, Opal],
        },
    ),
    // Salts, phosphates and silica come out with its plumes (Cassini).
    (
        "Enceladus",
        Makeup {
            near: &[Ice, Salt],
            middle: &[Phosphate, Salt, Ice],
            deep: &[Opal, Phosphate],
        },
    ),
    (
        "Titan",
        Makeup {
            near: &[Tholin, Ice],
            middle: &[Tholin, Ice],
            deep: &[Phosphate, Opal],
        },
    ),
    (
        "Pluto",
        Makeup {
            near: &[Ice, Tholin],
            middle: &[Tholin, Salt],
            deep: &[Peridot, Diamond],
        },
    ),
    (
        "Triton",
        Makeup {
            near: &[Ice, Tholin],
            middle: &[Tholin, Salt],
            deep: &[Opal, Diamond],
        },
    ),
    // Sodium carbonate and salts come up in Occator's bright spots, from brine (Dawn).
    (
        "Ceres",
        Makeup {
            near: &[Salt, Ice, Graphite],
            middle: &[Salt, Phosphate, Ice],
            deep: &[Opal, Peridot],
        },
    ),
    // Basalt over a mantle of olivine: the howardites, eucrites and diogenites are bits of it.
    (
        "Vesta",
        Makeup {
            near: &[Iron, Titanium],
            middle: &[Peridot, Nickel, Titanium],
            deep: &[Peridot, Diamond],
        },
    ),
    // Rich in metal, maybe a core laid bare: iron, nickel, and what goes with them.
    (
        "Psyche",
        Makeup {
            near: &[Nickel, Iron],
            middle: &[Cobalt, Nickel, Gold],
            deep: &[Iridium, Platinum, Gold],
        },
    ),
    // An ordinary chondrite: olivine, pyroxene, metal, iron sulfide (NEAR Shoemaker).
    (
        "Eros",
        Makeup {
            near: &[Nickel, Peridot],
            middle: &[Peridot, Cobalt, Sulfur],
            deep: &[Platinum, Gold, Iridium],
        },
    ),
    // Water ice under a crust of dark organics, phosphorus and sulfur (Giotto, Vega; and Rosetta
    // at another).
    (
        "Halley's Comet",
        Makeup {
            near: &[Ice, Tholin],
            middle: &[Ice, Phosphate, Sulfur],
            deep: &[Diamond, Opal],
        },
    ),
    (
        "Comet Schwassmann-Wachmann",
        Makeup {
            near: &[Ice, Tholin],
            middle: &[Tholin, Ice, Salt],
            deep: &[Phosphate, Diamond],
        },
    ),
];

const ROCKY: [Makeup; 3] = [
    Makeup {
        near: &[Iron, Copper],
        middle: &[Titanium, Cobalt, Copper],
        deep: &[Gold, Thorium],
    },
    Makeup {
        near: &[Copper, Gypsum],
        middle: &[Cobalt, Nickel, Iron],
        deep: &[Platinum, Peridot],
    },
    Makeup {
        near: &[Iron, Sulfur],
        middle: &[Nickel, Titanium, Galena],
        deep: &[Gold, Diamond],
    },
];
const MOLTEN: Makeup = Makeup {
    near: &[Sulfur, Iron],
    middle: &[Nickel, Titanium, Galena],
    deep: &[Iridium, Platinum, Diamond],
};
const VIABLE: Makeup = Makeup {
    near: &[Iron, Copper, Gypsum],
    middle: &[Cobalt, Titanium, Salt],
    deep: &[Gold, Opal, Thorium],
};
const ICY: [Makeup; 2] = [
    Makeup {
        near: &[Ice, Salt],
        middle: &[Salt, Phosphate, Ice],
        deep: &[Opal, Peridot],
    },
    Makeup {
        near: &[Ice, Tholin],
        middle: &[Tholin, Salt],
        deep: &[Phosphate, Diamond],
    },
];

/// What is dug on the world of a beacon; none where nobody digs: no solid ground, or one that is
/// not to be touched ([`protected`]).
pub fn makeup(nav: &Nav, world: u32) -> Option<Makeup> {
    let (system, body, terrain) = nav.body(world)?;
    if !terrain.landable() || protected(nav, world) {
        return None;
    }
    let beacon = nav.beacon(world)?;
    if system == SOL
        && let Some((_, known)) = WORLDS.iter().find(|(name, _)| *name == beacon.en)
    {
        return Some(*known);
    }
    let icy = matches!(body, Body::Moon(_)) && terrain.tint.iter().sum::<f32>() > 1.35;
    Some(of_kind(&terrain, icy))
}

fn of_kind(terrain: &Terrain, icy: bool) -> Makeup {
    let pick = Rng::new(terrain.seed ^ 0x04D1_4E8A).next_u64() as usize;
    match terrain.kind {
        PlanetKind::Ice => ICY[pick % ICY.len()],
        _ if icy => ICY[pick % ICY.len()],
        PlanetKind::Molten => MOLTEN,
        PlanetKind::Viable => VIABLE,
        _ => ROCKY[pick % ROCKY.len()],
    }
}

/// Whether a world's ground is nobody's to take away: the Earth's and the Moon's. One builds
/// there as anywhere else.
pub fn protected(nav: &Nav, world: u32) -> bool {
    nav.beacon(world)
        .is_some_and(|b| b.system == SOL && matches!(b.en, "Earth" | "Moon" | "The Moon"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_is_found_somewhere_and_the_earth_and_moon_are_left_alone() {
        let nav = Nav::new();
        let named = |name: &str| {
            nav.beacons
                .iter()
                .position(|b| b.system == SOL && b.en == name && b.anchor.body().is_some())
                .unwrap_or_else(|| panic!("no {name}")) as u32
        };
        for (name, known) in WORLDS {
            assert_eq!(makeup(&nav, named(name)), Some(*known), "{name}");
        }
        let kept: Vec<u32> = (0..nav.beacons.len() as u32)
            .filter(|b| nav.body(*b).is_some() && protected(&nav, *b))
            .collect();
        assert_eq!(kept.len(), 2, "the Earth and the Moon");
        assert!(kept.iter().all(|b| makeup(&nav, *b).is_none()));
        let mut found = std::collections::BTreeSet::new();
        for makeup in WORLDS
            .iter()
            .map(|w| &w.1)
            .chain(&ROCKY)
            .chain(&ICY)
            .chain([&MOLTEN, &VIABLE])
        {
            for part in [makeup.near, makeup.middle, makeup.deep] {
                assert!(!part.is_empty());
                found.extend(part.iter().copied());
            }
        }
        for mineral in MINERALS {
            assert!(found.contains(&mineral), "{mineral:?} is nowhere");
            assert_eq!(MINERALS[mineral.index()], mineral);
        }
    }

    #[test]
    fn what_is_deeper_is_worth_more() {
        let worth =
            |all: &[Mineral]| all.iter().map(|m| m.good().worth()).sum::<f64>() / all.len() as f64;
        for makeup in WORLDS
            .iter()
            .map(|w| &w.1)
            .chain(&ROCKY)
            .chain(&ICY)
            .chain([&MOLTEN, &VIABLE])
        {
            assert!(worth(makeup.near) < worth(makeup.deep), "{makeup:?}");
        }
    }
}
