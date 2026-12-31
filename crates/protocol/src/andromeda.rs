//! The Andromeda galaxy (M31) as it was measured: where it is, how it leans, how its stars and its
//! dust are spread. Its stars are worked out from it by [`crate::universe`].
//!
//! Its own frame is in light years from its middle: x along the longest way across it on our sky,
//! toward the north-east, z its axis of rotation.
//!
//! Distance: 776.2 kpc (Savino et al. 2022). Lean and position angle: 77° and 38°, the
//! north-west side the nearer. Disc: scale length 5.5 kpc; bulge: a kiloparsec for half its light
//! (Courteau et al. 2011). Masses of both: Tamm et al. 2012. Rings of young stars at 5, 10 and
//! 15 kpc, the middle one the greatest by far (Lewis et al. 2015). Black hole: 1.4e8 Suns (Bender
//! et al. 2005).

use crate::nav::sky_direction;
use crate::stars::LY_PER_PARSEC;
use crate::universe::Shape;

/// Light years.
pub const DISTANCE: f64 = 776_200.0 * LY_PER_PARSEC;
const RIGHT_ASCENSION: f64 = 10.6847;
const DECLINATION: f64 = 41.2691;
const LEAN_DEG: f64 = 77.0;
const POSITION_ANGLE_DEG: f64 = 38.0;

/// Places to begin with: their names, and near where in the galaxy's own frame; none, its heart.
pub const LANDFALLS: [(&str, &str, Option<[f64; 3]>); 4] = [
    (
        "Andromeda, the ring of young stars",
        "Andromède, l'anneau des jeunes étoiles",
        // (Over most of its dust: from within it, nothing shows of the galaxy.)
        Some([33_600.0, 3_000.0, 600.0]),
    ),
    (
        "Andromeda, the edge of the bulge",
        "Andromède, au bord du bulbe",
        Some([2_500.0, -5_500.0, 900.0]),
    ),
    (
        "Andromeda, over the disc",
        "Andromède, au-dessus du disque",
        Some([-14_000.0, 9_000.0, 17_000.0]),
    ),
    (
        "M31*, the heart of Andromeda",
        "M31*, le cœur d'Andromède",
        None,
    ),
];

/// Places of it seen one by one ([`crate::known`]): their names, and those of the catalogues.
pub const SEEN: [(&str, &str, &str); 2] = [
    (
        "Mayall II, the greatest cluster of Andromeda",
        "Mayall II, le plus grand amas d'Andromède",
        "G001-MII",
    ),
    (
        "AE Andromedae, an unstable giant",
        "AE Andromedae, une géante instable",
        "J004302.52+414912.4",
    ),
];

pub fn shape() -> Shape {
    let way = sky_direction(RIGHT_ASCENSION, DECLINATION);
    // North and east on the sky there.
    let north = sky_direction(RIGHT_ASCENSION, DECLINATION + 90.0);
    let east = sky_direction(RIGHT_ASCENSION + 90.0, 0.0);
    let (s, c) = POSITION_ANGLE_DEG.to_radians().sin_cos();
    let long = [0, 1, 2].map(|k| north[k] * c + east[k] * s);
    let north_west = [0, 1, 2].map(|k| north[k] * s - east[k] * c);
    // In the disc, across: toward the north-west it comes nearer to us.
    let (s, c) = LEAN_DEG.to_radians().sin_cos();
    let near = [0, 1, 2].map(|k| north_west[k] * c - way[k] * s);
    // The north-east side goes away from us, the way opposite to `near`.
    let across = near.map(|v| -v);
    Shape {
        centre: way.map(|v| v * DISTANCE),
        axes: [long, across, cross(long, across)],
        reach: 150_000.0,
        crowd: Box::new(crowd),
        dust: Box::new(dust),
        heart: 1.4e8,
        // (It hardly eats: a faint glow in radio and X-rays.)
        feeding: false,
        sign: "M31",
        seen: 62_000.0,
        landfall: [-14_000.0, 9_000.0, 17_000.0],
    }
}

/// How much of a ring there is so far from the middle.
fn ring(r: f64, at: f64, wide: f64) -> f64 {
    (-0.5 * ((r - at) / wide).powi(2)).exp()
}

