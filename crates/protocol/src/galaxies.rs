//! The near galaxies known one by one (`stars/galaxies.tsv`): each one's shape, from what was
//! measured of it: its kind, its light, how wide it is and how it lies on our sky. Its stars are
//! worked out from it by [`crate::universe`].
//!
//! What is known of a galaxy says how many stars it has, how far they spread and how it leans, not
//! where each arm goes: arms, their sense and which side is the nearer are drawn from its number.
//! A frame is as Andromeda's: light years from its middle, x along its long way on our sky, z its
//! axis.

use crate::milkyway;
use crate::nav::sky_direction;
use crate::procgen::Rng;
use crate::stars::LY_PER_PARSEC;
use crate::universe::Shape;
use std::collections::HashMap;
use std::sync::OnceLock;

/// A galaxy of the catalogue.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    /// Its number in the Principal Galaxies Catalogue (PGC): its stars' addresses hold it.
    pub id: u32,
    /// What its stars' names start with.
    pub sign: &'static str,
    pub en: &'static str,
    pub fr: &'static str,
    /// Degrees.
    pub right_ascension: f64,
    pub declination: f64,
    /// Light years.
    pub distance: f64,
    /// De Vaucouleurs' type: from -5, elliptical, to 10, irregular.
    pub stage: f64,
    /// How bright it looks from here, visual magnitude.
    pub magnitude: f64,
    /// From one edge to the other on our sky, its long way and its short one, minutes of arc.
    pub across: [f64; 2],
    /// The long way's, degrees from north to east.
    pub position_angle: f64,
    /// Its middle's black hole, in Suns; 0 if none was measured.
    pub heart: f64,
    pub feeding: bool,
}

impl Entry {
    pub fn name(&self, french: bool) -> &'static str {
        if french { self.fr } else { self.en }
    }

    /// From its middle to its edge, light years.
    pub fn radius(&self) -> f64 {
        self.distance * (self.across[0] / 120.0).to_radians().tan()
    }

    /// Its light, in Suns.
    pub fn light(&self) -> f64 {
        let absolute = self.magnitude - 5.0 * (self.distance / LY_PER_PARSEC / 10.0).log10();
        10f64.powf(0.4 * (4.83 - absolute))
    }
}

/// All of them, the nearest first.
pub fn all() -> &'static [Entry] {
    static ALL: OnceLock<Vec<Entry>> = OnceLock::new();
    ALL.get_or_init(|| {
        let mut all: Vec<Entry> = include_str!("../stars/galaxies.tsv")
            .lines()
            .filter(|l| !l.starts_with('#'))
            .filter_map(read)
            .collect();
        all.sort_by(|a, b| a.distance.total_cmp(&b.distance));
        all
    })
}

fn read(line: &'static str) -> Option<Entry> {
    let f: Vec<&'static str> = line.split('\t').collect();
    let num = |i: usize| f.get(i)?.parse::<f64>().ok();
    let en = *f.get(2)?;
    Some(Entry {
        id: f[0].parse().ok()?,
        sign: f[1],
        en,
        fr: Some(f[3]).filter(|n| !n.is_empty()).unwrap_or(en),
        right_ascension: num(4)?,
        declination: num(5)?,
        distance: num(6)? * 1e6 * LY_PER_PARSEC,
        stage: num(7)?,
        magnitude: num(8)?,
        across: [num(9)?, num(10)?],
        position_angle: num(11)?,
        heart: num(12).unwrap_or(0.0),
        feeding: f.get(13) == Some(&"*"),
    })
}

fn known(id: u32) -> Option<&'static (&'static Entry, Shape)> {
    static KNOWN: OnceLock<HashMap<u32, (&'static Entry, Shape)>> = OnceLock::new();
    KNOWN
        .get_or_init(|| all().iter().map(|e| (e.id, (e, shape_of(e)))).collect())
        .get(&id)
}

pub fn entry(id: u32) -> Option<&'static Entry> {
    known(id).map(|k| k.0)
}

pub fn shape(id: u32) -> Option<&'static Shape> {
    known(id).map(|k| &k.1)
}

