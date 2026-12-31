//! The light of whole galaxies: the glow of the sky within any of them, and how each looks from
//! afar. Both are worked out from the same model as its stars ([`crate::universe`]), or, for the
//! Milky Way, from its own finer one ([`crate::milkyway`]).

use crate::milkyway;
use crate::universe::{Galaxy, Shape};

/// What the young stars and the old ones give out where they are as many as round the Sun, in the
/// units of [`milkyway::emission`]; and each one's colours (blue, green, red).
const YOUNG: f64 = 0.065;
const OLD: f64 = 0.031;
const YOUNG_COLOR: [f64; 3] = [1.0, 0.85, 0.7];
const OLD_COLOR: [f64; 3] = [0.55, 0.8, 1.0];
/// Magnitudes in a depth of one.
const MAGNITUDES: f64 = 1.085_7;

/// Galaxies that look smaller than this are not drawn (half their square, against the distance): a
/// few points of a screen. Nor more of them than this, the widest first.
const SMALLEST: f64 = 0.0015;
const MOST: usize = 16;

fn emission(galaxy: Galaxy, shape: &Shape, p: [f64; 3]) -> [f64; 3] {
    if galaxy == Galaxy::MilkyWay {
        return milkyway::emission(p);
    }
    let [young, old] = (shape.crowd)(p);
    [0, 1, 2].map(|k| young * YOUNG * YOUNG_COLOR[k] + old * OLD * OLD_COLOR[k])
}

/// How opaque it is there for each light year, down to clouds of `finest` light years.
fn opacity(shape: &Shape, p: [f64; 3], finest: f64) -> f64 {
    let dust = (shape.dust)(p) / MAGNITUDES;
    if dust < 1e-6 {
        return 0.0;
    }
    dust * milkyway::wisps(p, 560.0, finest, 1.15)
}

/// The galaxy whose glow fills the sky of `viewer` (light years from the Sun, the game's frame).
fn host(viewer: [f64; 3]) -> Option<(Galaxy, &'static Shape)> {
    let galaxy = Galaxy::at(viewer)?;
    Some((galaxy, galaxy.shape()?))
}

/// The axes the map of the sky is drawn along, in the game's frame: those of the galaxy one is in.
pub fn sky_axes(viewer: [f64; 3]) -> [[f64; 3]; 3] {
    host(viewer)
        .map(|(_, shape)| shape.axes)
        .or_else(|| Galaxy::MilkyWay.shape().map(|s| s.axes))
        .unwrap_or([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]])
}

/// Whether the rows of the map seen from there are crowded by latitude ([`latitude_row`]). (Those of
/// the Milky Way are by its sine, which leaves few of them near the poles: from its disc there is
/// little to see there, from above the disc of another galaxy, all of it.)
pub fn by_latitude(viewer: [f64; 3]) -> bool {
    host(viewer).is_some_and(|(galaxy, _)| galaxy != Galaxy::MilkyWay)
}

/// The latitude, a quarter turn at 1, at so much of the way down such a map.
fn latitude(v: f64) -> f64 {
    let t = 1.0 - 2.0 * v;
    milkyway::MAP_CROWD * t / (1.0 + milkyway::MAP_CROWD - t.abs())
}

/// How far down such a map a latitude is, a quarter turn at 1: the other way round.
pub fn latitude_row(latitude: f64) -> f64 {
    let crowd = milkyway::MAP_CROWD;
    0.5 - 0.5 * latitude * (1.0 + crowd) / (latitude.abs() + crowd)
}

/// How bright a sky is on the whole: the mean over the sphere of a map seen from `viewer`.
pub fn mean(viewer: [f64; 3], light: &[[f32; 3]], width: usize) -> f32 {
    let height = light.len() / width;
    let by_latitude = by_latitude(viewer);
    let up = |j: usize| {
        let v = j as f64 / height as f64;
        if by_latitude {
            (latitude(v) * std::f64::consts::FRAC_PI_2).sin()
        } else {
            milkyway::map_direction(0.5, v)[2]
        }
    };
    let sum: f64 = light
        .chunks(width)
        .enumerate()
        .map(|(j, row)| {
            let green: f64 = row.iter().map(|c| f64::from(c[1])).sum();
            green / width as f64 * (up(j) - up(j + 1)) * 0.5
        })
        .sum();
    sum as f32
}

/// The mean light of a sky an eye is at ease with; that of the Sun's is a third of it.
const EASE: f32 = 0.12;

