//! The galaxies nobody's catalogue has, to the edge of the universe one can observe: each worked out
//! from its cube of the universe and its rank there, the same for everyone, as its stars are.
//!
//! They are as many and as bright as those that were counted (Schechter's law), and gather as the
//! real ones do: in clusters, along threads and walls, with great voids between. None is there where
//! it would have been seen: near us, the catalogues have them all, and farther all those bright
//! enough. So the made ones start as the dwarfs the surveys missed, and end as all there is.

use crate::galaxies::{self, Entry};
use crate::procgen::Rng;
use crate::stars::LY_PER_PARSEC;
use crate::terrain::noise;
use crate::universe::{Galaxy, Shape};
use crate::{milkyway, nav};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

/// The edge: what is farther now sent no light that had the time to reach us, light years.
pub const EDGE: f64 = 46.5e9;
/// The side of a cube, light years, and in how many slices each way it is weighed.
pub const CUBE: f64 = 32.0e6;
const SLICES: i32 = 4;
/// How many there are in a cube on average, from the brightest to the faintest made.
const MANY: f64 = 56.0;
const BRIGHTEST: f64 = -24.0;
const FAINTEST: f64 = -15.0;
/// Schechter's law: the magnitude (visual) the bright ones stop round, and how the faint ones go on.
const KNEE: f64 = -21.5;
const SLOPE: f64 = -1.2;
/// Nearer than this, the near catalogue has them all, light years.
const COUNTED: f64 = 11.0e6 * LY_PER_PARSEC;
/// How bright a galaxy had to be for the 2MASS survey to have it (infrared, K).
const SURVEYED: f64 = 11.75;
/// The brightest seen from farther than this are too faint for an eye, light years.
pub const SEEN: f64 = 75.0e6;

/// A galaxy told in few words, before any of its stars.
#[derive(Debug, Clone, Copy)]
pub struct Sketch {
    pub galaxy: Galaxy,
    /// Its middle, light years from the Sun, in the game's frame.
    pub at: [f64; 3],
    /// Its absolute visual magnitude.
    pub absolute: f64,
    /// As in [`Entry`].
    pub stage: f64,
    /// Light years, from its middle to its edge.
    pub radius: f64,
}

/// How galaxies gather there, 1 on average: next to nothing in the voids, some on the walls between
/// them, more along the threads where walls meet, most where threads do.
fn gathered(p: [f64; 3]) -> f64 {
    let field = |seed: u64| {
        // (The walls are wrinkled.)
        let wide = noise(seed, p.map(|c| c / 230.0e6));
        let fine = noise(seed ^ 0xF1, p.map(|c| c / 60.0e6));
        let there = (wide + 0.25 * fine) / 0.09;
        (-0.5 * there * there).exp()
    };
    let [a, b, c] = [0xB161, 0xB162, 0xB163].map(field);
    (0.03 + 0.7 * a + 4.0 * a * b + 7.0 * a * b * c) / 0.78
}

/// One star's worth of Schechter's law: the magnitude at so much of the way through all of them.
fn magnitude(share: f64) -> f64 {
    static TABLE: OnceLock<Vec<f64>> = OnceLock::new();
    const STEPS: usize = 180;
    let step = (FAINTEST - BRIGHTEST) / STEPS as f64;
    let table = TABLE.get_or_init(|| {
        let mut sum = 0.0;
        let mut sums = vec![0.0];
        for i in 0..STEPS {
            let m = BRIGHTEST + (i as f64 + 0.5) * step;
            let light = 10f64.powf(0.4 * (KNEE - m));
            sum += light.powf(SLOPE + 1.0) * (-light).exp();
            sums.push(sum);
        }
        sums.iter().map(|s| s / sum).collect()
    });
    let i = table.partition_point(|s| *s < share).clamp(1, STEPS);
    let part = (share - table[i - 1]) / (table[i] - table[i - 1]).max(1e-300);
    BRIGHTEST + (i as f64 - 1.0 + part.clamp(0.0, 1.0)) * step
}

