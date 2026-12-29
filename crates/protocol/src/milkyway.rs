//! The Milky Way beyond the catalogues: the hundreds of billions of stars nobody has listed, as a
//! model of the galaxy (an old bar and bulge, a thin and a thick disc, four spiral arms, and the
//! dust that darkens them), from which the sky's diffuse glow is worked out, from anywhere.
//!
//! Lengths are light years. The galactocentric frame has the centre at its origin, the Sun on its
//! -x axis [`SUN_FROM_CENTRE`] away and a little above the plane, z toward the galaxy's north
//! pole, y the way the Sun goes round.
//!
//! The light of the stars near enough to be catalogued is not counted twice: the glow is summed
//! only beyond [`CATALOGUED_LY`] of the viewer, where the catalogues thin out.

use crate::nebulae::{Glow, Nebula};
use crate::stars::LY_PER_PARSEC;

/// The Sun's distance from the galactic centre (GRAVITY 2019: 8.178 kpc).
pub const SUN_FROM_CENTRE: f64 = 8_178.0 * LY_PER_PARSEC;
/// How far above the galactic plane the Sun is (20.8 pc).
pub const SUN_ABOVE_PLANE: f64 = 20.8 * LY_PER_PARSEC;
/// Nearer than this, the stars are those of the catalogues.
pub const CATALOGUED_LY: f64 = 900.0;

/// From J2000 equatorial axes to the heliocentric galactic ones (x toward the centre, z toward the
/// north galactic pole): the IAU's rotation.
const EQUATORIAL_TO_GALACTIC: [[f64; 3]; 3] = [
    [-0.054_875_560_4, -0.873_437_090_2, -0.483_835_015_5],
    [0.494_109_427_9, -0.444_829_630_0, 0.746_982_244_5],
    [-0.867_666_149_0, -0.198_076_373_4, 0.455_983_776_2],
];

const OBLIQUITY_DEG: f64 = 23.439_29;

/// From the game's frame (see [`crate::stars`]) to J2000 equatorial axes.
pub fn game_to_equatorial(g: [f64; 3]) -> [f64; 3] {
    let e = OBLIQUITY_DEG.to_radians();
    let (xe, ye, ze) = (g[0], -g[2], g[1]);
    [xe, ye * e.cos() - ze * e.sin(), ye * e.sin() + ze * e.cos()]
}

/// From the game's frame, from the Sun, to the galactocentric frame.
pub fn game_to_galactocentric(g: [f64; 3]) -> [f64; 3] {
    let q = game_to_equatorial(g);
    let m = EQUATORIAL_TO_GALACTIC;
    let h = [0, 1, 2].map(|r| m[r][0] * q[0] + m[r][1] * q[1] + m[r][2] * q[2]);
    [h[0] - SUN_FROM_CENTRE, h[1], h[2] + SUN_ABOVE_PLANE]
}

/// A direction of the game's frame turned into the galactocentric axes (no shift).
fn game_direction_to_galactic(g: [f64; 3]) -> [f64; 3] {
    let q = game_to_equatorial(g);
    let m = EQUATORIAL_TO_GALACTIC;
    [0, 1, 2].map(|r| m[r][0] * q[0] + m[r][1] * q[1] + m[r][2] * q[2])
}

/// Galactic longitude and latitude (degrees) of a direction of the game's frame.
pub fn galactic_coordinates(g: [f64; 3]) -> (f64, f64) {
    let h = game_direction_to_galactic(g);
    let r = (h[0] * h[0] + h[1] * h[1] + h[2] * h[2]).sqrt().max(1e-12);
    let l = h[1].atan2(h[0]).to_degrees().rem_euclid(360.0);
    (l, (h[2] / r).asin().to_degrees())
}