/// The brightest a map is drawn, its shades kept to the end: a galaxy's middle is a hundred times
/// as bright as the rest, and would be a flat white disc.
pub fn soften(light: &mut [f32; 3]) {
    const KNEE: f32 = 0.45;
    const ROOM: f32 = 1.1;
    let most = light[0].max(light[1]).max(light[2]);
    if most > KNEE {
        let over = most - KNEE;
        let soft = KNEE + ROOM * over / (over + 2.5 * ROOM);
        *light = light.map(|c| c * soft.min(most) / most);
    }
}

/// How much of the light an eye used to the place lets through: all of it but where the whole sky
/// shines, as in the middle of a galaxy, for its shape to be seen there too.
pub fn eye(mean: f32) -> f32 {
    (EASE / mean.max(EASE)).powf(0.85)
}

/// [`milkyway::sky_map`], from any galaxy, along its own axes ([`sky_axes`]).
pub fn sky_map(viewer: [f64; 3], width: usize, height: usize) -> Vec<[f32; 3]> {
    let mut map = Vec::with_capacity(width * height);
    for row in 0..height {
        sky_row(viewer, width, height, row, &mut map);
    }
    map
}

/// One row of [`sky_map`], put at the end of `map`.
pub fn sky_row(viewer: [f64; 3], width: usize, height: usize, row: usize, map: &mut Vec<[f32; 3]>) {
    let (galaxy, shape) = match host(viewer) {
        Some((Galaxy::MilkyWay, _)) => {
            return milkyway::sky_row(viewer, width, height, row, map);
        }
        Some(host) => host,
        // Between the galaxies there is no glow.
        None => return map.extend(std::iter::repeat_n([0.0; 3], width)),
    };
    let start = shape.within(viewer);
    // (No finer than its rows, for clouds not to be drawn out into streaks.)
    let quarter = |v: f64| latitude(v) * std::f64::consts::FRAC_PI_2;
    let fine = quarter(row as f64 / height as f64) - quarter((row as f64 + 1.0) / height as f64);
    let (up, flat) = quarter((row as f64 + 0.5) / height as f64).sin_cos();
    for i in 0..width {
        let u = (i as f64 + 0.5) / width as f64;
        let (y, x) = ((u - 0.5) * std::f64::consts::TAU).sin_cos();
        let light = milkyway::look(
            start,
            [flat * x, flat * y, up],
            fine,
            &[],
            |p| emission(galaxy, shape, p),
            |p, finest| opacity(shape, p, finest),
        );
        map.push(shown(light));
    }
}

/// Red, green, blue, 1 at the brightest of the Milky Way seen from the Sun.
fn shown([b, g, r]: [f64; 3]) -> [f32; 3] {
    [r, g, b].map(|x| (x / milkyway::BRIGHTEST) as f32)
}

/// A galaxy seen from outside, on a square of the sky.
#[derive(Clone, Copy, Debug)]
pub struct Portrait {
    pub galaxy: Galaxy,
    /// The way to its middle, then to the right and to the top of the square: unit vectors of the
    /// game's frame.
    pub way: [f64; 3],
    pub right: [f64; 3],
    pub up: [f64; 3],
    /// Half the square's side, against the distance to it.
    pub half: f64,
    /// From where it is seen, in its own frame.
    from: [f64; 3],
}

/// The galaxies one sees whole from `viewer`: those it is not in, the widest last.
pub fn portraits(viewer: [f64; 3]) -> Vec<Portrait> {
    // (Only what may be wide enough is looked at more closely: there are tens of thousands.)
    let wide = |e: &&crate::galaxies::Entry| {
        let to = [0, 1, 2].map(|k| e.centre[k] - viewer[k]);
        e.seen() >= SMALLEST * length(to)
    };
    let listed = crate::galaxies::all().iter().filter(wide);
    let made = crate::beyond::around(viewer, crate::beyond::SEEN)
        .filter(|s| {
            let to = [0, 1, 2].map(|k| s.at[k] - viewer[k]);
            s.radius * 1.35 >= SMALLEST * length(to)
        })
        .map(|s| s.galaxy);
    let mut seen: Vec<Portrait> = [Galaxy::MilkyWay, Galaxy::Andromeda]
        .into_iter()
        .chain(listed.map(|e| Galaxy::Listed(e.id)))
        .chain(made)
        .filter_map(|galaxy| {
            let shape = galaxy.shape()?;
            let to = [0, 1, 2].map(|k| shape.centre[k] - viewer[k]);
            let distance = length(to);
            if distance < shape.reach || shape.seen / distance < SMALLEST {
                return None;
            }
            let way = to.map(|c| c / distance);
            // Its long way across the square, as seen from there: right across its axis.
            let axis = shape.axes[2];
            let right = cross(way, axis);
            let right = if length(right) > 1e-6 {
                right.map(|c| c / length(right))
            } else {
                shape.axes[0]
            };
            Some(Portrait {
                galaxy,
                way,
                right,
                up: cross(right, way),
                half: shape.seen / distance,
                from: shape.within(viewer),
            })
        })
        .collect();
    seen.sort_by(|a, b| a.half.total_cmp(&b.half));
    seen.split_off(seen.len().saturating_sub(MOST))
}