/// The slices of a cube, each with how many galaxies are in it and in those before, on average.
fn slices(cell: [i32; 3]) -> Vec<([i32; 3], f64)> {
    let side = CUBE / f64::from(SLICES);
    let each = MANY / f64::from(SLICES * SLICES * SLICES);
    let mut sum = 0.0;
    (0..SLICES * SLICES * SLICES)
        .map(|n| {
            let slice = [n % SLICES, n / SLICES % SLICES, n / SLICES / SLICES];
            let middle =
                [0, 1, 2].map(|k| f64::from(cell[k]) * CUBE + (f64::from(slice[k]) + 0.5) * side);
            sum += each * gathered(middle);
            (slice, sum)
        })
        .collect()
}

fn count(cell: [i32; 3], slices: &[([i32; 3], f64)]) -> u32 {
    let nearest = cell.map(|c| f64::from(c.max(-c - 1)) * CUBE);
    if length(nearest) > EDGE {
        return 0;
    }
    // (A number of its own: no galaxy has the last rank.)
    let cube = Galaxy::Made {
        cell,
        index: u32::MAX,
    };
    crate::universe::drawn(
        slices.last().map_or(0.0, |s| s.1),
        &mut Rng::new(cube.seed()),
    )
}

/// Whether the catalogues would have it, were it real.
fn would_be_known(at: [f64; 3], absolute: f64, stage: f64) -> bool {
    let distance = length(at);
    if distance < COUNTED {
        return true;
    }
    let infrared = absolute + modulus(distance) - galaxies::infrared(stage);
    if infrared > SURVEYED {
        return false;
    }
    // The survey leaves out the Milky Way's own band, wider toward its middle.
    let (l, b) = milkyway::galactic_coordinates(at.map(|c| c / distance));
    let middle = !(30.0..330.0).contains(&l);
    b.abs() > if middle { 8.0 } else { 5.0 }
}

/// Magnitudes a distance takes.
fn modulus(distance: f64) -> f64 {
    5.0 * (distance / LY_PER_PARSEC / 10.0).log10()
}

fn drawn(cell: [i32; 3], index: u32, slices: &[([i32; 3], f64)]) -> Option<Sketch> {
    let galaxy = Galaxy::Made { cell, index };
    let mut rng = Rng::new(galaxy.seed());
    let total = slices.last()?.1;
    let pick = rng.range64(0.0, total);
    let i = slices
        .partition_point(|s| s.1 <= pick)
        .min(slices.len() - 1);
    let (slice, upto) = slices[i];
    let here = upto - if i > 0 { slices[i - 1].1 } else { 0.0 };
    let side = CUBE / f64::from(SLICES);
    let at = [0, 1, 2]
        .map(|k| f64::from(cell[k]) * CUBE + (f64::from(slice[k]) + rng.range64(0.0, 1.0)) * side);
    let absolute = magnitude(rng.range64(0.0, 1.0));
    // Where they crowd, the old round ones are many (Dressler 1980); the faint are irregular.
    let crowded = here * f64::from(SLICES * SLICES * SLICES) / MANY;
    let old = 0.12 + 0.5 * (crowded / 6.0).min(1.0);
    let what = rng.range64(0.0, 1.0);
    let stage = match what {
        x if x < old * 0.6 => -5.0,
        x if x < old => -2.0,
        _ if absolute > -17.5 => 10.0,
        _ if absolute > -19.0 => rng.range64(6.0, 9.4).round(),
        _ => rng.range64(1.0, 6.4).round(),
    };
    // Wider the brighter they are (Shen et al. 2003), more or less.
    let spread: f64 = (0..3).map(|_| rng.range64(-0.2, 0.2)).sum::<f64>() / 1.7;
    let radius = 49_000.0 * 10f64.powf(-0.15 * (absolute + 21.0) + spread);
    if length(at) > EDGE || would_be_known(at, absolute, stage) {
        return None;
    }
    Some(Sketch {
        galaxy,
        at,
        absolute,
        stage,
        radius,
    })
}

/// One of them, by its cube and its rank there; none if there is none by them.
pub fn sketch(cell: [i32; 3], index: u32) -> Option<Sketch> {
    let slices = slices(cell);
    (index < count(cell, &slices))
        .then(|| drawn(cell, index, &slices))
        .flatten()
}