/// The light the galaxy's stars give out at a point (galactocentric), in three colours (blue,
/// green, red), in arbitrary units: young blue stars in the arms, old red ones in the bulge.
pub fn emission(p: [f64; 3]) -> [f64; 3] {
    let r = (p[0] * p[0] + p[1] * p[1]).sqrt();
    let z = p[2].abs();
    // The thin disc (scale length 2.6 kpc, height 300 pc) and the thick one (2 kpc, 900 pc), with
    // a hole in the middle where the bar has swept it.
    let hole = 1.0 - (-(r / 9_000.0).powi(2)).exp() * 0.6;
    let thin = (-r / 8_500.0 - z / 1_000.0).exp() * hole;
    let thick = 0.085 * (-r / 6_500.0 - z / 3_000.0).exp() * hole;
    let arms = arm_strength(p[0], p[1], r);
    // The bar, some 3 kpc long and tilted 27° from the Sun's line, and the bulge round it.
    let (c, s) = (27f64.to_radians().cos(), 27f64.to_radians().sin());
    let bx = p[0] * c + p[1] * s;
    let by = -p[0] * s + p[1] * c;
    let q2 = (bx / 5_000.0).powi(2) + (by / 2_000.0).powi(2) + (p[2] / 1_500.0).powi(2);
    let bar = (-0.5 * q2).exp() * BAR;
    // Star clouds: the arms' young stars gather in great clumps.
    let young = thin * arms * 1.6 * (0.4 + 1.2 * fractal(p, 1_500.0, 3));
    let old = thin * 0.7 + thick + bar;
    [
        young * 1.0 + old * 0.55,
        young * 0.85 + old * 0.8,
        young * 0.7 + old * 1.0,
    ]
}

/// How much more starlight the spiral arms hold there: four logarithmic arms, pitched 12°.
fn arm_strength(x: f64, y: f64, r: f64) -> f64 {
    if r < 100.0 {
        return 1.0;
    }
    let pitch = 12f64.to_radians();
    let theta = y.atan2(x);
    // Arm k passes where theta = ln(r / r0) / tan(pitch) + k π/2.
    let phase = (r / 7_000.0).ln() / pitch.tan() - theta;
    let near = (4.0 * phase).cos() * 0.5 + 0.5;
    1.0 + 2.5 * near.powi(6) * (1.0 - (-(r / 10_000.0).powi(2)).exp())
}

/// How much dust there is at a point (galactocentric), but for the clouds that have a name
/// ([`crate::nebulae`]): a disc thinner than the stars' (100 pc), gathered on the arms' inner
/// edges, in clouds, sheets and threads down to `finest` light years.
pub fn dust(p: [f64; 3], finest: f64) -> f64 {
    let r = (p[0] * p[0] + p[1] * p[1]).sqrt();
    // The layer is not flat: it waves up and down by some hundred light years.
    let wave = (noise([p[0], p[1], 0.0], 3_800.0) - 0.5) * 260.0;
    let z = (p[2] - wave).abs();
    // Here and there it is blown high above the plane, in tall wisps.
    let high = 190.0 + 620.0 * noise(p, 900.0).powi(3);
    let layer = z / high + (r - SUN_FROM_CENTRE).max(-15_000.0) / 11_000.0;
    if layer > 7.0 {
        return 0.0;
    }
    // Little of it within the bar, which has swept its surroundings.
    let swept = 1.0 - 0.88 * (-(r / 9_000.0).powi(4)).exp();
    let arms = 0.4 + 0.6 * arm_strength(p[0], p[1], r) / 3.5;
    (-layer).exp() * swept * arms * wisps(p, 560.0, finest, 1.15) * 0.5
}

/// How gas gathers: a number about 1 on average, near 0 in the gaps, up to ten and more in the
/// threads. The logarithm of its density is a noise folded on itself, as turbulence makes it.
/// `size`: how wide its largest lumps are; `finest`: the smallest; `contrast`: 1 as in the open
/// galaxy.
pub fn wisps(p: [f64; 3], size: f64, finest: f64, contrast: f64) -> f64 {
    // Bent by a slower noise: clouds are drawn out in curls, never round.
    let bend = size * 0.55;
    let off = |k: f64| noise([p[0] + k, p[1] - k * 1.7, p[2] + k * 0.6], size * 0.8) - 0.5;
    let q = [
        p[0] + bend * off(917.0),
        p[1] + bend * off(3_301.0),
        p[2] + bend * off(-7_043.0),
    ];
    let (mut sum, mut weight, mut width) = (0.0, 1.0, size);
    let mut octave = 0;
    while width > finest && octave < 9 {
        let n = noise(q, width) * 2.0 - 1.0;
        // The large lumps are round, the finer ones are threads (sharp where the noise is 0).
        let threads = 1.0 - 3.1 * n.abs();
        let share = (octave as f64 / 3.0).min(0.75);
        sum += (n * 1.7 * (1.0 - share) + threads * 0.85 * share) * weight;
        weight *= 0.78;
        width *= 0.47;
        octave += 1;
    }
    (sum * 1.7 * contrast - 0.7 * contrast * contrast).exp()
}

