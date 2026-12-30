//! What a people gone long before anyone came has left on the worlds beyond the solar system: great
//! constructions, half fallen, a few kilometres from one another. Where they are and which they
//! are: the same for the server, the game and the bots, from the world's seed; nothing of it is
//! stored or sent, and the ground is left as it is under them. (The stones themselves are the
//! client's, `ruins.rs`.)
//!
//! The ground is cut into regions about two kilometres wide; many have one. It stands on the
//! flattest place found near where the seed says, clear of the seas, the caves and the city.

use crate::nav::Frame;
use crate::orbit::V3;
use crate::procgen::Rng;
use crate::terrain::{BLOCK, Terrain, face_direction};

/// Regions are this power of two of the columns a side.
const SPAN: u32 = 12;
/// Out of a hundred regions, so many have a ruin.
const OFTEN: u64 = 48;
/// How far from its region's edges it keeps, metres.
const MARGIN: f64 = 200.0;
/// The flattest place is looked for this far round, metres.
const ABOUT: f64 = 70.0;
/// Nothing of a ruin is farther from its middle, metres.
pub const REACH: f64 = 46.0;
/// More uneven than this over its ground, none is built, metres.
const STEEP: f64 = 9.0;

/// What was built.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Work {
    /// Standing stones in rings, a slab in the middle.
    Circle,
    /// Steps up to a shrine, a chamber under it.
    Pyramid,
    /// A ring standing on its edge, as a gate.
    Gate,
    /// Arches one after another, that carried water.
    Arches,
    /// A round hall under a broken dome.
    Dome,
    /// A head of stone, sunk to its chin.
    Colossus,
    /// A tower that turns as it rises.
    Spire,
}

pub const WORKS: [Work; 7] = [
    Work::Circle,
    Work::Pyramid,
    Work::Gate,
    Work::Arches,
    Work::Dome,
    Work::Colossus,
    Work::Spire,
];

impl Work {
    pub fn name(self, french: bool) -> &'static str {
        match (self, french) {
            (Work::Circle, false) => "Circle of the hours",
            (Work::Circle, true) => "Cercle des heures",
            (Work::Pyramid, false) => "Stepped shrine",
            (Work::Pyramid, true) => "Sanctuaire à degrés",
            (Work::Gate, false) => "Silent gate",
            (Work::Gate, true) => "Porte muette",
            (Work::Arches, false) => "Dry arches",
            (Work::Arches, true) => "Arches sèches",
            (Work::Dome, false) => "Broken dome",
            (Work::Dome, true) => "Dôme brisé",
            (Work::Colossus, false) => "Buried colossus",
            (Work::Colossus, true) => "Colosse enseveli",
            (Work::Spire, false) => "Turning tower",
            (Work::Spire, true) => "Tour tournante",
        }
    }
}

/// A ruin of a world.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ruin {
    /// The frame of the ground at its middle.
    pub frame: Frame,
    /// Its middle, from the body's centre (a unit vector, in the body's own frame).
    pub dir: V3,
    pub work: Work,
    pub seed: u64,
}

/// Whether a world has some: where something lives, something once built.
pub fn has_ruins(terrain: &Terrain) -> bool {
    terrain.life.is_some()
}

fn direction(face: u8, cell: [u32; 2], n: u32) -> V3 {
    let across = |k: u32| (f64::from(k) + 0.5) / f64::from(n) * 2.0 - 1.0;
    face_direction(face, across(cell[0]), across(cell[1]))
}

fn apart(terrain: &Terrain, a: V3, b: V3) -> f64 {
    let off = [0, 1, 2].map(|k| a[k] - b[k]);
    crate::orbit::length(off) * terrain.radius
}