/// The galaxies too small on the sky for a portrait, but bright enough to be a point of it: the way to
/// each (a unit vector of the game's frame), its apparent magnitude and its colour (B−V).
pub fn specks(viewer: [f64; 3], faintest: f64) -> Vec<([f64; 3], f64, f64)> {
    let drawn: Vec<Galaxy> = portraits(viewer).iter().map(|p| p.galaxy).collect();
    let point = |galaxy: Galaxy, at: [f64; 3], absolute: f64, stage: f64, reach: f64| {
        let to = [0, 1, 2].map(|k| at[k] - viewer[k]);
        let distance = length(to);
        let magnitude = crate::stars::apparent_magnitude(absolute, distance);
        if distance < reach || magnitude > faintest || drawn.contains(&galaxy) {
            return None;
        }
        // The old ones are yellow, those that make stars are blue.
        let color = 0.9 - 0.05 * (stage + 1.0).clamp(0.0, 10.0);
        Some((to.map(|c| c / distance), magnitude, color))
    };
    let listed = (crate::galaxies::all().iter()).filter_map(|e| {
        let galaxy = Galaxy::Listed(e.id);
        point(galaxy, e.centre, e.absolute(), e.stage, e.reach())
    });
    let made = crate::beyond::around(viewer, crate::beyond::SEEN)
        .filter_map(|s| point(s.galaxy, s.at, s.absolute, s.stage, s.radius * 2.2));
    listed.chain(made).collect()
}

impl Portrait {
    /// A row of its picture, `size` points square, from its top, put at the end of `map`: as
    /// [`sky_row`].
    pub fn row(&self, size: usize, row: usize, map: &mut Vec<[f32; 3]>) {
        let Some(shape) = self.galaxy.shape() else {
            return map.extend(std::iter::repeat_n([0.0; 3], size));
        };
        let across = |i: usize| ((i as f64 + 0.5) / size as f64 * 2.0 - 1.0) * self.half;
        let y = -across(row);
        for i in 0..size {
            let x = across(i);
            let way = [0, 1, 2].map(|k| self.way[k] + self.right[k] * x + self.up[k] * y);
            let way = shape.axes.map(|a| dot(a, way));
            let long = length(way);
            map.push(shown(self.through(
                shape,
                way.map(|c| c / long),
                2.0 * shape.seen / size as f64,
            )));
        }
    }