/// Smooth noise from 0 to 1 at a point, its features about `size` wide: the same everywhere and
/// for everyone.
fn noise(p: [f64; 3], size: f64) -> f64 {
    let q = p.map(|c| c / size);
    let cell = q.map(f64::floor);
    let f = [0, 1, 2].map(|k| {
        let t = q[k] - cell[k];
        t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
    });
    let [i, j, k] = cell.map(|c| c as i64 as u64);
    let corner = |dx: u64, dy: u64, dz: u64| {
        let mut h = i.wrapping_add(dx).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ j.wrapping_add(dy);
        h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9) ^ k.wrapping_add(dz);
        h = (h ^ (h >> 31)).wrapping_mul(0x94D0_49BB_1331_11EB);
        (h >> 11) as f64 / (1u64 << 53) as f64
    };
    let lerp = |a: f64, b: f64, t: f64| a + (b - a) * t;
    let x00 = lerp(corner(0, 0, 0), corner(1, 0, 0), f[0]);
    let x10 = lerp(corner(0, 1, 0), corner(1, 1, 0), f[0]);
    let x01 = lerp(corner(0, 0, 1), corner(1, 0, 1), f[0]);
    let x11 = lerp(corner(0, 1, 1), corner(1, 1, 1), f[0]);
    lerp(lerp(x00, x10, f[1]), lerp(x01, x11, f[1]), f[2])
}

/// [`noise`] over `octaves`, each twice as fine and half as strong: from 0 to 1.
fn fractal(p: [f64; 3], size: f64, octaves: u32) -> f64 {
    let (mut sum, mut weight, mut total, mut size) = (0.0, 1.0, 0.0, size);
    for _ in 0..octaves {
        sum += noise(p, size) * weight;
        total += weight;
        weight *= 0.5;
        size *= 0.5;
    }
    sum / total
}

/// What a named cloud adds at a point: how opaque it is there for each light year, and the light
/// it gives (blue, green, red; as [`emission`]).
pub fn cloud(n: &Nebula, p: [f64; 3], finest: f64) -> (f64, [f64; 3]) {
    // Its edge is torn, its middle line winds: seen through two noises, a wide one and a finer.
    let r = n.radius;
    let q = [0, 1, 2].map(|k| {
        let shift = k as f64 * 97.3 * r;
        let at = |s: f64| [p[0] + shift, p[1] - shift * 0.7, p[2] + shift * s];
        let wide = noise(at(0.3), r * 1.9) - 0.5;
        let fine = noise(at(0.9), r * 0.55) - 0.5;
        p[k] + r * (wide * 1.9 + fine * 0.8)
    });
    let depth = n.depth(q);
    if depth <= 0.0 {
        return (0.0, [0.0; 3]);
    }
    let inside = {
        let t = (depth / 0.75).min(1.0);
        t * t * (3.0 - 2.0 * t)
    };
    // Each has its own lumps: threads for the dark ones, softer veils for those that shine.
    let dark = n.glow == Glow::Dark;
    let lumps = wisps(p, r * 2.0, finest, if dark { 1.0 } else { 0.75 });
    // Through its middle, that makes its whole opacity and its whole light.
    let through = 1.0 / (1.35 * n.radius);
    let opaque = if dark {
        0.3 * n.dust.powf(0.7)
    } else {
        0.8 * n.dust
    } * through
        * inside
        * lumps;
    let shine = 1.6 * n.light * BRIGHTEST * through * inside * inside * lumps.min(4.0);
    let color = match n.glow {
        Glow::Dark => [0.0; 3],
        // Hydrogen's red (and its blue), oxygen's teal by the stars.
        Glow::Lit => {
            let hot = (depth * 1.25 - 0.25).clamp(0.0, 1.0).powi(2);
            let mix = |far: f64, near: f64| far + (near - far) * hot;
            [mix(0.42, 1.0), mix(0.24, 0.85), mix(1.0, 0.95)]
        }
        Glow::Mirror => [1.0, 0.66, 0.42],
        Glow::Amber => [0.32, 0.66, 1.0],
    };
    (opaque, color.map(|c| c * shine))
}