/// All those of a cube.
pub fn in_cube(cell: [i32; 3]) -> impl Iterator<Item = Sketch> {
    let slices = slices(cell);
    (0..count(cell, &slices)).filter_map(move |index| drawn(cell, index, &slices))
}

/// Those nearer than so many light years.
pub fn around(place: [f64; 3], far: f64) -> impl Iterator<Item = Sketch> {
    let [x, y, z] = place.map(|c| {
        let end = |c: f64| (c / CUBE).floor() as i32;
        end(c - far)..=end(c + far)
    });
    x.flat_map(move |x| {
        let z = z.clone();
        y.clone()
            .flat_map(move |y| z.clone().map(move |z| [x, y, z]))
    })
    .filter(move |cell| {
        // (Near us there is none to make: not worth asking.)
        let farthest = cell.map(|c| f64::from((c + 1).max(-c)) * CUBE);
        length(farthest) > COUNTED
    })
    .flat_map(in_cube)
    .filter(move |s| length([0, 1, 2].map(|k| s.at[k] - place[k])) < far)
}

/// As the galaxies of the catalogues are told: kept for good, as few are ever looked at closely.
fn known(galaxy: Galaxy) -> Option<&'static (Entry, OnceLock<Shape>)> {
    type Known = HashMap<Galaxy, &'static (Entry, OnceLock<Shape>)>;
    static KNOWN: OnceLock<Mutex<Known>> = OnceLock::new();
    let Galaxy::Made { cell, index } = galaxy else {
        return None;
    };
    let known = KNOWN.get_or_init(Default::default);
    let mut known = known.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(it) = known.get(&galaxy) {
        return Some(it);
    }
    let it = &*Box::leak(Box::new((told(sketch(cell, index)?), OnceLock::new())));
    known.insert(galaxy, it);
    Some(it)
}

fn told(s: Sketch) -> Entry {
    let seed = s.galaxy.seed();
    let mut rng = Rng::new(seed ^ 0x701D);
    let lasting = |name: String| -> &'static str { Box::leak(name.into_boxed_str()) };
    let letters = crate::universe::digits(36u64.pow(5) + seed % (35 * 36u64.pow(5)));
    let letters = letters.to_uppercase();
    let (one, other) = letters.split_at(3);
    let distance = length(s.at);
    let (right_ascension, declination) = nav::sky_coordinates(s.at.map(|c| c / distance));
    // Any way round: a disc is seen from its edge as often as from above.
    let round = if s.stage <= -3.5 {
        rng.range64(0.5, 1.0)
    } else {
        let thin: f64 = if s.stage >= 8.5 { 0.4 } else { 0.2 };
        let up = rng.range64(0.0, 1.0);
        (up * up * (1.0 - thin * thin) + thin * thin).sqrt()
    };
    let across = 2.0 * (s.radius / distance).atan().to_degrees() * 60.0;
    // Its great black hole goes with its bulge, a six hundredth of it (Kormendy & Ho 2013).
    let light = 10f64.powf(0.4 * (4.83 - s.absolute));
    let bulge = match s.stage {
        t if t <= -3.5 => 1.0,
        t if t >= 5.0 => 0.0,
        t => 0.4 - 0.07 * t,
    };
    Entry {
        id: 0,
        seed,
        sign: lasting(format!("U{letters}")),
        en: lasting(format!("Galaxy U {one}-{other}")),
        fr: lasting(format!("Galaxie U {one}-{other}")),
        right_ascension,
        declination,
        distance,
        centre: s.at,
        stage: s.stage,
        magnitude: s.absolute + modulus(distance),
        across: [across, across * round],
        position_angle: None,
        heart: (light * bulge * 4.0 / 600.0).round(),
        feeding: rng.range64(0.0, 1.0) < 0.04,
    }
}

pub fn entry(galaxy: Galaxy) -> Option<&'static Entry> {
    known(galaxy).map(|k| &k.0)
}