/// The ruin of a region of a face, if it has one, and it may be nearer `of` than so many metres:
/// where it stands exactly is worked out only then.
fn ruin_in(terrain: &Terrain, body: u32, face: u8, a: i64, b: i64, of: (V3, f64)) -> Option<Ruin> {
    let n = Terrain::columns(terrain.deepest());
    let regions = i64::from(n >> SPAN);
    if a < 0 || b < 0 || a >= regions || b >= regions {
        return None;
    }
    let mut rng = Rng::new(
        crate::flora::seed_of(terrain)
            ^ 0x01D_570E5
            ^ ((a as u64) << 32 | b as u64).wrapping_mul(0x9FB2_1C65_1E98_DF25)
            ^ u64::from(face).wrapping_mul(0xC2B2_AE3D_27D4_EB4F),
    );
    if rng.next_u64() % 100 >= OFTEN {
        return None;
    }
    let wide = 1u32 << SPAN;
    let keep = (MARGIN / BLOCK) as u32;
    let mut spot =
        |k: i64| ((k as u32) << SPAN) + keep + (rng.next_u64() % u64::from(wide - 2 * keep)) as u32;
    let rough = [spot(a), spot(b)];
    let work = *rng.pick(&WORKS);
    let seed = rng.next_u64();
    let there = direction(face, rough, n);
    if apart(terrain, there, of.0) > of.1 + ABOUT * 1.5 {
        return None;
    }
    if crate::town::away(terrain, there).is_some_and(|far| far < 1_200.0)
        || crate::caves::near_a_cave(terrain, there, REACH + ABOUT)
    {
        return None;
    }
    // The flattest of a few places round there.
    let height = |cell: [i64; 2]| {
        let at = cell.map(|c| c.clamp(0, i64::from(n) - 1));
        terrain.elevation(direction(face, at.map(|c| c as u32), n))
    };
    let mut best: Option<(f64, [i64; 2])> = None;
    for k in 0..14 {
        let (angle, r) = (
            f64::from(k) * 2.399_963,
            ABOUT * (f64::from(k) / 14.0).sqrt() / BLOCK,
        );
        let cell = [
            i64::from(rough[0]) + (r * angle.cos()) as i64,
            i64::from(rough[1]) + (r * angle.sin()) as i64,
        ];
        let here = height(cell);
        if terrain.ocean && here < 6.0 {
            continue;
        }
        let uneven = (0..12)
            .map(|i| {
                let a = f64::from(i) * std::f64::consts::TAU / 12.0;
                let r = if i % 2 == 0 { 26.0 } else { 12.0 } / BLOCK;
                let off = [(r * a.cos()) as i64, (r * a.sin()) as i64];
                (height([cell[0] + off[0], cell[1] + off[1]]) - here).abs()
            })
            .fold(0.0, f64::max);
        if best.is_none_or(|(least, _)| uneven < least) {
            best = Some((uneven, cell));
        }
    }
    let (uneven, cell) = best?;
    if uneven > STEEP {
        return None;
    }
    let cell = cell.map(|c| c as u32);
    Some(Ruin {
        frame: Frame::Ground { body, face, cell },
        dir: direction(face, cell, n),
        work,
        seed,
    })
}

/// The ruins within `reach` metres of a direction (`reach` at most a region's width, two
/// kilometres).
pub fn ruins_near(terrain: &Terrain, body: u32, dir: V3, reach: f64) -> Vec<Ruin> {
    if !has_ruins(terrain) {
        return Vec::new();
    }
    let (face, [i, j]) = terrain.cell_of(dir);
    let (a, b) = (i64::from(i >> SPAN), i64::from(j >> SPAN));
    (-1..=1)
        .flat_map(|da| (-1..=1).map(move |db| (a + da, b + db)))
        .filter_map(|(a, b)| ruin_in(terrain, body, face, a, b, (dir, reach)))
        .filter(|ruin| apart(terrain, dir, ruin.dir) < reach)
        .collect()
}

/// Whether a place (a direction from the body's centre) is within `room` metres of a ruin's stones.
pub fn near_a_ruin(terrain: &Terrain, dir: V3, room: f64) -> bool {
    !ruins_near(terrain, 0, dir, room + REACH).is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nav::Nav;

    #[test]
    fn worlds_with_life_have_ruins_of_every_kind_on_level_ground() {
        let nav = Nav::new();
        let mut seen = std::collections::HashSet::new();
        for (name, _) in crate::flora::KNOWN {
            let id = nav.beacons.iter().position(|b| b.en == name).unwrap() as u32;
            let (_, _, terrain) = nav.body(id).unwrap();
            let mut here = 0;
            for k in 0..60 {
                let y = (f64::from(k) / 60.0 - 0.5) * 1.2;
                let a = f64::from(k) * 2.399_963;
                let r = (1.0 - y * y).sqrt();
                let dir = [r * a.cos(), y, r * a.sin()];
                for ruin in ruins_near(&terrain, id, dir, 2_000.0) {
                    here += 1;
                    seen.insert(ruin.work);
                    assert!(near_a_ruin(&terrain, ruin.dir, 1.0));
                    assert!(!terrain.ocean || terrain.elevation(ruin.dir) > 0.0);
                    // The same from elsewhere.
                    let again = ruins_near(&terrain, id, ruin.dir, 50.0);
                    assert!(again.contains(&ruin));
                }
            }
            assert!(here > 8, "{name}: {here}");
        }
        assert_eq!(seen.len(), WORKS.len());
    }

    #[test]
    fn none_in_the_solar_system() {
        let nav = Nav::new();
        let mars = nav.beacons.iter().position(|b| b.en == "Mars").unwrap() as u32;
        let (_, _, terrain) = nav.body(mars).unwrap();
        assert!(ruins_near(&terrain, mars, [0.6, 0.0, 0.8], 2_000.0).is_empty());
    }
}
