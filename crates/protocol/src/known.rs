//! What was seen one by one in the great galaxies next to ours: the brightest stars of Andromeda and
//! of the Triangle, and Andromeda's clusters. The stars made by [`crate::universe`] stay as they were
//! round them.
//!
//! On our sky each is where it was measured. How deep it lies was not: the young are taken to be in
//! the disc, as the young are; the old clusters are spread round the galaxy's middle as deep as they
//! are wide. Of a cluster its light and its age are known; its stars are made, as many as give that
//! light.

use crate::nav::sky_direction;
use crate::procgen::Rng;
use crate::stars::LY_PER_PARSEC;
use crate::universe::{Galaxy, Made, Shape};
use std::collections::HashMap;
use std::sync::OnceLock;

/// Written by `mmo-starmap known`. A line never changes once released: people build there.
const LINES: &str = include_str!("../stars/known.tsv");

/// The number of the Triangle in the catalogue of galaxies.
pub const TRIANGLE: u32 = 5818;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Star,
    /// A globular cluster, among the oldest things there are.
    Old,
    /// A cluster born not long ago, in the disc.
    Young,
}

/// One of them.
#[derive(Debug)]
pub struct Known {
    pub galaxy: Galaxy,
    /// Its number in its galaxy, from 1.
    pub number: u32,
    pub kind: Kind,
    pub name: &'static str,
    /// Light years, in its galaxy's own frame.
    pub at: [f64; 3],
    /// Absolute visual magnitude, of a cluster as a whole.
    pub magnitude: f64,
    /// B−V.
    pub color: f64,
}

/// The dust on the way to such stars on the whole, B−V (Massey et al. 2007).
const REDDENED: f64 = 0.13;
/// Magnitudes (visual) for each magnitude of reddening.
const DIMMED: f64 = 3.1;
/// How thick the disc of the young is, light years.
const THICK: f64 = 300.0;
/// Farther from the middle than this, one is not in the disc.
const DISC: f64 = 100_000.0;

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Where one seen that way is: light years, in the galaxy's own frame.
fn placed(shape: &Shape, way: [f64; 3], kind: Kind, rng: &mut Rng) -> [f64; 3] {
    // As deep as the galaxy's middle, and how far aside from it.
    let middle = dot(way, shape.centre);
    let at = |deep: f64| shape.within(way.map(|c| c * deep));
    let aside = at(middle);
    if kind != Kind::Old {
        let height = rng.range64(-0.5, 0.5) * THICK;
        let up = dot(shape.axes[2], way);
        let deep = (dot(shape.axes[2], shape.centre) + height) / up;
        let there = at(deep);
        if up.abs() > 1e-3 && there[0].hypot(there[1]) < DISC {
            return there;
        }
    }
    // (So their number falls as the cube of the distance, as that of the globular clusters does.)
    let wide = dot(aside, aside).sqrt().min(DISC) + 3_000.0;
    let share = rng.range64(-0.93, 0.93);
    at(middle + wide * share / (1.0 - share * share).sqrt())
}

fn read(line: &'static str) -> Option<Known> {
    let mut cells = line.split('\t');
    let galaxy = match cells.next()? {
        "M31" => Galaxy::Andromeda,
        "M33" => Galaxy::Listed(TRIANGLE),
        _ => return None,
    };
    let number = cells.next()?.parse().ok()?;
    let kind = match cells.next()? {
        "star" => Kind::Star,
        "old" => Kind::Old,
        "young" => Kind::Young,
        _ => return None,
    };
    let name = cells.next()?;
    let mut numbers = [0.0; 4];
    for n in &mut numbers {
        *n = cells.next()?.parse::<f64>().ok()?;
    }
    let [right_ascension, declination, seen, color] = numbers;
    let shape = galaxy.shape()?;
    let mut rng = Rng::new(galaxy.seed() ^ u64::from(number).wrapping_mul(0x9E37_79B9_7F4A_7C15));
    let way = sky_direction(right_ascension, declination);
    let at = placed(shape, way, kind, &mut rng);
    let distance = dot(shape.centre, shape.centre).sqrt();
    let modulus = 5.0 * (distance / LY_PER_PARSEC / 10.0).log10();
    Some(Known {
        galaxy,
        number,
        kind,
        name,
        at,
        magnitude: seen - modulus - DIMMED * REDDENED,
        color: (color - REDDENED).clamp(-0.33, 2.0),
    })
}