/// The light round the Sun, in Suns for a cubic light year, of the old stars and of the young.
const OLD_LIGHT: f64 = 0.0186 / (LY_PER_PARSEC * LY_PER_PARSEC * LY_PER_PARSEC);
const YOUNG_LIGHT: f64 = 0.0414 / (LY_PER_PARSEC * LY_PER_PARSEC * LY_PER_PARSEC);
/// No place is more crowded, against what is round the Sun: see [`crate::andromeda`].
const MOST_CROWDED: f64 = 1_000.0;
/// The farthest from the middle an address can say.
const FARTHEST: f64 = 380_000.0;

/// A value along the types, from what is known at some of them.
fn along(table: &[(f64, f64)], stage: f64) -> f64 {
    let k = (1..table.len() - 1)
        .find(|k| stage < table[*k].0)
        .unwrap_or(table.len() - 1);
    let ((a, x), (b, y)) = (table[k - 1], table[k]);
    x + (y - x) * ((stage - a) / (b - a)).clamp(0.0, 1.0)
}

/// How its stars and its dust are spread.
struct Model {
    /// The disc's scale length and its heights, of the old and of the young.
    length: f64,
    thick: f64,
    thin: f64,
    /// How crowded the middle of the disc is.
    old: f64,
    young: f64,
    /// The bulge, or the whole of an elliptical: Hernquist's, its size, how flat, how crowded.
    round: f64,
    flat: f64,
    bulge: f64,
    /// The tangent of the angle its arms wind at, none for one without arms; how many, their sense.
    pitch: Option<f64>,
    arms: f64,
    sense: f64,
    /// Where its clouds are drawn from.
    shift: f64,
    /// Magnitudes through its middle, seen from above.
    dust: f64,
}

fn model(e: &Entry) -> Model {
    let mut rng = Rng::new(0x6A1A_0000_0000 ^ u64::from(e.id));
    let elliptical = e.stage <= -3.5;
    let irregular = e.stage >= 8.5;
    let length = e.radius() / 3.8;
    let thick = length * if irregular { 0.25 } else { 1.0 / 13.0 };
    let thin = (length / 40.0).clamp(150.0, 350.0).min(thick);
    // The shares of its light: of the bulge, then of the young in what is left.
    let in_bulge = match elliptical {
        true => 1.0,
        false => along(
            &[
                (-3.0, 0.5),
                (0.0, 0.35),
                (3.0, 0.2),
                (5.0, 0.06),
                (7.0, 0.0),
            ],
            e.stage,
        ),
    };
    let in_young = along(
        &[(-2.0, 0.0), (0.0, 0.1), (3.0, 0.4), (6.0, 0.6), (9.0, 0.7)],
        e.stage,
    );
    let light = e.light();
    let disc = |height: f64| 4.0 * std::f64::consts::PI * length * length * height;
    // Half an elliptical's light is within a quarter of its edge.
    let round = if elliptical {
        e.radius() * 0.25 / 1.8153
    } else {
        length * 0.1
    };
    let flat = if elliptical {
        e.across[1] / e.across[0]
    } else {
        0.8
    };
    let pitch = (e.stage > 0.0 && !irregular).then(|| {
        along(
            &[(1.0, 8.0), (3.0, 13.0), (5.0, 19.0), (8.0, 28.0)],
            e.stage,
        )
        .to_radians()
        .tan()
    });
    Model {
        length,
        thick,
        thin,
        old: light * (1.0 - in_bulge) * (1.0 - in_young) / OLD_LIGHT / disc(thick),
        // (Their disc is a little wider.)
        young: light * (1.0 - in_bulge) * in_young / YOUNG_LIGHT / (disc(thin) * 1.44),
        round,
        flat,
        bulge: light * in_bulge / OLD_LIGHT / (std::f64::consts::TAU * flat),
        pitch,
        arms: if rng.range64(0.0, 1.0) < 0.6 {
            2.0
        } else {
            4.0
        },
        sense: if rng.range64(0.0, 1.0) < 0.5 {
            1.0
        } else {
            -1.0
        },
        shift: rng.range64(-1.0, 1.0) * 1e6,
        dust: along(
            &[
                (-3.5, 0.0),
                (0.0, 0.2),
                (3.0, 1.0),
                (6.0, 0.8),
                (10.0, 0.15),
            ],
            e.stage,
        ),
    }
}