/// The young and the old, against what there is of each round the Sun.
fn crowd(p: [f64; 3]) -> [f64; 2] {
    let r = p[0].hypot(p[1]);
    let z = p[2].abs();
    let far = (r * r + z * z).sqrt();
    // Two arms, tightly wound (about 8°), seen mostly as pieces of the rings.
    let theta = p[1].atan2(p[0]);
    let phase = 2.0 * ((r.max(500.0) / 10_000.0).ln() / 8f64.to_radians().tan() - theta);
    let arm = 0.55 + 0.9 * (phase.cos() * 0.5 + 0.5).powi(3);
    let rings = 0.3 * ring(r, 16_300.0, 1_800.0)
        + ring(r, 35_000.0, 2_600.0)
        + 0.4 * ring(r, 49_000.0, 3_000.0);
    let young = (rings + 0.12 * (-r / 25_000.0).exp()) * arm * (-z / 330.0).exp();
    let disc = 10.6 * (-r / 17_900.0 - z / 1_300.0).exp();
    // Hernquist's bulge, a little flattened; its very middle, more crowded than can be told one
    // star from another, is held to a thousand times what is round the Sun.
    let flat = (r * r + (z / 0.8).powi(2)).sqrt().max(20.0);
    let a = 1_800.0;
    let bulge = 4.4e12 * a / (flat * (flat + a).powi(3));
    let halo = 0.004 * (far.max(4_000.0) / 26_000.0).powi(-3);
    [young, (disc + bulge + halo).min(1_000.0)]
}

/// Magnitudes for a light year: the dust follows the rings, about a magnitude through the great one
/// seen from above (Dalcanton et al. 2015).
fn dust(p: [f64; 3]) -> f64 {
    let r = p[0].hypot(p[1]);
    let rings = 0.35 * ring(r, 18_000.0, 3_500.0)
        + ring(r, 36_000.0, 4_500.0)
        + 0.35 * ring(r, 49_000.0, 4_000.0);
    (rings + 0.1 * (-r / 30_000.0).exp()) * (-p[2].abs() / 330.0).exp() / 660.0
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
        a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
    }

    #[test]
    fn it_leans_as_we_see_it() {
        let s = shape();
        let way = s.centre.map(|c| c / DISTANCE);
        for a in 0..3 {
            for b in 0..3 {
                let want = if a == b { 1.0 } else { 0.0 };
                assert!((dot(s.axes[a], s.axes[b]) - want).abs() < 1e-9);
            }
        }
        // Its axis is 77° from our line of sight, its long way right across it.
        assert!((dot(s.axes[2], way).abs() - LEAN_DEG.to_radians().cos()).abs() < 1e-9);
        assert!(dot(s.axes[0], way).abs() < 1e-9);
        // The north-east side goes away from us: it turns from x to y about z.
        assert!(dot(s.axes[1], way) > 0.9);
        // The end of its long way, 15 kpc out, a degree and more to the north-east on our sky.
        let end = s.out([48_900.0, 0.0, 0.0]);
        let far = dot(end, end).sqrt();
        let apart = (dot(end, way) / far).acos().to_degrees();
        assert!((1.0..1.2).contains(&apart), "{apart}");
        assert!(dot(end.map(|c| c / far), sky_direction(11.5, 42.2)) > 0.9999);
    }

    /// About a hundred and fifty thousand million of our mean stars, a third of them in the bulge.
    #[test]
    fn it_holds_as_many_stars_as_was_measured() {
        let (mut all, mut inner) = (0.0, 0.0);
        let (dr, dz) = (100.0, 50.0);
        for i in 0..1_500 {
            let r = (f64::from(i) + 0.5) * dr;
            for j in 0..800 {
                let z = (f64::from(j) + 0.5) * dz;
                let stars = crowd([r, 0.0, z])[1] * 0.1 / LY_PER_PARSEC.powi(3)
                    * std::f64::consts::TAU
                    * r
                    * dr
                    * dz
                    * 2.0;
                all += stars;
                if r.hypot(z) < 6_500.0 {
                    inner += stars;
                }
            }
        }
        println!("{all:e} stars, {inner:e} within two kiloparsecs");
        assert!((1.5e11..4.0e11).contains(&all), "{all:e}");
        assert!((0.15..0.5).contains(&(inner / all)), "{}", inner / all);
    }
}