/// All of them, by galaxy.
pub fn all() -> &'static [Known] {
    static ALL: OnceLock<Vec<Known>> = OnceLock::new();
    ALL.get_or_init(|| {
        LINES
            .lines()
            .filter(|l| !l.starts_with('#'))
            .filter_map(read)
            .collect()
    })
}

/// Whether one by one stars of a galaxy are known: nothing is read for the others.
pub fn any(galaxy: Galaxy) -> bool {
    matches!(galaxy, Galaxy::Andromeda | Galaxy::Listed(TRIANGLE))
}

pub fn of(galaxy: Galaxy) -> impl Iterator<Item = &'static Known> {
    let all = if any(galaxy) { all() } else { &[] };
    all.iter().filter(move |k| k.galaxy == galaxy)
}

pub fn get(galaxy: Galaxy, number: u32) -> Option<&'static Known> {
    static NUMBERS: OnceLock<HashMap<(Galaxy, u32), usize>> = OnceLock::new();
    if !any(galaxy) {
        return None;
    }
    let numbers = NUMBERS.get_or_init(|| {
        (all().iter().enumerate())
            .map(|(i, k)| ((k.galaxy, k.number), i))
            .collect()
    });
    all().get(*numbers.get(&(galaxy, number))?)
}

/// The stars of a cluster: the magnitudes they go from and to, and how many times as many there are
/// from a magnitude to the next, as a power of ten. The old have only giants left to be bright.
const OLD_STARS: [f64; 3] = [-2.4, 4.0, 0.3];
const YOUNG_STARS: [f64; 3] = [-5.5, 4.0, 0.35];
/// No cluster has more of its stars shown than this: the brightest.
const MOST: u32 = 5_000;

impl Known {
    pub fn cluster(&self) -> bool {
        self.kind != Kind::Star
    }

    fn stars(&self) -> [f64; 3] {
        match self.kind {
            Kind::Old => OLD_STARS,
            _ => {
                let [from, to, slope] = YOUNG_STARS;
                // (None shines more than the whole of it.)
                [from.max(self.magnitude + 0.7).min(to - 1.0), to, slope]
            }
        }
    }

    /// How many there are down to the faintest told, for all of them to give the light seen.
    fn count(&self) -> f64 {
        let [from, to, slope] = self.stars();
        let ln = std::f64::consts::LN_10;
        let sum = |k: f64| (10f64.powf(k * to) - 10f64.powf(k * from)) / (k * ln);
        // The mean light of one, against that of a star of magnitude 0.
        let mean = sum(slope - 0.4) / sum(slope);
        (10f64.powf(-0.4 * self.magnitude) / mean).max(1.0)
    }

    /// How many stars of here it has: one, or those of the cluster.
    pub fn members(&self) -> u32 {
        match self.kind {
            Kind::Star => 1,
            _ => (self.count() as u32).clamp(1, MOST),
        }
    }

    /// Half its stars are within this or so, light years.
    pub fn width(&self) -> f64 {
        match self.kind {
            Kind::Star => 0.0,
            // (Two or three parsecs, the brightest a little wider.)
            Kind::Old => 8.0 * 10f64.powf(-0.04 * (self.magnitude + 7.0)),
            Kind::Young => 6.0,
        }
    }