impl Model {
    /// How the young crowd there against the mean so far from the middle: in arms, or in patches.
    fn gathered(&self, p: [f64; 3], r: f64) -> f64 {
        match self.pitch {
            Some(pitch) => {
                let theta = p[1].atan2(p[0]) * self.sense;
                let turn = (r.max(self.length * 0.1) / self.length).ln() / pitch - theta;
                0.4 + 1.92 * ((self.arms * turn).cos() * 0.5 + 0.5).powi(3)
            }
            None => {
                let q = [p[0] + self.shift, p[1] - self.shift, p[2]];
                milkyway::wisps(q, self.length * 0.8, self.length * 0.2, 0.6)
            }
        }
    }

    fn crowd(&self, p: [f64; 3]) -> [f64; 2] {
        let (r, z) = (p[0].hypot(p[1]), p[2].abs());
        let far = r.hypot(z);
        let mut old = self.old * (-r / self.length - z / self.thick).exp();
        // The halo, thin and wide.
        old += self.old * 4e-4 * (far.max(self.length * 0.25) / (self.length * 1.5)).powi(-3);
        if self.bulge > 0.0 {
            let m = r.hypot(z / self.flat).max(20.0);
            old += self.bulge * self.round / (m * (m + self.round).powi(3));
        }
        let young = match self.young {
            y if y > 0.0 => {
                let there = y * (-r / (self.length * 1.2) - z / self.thin).exp();
                // (Not worth asking where there is next to nothing.)
                if there > 1e-5 {
                    there * self.gathered(p, r)
                } else {
                    0.0
                }
            }
            _ => 0.0,
        };
        [young.min(MOST_CROWDED), old.min(MOST_CROWDED)]
    }

    fn dust(&self, p: [f64; 3]) -> f64 {
        if self.dust <= 0.0 {
            return 0.0;
        }
        let r = p[0].hypot(p[1]);
        let high = self.thin.max(200.0);
        let there = self.dust * (-r / (self.length * 1.3) - p[2].abs() / high).exp() / (2.0 * high);
        if there < 1e-9 {
            return 0.0;
        }
        there * self.gathered(p, r).min(3.0)
    }
}

/// How far a disc leans from the sky's plane, radians, from how round it looks: no disc is quite
/// flat (Hubble 1926).
fn lean(ratio: f64, stage: f64) -> f64 {
    let edge: f64 = if stage >= 8.5 { 0.4 } else { 0.2 };
    let flat = (ratio * ratio - edge * edge) / (1.0 - edge * edge);
    flat.clamp(0.0, 1.0).sqrt().acos()
}