/// The glow of the uncatalogued galaxy seen from `viewer` (light years from the Sun, the game's
/// frame) along `direction` (a unit vector of the game's frame): blue, green, red. `fine` is the
/// angle (radians) under which nothing is worth drawing.
pub fn glow(viewer: [f64; 3], direction: [f64; 3], fine: f64) -> [f64; 3] {
    let sun = [-SUN_FROM_CENTRE, 0.0, SUN_ABOVE_PLANE];
    let far = |p: [f64; 3]| (0..3).map(|k| (p[k] - sun[k]).powi(2)).sum::<f64>().sqrt();
    look(
        game_to_galactocentric(viewer),
        game_direction_to_galactic(direction),
        fine,
        crate::nebulae::nebulae(),
        emission,
        |p, finest| {
            // (Hardly any dust round the Sun: supernovae have blown it away.)
            let bubble = ((far(p) - 150.0) / 500.0).clamp(0.0, 1.0);
            if bubble > 0.0 {
                dust(p, finest) * bubble * DUST_OPACITY
            } else {
                0.0
            }
        },
    )
}

/// [`glow`] from the Sun, through the dust measured that way: `through` is how opaque it is to
/// green light all the way out of the galaxy. Where along the way it is, the measure does not say:
/// it is laid out as the galaxy's layer is; what there is more toward a cloud that shines is in its
/// back, as in Orion; and within the plane, where the look goes through the whole galaxy, what is
/// out of the ordinary is mostly far away, behind much of the light.
pub fn glow_measured(direction: [f64; 3], fine: f64, through: f64) -> [f64; 3] {
    let sun = [-SUN_FROM_CENTRE, 0.0, SUN_ABOVE_PLANE];
    let way = game_direction_to_galactic(direction);
    let at = |s: f64| [0, 1, 2].map(|k| sun[k] + way[k] * s);
    let layer = |s: f64| {
        let bubble = ((s - 150.0) / 500.0).clamp(0.0, 1.0);
        dust_layer(at(s)) * bubble * DUST_OPACITY
    };
    let (mut usual, mut far, mut s) = (0.0, 0.0, 0.0);
    while s < 90_000.0 {
        let step = f64::clamp(s * 0.05, 30.0, 1_500.0);
        let here = layer(s + step * 0.5) * step;
        usual += here;
        far += here * beyond(s + step * 0.5);
        s += step;
    }
    let usual = usual.max(1e-6);
    let far = far / usual;
    // The cloud most in the way: how much so, from where to where.
    let mut cloud = (0.0, 0.0, 1.0);
    for n in lit_clouds() {
        let m = n.middle();
        let to = [0, 1, 2].map(|k| m[k] - sun[k]);
        let along: f64 = (0..3).map(|k| to[k] * way[k]).sum();
        let aside = (to.iter().map(|c| c * c).sum::<f64>() - along * along).max(0.0);
        let reach = n.reach() + n.radius * TORN;
        let share = (1.0 - aside.sqrt() / reach) * 2.0;
        if along > 0.0 && share > cloud.0 {
            // (Behind its middle, which its torn shape puts here or there.)
            // (And no thinner than some steps of the look.)
            let from = along + n.radius * 0.8;
            cloud = (share, from, from + (n.radius * 1.2).max(along * 0.2));
        }
    }
    let more = (through - usual).max(0.0) * f64::min(cloud.0, 1.0);
    let whole = (through - more) / usual;
    // Near, in so far as there is a far: a root of what is out of the ordinary.
    let near = whole + (whole.powf(NEARBY) - whole) * (far * 2.0).min(1.0);
    let away = if far > 0.0 {
        ((whole - near * (1.0 - far)) / far).max(0.0)
    } else {
        near
    };
    look(sun, way, fine, lit_clouds(), emission, |p, _| {
        let s = (0..3).map(|k| (p[k] - sun[k]) * way[k]).sum::<f64>();
        // (Thickest in its middle.)
        let inside = (s - cloud.1) / (cloud.2 - cloud.1);
        let inside = (2.0 - (inside * 4.0 - 2.0).abs()).max(0.0);
        layer(s) * (near + (away - near) * beyond(s)) + inside * more / (cloud.2 - cloud.1)
    })
    .map(|c| c * MEASURED_LIGHT)
}