    /// One of its stars, the brightest first.
    pub fn member(&self, rank: u32) -> Option<Made> {
        if rank >= self.members() {
            return None;
        }
        if self.kind == Kind::Star {
            return Some(Made {
                at: self.at,
                magnitude: self.magnitude,
                color: self.color,
            });
        }
        let seed = self.galaxy.seed() ^ (u64::from(self.number) << 20 | u64::from(rank) | 1 << 50);
        let mut rng = Rng::new(seed);
        let [from, to, slope] = self.stars();
        let share = (f64::from(rank) + rng.range64(0.0, 1.0)) / self.count();
        let grown = 10f64.powf(slope * (to - from));
        let magnitude = from + (1.0 + share.min(1.0) * (grown - 1.0)).log10() / slope;
        let spread = rng.range64(-0.05, 0.05);
        let color = match self.kind {
            // Their giants, redder as they swell, then those about to leave the main sequence.
            Kind::Old if magnitude < 3.2 => 0.72 + 0.045 * (3.2 - magnitude).powf(1.5),
            Kind::Old => 0.55,
            _ if rng.range64(0.0, 1.0) < 0.06 && magnitude < 0.0 => 1.6,
            _ => -0.28 + 0.045 * (magnitude + 5.5),
        };
        // Plummer's sphere.
        let r = self.width() / (rng.range64(0.0, 0.99).max(1e-4).powf(-2.0 / 3.0) - 1.0).sqrt();
        let up = rng.range64(-1.0, 1.0);
        let (s, c) = rng.range64(0.0, std::f64::consts::TAU).sin_cos();
        let flat = (1.0 - up * up).sqrt();
        let way = [flat * c, flat * s, up];
        Some(Made {
            at: [0, 1, 2].map(|k| self.at[k] + way[k] * r),
            magnitude,
            color: color + spread,
        })
    }
}

/// Those whose names a search finds, as many at most.
pub fn named(
    many: usize,
    matches: impl Fn(&'static str) -> bool,
) -> impl Iterator<Item = &'static Known> {
    all().iter().filter(move |k| matches(k.name)).take(many)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::galaxies;
    use crate::nav::sky_coordinates;
    use crate::universe::{Address, number};

    #[test]
    fn every_line_is_read_and_no_two_share_a_number() {
        let lines = LINES.lines().filter(|l| !l.starts_with('#')).count();
        assert_eq!(all().len(), lines);
        assert!(lines > 4_000, "{lines}");
        for k in all() {
            assert!(std::ptr::eq(get(k.galaxy, k.number).unwrap(), k));
            assert!(k.number > 0 && k.number < 1 << 20);
        }
        assert_eq!(galaxies::entry(TRIANGLE).unwrap().sign, "M33");
    }

    /// They are seen from here where they were seen.
    #[test]
    fn they_are_where_they_were_measured() {
        for line in LINES.lines().filter(|l| !l.starts_with('#')) {
            let cells: Vec<&str> = line.split('\t').collect();
            let (ra, dec): (f64, f64) = (cells[4].parse().unwrap(), cells[5].parse().unwrap());
            let k = read(line).unwrap();
            let place = k.galaxy.shape().unwrap().out(k.at);
            let far = dot(place, place).sqrt();
            let (a, d) = sky_coordinates(place.map(|c| c / far));
            assert!((a - ra).abs() < 1e-5 && (d - dec).abs() < 1e-5, "{line}");
            let middle = k.galaxy.shape().unwrap().centre;
            let ratio = far / dot(middle, middle).sqrt();
            assert!((0.85..1.15).contains(&ratio), "{line} {ratio}");
        }
    }

    /// The stars shown of a cluster give its light, but for the faint ones left out.
    #[test]
    fn clusters_shine_as_much_as_was_measured() {
        for k in all().iter().filter(|k| k.cluster()).step_by(40) {
            let light: f64 = (0..k.members())
                .filter_map(|r| k.member(r))
                .map(|m| 10f64.powf(-0.4 * (m.magnitude - k.magnitude)))
                .sum();
            assert!((0.45..1.6).contains(&light), "{} {light:.2}", k.name);
        }
    }

    /// The greatest cluster of Andromeda has an address one goes to and comes back to.
    #[test]
    fn mayall_ii_is_gone_to() {
        let k = named(1, |n| n.contains("G001")).next().unwrap();
        assert!(k.kind == Kind::Old && k.magnitude < -10.0, "{k:?}");
        let address = Address::known(k, 0);
        assert_eq!(address.to_string().parse(), Ok(address));
        let system = number(address).unwrap();
        let far = crate::universe::far(system).unwrap();
        assert!(far.reached.name.contains("G001"));
        assert_ne!(Address::known(k, 1), address);
    }
}