fn shape_of(e: &Entry) -> Shape {
    let way = sky_direction(e.right_ascension, e.declination);
    let north = sky_direction(e.right_ascension, e.declination + 90.0);
    let east = sky_direction(e.right_ascension + 90.0, 0.0);
    let (s, c) = e.position_angle.to_radians().sin_cos();
    let long = [0, 1, 2].map(|k| north[k] * c + east[k] * s);
    let aside = [0, 1, 2].map(|k| north[k] * s - east[k] * c);
    let mut rng = Rng::new(0x1EA0_0000_0000 ^ u64::from(e.id));
    // An elliptical is taken to be seen from its side: as flat as it looks.
    let angle = if e.stage <= -3.5 {
        std::f64::consts::FRAC_PI_2
    } else {
        lean(e.across[1] / e.across[0], e.stage)
    };
    let side = if rng.range64(0.0, 1.0) < 0.5 {
        1.0
    } else {
        -1.0
    };
    let (s, c) = (angle * side).sin_cos();
    let across = [0, 1, 2].map(|k| aside[k] * c + way[k] * s);
    let model = model(e);
    let radius = e.radius();
    let wide = if e.stage <= -3.5 { 3.0 } else { 2.2 };
    let (length, thick) = (model.length, model.thick);
    let round = model.round;
    let landfall = if e.stage <= -3.5 {
        [2.0 * round, 3.0 * round, round]
    } else {
        [-0.8 * length, 0.5 * length, (0.9 * length).max(3.0 * thick)]
    };
    let dust = std::sync::Arc::new(model);
    let crowd = dust.clone();
    Shape {
        centre: way.map(|v| v * e.distance),
        axes: [long, across, cross(long, across)],
        reach: (radius * wide).min(FARTHEST),
        crowd: Box::new(move |p| crowd.crowd(p)),
        dust: Box::new(move |p| dust.dust(p)),
        heart: e.heart,
        feeding: e.feeding,
        sign: e.sign,
        seen: radius * 1.35,
        landfall,
    }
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
    use crate::universe::Galaxy;

    fn length(a: [f64; 3]) -> f64 {
        a.iter().map(|c| c * c).sum::<f64>().sqrt()
    }

    #[test]
    fn every_line_is_read_and_no_two_share_a_number() {
        let lines = include_str!("../stars/galaxies.tsv")
            .lines()
            .filter(|l| !l.starts_with('#'))
            .count();
        assert_eq!(all().len(), lines);
        let mut ids: Vec<u32> = all().iter().map(|e| e.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), lines);
        for e in all() {
            assert!(e.across[1] <= e.across[0] && e.radius() > 0.0, "{}", e.en);
        }
    }

    /// A place is in one galaxy at most.
    #[test]
    fn none_reaches_into_another() {
        let shapes: Vec<(Galaxy, &Shape)> = Galaxy::known()
            .filter_map(|g| Some((g, g.shape()?)))
            .collect();
        for (i, (g, a)) in shapes.iter().enumerate() {
            for (h, b) in &shapes[..i] {
                let apart = length([0, 1, 2].map(|k| a.centre[k] - b.centre[k]));
                assert!(
                    apart > a.reach + b.reach,
                    "{} {}",
                    g.name(false),
                    h.name(false)
                );
            }
        }
    }

    /// The stars worked out give the light that was measured.
    #[test]
    fn they_shine_as_much_as_was_measured() {
        for e in all() {
            let shape = shape(e.id).unwrap();
            // By shells of ever greater size, a few ways in each.
            let (mut light, steps, ways) = (0.0, 120, 600);
            let (first, last) = (10f64.ln(), shape.reach.ln());
            let each = (last - first) / f64::from(steps);
            for i in 0..steps {
                let r = (first + (f64::from(i) + 0.5) * each).exp();
                let mut mean = 0.0;
                for w in 0..ways {
                    let up = (f64::from(w) + 0.5) / f64::from(ways) * 2.0 - 1.0;
                    // (As many ways near the plane as elsewhere: discs are thin.)
                    let weight = 3.0 * up * up;
                    let up = up * up * up;
                    let (s, c) = (f64::from(w) * 2.399_963).sin_cos();
                    let flat = (1.0 - up * up).sqrt();
                    let [young, old] = (shape.crowd)([r * flat * c, r * flat * s, r * up]);
                    mean += (young * YOUNG_LIGHT + old * OLD_LIGHT) * weight;
                }
                mean /= f64::from(ways);
                light += mean * 4.0 * std::f64::consts::PI * r.powi(3) * each;
            }
            let ratio = light / e.light();
            println!("{}: {:.2e} Suns, {ratio:.2} of it made", e.en, e.light());
            assert!((0.6..1.5).contains(&ratio), "{} {ratio}", e.en);
        }
    }

    #[test]
    fn one_can_go_to_each() {
        for e in all() {
            let system = crate::universe::landfall(e.id).unwrap_or_else(|| panic!("{}", e.en));
            let address = crate::universe::address(system).unwrap();
            assert_eq!(address.galaxy, Galaxy::Listed(e.id));
            let place = address.place().unwrap();
            assert_eq!(Galaxy::at(place), Some(address.galaxy));
            assert!((length(place) / e.distance - 1.0).abs() < 0.3, "{}", e.en);
            assert_eq!(address.to_string().parse(), Ok(address));
        }
    }

    /// The Triangle leans as was measured, some 54° from the sky's plane.
    #[test]
    fn a_disc_leans_as_it_looks() {
        let e = entry(5818).unwrap();
        let shape = shape(5818).unwrap();
        let way = shape.centre.map(|c| c / e.distance);
        let along: f64 = (0..3).map(|k| way[k] * shape.axes[2][k]).sum();
        assert!((50.0..58.0).contains(&along.abs().acos().to_degrees()));
    }
}