/// How far along a look its dust counts as far away, from 0 to 1.
fn beyond(s: f64) -> f64 {
    let t = ((s - 5_000.0) / 6_000.0).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// See [`glow_measured`].
const NEARBY: f64 = 0.35;

/// How much more light the measured sky is given, so that what the dust leaves of it is as bright
/// as in photographs.
const MEASURED_LIGHT: f64 = 1.35;

/// The named clouds that shine, without their dust: the measured one has it.
fn lit_clouds() -> &'static [Nebula] {
    static LIT: std::sync::OnceLock<Vec<Nebula>> = std::sync::OnceLock::new();
    LIT.get_or_init(|| {
        (crate::nebulae::nebulae().iter())
            .filter(|n| n.glow != Glow::Dark)
            .map(|n| Nebula {
                dust: 0.0,
                ..n.clone()
            })
            .collect()
    })
}

/// The dust of the galaxy as [`dust`] has it, evened out: neither waves nor clouds.
fn dust_layer(p: [f64; 3]) -> f64 {
    let r = (p[0] * p[0] + p[1] * p[1]).sqrt();
    let layer = p[2].abs() / 300.0 + (r - SUN_FROM_CENTRE).max(-15_000.0) / 11_000.0;
    if layer > 7.0 {
        return 0.0;
    }
    let swept = 1.0 - 0.88 * (-(r / 9_000.0).powi(4)).exp();
    let arms = 0.4 + 0.6 * arm_strength(p[0], p[1], r) / 3.5;
    (-layer).exp() * swept * arms * 0.5
}

/// The light that comes to `start` along `way` (a unit vector), both in a galaxy's own frame (its
/// middle at the origin, z its axis; light years), from what its stars give out (`emission`: blue,
/// green, red), through its dust (`opacity` for each light year, down to so many light years) and
/// its named clouds: any galaxy's.
pub fn look(
    start: [f64; 3],
    way: [f64; 3],
    fine: f64,
    clouds: &[Nebula],
    emission: impl Fn([f64; 3]) -> [f64; 3],
    opacity: impl Fn([f64; 3], f64) -> f64,
) -> [f64; 3] {
    // The named clouds the look goes through, from where to where.
    let mut through: Vec<(f64, f64, &Nebula)> = Vec::new();
    for n in clouds {
        let (m, reach) = (n.middle(), n.reach() + n.radius * TORN);
        let to = [0, 1, 2].map(|k| m[k] - start[k]);
        let along: f64 = (0..3).map(|k| to[k] * way[k]).sum();
        let aside = to.iter().map(|c| c * c).sum::<f64>() - along * along;
        let half = reach * reach - aside;
        if half > 0.0 && along + half.sqrt() > 0.0 {
            let half = half.sqrt();
            through.push(((along - half).max(0.0), along + half, n));
        }
    }
    // Steps growing with distance: fine near, coarse far.
    let mut light = [0.0; 3];
    let mut depth: f64 = 0.0;
    let mut s = 0.0;
    while s < 90_000.0 {
        let mut step = f64::clamp(s * 0.05, 30.0, 1_500.0);
        for (from, to, n) in &through {
            if s >= *from && s < *to {
                step = step.min(n.radius / 5.0);
            } else if s < *from {
                step = step.min((from - s).max(0.5));
            }
        }
        let middle = s + step * 0.5;
        let p = [0, 1, 2].map(|k| start[k] + way[k] * middle);
        // Out of the galaxy.
        if p[2].abs() > 22_000.0 && p[2] * way[2] > 0.0 {
            break;
        }
        let finest = (middle * fine).max(0.02);
        let mut opaque = opacity(p, finest);
        // The stars nearer than these are drawn one by one.
        let far = ((middle - 100.0) / CATALOGUED_LY).clamp(0.0, 1.0);
        let mut e = if far > 0.0 {
            emission(p).map(|c| c * far)
        } else {
            [0.0; 3]
        };
        for (from, to, n) in &through {
            if middle > *from && middle < *to {
                let (dark, shine) = cloud(n, p, finest);
                opaque += dark;
                e = [0, 1, 2].map(|k| e[k] + shine[k]);
            }
        }
        // Dust dims blue more than red.
        for (k, reddening) in REDDENING.into_iter().enumerate() {
            let here = opaque * reddening * step;
            // (What shines within the step is dimmed by half of it.)
            light[k] += e[k] * step * (-(depth * reddening) - here * 0.5).exp();
        }
        depth += opaque * step;
        if depth > 14.0 {
            break;
        }
        s += step;
    }
    light
}

/// How far beyond its own edge a named cloud's shreds go, in its radii.
const TORN: f64 = 0.7;

/// How much more dust dims blue, green and red than green.
pub(crate) const REDDENING: [f64; 3] = [1.34, 1.0, 0.74];

