//! The gas one flies into: round the place where ships arrive in a named nebula
//! ([`crate::nebulae`]), it is gathered in banks kilometres thick, with globules darker and
//! denser than the rest, where stars will be born. A ship takes it in by its scoop, faster where it
//! is thicker; what it is follows from what the nebula truly is made of.
//!
//! How thick the gas is at a point is a sum both sides work out: the server to count what is taken,
//! the game's shader (`gas.wgsl`) to draw it. Keep the two alike.

use crate::market::Good;
use crate::nav::{Anchor, Frame, Nav};
use crate::nebulae::{Glow, Nebula, nebulae};
use crate::procgen::Rng;

/// The banks lie within this of where ships arrive, metres.
pub const REACH: f32 = 30_000.0;
/// How wide the largest billows are, metres.
pub const BILLOW: f32 = 7_000.0;
/// Globules in a nebula, and how wide, metres.
pub const GLOBULES: usize = 5;
const GLOBULE: (f32, f32) = (700.0, 1_900.0);
/// What a scoop takes in a second where the gas is thickest.
pub const RATE: f32 = 2.5;
/// Thinner than this there is nothing to take.
pub const THIN: f32 = 0.06;

/// The gas round the arrival point of a nebula.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Banks {
    /// Its number in [`nebulae`].
    pub nebula: usize,
    /// Where in the noise it is cut out, for no two to be alike.
    pub seed: [f32; 3],
    /// Its globules: their middles and radii.
    pub globules: [([f32; 3], f32); GLOBULES],
}

/// The gas about a frame, if it is where ships arrive in a nebula.
pub fn banks(nav: &Nav, frame: Frame) -> Option<Banks> {
    let Frame::Beacon(id) = frame else {
        return None;
    };
    let beacon = nav.beacon(id)?;
    if beacon.anchor != Anchor::Star {
        return None;
    }
    let first = crate::nav::first_nebula();
    let nebula = beacon.system.checked_sub(first)?;
    (nebula < nebulae().len()).then(|| Banks::of(nebula))
}

fn hash(p: [f32; 3]) -> f32 {
    let q = p.map(|c| (c * 0.1031).rem_euclid(1.0));
    let dot = q[0] * (q[2] + 31.32) + q[1] * (q[1] + 31.32) + q[2] * (q[0] + 31.32);
    let q = q.map(|c| c + dot);
    ((q[0] + q[1]) * q[2]).rem_euclid(1.0)
}

/// How many corners of the noise there are along each axis, before it begins again.
pub const TILE: usize = 64;

/// The noise's corners, from 0 to 255, x first, then y, then z: the game's shader reads them from
/// a texture, for it to cost little.
pub fn lattice() -> &'static [u8] {
    static CORNERS: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    CORNERS.get_or_init(|| {
        let all = 0..TILE * TILE * TILE;
        all.map(|i| {
            let at = [i % TILE, i / TILE % TILE, i / (TILE * TILE)];
            (hash(at.map(|c| c as f32)) * 255.99) as u8
        })
        .collect()
    })
}

fn noise(p: [f32; 3]) -> f32 {
    let corners = lattice();
    let i = p.map(f32::floor);
    let u = [0, 1, 2].map(|k| {
        let f = p[k] - i[k];
        f * f * (3.0 - 2.0 * f)
    });
    let turn = |c: f32| c.rem_euclid(TILE as f32) as usize % TILE;
    let at = |x: f32, y: f32, z: f32| {
        let (x, y, z) = (turn(i[0] + x), turn(i[1] + y), turn(i[2] + z));
        f32::from(corners[x + TILE * (y + TILE * z)]) / 255.0
    };
    let mix = |a: f32, b: f32, t: f32| a + (b - a) * t;
    let a = mix(at(0.0, 0.0, 0.0), at(1.0, 0.0, 0.0), u[0]);
    let b = mix(at(0.0, 1.0, 0.0), at(1.0, 1.0, 0.0), u[0]);
    let c = mix(at(0.0, 0.0, 1.0), at(1.0, 0.0, 1.0), u[0]);
    let d = mix(at(0.0, 1.0, 1.0), at(1.0, 1.0, 1.0), u[0]);
    mix(mix(a, b, u[1]), mix(c, d, u[1]), u[2])
}