pub fn shape(galaxy: Galaxy) -> Option<&'static Shape> {
    known(galaxy).map(|(entry, shape)| shape.get_or_init(|| galaxies::shape_of(entry)))
}

/// Those whose stars reach a place.
pub fn round(place: [f64; 3]) -> impl Iterator<Item = Galaxy> {
    around(place, galaxies::FARTHEST).filter_map(move |s| {
        let entry = entry(s.galaxy)?;
        let apart = length([0, 1, 2].map(|k| s.at[k] - place[k]));
        (apart < entry.reach()).then_some(s.galaxy)
    })
}

/// A great spiral as far as one likes, along a way (a unit vector of the game's frame): the brightest
/// of the first cubes there that have one.
pub fn great(way: [f64; 3], distance: f64) -> Option<Galaxy> {
    (0..200).find_map(|step| {
        let distance = distance - f64::from(step) * CUBE;
        let cell = way.map(|c| (c * distance / CUBE).floor() as i32);
        in_cube(cell)
            .filter(|s| (1.0..=5.0).contains(&s.stage) && s.absolute < -21.0)
            .min_by(|a, b| a.absolute.total_cmp(&b.absolute))
            .map(|s| s.galaxy)
    })
}

fn length(p: [f64; 3]) -> f64 {
    p.iter().map(|c| c * c).sum::<f64>().sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As many on average as were counted, and far from evenly: voids and clusters.
    #[test]
    fn they_gather_and_are_as_many_as_counted() {
        let (mut sum, mut most, mut empty) = (0.0, 0.0f64, 0);
        const TRIED: i32 = 40_000;
        for n in 0..TRIED {
            let mut rng = Rng::new(n as u64);
            let p = [0; 3].map(|_| rng.range64(-2.0e10, 2.0e10));
            let g = gathered(p);
            sum += g;
            most = most.max(g);
            empty += i32::from(g < 0.2);
        }
        let mean = sum / f64::from(TRIED);
        println!("mean {mean:.2}, most {most:.1}, {empty} of {TRIED} nearly empty");
        assert!((0.8..1.25).contains(&mean), "{mean}");
        assert!(most > 6.0 && empty > TRIED / 4);
    }

    #[test]
    fn none_is_made_where_all_are_known() {
        assert!(round([0.0; 3]).next().is_none());
        assert!(around([0.0; 3], COUNTED).next().is_none());
        // A little farther, only what the survey missed.
        for s in around([0.0; 3], 3.0 * COUNTED) {
            assert!(!would_be_known(s.at, s.absolute, s.stage));
        }
    }

    #[test]
    fn they_go_to_the_edge_and_no_farther() {
        let way = [0.6, 0.0, 0.8];
        let far = great(way, EDGE - 2.0 * CUBE).unwrap();
        let s = entry(far).unwrap();
        assert!(s.distance > 0.8 * EDGE && s.distance < EDGE);
        let past = way.map(|c| ((c * EDGE * 1.01) / CUBE) as i32);
        assert_eq!(in_cube(past).count(), 0);
    }

    /// A whole galaxy at the end of everything, its stars at their addresses, the same each time.
    #[test]
    fn one_goes_to_a_star_at_the_end_of_everything() {
        for distance in [1.0e9, 13.0e9, 46.0e9] {
            let galaxy = great([0.6, 0.0, 0.8], distance).unwrap();
            let system = crate::universe::landfall(galaxy).unwrap();
            let address = crate::universe::address(system).unwrap();
            let place = address.place().unwrap();
            assert_eq!(Galaxy::at(place), Some(galaxy));
            assert_eq!(address.to_string().parse(), Ok(address));
            assert_eq!(entry(galaxy).unwrap().centre, shape(galaxy).unwrap().centre);
        }
    }

    #[test]
    fn a_place_of_the_sky_is_found_again() {
        for (ra, dec) in [(10.0, 41.0), (201.0, -43.0), (350.0, 80.0)] {
            let (a, d) = nav::sky_coordinates(nav::sky_direction(ra, dec));
            assert!((a - ra).abs() < 1e-6 && (d - dec).abs() < 1e-6, "{a} {d}");
        }
    }
}