    /// The light that comes along `way` (the galaxy's own axes) through the whole of it.
    fn through(&self, shape: &Shape, way: [f64; 3], finest: f64) -> [f64; 3] {
        let nearest = -dot(self.from, way);
        let aside = [0, 1, 2].map(|k| self.from[k] + way[k] * nearest);
        let half = shape.seen * shape.seen - dot(aside, aside);
        let mut light = [0.0; 3];
        if half <= 0.0 {
            return light;
        }
        let half = half.sqrt();
        // (Finer steps in a smaller one.)
        let scale = (shape.seen / 62_000.0).min(1.0);
        let mut depth: f64 = 0.0;
        let mut s = -half;
        while s < half && depth < 14.0 {
            // Fine steps through the thin layer of the disc, and near the middle.
            let at = |s: f64| [0, 1, 2].map(|k| aside[k] + way[k] * s);
            let p = at(s);
            let to_plane = (p[2] / way[2].abs().max(1e-3)).abs();
            let step = (to_plane * 0.3)
                .min(length(p) * 0.15)
                .clamp(60.0 * scale, 1_500.0 * scale);
            let p = at(s + step * 0.5);
            let opaque = opacity(shape, p, finest);
            let e = emission(self.galaxy, shape, p);
            for (k, reddening) in milkyway::REDDENING.into_iter().enumerate() {
                let here = opaque * reddening * step;
                light[k] += e[k] * step * (-(depth * reddening) - here * 0.5).exp();
            }
            depth += opaque * step;
            s += step;
        }
        light
    }
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn length(a: [f64; 3]) -> f64 {
    dot(a, a).sqrt()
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

    fn picture(p: &Portrait, size: usize) -> Vec<[f32; 3]> {
        let mut map = Vec::new();
        for row in 0..size {
            p.row(size, row, &mut map);
        }
        map
    }

    /// Andromeda from here: three degrees of sky, long and thin, brightest in its middle.
    #[test]
    fn andromeda_looks_as_we_see_it() {
        let seen = portraits([0.0; 3]);
        let p = (seen.iter().find(|p| p.galaxy == Galaxy::Andromeda)).unwrap();
        assert!((2.5..3.5).contains(&(2.0 * p.half).to_degrees()));
        let size = 33;
        let map = picture(p, size);
        let light = |x: usize, y: usize| map[y * size + x][1];
        let middle = light(16, 16);
        assert!(map.iter().all(|c| c[1] <= middle * 1.001));
        // Along its long way there is more to see than across it.
        assert!(light(24, 16) > 3.0 * light(16, 24), "{:?}", light(24, 16));
        assert!(light(24, 16) > 0.0 && middle < 40.0, "{middle}");
    }

    #[test]
    fn a_latitude_is_found_again_on_the_map() {
        for v in [0.0, 0.1, 0.4, 0.5, 0.8, 1.0] {
            assert!((latitude_row(latitude(v)) - v).abs() < 1e-12);
        }
    }

    #[test]
    fn bright_places_keep_their_shades() {
        let soft = |x: f32| {
            let mut c = [x, x * 0.8, x * 0.5];
            soften(&mut c);
            assert!((c[1] / c[0] - 0.8).abs() < 1e-5);
            c[0]
        };
        assert_eq!(soft(0.3), 0.3);
        assert!(soft(1.0) < soft(3.0) && soft(3.0) < soft(30.0) && soft(300.0) < 1.6);
    }

    /// An eye is at ease under the Sun's sky, and dazzled in the middle of Andromeda.
    #[test]
    fn the_middle_of_a_galaxy_dazzles() {
        let shape = Galaxy::Andromeda.shape().unwrap();
        let sky = |viewer| mean(viewer, &sky_map(viewer, 64, 32), 64);
        let ring = shape.out([36_000.0, 0.0, 0.0]);
        let (sun, ring, middle) = (sky([0.0; 3]), sky(ring), sky(shape.centre));
        println!("mean light: Sun {sun}, ring {ring}, middle {middle}");
        assert!(eye(sun) == 1.0 && eye(ring) == 1.0, "{sun} {ring}");
        assert!(eye(middle) < 0.5 && eye(middle) * middle > EASE, "{middle}");
    }

    #[test]
    fn from_andromeda_the_milky_way_is_seen_whole() {
        let there = Galaxy::Andromeda
            .shape()
            .unwrap()
            .out([-14_000.0, 9_000.0, 17_000.0]);
        let seen = portraits(there);
        // (Only what turns round Andromeda looks wider.)
        let milky_way = seen.iter().find(|p| p.galaxy == Galaxy::MilkyWay);
        assert!(milky_way.is_some_and(|p| p.half > 0.02), "{milky_way:?}");
        // Its own glow is all on one side from over the disc.
        let (w, h) = (16, 8);
        let map = sky_map(there, w, h);
        let half = |rows: std::ops::Range<usize>| {
            rows.flat_map(|r| &map[r * w..(r + 1) * w])
                .map(|c| f64::from(c[1]))
                .sum::<f64>()
        };
        assert!(
            half(4..8) > 5.0 * half(0..4),
            "{} {}",
            half(0..4),
            half(4..8)
        );
        // Between the two, night.
        let between = there.map(|c| c * 0.5);
        assert!(sky_map(between, 4, 2).iter().all(|c| *c == [0.0; 3]));
        let whole = portraits(between);
        for galaxy in [Galaxy::MilkyWay, Galaxy::Andromeda] {
            assert!(whole.iter().any(|p| p.galaxy == galaxy));
        }
    }
}