fn smooth(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl Banks {
    pub fn of(nebula: usize) -> Banks {
        let mut rng = Rng::new(nebula as u64 ^ 0x6e65_6275_6c61);
        let seed = [0; 3].map(|_| rng.range64(3.0, 60.0).floor() as f32);
        let globules = [0; GLOBULES].map(|_| {
            // Neither on top of who arrives, nor beyond reach.
            let way = [0; 3].map(|_| rng.range64(-1.0, 1.0));
            let long = way.iter().map(|c| c * c).sum::<f64>().sqrt().max(0.1);
            let far = rng.range64(4_500.0, 16_000.0);
            let radius = rng.range64(GLOBULE.0.into(), GLOBULE.1.into()) as f32;
            let at = [0, 1, 2].map(|k| {
                let flat = if k == 1 { 0.5 } else { 1.0 };
                (way[k] / long * far * flat) as f32
            });
            (at, radius)
        });
        Banks {
            nebula,
            seed,
            globules,
        }
    }

    pub fn nebula(&self) -> &'static Nebula {
        &nebulae()[self.nebula]
    }

    /// How thick the gas is there, from 0 to 1, but for the globules.
    pub fn veil(&self, at: [f32; 3]) -> f32 {
        let far = at.iter().map(|c| c * c).sum::<f32>().sqrt() / REACH;
        if far >= 1.0 {
            return 0.0;
        }
        let q = [0, 1, 2].map(|k| at[k] / BILLOW + self.seed[k]);
        // Bent by itself, then in three sizes.
        let bend = noise(q.map(|c| c * 0.7 + 11.0)) * 1.4;
        let q = [q[0] + bend, q[1] * 1.6 + bend * 0.4, q[2] - bend * 0.6];
        let n = noise(q) * 0.58
            + noise(q.map(|c| c * 2.3 + 7.0)) * 0.28
            + noise(q.map(|c| c * 5.1 + 3.0)) * 0.14;
        // Clear round who arrives, and gone at the edge.
        let clear = smooth(0.02, 0.1, far) * (1.0 - smooth(0.6, 1.0, far));
        smooth(0.5, 0.78, n) * clear
    }

    /// How deep in a globule: 0 outside, 1 in its middle.
    pub fn globule(&self, at: [f32; 3]) -> f32 {
        (self.globules.iter())
            .map(|(middle, radius)| {
                let d = (0..3).map(|k| (at[k] - middle[k]).powi(2)).sum::<f32>();
                1.0 - smooth(0.35, 1.0, d.sqrt() / radius)
            })
            .fold(0.0, f32::max)
    }

    /// What a scoop takes there, and how much a second.
    pub fn taken(&self, at: [f32; 3]) -> Option<(Good, f32)> {
        let (veil, globule) = (self.veil(at), self.globule(at));
        let (common, rare) = goods(self.nebula().glow);
        if globule > 0.25 {
            Some((rare, RATE * globule))
        } else {
            (veil > THIN).then_some((common, RATE * veil))
        }
    }
}

/// What a nebula's veils and its globules give. The gas between the stars is three quarters
/// hydrogen; hot stars light its oxygen; the cold clouds are where astronomers find alcohol, sugars
/// and the other molecules of life, on grains of dust.
pub fn goods(glow: Glow) -> (Good, Good) {
    match glow {
        Glow::Lit => (Good::Hydrogen, Good::Oxygen),
        Glow::Dark => (Good::Hydrogen, Good::Organics),
        Glow::Mirror | Glow::Amber => (Good::Stardust, Good::Organics),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_nebula_has_gas_to_take_and_room_to_arrive() {
        for k in 0..nebulae().len() {
            let banks = Banks::of(k);
            assert_eq!(banks.veil([0.0; 3]), 0.0);
            assert_eq!(banks.globule([0.0; 3]), 0.0);
            assert_eq!(banks.veil([REACH, 0.0, 0.0]), 0.0);
            let mut full = 0;
            let mut rng = Rng::new(k as u64);
            for _ in 0..2_000 {
                let at = [0; 3].map(|_| rng.range64(-15_000.0, 15_000.0) as f32);
                full += usize::from(banks.veil(at) > THIN);
            }
            // Between a tenth and two thirds of the room is clouds.
            assert!((200..1_350).contains(&full), "{k}: {full}");
            for (middle, radius) in banks.globules {
                assert!(banks.globule(middle) > 0.99 && radius > 600.0);
                let (good, rate) = banks.taken(middle).unwrap();
                assert_eq!(good, goods(banks.nebula().glow).1);
                assert!(rate > RATE * 0.9);
            }
        }
    }

    #[test]
    fn the_gas_is_where_ships_arrive_in_a_nebula_only() {
        let nav = Nav::new();
        assert!(banks(&nav, Frame::Station).is_none());
        let mut found = 0;
        for (id, beacon) in crate::nav::beacons().iter().enumerate() {
            if let Some(banks) = banks(&nav, Frame::Beacon(id as u32)) {
                assert_eq!(beacon.en, banks.nebula().en);
                found += 1;
            }
        }
        assert_eq!(found, nebulae().len());
    }
}