/// How bright the bar and bulge are, against the disc at the centre.
const BAR: f64 = 8.5;

/// How bright the brightest of the galaxy's middle looks from the Sun, in [`glow`]'s units.
pub const BRIGHTEST: f64 = 9_000.0;

/// How opaque the dust is, per light year at the density of the Sun's neighbourhood: about one
/// magnitude of extinction for every 3 000 light years in the plane.
const DUST_OPACITY: f64 = 1.0 / 3_000.0 / 0.47;

/// The glow over the whole sky from `viewer`, in a map of `width` by `height` (see
/// [`sky_map_direction`]), linear RGB, 1 at [`BRIGHTEST`].
pub fn sky_map(viewer: [f64; 3], width: usize, height: usize) -> Vec<[f32; 3]> {
    let mut map = Vec::with_capacity(width * height);
    for j in 0..height {
        sky_row(viewer, width, height, j, &mut map);
    }
    map
}

/// One row of [`sky_map`], put at the end of `map`.
pub fn sky_row(viewer: [f64; 3], width: usize, height: usize, row: usize, map: &mut Vec<[f32; 3]>) {
    let v = (row as f64 + 0.5) / height as f64;
    let fine = std::f64::consts::TAU / width as f64;
    for i in 0..width {
        let u = (i as f64 + 0.5) / width as f64;
        let [b, g, r] = glow(viewer, sky_map_direction(u, v), fine);
        map.push([r, g, b].map(|x| (x / BRIGHTEST) as f32));
    }
}

/// Width and height of the map the game ships, seen from the Sun.
pub const MAP_WIDTH: usize = 4096;
pub const MAP_HEIGHT: usize = 1024;

/// A map of [`sky_map`] in bytes, three to a point: the square roots of its colours, so the faint
/// parts keep their shades. (Bright nebulae go over 1: the map holds up to 2.)
pub fn encode_map(map: &[[f32; 3]]) -> Vec<u8> {
    map.iter()
        .flat_map(|c| c.map(|x| ((x.max(0.0) / MAP_MOST).sqrt() * 255.0).round().min(255.0) as u8))
        .collect()
}

/// The light the brightest byte of [`encode_map`] stands for.
pub const MAP_MOST: f32 = 2.0;

/// How the map's rows crowd round the Milky Way's plane (the smaller, the more).
pub const MAP_CROWD: f64 = 1.5;

/// The direction of the game's frame that a point of [`sky_map`] shows: u the galactic longitude,
/// the galaxy's middle at u = 0.5; v from its north pole down to the south one, the rows closer to
/// each other near the plane, where there is the most to see.
pub fn sky_map_direction(u: f64, v: f64) -> [f64; 3] {
    galactic_direction_to_game(map_direction(u, v))
}

/// The same, in the axes the map is drawn along.
pub fn map_direction(u: f64, v: f64) -> [f64; 3] {
    let t = 1.0 - 2.0 * v;
    let up = MAP_CROWD * t / (1.0 + MAP_CROWD - t.abs());
    let lon = (u - 0.5) * std::f64::consts::TAU;
    let flat = (1.0 - up * up).max(0.0).sqrt();
    [flat * lon.cos(), flat * lon.sin(), up]
}

/// A direction of the galaxy's axes (x from the Sun toward its middle, z its north) turned into the
/// game's frame.
pub fn galactic_direction_to_game(h: [f64; 3]) -> [f64; 3] {
    // (The matrix is a rotation: back by its transpose.)
    let m = EQUATORIAL_TO_GALACTIC;
    let q = [0, 1, 2].map(|c| m[0][c] * h[0] + m[1][c] * h[1] + m[2][c] * h[2]);
    crate::stars::equatorial_to_game(q)
}

/// A star too faint for the catalogues the game carries, made up: its direction (the game's
/// frame), its magnitude and its B−V.
pub struct Faint {
    pub direction: [f64; 3],
    pub magnitude: f32,
    pub bv: f32,
}

/// The `count` first of the faint stars of a sky, as many as there truly are more where the Milky
/// Way glows: `seen` tells its light (0 to 1) at a point of [`sky_map`]. From magnitude `from` on.
pub fn faint_stars(count: usize, from: f32, seen: impl Fn(f64, f64) -> f32) -> Vec<Faint> {
    let mut state = 0x5EED_0F57_A2B1_u64;
    let mut next = move || {
        state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    };
    let mut all = Vec::with_capacity(count);
    for _ in 0..count * 40 {
        if all.len() >= count {
            break;
        }
        let up = 2.0 * next() - 1.0;
        let t = up.signum() * (1.0 + MAP_CROWD) * up.abs() / (up.abs() + MAP_CROWD);
        let (u, v) = (next(), (1.0 - t) * 0.5);
        let light = f64::from(seen(u, v));
        let (keep, rank, hue) = (next(), next(), (next() + next() + next()) / 3.0);
        if keep > 0.07 + 1.7 * light.powf(0.7) {
            continue;
        }
        all.push(Faint {
            direction: sky_map_direction(u, v),
            // Three times as many for each magnitude fainter.
            magnitude: from + (1.0 + rank * (3f64.powf(2.6) - 1.0)).log(3.0) as f32,
            bv: (-0.15 + 2.0 * hue) as f32,
        });
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    const FINE: f64 = 0.0015;

    fn total(c: [f64; 3]) -> f64 {
        c[0] + c[1] + c[2]
    }

    /// A direction of the game's frame from galactic longitude and latitude.
    fn toward(l: f64, b: f64) -> [f64; 3] {
        let (l, b) = (l.to_radians(), b.to_radians());
        galactic_direction_to_game([b.cos() * l.cos(), b.cos() * l.sin(), b.sin()])
    }

    /// The mean light at a latitude over some longitudes: the threads of dust even out.
    fn mean(longitudes: std::ops::Range<i32>, b: f64) -> f64 {
        let count = longitudes.len() as f64;
        let light = |l: i32| total(glow([0.0; 3], toward(f64::from(l) + 0.37, b), FINE));
        longitudes.map(light).sum::<f64>() / count
    }

    #[test]
    fn the_galactic_frame_is_the_astronomers() {
        // Sagittarius A*: RA 266.4168°, Dec −29.0078°, at l ≈ 359.94°, b ≈ −0.05°.
        let d = crate::nav::sky_direction(266.4168, -29.0078);
        let (l, b) = galactic_coordinates(d);
        assert!(l > 359.8 || l < 0.2, "{l}");
        assert!(b.abs() < 0.2, "{b}");
        // The north galactic pole: RA 192.8595°, Dec 27.1283°.
        let (_, b) = galactic_coordinates(crate::nav::sky_direction(192.8595, 27.1283));
        assert!(b > 89.9, "{b}");
        // The Sun is where it should be.
        let sun = game_to_galactocentric([0.0; 3]);
        assert!((sun[0] + SUN_FROM_CENTRE).abs() < 1e-6 && sun[1].abs() < 1e-6);
        for (l, b) in [(30.0, 10.0), (200.0, -40.0)] {
            let (l2, b2) = galactic_coordinates(toward(l, b));
            assert!((l2 - l).abs() < 1e-6 && (b2 - b).abs() < 1e-6);
        }
    }

    #[test]
    #[ignore]
    fn print_the_band() {
        for (l, b) in [
            (0.0, 0.0),
            (5.0, -4.0),
            (5.0, 4.0),
            (30.0, 0.0),
            (30.0, 3.0),
            (90.0, 0.0),
            (180.0, 0.0),
            (90.0, 45.0),
            (0.0, 90.0),
        ] {
            println!("l {l} b {b}: {:?}", glow([0.0; 3], toward(l, b), FINE));
        }
        let t = std::time::Instant::now();
        let _ = sky_map([0.0; 3], MAP_WIDTH, MAP_HEIGHT);
        println!("a map in {:?}", t.elapsed());
    }

    #[test]
    fn the_milky_way_is_a_band_brightest_toward_the_centre() {
        let centre = mean(-60..60, 4.0);
        let anticentre = mean(120..240, 0.0);
        let off = mean(30..150, 45.0);
        let pole = mean(0..360, 85.0);
        assert!(centre > anticentre * 3.0, "{centre} {anticentre}");
        assert!(anticentre > off * 1.5, "{anticentre} {off}");
        assert!(off > pole * 0.5 && pole > 0.0, "{off} {pole}");
        // The plane itself is darkened by dust: a little above it, and below, it is brighter.
        let lane = mean(-60..60, 0.0);
        let above = mean(-60..60, 3.0).min(mean(-60..60, -3.0));
        assert!(above > lane * 2.0, "{above} {lane}");
    }

    #[test]
    fn the_map_covers_the_sky_and_is_scaled() {
        let map = sky_map([0.0; 3], 128, 32);
        assert_eq!(map.len(), 128 * 32);
        // Bright, and next to nothing brighter than the bytes can hold.
        let top = map.iter().flatten().fold(0.0f32, |a, b| a.max(*b));
        assert!(top > 0.5, "{top}");
        let lost = map.iter().flatten().filter(|c| **c > MAP_MOST).count();
        assert!(lost < map.len() / 200, "{lost}");
        // The middle of the map is the galaxy's; its top, the galaxy's north.
        let (l, b) = galactic_coordinates(sky_map_direction(0.5, 0.5));
        assert!((l < 1e-6 || l > 360.0 - 1e-6) && b.abs() < 1e-6, "{l} {b}");
        let (_, b) = galactic_coordinates(sky_map_direction(0.2, 1e-9));
        assert!(b > 89.0, "{b}");
    }

    #[test]
    fn a_cloud_is_seen_from_afar_and_from_within() {
        let orion = (crate::nebulae::nebulae().iter())
            .find(|n| n.en == "Orion Nebula")
            .unwrap();
        // From the Sun, brighter and redder than the sky beside it.
        let ring = |r: f64| {
            let mut sum = [0.0; 3];
            for k in 0..24 {
                let a = f64::from(k) * std::f64::consts::TAU / 24.0;
                let at = toward(209.0 + r * a.cos(), -19.4 + r * a.sin());
                let c = glow([0.0; 3], at, FINE);
                sum = [0, 1, 2].map(|k| sum[k] + c[k] / 24.0);
            }
            sum
        };
        let (on, beside) = (ring(0.3), ring(2.0));
        assert!(total(on) > total(beside) * 5.0, "{on:?} {beside:?}");
        assert!(on[2] / on[0] > beside[2] / beside[0], "{on:?} {beside:?}");
        // From its middle, it is all around.
        let m = orion.middle();
        let from_sun = [m[0] + SUN_FROM_CENTRE, m[1], m[2] - SUN_ABOVE_PLANE];
        let inside = galactic_direction_to_game(from_sun);
        let back = game_to_galactocentric(inside);
        assert!(
            (0..3).all(|k| (back[k] - m[k]).abs() < 0.01),
            "{back:?} {m:?}"
        );
        let ways =
            (0..12).flat_map(|k| [-50.0, -15.0, 15.0, 50.0].map(|b| (f64::from(k) * 30.0, b)));
        let around = ways
            .map(|(l, b)| total(glow(inside, toward(l, b), FINE)))
            .sum::<f64>()
            / 48.0;
        assert!(around > total(beside) * 1.5, "{around} {beside:?}");
    }

    #[test]
    fn the_measured_dust_dims_and_reddens_but_not_a_cloud_in_front_of_it() {
        // Halfway up: the more dust, the darker and the redder.
        let seen = |l: f64, b: f64, through: f64| glow_measured(toward(l, b), FINE, through);
        let (clear, veiled, dark) = (
            seen(5.0, 6.0, 0.1),
            seen(5.0, 6.0, 1.0),
            seen(5.0, 6.0, 5.0),
        );
        assert!(total(clear) > total(veiled) * 1.3 && total(veiled) > total(dark) * 1.5);
        assert!(veiled[2] / veiled[0] > clear[2] / clear[0]);
        // Within the plane, the near stars are seen whatever is behind them.
        assert!(total(seen(20.0, 0.0, 200.0)) > total(seen(20.0, 0.0, 20.0)) * 0.2);
        // Orion shines in front of its dust.
        let (thin, thick) = (seen(209.0, -19.4, 0.5), seen(209.0, -19.4, 6.0));
        assert!(total(thick) > total(thin) * 0.4, "{thin:?} {thick:?}");
    }

    #[test]
    fn faint_stars_crowd_where_the_sky_glows() {
        let seen = |_: f64, v: f64| if (v - 0.5).abs() < 0.2 { 0.5 } else { 0.0 };
        let all = faint_stars(4_000, 8.0, seen);
        assert_eq!(all.len(), 4_000);
        let near = |low: f64, high: f64| {
            (all.iter())
                .filter(|s| (low..high).contains(&galactic_coordinates(s.direction).1.abs()))
                .count()
        };
        // (Between two latitudes, as much sky as their sines are apart.)
        assert!(near(0.0, 14.0) > 2 * near(30.0, 48.0));
        assert!(all.iter().all(|s| (8.0..10.7).contains(&s.magnitude)));
    }
}
