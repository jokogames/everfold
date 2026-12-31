//! Every star there is: where the catalogues stop, the rest is worked out, the same for everyone,
//! from an [`Address`] alone. Nothing of it is stored nor sent.
//!
//! A galaxy is a [`Shape`]: how crowded it is at any point, by young stars and by old ones, as
//! astronomers measured it. Space is cut in cubes, in six [`LAYERS`] by how much light a star
//! gives: the few beacons seen from the other end of a galaxy in cubes thousands of light years
//! wide, the countless red dwarfs in cubes of twelve. A star's address says its galaxy, its layer,
//! its cube and its rank there, so any one star is made without its neighbours, and the sky from
//! anywhere takes only the cubes whose stars can be seen.
//!
//! In a running game a system has a number (`usize`) and a place a beacon (`u32`), as those of the
//! listed ones. The ones of here are given such numbers as they are met, from [`SYSTEMS`] and
//! [`BEACONS`] on: they are worth nothing outside the process that gave them. What is sent or
//! saved is the address ([`wire`]), what draws anything at random takes [`stable`] or
//! [`stable_system`].

use crate::known::{self, Known};
use crate::nav::{Anchor, Beacon};
use crate::procgen::Rng;
use crate::reach::{Far, Reached};
use crate::stars::{self, CatalogStar, LY_PER_PARSEC};
use crate::{Source, StarKind, andromeda, beyond, galaxies, milkyway};
use std::collections::HashMap;
use std::fmt;
use std::str::FromStr;
use std::sync::{Mutex, MutexGuard, OnceLock};

/// The version of all that is worked out here. What a star is must never change for a given
/// version: people build there. A change of any number below is a new one, the old kept.
pub const GENERATOR: u32 = 1;

/// The first number of a system of here, and of its beacons, [`SLOTS`] to a system.
pub const SYSTEMS: usize = 1 << 30;
pub const BEACONS: u32 = 1 << 31;
const SLOTS: u32 = 128;
/// The moons' beacons come after the star's, the planets' and the companions'.
const FIRST_MOON: u32 = 16;
const COMPANIONS: usize = 10;
/// No process meets more systems than this.
const MOST: usize = 1 << 22;

/// A galaxy, by what it is known by. (The numbers are those written: they never change.)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Galaxy {
    /// Nobody's catalogue has it: its cube of the universe, and its rank there.
    Made {
        cell: [i32; 3],
        index: u32,
    },
    MilkyWay,
    Andromeda,
    /// Another real one, by its number in the catalogue of galaxies.
    Listed(u32),
}

/// A star not of the catalogue of our own: its galaxy, and which one there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Address {
    pub galaxy: Galaxy,
    pub star: u64,
}

/// The stars of a galaxy known one by one have this bit, and a number of their own.
const KNOWN: u64 = 1 << 63;
/// The middle of a galaxy: its great black hole.
pub const HEART: u64 = KNOWN;
/// The others: their number in their galaxy, then the rank of a star in its cluster.
const MEMBER_BITS: u32 = 20;

/// How crowded a galaxy is, and where it lies.
pub struct Shape {
    /// Its middle, light years from the Sun, in the game's frame.
    pub centre: [f64; 3],
    /// Its own axes in the game's frame: two in its plane, then its axis of rotation.
    pub axes: [[f64; 3]; 3],
    /// Farther than this from its middle it has no star, light years.
    pub reach: f64,
    /// Its young stars and its old ones at a point of its own frame, each against what there is
    /// round the Sun.
    pub crowd: Box<dyn Fn([f64; 3]) -> [f64; 2] + Send + Sync>,
    /// How much of the light its dust stops there, magnitudes for a light year.
    pub dust: Box<dyn Fn([f64; 3]) -> f64 + Send + Sync>,
    /// The great black hole of its middle, in Suns; 0 if none is known. Whether it feeds.
    pub heart: f64,
    pub feeding: bool,
    /// What its stars' names start with.
    pub sign: &'static str,
    /// How far from its middle it is seen from afar, light years.
    pub seen: f64,
    /// A place to see it well from, in its own frame.
    pub landfall: [f64; 3],
}

impl Shape {
    /// A point of the galaxy's own frame, in the game's, from the Sun.
    pub fn out(&self, p: [f64; 3]) -> [f64; 3] {
        [0, 1, 2].map(|k| self.centre[k] + (0..3).map(|a| self.axes[a][k] * p[a]).sum::<f64>())
    }

    /// The other way.
    pub fn within(&self, g: [f64; 3]) -> [f64; 3] {
        let d = [0, 1, 2].map(|k| g[k] - self.centre[k]);
        self.axes.map(|a| dot(a, d))
    }
}

impl Galaxy {
    /// What is known of it, or made of it; none if there is none such.
    pub fn shape(self) -> Option<&'static Shape> {
        static OURS: OnceLock<Shape> = OnceLock::new();
        static ANDROMEDA: OnceLock<Shape> = OnceLock::new();
        match self {
            Galaxy::MilkyWay => Some(OURS.get_or_init(milky_way)),
            Galaxy::Andromeda => Some(ANDROMEDA.get_or_init(andromeda::shape)),
            Galaxy::Listed(id) => galaxies::shape(id),
            Galaxy::Made { .. } => beyond::shape(self),
        }
    }

    pub fn name(self, french: bool) -> &'static str {
        match self {
            Galaxy::MilkyWay if french => "la Voie lactée",
            Galaxy::MilkyWay => "the Milky Way",
            Galaxy::Andromeda if french => "la galaxie d'Andromède",
            Galaxy::Andromeda => "the Andromeda galaxy",
            Galaxy::Listed(id) => galaxies::entry(id).map_or("?", |e| e.name(french)),
            Galaxy::Made { .. } => beyond::entry(self).map_or("?", |e| e.name(french)),
        }
    }

    /// Those we know one by one: our own, Andromeda, then the catalogue's, nearest first.
    pub fn known() -> impl Iterator<Item = Galaxy> {
        let listed = galaxies::all().iter().map(|e| Galaxy::Listed(e.id));
        [Galaxy::MilkyWay, Galaxy::Andromeda]
            .into_iter()
            .chain(listed)
    }

    /// The galaxy a place is in, light years from the Sun; none between them.
    pub fn at(place: [f64; 3]) -> Option<Galaxy> {
        let ours = [Galaxy::MilkyWay, Galaxy::Andromeda]
            .into_iter()
            .filter_map(|g| Some((g, g.shape()?)))
            .filter(|(_, s)| length(s.within(place)) < s.reach);
        let listed = galaxies::round(place)
            .map(|e| Galaxy::Listed(e.id))
            .filter_map(|g| Some((g, g.shape()?)));
        let made = beyond::round(place).filter_map(|g| Some((g, g.shape()?)));
        let mut there: Vec<_> = ours.chain(listed).chain(made).collect();
        if there.len() > 1 {
            // (One turns round another, within its halo: it is in the one of most of the stars there.)
            let crowd = |s: &Shape| (s.crowd)(s.within(place)).iter().sum::<f64>();
            there.sort_by(|a, b| crowd(b.1).total_cmp(&crowd(a.1)));
        }
        there.first().map(|(g, _)| *g)
    }
}

fn milky_way() -> Shape {
    let zero = milkyway::game_to_galactocentric([0.0; 3]);
    // The rows of a rotation are what its columns come from.
    let turned = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]].map(|unit| {
        let p = milkyway::game_to_galactocentric(unit);
        [0, 1, 2].map(|k| p[k] - zero[k])
    });
    let axes = [0, 1, 2].map(|a| [turned[0][a], turned[1][a], turned[2][a]]);
    Shape {
        centre: [0, 1, 2].map(|k| -(0..3).map(|a| axes[a][k] * zero[a]).sum::<f64>()),
        axes,
        reach: 120_000.0,
        crowd: Box::new(our_crowd),
        dust: Box::new(our_dust),
        heart: 4.297e6,
        feeding: false,
        sign: "MW",
        seen: 62_000.0,
        landfall: [0.0; 3],
    }
}

/// The Milky Way's stars, each kind against what there is round the Sun: a thin disc (scale length
/// 2.6 kpc, 300 pc thick), the thick one, the bar, the halo (Bland-Hawthorn & Gerhard 2016).
fn our_crowd(p: [f64; 3]) -> [f64; 2] {
    let r = p[0].hypot(p[1]);
    let z = p[2].abs();
    let from_sun = r - milkyway::SUN_FROM_CENTRE;
    let hole = 1.0 - (-(r / 9_000.0).powi(2)).exp() * 0.8;
    // The young keep to the plane, and to the arms.
    let theta = p[1].atan2(p[0]);
    let phase = (r.max(100.0) / 7_000.0).ln() / 12f64.to_radians().tan() - theta;
    let arm = 0.5 + 2.2 * ((4.0 * phase).cos() * 0.5 + 0.5).powi(4);
    let young = (-from_sun / 8_500.0 - z / 300.0).exp() * hole * hole * arm;
    let thin = 0.9 * (-from_sun / 8_500.0 - z / 980.0).exp() * hole;
    let thick = 0.1 * (-from_sun / 6_500.0 - z / 2_900.0).exp() * hole;
    let (s, c) = 27f64.to_radians().sin_cos();
    let along = p[0] * c + p[1] * s;
    let across = p[1] * c - p[0] * s;
    let bar = 60.0
        * (-((along / 5_000.0).powi(2) + (across / 2_000.0).powi(2) + (z / 1_300.0).powi(2))
            .sqrt())
        .exp();
    let halo = 0.002 * (length(p).max(3_000.0) / milkyway::SUN_FROM_CENTRE).powi(-3);
    [young, thin + thick + bar + halo]
}

/// About a magnitude for every 3 000 light years round the Sun.
fn our_dust(p: [f64; 3]) -> f64 {
    let r = p[0].hypot(p[1]);
    let hole = 1.0 - (-(r / 9_000.0).powi(2)).exp() * 0.8;
    (-(r - milkyway::SUN_FROM_CENTRE) / 11_000.0 - p[2].abs() / 330.0).exp() * hole / 3_000.0
}

/// A layer: the stars of a range of brightness.
struct Layer {
    /// Absolute magnitudes, brightest first.
    from: f64,
    to: f64,
    /// How many there are round the Sun, in a cubic light year.
    often: f64,
    /// How many times as many there are from a magnitude to the next, as a power of ten.
    slope: f64,
    /// How wide its cubes are, light years, and in how many slices each is weighed, across the
    /// galaxy's plane and through it: a disc is thinner than the widest of them.
    cell: f64,
    slices: [i32; 2],
    /// The share of them that is young.
    young: f64,
}

/// After the luminosity function round the Sun (Wielen, Jahreiß & Krüger 1983; Reid, Gizis &
/// Hawley 2002), given there per cubic parsec.
const LAYERS: [Layer; 6] = {
    const fn layer(
        range: [f64; 2],
        per_parsec: f64,
        slope: f64,
        cell: f64,
        slices: [i32; 2],
        young: f64,
    ) -> Layer {
        Layer {
            from: range[0],
            to: range[1],
            often: per_parsec / (LY_PER_PARSEC * LY_PER_PARSEC * LY_PER_PARSEC),
            slope,
            cell,
            slices,
            young,
        }
    }
    [
        layer([-9.0, -5.0], 6.0e-9, 0.8, 3_072.0, [2, 16], 1.0),
        layer([-5.0, -2.0], 2.0e-6, 0.65, 448.0, [1, 4], 0.9),
        layer([-2.0, 1.0], 1.5e-4, 0.5, 100.0, [1, 1], 0.45),
        layer([1.0, 4.0], 2.5e-3, 0.3, 40.0, [1, 1], 0.12),
        layer([4.0, 8.0], 1.3e-2, 0.08, 24.0, [1, 1], 0.05),
        layer([8.0, 16.0], 8.5e-2, 0.02, 12.0, [1, 1], 0.05),
    ]
};

const RANK_BITS: u32 = 12;
const CELL_BITS: u32 = 16;
/// No cube holds more: only the very middle of a galaxy is so crowded.
const FULL: u32 = 1 << RANK_BITS;

fn pack(layer: usize, cell: [i32; 3], rank: u32) -> Option<u64> {
    let mut n = layer as u64;
    for c in cell {
        let c = u16::try_from(c + (1 << (CELL_BITS - 1))).ok()?;
        n = n << CELL_BITS | u64::from(c);
    }
    (rank < FULL).then_some(n << RANK_BITS | u64::from(rank))
}

fn unpack(star: u64) -> Option<(usize, [i32; 3], u32)> {
    let rank = (star & u64::from(FULL - 1)) as u32;
    let cell = [2, 1, 0].map(|k| {
        let c = star >> (RANK_BITS + k * CELL_BITS) & 0xFFFF;
        c as i32 - (1 << (CELL_BITS - 1))
    });
    let layer = (star >> (RANK_BITS + 3 * CELL_BITS)) as usize;
    (layer < LAYERS.len()).then_some((layer, cell, rank))
}

fn mix(a: u64, b: u64) -> u64 {
    Rng::new(a ^ b.wrapping_mul(0x9E37_79B9_7F4A_7C15)).next_u64()
}

impl Galaxy {
    /// What its stars are drawn from.
    pub(crate) fn seed(self) -> u64 {
        let of = |kind: u64| mix(0x0B16_051B, kind);
        match self {
            Galaxy::Made { cell, index } => {
                let c = cell.map(|c| u64::from(c as u32));
                mix(mix(mix(of(0), c[0] << 32 | c[1]), c[2]), u64::from(index))
            }
            Galaxy::MilkyWay => of(1),
            Galaxy::Andromeda => of(2),
            Galaxy::Listed(id) => mix(of(3), u64::from(id)),
        }
    }
}

/// How many stars a cube has, and in which of its slices (young ones and old ones apart).
struct Census {
    count: u32,
    total: f64,
    slices: Vec<([i32; 3], [f64; 2])>,
}

fn census(galaxy: Galaxy, shape: &Shape, layer: usize, cell: [i32; 3]) -> Census {
    let l = &LAYERS[layer];
    let [wide, deep] = l.slices;
    let (step, rise) = (l.cell / f64::from(wide), l.cell / f64::from(deep));
    let each = l.often * step * step * rise;
    let mut slices = Vec::with_capacity((wide * wide * deep) as usize);
    let mut total = 0.0;
    for x in 0..wide {
        for y in 0..wide {
            for z in 0..deep {
                let p = [
                    f64::from(cell[0]) * l.cell + (f64::from(x) + 0.5) * step,
                    f64::from(cell[1]) * l.cell + (f64::from(y) + 0.5) * step,
                    f64::from(cell[2]) * l.cell + (f64::from(z) + 0.5) * rise,
                ];
                if length(p) > shape.reach {
                    continue;
                }
                let [young, old] = (shape.crowd)(p);
                let held = [young * l.young * each, old * (1.0 - l.young) * each];
                if held[0] + held[1] > 0.0 {
                    total += held[0] + held[1];
                    slices.push(([x, y, z], held));
                }
            }
        }
    }
    let mut rng = Rng::new(cell_seed(galaxy, layer, cell));
    Census {
        count: drawn(total, &mut rng).min(FULL),
        total,
        slices,
    }
}

fn cell_seed(galaxy: Galaxy, layer: usize, cell: [i32; 3]) -> u64 {
    // (A cube's own address, with no rank.)
    mix(galaxy.seed(), pack(layer, cell, 0).unwrap_or(u64::MAX))
}

/// So many on average, by Poisson's law; by the bell curve it comes to when there are many.
pub(crate) fn drawn(mean: f64, rng: &mut Rng) -> u32 {
    if mean > 40.0 {
        let (a, b) = (rng.range64(1e-12, 1.0), rng.range64(0.0, 1.0));
        let bell = (-2.0 * a.ln()).sqrt() * (std::f64::consts::TAU * b).cos();
        return (mean + bell * mean.sqrt()).round().max(0.0) as u32;
    }
    let least = (-mean).exp();
    let mut count = 0;
    let mut product = rng.range64(0.0, 1.0);
    while product > least {
        count += 1;
        product *= rng.range64(0.0, 1.0);
    }
    count
}

/// A star worked out: where it is in its galaxy, and what it looks like.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Made {
    /// Light years, in the galaxy's own frame.
    pub at: [f64; 3],
    /// Absolute visual magnitude.
    pub magnitude: f64,
    /// B−V.
    pub color: f64,
}

fn star_in(galaxy: Galaxy, layer: usize, cell: [i32; 3], rank: u32, census: &Census) -> Made {
    let l = &LAYERS[layer];
    let mut rng = Rng::new(mix(cell_seed(galaxy, layer, cell), u64::from(rank) + 1));
    let mut pick = rng.range64(0.0, census.total);
    let mut found = ([0; 3], false);
    'slices: for (slice, held) in &census.slices {
        for (share, young) in held.iter().zip([true, false]) {
            if *share > 0.0 {
                found = (*slice, young);
                if pick < *share {
                    break 'slices;
                }
                pick -= share;
            }
        }
    }
    let (slice, young) = found;
    let [wide, deep] = l.slices;
    let size = [wide, wide, deep].map(|n| l.cell / f64::from(n));
    let at = [0, 1, 2].map(|k| {
        f64::from(cell[k]) * l.cell + (f64::from(slice[k]) + rng.range64(0.0, 1.0)) * size[k]
    });
    // More of them the fainter they are.
    let grown = 10f64.powf(l.slope * (l.to - l.from));
    let magnitude = l.from + (1.0 + rng.range64(0.0, 1.0) * (grown - 1.0)).log10() / l.slope;
    Made {
        at,
        magnitude,
        color: color(magnitude, young, &mut rng),
    }
}

/// The colour (B−V) of a star of that brightness: of the main sequence, a giant, or a white dwarf.
fn color(magnitude: f64, young: bool, rng: &mut Rng) -> f64 {
    let (what, spread) = (rng.range64(0.0, 1.0), rng.range64(-1.0, 1.0));
    // Old stars that bright have all left the main sequence.
    let giant = match magnitude {
        m if m > 3.6 => 0.0,
        _ if !young => 1.0,
        m if m < -2.0 => 0.18,
        _ => 0.12,
    };
    if what < giant {
        // Redder as they swell: subgiants, then the clump, then the tip of their branch.
        let red = match magnitude {
            m if m > 0.5 => 1.05 - (m - 0.5) * 0.12,
            m => 1.05 + (0.5 - m) * 0.17,
        };
        return (red + spread * 0.12).clamp(0.55, 1.85);
    }
    if (10.0..15.5).contains(&magnitude) && what > 0.92 {
        return 0.05 + (magnitude - 10.0) * 0.12 + spread * 0.1;
    }
    /// The main sequence: magnitude, B−V (Pecaut & Mamajek 2013).
    const SEQUENCE: [(f64, f64); 14] = [
        (-9.0, -0.3),
        (-5.0, -0.32),
        (-2.0, -0.24),
        (-0.5, -0.14),
        (1.0, 0.02),
        (2.0, 0.2),
        (3.0, 0.38),
        (4.0, 0.52),
        (4.8, 0.65),
        (6.0, 0.86),
        (7.5, 1.18),
        (9.0, 1.42),
        (12.0, 1.62),
        (16.0, 1.95),
    ];
    let k = (1..SEQUENCE.len() - 1)
        .find(|k| magnitude < SEQUENCE[*k].0)
        .unwrap_or(SEQUENCE.len() - 1);
    let ((m0, c0), (m1, c1)) = (SEQUENCE[k - 1], SEQUENCE[k]);
    let t = ((magnitude - m0) / (m1 - m0)).clamp(0.0, 1.0);
    c0 + (c1 - c0) * t + spread * 0.03
}

impl Address {
    /// One of the stars of what was seen one by one, by its rank there.
    pub fn known(of: &Known, rank: u32) -> Address {
        Address {
            galaxy: of.galaxy,
            star: KNOWN | u64::from(of.number) << MEMBER_BITS | u64::from(rank),
        }
    }

    /// The other way round.
    pub fn listed(self) -> Option<(&'static Known, u32)> {
        let number = (self.star & !KNOWN) >> MEMBER_BITS;
        if self.star & KNOWN == 0 || number == 0 {
            return None;
        }
        let rank = (self.star & ((1 << MEMBER_BITS) - 1)) as u32;
        Some((known::get(self.galaxy, u32::try_from(number).ok()?)?, rank))
    }

    /// The star worked out from the address, or measured; none if there is none by it, or if it is
    /// the middle of a galaxy.
    pub fn made(self) -> Option<Made> {
        let shape = self.galaxy.shape()?;
        if self.star & KNOWN != 0 {
            let (of, rank) = self.listed()?;
            return of.member(rank);
        }
        let (layer, cell, rank) = unpack(self.star)?;
        let census = census(self.galaxy, shape, layer, cell);
        (rank < census.count).then(|| star_in(self.galaxy, layer, cell, rank, &census))
    }

    /// Where it is, light years from the Sun, in the game's frame.
    pub fn place(self) -> Option<[f64; 3]> {
        let shape = self.galaxy.shape()?;
        match self.star {
            HEART => (shape.heart > 0.0).then_some(shape.centre),
            _ => Some(shape.out(self.made()?.at)),
        }
    }

    fn seed(self) -> u64 {
        mix(self.galaxy.seed(), self.star)
    }

    /// A name for a star nobody named: its galaxy's sign, then its own letters.
    fn name(self, shape: &Shape) -> String {
        if let Some((of, rank)) = self.listed() {
            return match rank {
                0 => format!("{} {}", shape.sign, of.name),
                _ => format!("{} {} #{}", shape.sign, of.name, rank + 1),
            };
        }
        let letters = digits(self.star).to_uppercase();
        let half = letters.len() / 2;
        format!("{} {}-{}", shape.sign, &letters[..half], &letters[half..])
    }
}

/// In base 36, for names and addresses to be short.
pub(crate) fn digits(mut n: u64) -> String {
    let mut out = Vec::new();
    loop {
        out.push(b"0123456789abcdefghijklmnopqrstuvwxyz"[(n % 36) as usize]);
        n /= 36;
        if n == 0 {
            break;
        }
    }
    out.reverse();
    out.into_iter().map(char::from).collect()
}

fn undigits(text: &str) -> Option<u64> {
    // (One way to write each: a place has one address.)
    let sound = !text.is_empty()
        && (text == "0" || !text.starts_with('0'))
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || b.is_ascii_lowercase());
    sound.then(|| u64::from_str_radix(text, 36).ok()).flatten()
}

/// `1.<star>` in our galaxy, `2.<star>` in Andromeda, `3.<galaxy>.<star>` in another of the
/// catalogue, `0.<cube>.<rank>.<star>` in one of the others.
impl fmt::Display for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let star = digits(self.star);
        match self.galaxy {
            Galaxy::Made { cell, index } => {
                let [x, y, z] = cell.map(|c| digits(u64::from(c as u32)));
                write!(f, "0.{x}.{y}.{z}.{}.{star}", digits(index.into()))
            }
            Galaxy::MilkyWay => write!(f, "1.{star}"),
            Galaxy::Andromeda => write!(f, "2.{star}"),
            Galaxy::Listed(id) => write!(f, "3.{}.{star}", digits(id.into())),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct BadAddress;

impl FromStr for Address {
    type Err = BadAddress;

    fn from_str(text: &str) -> Result<Self, BadAddress> {
        let parts: Vec<u64> = text
            .split('.')
            .map(|p| undigits(p).ok_or(BadAddress))
            .collect::<Result<_, _>>()?;
        let small = |n: u64| u32::try_from(n).map_err(|_| BadAddress);
        let (galaxy, star) = match parts[..] {
            [0, x, y, z, index, star] => {
                let cell = [small(x)? as i32, small(y)? as i32, small(z)? as i32];
                let index = small(index)?;
                (Galaxy::Made { cell, index }, star)
            }
            [1, star] => (Galaxy::MilkyWay, star),
            [2, star] => (Galaxy::Andromeda, star),
            [3, id, star] => (Galaxy::Listed(small(id)?), star),
            _ => return Err(BadAddress),
        };
        Ok(Address { galaxy, star })
    }
}

/// The systems met so far, by their numbers and by their addresses, and those looked into.
#[derive(Default)]
struct Met {
    all: Vec<Address>,
    numbers: HashMap<Address, u32>,
    made: HashMap<u32, Option<&'static Far>>,
}

fn met() -> MutexGuard<'static, Met> {
    static MET: OnceLock<Mutex<Met>> = OnceLock::new();
    MET.get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

/// The number of a star's system here, given now if it had none; none past [`MOST`].
pub fn number(address: Address) -> Option<usize> {
    let mut met = met();
    if let Some(k) = met.numbers.get(&address) {
        return Some(SYSTEMS + *k as usize);
    }
    let k = met.all.len();
    if k >= MOST {
        return None;
    }
    met.all.push(address);
    met.numbers.insert(address, k as u32);
    Some(SYSTEMS + k)
}

/// The address of a system of here.
pub fn address(system: usize) -> Option<Address> {
    met().all.get(system.checked_sub(SYSTEMS)?).copied()
}

/// The system and the slot of a beacon of here.
fn slot(beacon: u32) -> Option<(usize, u32)> {
    let k = beacon.checked_sub(BEACONS)?;
    Some((SYSTEMS + (k / SLOTS) as usize, k % SLOTS))
}

/// The beacon of the star of a system of here.
pub fn first_beacon(system: usize) -> u32 {
    BEACONS + (system - SYSTEMS) as u32 * SLOTS
}

/// The same number for a system in every game and for ever, to draw things from.
pub fn stable_system(system: usize) -> u64 {
    address(system).map_or(system as u64, Address::seed)
}

/// The same for a beacon.
pub fn stable(beacon: u32) -> u64 {
    slot(beacon)
        .and_then(|(system, slot)| Some(mix(address(system)?.seed(), slot.into())))
        .unwrap_or(beacon.into())
}

/// A system of here by its number, made the first time it is asked for; none if there is no star
/// by its address.
pub fn far(system: usize) -> Option<&'static Far> {
    let k = u32::try_from(system.checked_sub(SYSTEMS)?).ok()?;
    let address = {
        let met = met();
        if let Some(made) = met.made.get(&k) {
            return *made;
        }
        *met.all.get(k as usize)?
    };
    // (Not while the others wait: two may make it, one is kept.)
    let made = make(system, address).map(|far| &*Box::leak(Box::new(far)));
    *met().made.entry(k).or_insert(made)
}

/// A beacon of here by its number.
pub fn beacon(beacon: u32) -> Option<&'static Beacon> {
    let (system, slot) = slot(beacon)?;
    let far = far(system)?;
    match slot.checked_sub(FIRST_MOON) {
        Some(moon) => far.moon_beacons.get(moon as usize),
        None => far.beacons.get(slot as usize),
    }
}

fn make(system: usize, address: Address) -> Option<Far> {
    let shape = address.galaxy.shape()?;
    let (reached, names) = match address.star {
        HEART if shape.heart <= 0.0 => return None,
        HEART => heart(system, address.galaxy, shape),
        _ => {
            let star = address.made()?;
            let name: &'static str = Box::leak(address.name(shape).into_boxed_str());
            let thousandths = |ly: f64| (ly * 1_000.0).round() as i32;
            let seen = CatalogStar {
                id: 0,
                position: star.at.map(thousandths),
                absmag: (star.magnitude * 1_000.0).round() as i16,
                bv: ((star.color + 0.5) * 100.0).round().clamp(0.0, 254.0) as u8,
                flags: 0,
            };
            let mut of = crate::reach::made_system(system, &seen, name, address.seed());
            of.galactic_position = star.at;
            // (The stars of a cluster are made; the others were measured, but for their worlds.)
            if address.listed().is_some_and(|(k, _)| !k.cluster()) {
                of.source = match of.planets.is_empty() {
                    true => Source::Real,
                    false => Source::RealStar,
                };
            }
            let position = shape.out(star.at);
            let reached = Reached {
                id: 0,
                name,
                position,
                system: of,
            };
            (reached, [name, name])
        }
    };
    let beacon = |[en, fr]: [&'static str; 2], anchor| Beacon {
        en,
        fr,
        system,
        anchor,
    };
    let lasting = |name: &str| -> [&'static str; 2] {
        let name: &'static str = Box::leak(name.to_string().into_boxed_str());
        [name, name]
    };
    let of = &reached.system;
    let mut beacons = vec![beacon(names, Anchor::Star)];
    for (i, p) in of.planets.iter().enumerate().take(COMPANIONS - 1) {
        beacons.push(beacon(lasting(&p.name), Anchor::Planet(i)));
    }
    let left = FIRST_MOON as usize - COMPANIONS;
    for (i, c) in of.companions.iter().enumerate().take(left) {
        beacons.push(beacon(lasting(&c.name), Anchor::Companion(i)));
    }
    let moons = crate::moons::made(of);
    let moon_beacons = (moons.iter().enumerate())
        .map(|(i, m)| beacon([m.en, m.fr], Anchor::Moon(i)))
        .collect();
    let first = first_beacon(system);
    Some(Far {
        first,
        beacons,
        first_moon: first + FIRST_MOON,
        moon_beacons,
        moons,
        reached,
    })
}

/// The great black hole in the middle of a galaxy: measured, for the ones we have here.
fn heart(system: usize, galaxy: Galaxy, shape: &Shape) -> (Reached, [&'static str; 2]) {
    let names = match galaxy {
        Galaxy::Andromeda => ["M31*, the heart of Andromeda", "M31*, le cœur d'Andromède"],
        Galaxy::Listed(_) | Galaxy::Made { .. } => [false, true].map(|french| {
            let name = galaxy.name(french);
            let of = if french {
                format!("Le cœur : {name}")
            } else {
                format!("The heart: {name}")
            };
            &*Box::leak(of.into_boxed_str())
        }),
        _ => ["The heart of the galaxy", "Le cœur de la galaxie"],
    };
    let mass = shape.heart * crate::orbit::SOLAR_MASS;
    const LIGHT: f64 = 299_792_458.0;
    let star = crate::Star {
        radius: 2.0 * crate::orbit::G * mass / (LIGHT * LIGHT),
        mass,
        color: [1.0, 0.8, 0.55],
        kind: StarKind::BlackHole {
            feeding: shape.feeding,
        },
    };
    let of = crate::StarSystem {
        index: system as u64,
        name: names[0].to_string(),
        galactic_position: [0.0; 3],
        star,
        planets: Vec::new(),
        companions: Vec::new(),
        cloud: None,
        source: Source::Real,
    };
    let reached = Reached {
        id: 0,
        name: names[0],
        position: shape.centre,
        system: of,
    };
    (reached, names)
}

/// A star of the sky from somewhere.
#[derive(Debug, Clone, Copy)]
pub struct Seen {
    pub address: Address,
    /// The way to it, light years, in the game's frame.
    pub way: [f64; 3],
    /// How bright it looks, the dust between counted.
    pub magnitude: f64,
    /// Linear RGB, its brightest channel at 1.
    pub color: [f32; 3],
}

/// So many stars of a layer are shown one by one, from anywhere: only the middle of a galaxy, a
/// thousand times as crowded as here, has more.
const MOST_OF_A_LAYER: usize = 40_000;

/// Every star made that looks brighter than `faintest` from a place (light years from the Sun, the
/// game's frame), in the galaxy it is in. Fifty thousand cubes or so are looked into: a tenth of a
/// second's work (seconds of a browser's), for when one arrives: [`Looking`] does it a little at a
/// time.
pub fn seen_from(viewer: [f64; 3], faintest: f64) -> Vec<Seen> {
    let mut looking = Looking::new(viewer, faintest);
    while !looking.go_on() {}
    looking.seen
}

/// [`seen_from`] under way, one cube after the other.
pub struct Looking {
    pub viewer: [f64; 3],
    faintest: f64,
    of: Option<(Galaxy, &'static Shape)>,
    /// The layer looked into, its cubes still to come (the nearest last), and how many stars were
    /// seen before it.
    layer: usize,
    cells: Vec<[i32; 3]>,
    before: usize,
    pub seen: Vec<Seen>,
}

impl Looking {
    pub fn new(viewer: [f64; 3], faintest: f64) -> Self {
        let of = Galaxy::at(viewer).and_then(|g| Some((g, g.shape()?)));
        let mut looking = Self {
            viewer,
            faintest,
            of,
            layer: 0,
            cells: Vec::new(),
            before: 0,
            seen: Vec::new(),
        };
        looking.look_at_known();
        looking.before = looking.seen.len();
        looking.cells = looking.cubes();
        looking
    }

    /// The stars and the clusters known one by one: a cluster far away is one point.
    fn look_at_known(&mut self) {
        let Some((galaxy, shape)) = self.of else {
            return;
        };
        let here = shape.within(self.viewer);
        for k in known::of(galaxy) {
            let away = length([0, 1, 2].map(|a| k.at[a] - here[a]));
            if stars::apparent_magnitude(k.magnitude, away.max(1.0)) > self.faintest {
                continue;
            }
            if k.cluster() && away < 400.0 * k.width() {
                for rank in 0..k.members() {
                    if let Some(star) = k.member(rank) {
                        self.see(shape, here, Address::known(k, rank), &star);
                    }
                }
            } else {
                let whole = Made {
                    at: k.at,
                    magnitude: k.magnitude,
                    color: k.color,
                };
                self.see(shape, here, Address::known(k, 0), &whole);
            }
        }
    }

    /// Keeps a star if it looks bright enough from here (the galaxy's own frame).
    fn see(&mut self, shape: &Shape, here: [f64; 3], address: Address, star: &Made) {
        let way = [0, 1, 2].map(|k| star.at[k] - here[k]);
        let distance = length(way);
        let bare = stars::apparent_magnitude(star.magnitude, distance);
        if bare > self.faintest || distance < 1e-3 {
            return;
        }
        let dimmed = dimming(shape, here, way, distance);
        if bare + dimmed > self.faintest {
            return;
        }
        self.seen.push(Seen {
            address,
            way: [0, 1, 2].map(|k| (0..3).map(|a| shape.axes[a][k] * way[a]).sum::<f64>()),
            magnitude: bare + dimmed,
            // Dust reddens what it dims.
            color: stars::bv_color(star.color + dimmed / 3.1),
        });
    }

    /// The cubes of the layer from which a star may be seen, the nearest last.
    fn cubes(&self) -> Vec<[i32; 3]> {
        let (Some((_, shape)), Some(l)) = (self.of, LAYERS.get(self.layer)) else {
            return Vec::new();
        };
        let (here, faintest) = (shape.within(self.viewer), self.faintest);
        // How far the brightest of them is seen, and the widest cube round.
        let far = 10f64.powf((faintest - l.from + 5.0) / 5.0) * LY_PER_PARSEC;
        let far = far.min(shape.reach * 2.0);
        let span = |k: usize| {
            let end = |v: f64| (v.clamp(-shape.reach, shape.reach) / l.cell).floor() as i32;
            end(here[k] - far)..=end(here[k] + far)
        };
        let mut cells = Vec::new();
        for x in span(0) {
            for y in span(1) {
                for z in span(2) {
                    let cell = [x, y, z];
                    // Its nearest point.
                    let gap = [0, 1, 2].map(|k| {
                        let low = f64::from(cell[k]) * l.cell;
                        (low - here[k]).max(here[k] - low - l.cell).max(0.0)
                    });
                    if length(gap) > far {
                        continue;
                    }
                    cells.push((length(gap), cell));
                }
            }
        }
        // The nearest are looked into first: where they crowd too much for all to be told apart, the
        // farther ones are left to the glow. (Those as near as each other, in their order.)
        cells.sort_by(|a, b| a.0.total_cmp(&b.0));
        cells.into_iter().rev().map(|(_, cell)| cell).collect()
    }

    /// Looks into the next cube; whether all of them have been.
    pub fn go_on(&mut self) -> bool {
        let Some((galaxy, shape)) = self.of else {
            return true;
        };
        if self.seen.len() - self.before > MOST_OF_A_LAYER {
            self.cells.clear();
        }
        let Some(cell) = self.cells.pop() else {
            self.layer += 1;
            self.before = self.seen.len();
            self.cells = self.cubes();
            return self.layer >= LAYERS.len();
        };
        let (layer, here) = (self.layer, shape.within(self.viewer));
        let census = census(galaxy, shape, layer, cell);
        for rank in 0..census.count {
            let star = star_in(galaxy, layer, cell, rank, &census);
            if let Some(number) = pack(layer, cell, rank) {
                let address = Address {
                    galaxy,
                    star: number,
                };
                self.see(shape, here, address, &star);
            }
        }
        false
    }
}

/// What the dust takes of a star's light on its way, magnitudes.
fn dimming(shape: &Shape, from: [f64; 3], way: [f64; 3], distance: f64) -> f64 {
    let steps = (distance / 400.0).ceil().clamp(1.0, 24.0);
    let each = distance / steps;
    (0..steps as u32)
        .map(|i| {
            let t = (f64::from(i) + 0.5) / steps;
            (shape.dust)([0, 1, 2].map(|k| from[k] + way[k] * t)) * each
        })
        .sum()
}

/// A star with worlds one can stand on, near a place of a galaxy (its own frame, light years):
/// one like the Sun, with a living world if there is one round there.
pub fn welcoming(galaxy: Galaxy, near: [f64; 3]) -> Option<Address> {
    const LAYER: usize = 4;
    let shape = galaxy.shape()?;
    let middle = near.map(|c| (c / LAYERS[LAYER].cell).floor() as i32);
    let mut second = None;
    for ring in 0i32..12 {
        for x in -ring..=ring {
            for y in -ring..=ring {
                for z in -ring..=ring {
                    if x.abs().max(y.abs()).max(z.abs()) != ring {
                        continue;
                    }
                    let cell = [middle[0] + x, middle[1] + y, middle[2] + z];
                    let census = census(galaxy, shape, LAYER, cell);
                    for rank in 0..census.count {
                        let star = star_in(galaxy, LAYER, cell, rank, &census);
                        if !(4.2..6.0).contains(&star.magnitude) {
                            continue;
                        }
                        let Some(star) = pack(LAYER, cell, rank) else {
                            continue;
                        };
                        let address = Address { galaxy, star };
                        let kinds = make(SYSTEMS, address)
                            .map(|far| far.reached.system.planets)
                            .unwrap_or_default();
                        if kinds.iter().any(|p| p.kind == crate::PlanetKind::Viable) {
                            return Some(address);
                        }
                        if second.is_none() && !kinds.is_empty() {
                            second = Some(address);
                        }
                    }
                }
            }
        }
    }
    second
}

/// A place of another galaxy the navigation proposes by name.
pub struct Landfall {
    pub en: &'static str,
    pub fr: &'static str,
    pub system: usize,
}

/// The places to start from in Andromeda, found once.
pub fn landfalls() -> &'static [Landfall] {
    static ALL: OnceLock<Vec<Landfall>> = OnceLock::new();
    ALL.get_or_init(|| {
        andromeda::LANDFALLS
            .iter()
            .filter_map(|(en, fr, near)| {
                let galaxy = Galaxy::Andromeda;
                let address = match near {
                    Some(near) => welcoming(galaxy, *near)?,
                    None => Address {
                        galaxy,
                        star: HEART,
                    },
                };
                Some(Landfall {
                    en,
                    fr,
                    system: number(address)?,
                })
            })
            .chain(andromeda::SEEN.iter().filter_map(|(en, fr, name)| {
                let known = known::of(Galaxy::Andromeda).find(|k| k.name == *name)?;
                Some(Landfall {
                    en,
                    fr,
                    system: number(Address::known(known, 0))?,
                })
            }))
            .collect()
    })
}

/// The place to start from in a galaxy of the catalogue, or in one that is made: found once.
pub fn landfall(galaxy: Galaxy) -> Option<usize> {
    static FOUND: OnceLock<Mutex<HashMap<Galaxy, Option<usize>>>> = OnceLock::new();
    let found = FOUND.get_or_init(Default::default);
    let known = || found.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(system) = known().get(&galaxy) {
        return *system;
    }
    let system = (galaxy.shape())
        // (The faintest have next to no stars but in their middle.)
        .and_then(|shape| welcoming(galaxy, shape.landfall).or_else(|| welcoming(galaxy, [0.0; 3])))
        .and_then(number);
    known().insert(galaxy, system);
    system
}

/// The great galaxies nearest to a place, real and made, but the one it is in, as many at most and
/// none fainter than so many Suns: the nearest first, each with its distance in light years.
pub fn great_round(place: [f64; 3], many: usize, light: f64) -> Vec<(Galaxy, f64)> {
    let here = Galaxy::at(place);
    let apart = |at: [f64; 3]| length([0, 1, 2].map(|k| at[k] - place[k]));
    let absolute = 4.83 - 2.5 * light.log10();
    let listed = (galaxies::all().iter())
        .map(|e| (Galaxy::Listed(e.id), apart(e.centre), e.light()))
        .filter(|(_, far, shines)| *far < beyond::SEEN && *shines >= light)
        .map(|(g, far, _)| (g, far));
    let made = beyond::around(place, beyond::SEEN)
        .filter(|s| s.absolute <= absolute)
        .map(|s| (s.galaxy, apart(s.at)));
    let home = Galaxy::MilkyWay.shape().map(|s| apart(s.centre));
    let home = (home.into_iter())
        .filter(|far| *far < beyond::SEEN)
        .map(|far| (Galaxy::MilkyWay, far));
    let mut all: Vec<_> = (home.chain(listed).chain(made))
        .filter(|(g, _)| Some(*g) != here)
        .collect();
    all.sort_by(|a, b| a.1.total_cmp(&b.1));
    all.truncate(many);
    all
}

/// Galaxies farther than any catalogue goes, to go to by name: in English, in French, how far they are
/// looked for, light years. (All one way, the empty one of the Great Bear, where Hubble looked.)
const HORIZONS: [(&str, &str, f64); 3] = [
    (
        "A billion light years away",
        "À un milliard d'années-lumière",
        1.0e9,
    ),
    ("Halfway to the edge", "À mi-chemin du bord", 23.0e9),
    (
        "The edge of the observable universe",
        "Le bord de l'univers observable",
        46.4e9,
    ),
];

/// The places to start from in them, found once.
pub fn horizons() -> &'static [Landfall] {
    static ALL: OnceLock<Vec<Landfall>> = OnceLock::new();
    ALL.get_or_init(|| {
        let way = crate::nav::sky_direction(189.2, 62.2);
        (HORIZONS.iter())
            .filter_map(|(en, fr, far)| {
                let system = landfall(beyond::great(way, *far)?)?;
                Some(Landfall { en, fr, system })
            })
            .collect()
    })
}

/// How the numbers of here travel and are kept: as addresses. The others stay the plain numbers
/// they always were, so what was saved before is read as it was.
pub mod wire {
    use super::{
        Address, BEACONS, FIRST_MOON, SLOTS, SYSTEMS, address, first_beacon, number, slot,
    };
    use serde::de::{Error, Visitor};
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    fn write_beacon(beacon: u32) -> Option<String> {
        let (system, slot) = slot(beacon)?;
        Some(format!("{}:{slot}", address(system)?))
    }

    fn read_beacon(text: &str) -> Option<u32> {
        let (star, slot) = text.split_once(':')?;
        let system = number(star.parse::<Address>().ok()?)?;
        let slot: u32 = slot.parse().ok()?;
        (slot < SLOTS.min(FIRST_MOON + 64)).then(|| first_beacon(system) + slot)
    }

    fn read_system(text: &str) -> Option<u32> {
        u32::try_from(number(text.parse::<Address>().ok()?)?).ok()
    }

    /// A number below `end`, or an address `read` makes one of.
    struct Either {
        end: u32,
        read: fn(&str) -> Option<u32>,
    }

    impl Visitor<'_> for Either {
        type Value = u32;

        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            f.write_str("a number or an address")
        }

        fn visit_u64<E: Error>(self, n: u64) -> Result<u32, E> {
            (u32::try_from(n).ok())
                .filter(|n| *n < self.end)
                .ok_or_else(|| E::custom("no such number"))
        }

        fn visit_i64<E: Error>(self, n: i64) -> Result<u32, E> {
            self.visit_u64(u64::try_from(n).map_err(E::custom)?)
        }

        fn visit_str<E: Error>(self, text: &str) -> Result<u32, E> {
            (self.read)(text).ok_or_else(|| E::custom("no such address"))
        }
    }

    /// A beacon.
    pub mod beacon {
        use super::*;

        pub fn serialize<S: Serializer>(beacon: &u32, to: S) -> Result<S::Ok, S::Error> {
            match write_beacon(*beacon) {
                Some(text) => to.serialize_str(&text),
                None => to.serialize_u32(*beacon),
            }
        }

        pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<u32, D::Error> {
            from.deserialize_any(Either {
                end: BEACONS,
                read: read_beacon,
            })
        }
    }

    /// A system.
    pub mod system {
        use super::*;

        pub fn serialize<S: Serializer>(system: &u32, to: S) -> Result<S::Ok, S::Error> {
            match address(*system as usize) {
                Some(address) => to.serialize_str(&address.to_string()),
                None => to.serialize_u32(*system),
            }
        }

        pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<u32, D::Error> {
            from.deserialize_any(Either {
                end: SYSTEMS as u32,
                read: read_system,
            })
        }
    }

    #[derive(Serialize, Deserialize)]
    struct One(#[serde(with = "beacon")] u32);

    /// Some beacons.
    pub mod beacons {
        use super::*;

        pub fn serialize<S: Serializer>(all: &[u32], to: S) -> Result<S::Ok, S::Error> {
            to.collect_seq(all.iter().map(|b| One(*b)))
        }

        pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<Vec<u32>, D::Error> {
            let all = Vec::<One>::deserialize(from)?;
            Ok(all.into_iter().map(|b| b.0).collect())
        }
    }

    /// Some beacons, or nothing said of them.
    pub mod maybe_beacons {
        use super::*;

        pub fn serialize<S: Serializer>(all: &Option<Vec<u32>>, to: S) -> Result<S::Ok, S::Error> {
            let all: Option<Vec<One>> =
                (all.as_ref()).map(|all| all.iter().map(|b| One(*b)).collect());
            all.serialize(to)
        }

        pub fn deserialize<'de, D: Deserializer<'de>>(
            from: D,
        ) -> Result<Option<Vec<u32>>, D::Error> {
            let all = Option::<Vec<One>>::deserialize(from)?;
            Ok(all.map(|all| all.into_iter().map(|b| b.0).collect()))
        }
    }
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn length(p: [f64; 3]) -> f64 {
    dot(p, p).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nav::{Frame, Nav};

    #[test]
    fn a_star_is_the_same_by_its_address_as_in_the_sky() {
        let sun = seen_from([0.0; 3], 5.0);
        assert!(sun.len() > 300, "{}", sun.len());
        for seen in sun.iter().step_by(40) {
            let place = seen.address.place().unwrap();
            for k in 0..3 {
                assert!((place[k] - seen.way[k]).abs() < 1e-4);
            }
            let text = seen.address.to_string();
            assert_eq!(text.parse(), Ok(seen.address), "{text}");
        }
    }

    /// The same count of stars as the real sky has: the model is put to the test where we know.
    #[test]
    fn the_made_sky_round_the_sun_is_as_full_as_the_real_one() {
        let made = seen_from([0.0; 3], 6.5);
        // Those of the shipped catalogue, which has them all that bright.
        let catalog = stars::Catalog::parse(stars::BRIGHT).unwrap();
        for limit in [3.0, 4.5, 6.5] {
            let real = (catalog.stars())
                .filter(|s| s.id != stars::SUN && s.magnitude_from([0.0; 3]) < limit)
                .count() as f64;
            let ours = made.iter().filter(|s| s.magnitude < limit).count() as f64;
            println!("magnitude {limit}: {real} real, {ours} made");
            assert!(
                (0.5..2.0).contains(&(ours / real)),
                "{limit}: {ours} {real}"
            );
        }
    }

    /// In the very middle of a galaxy there are more stars than can be shown.
    #[test]
    fn the_heart_of_a_galaxy_is_crowded_but_not_without_end() {
        let shape = Galaxy::Andromeda.shape().unwrap();
        let started = std::time::Instant::now();
        let seen = seen_from(shape.centre, 8.5);
        println!(
            "{} seen from the heart in {:?}",
            seen.len(),
            started.elapsed()
        );
        assert!((30_000..LAYERS.len() * (MOST_OF_A_LAYER + FULL as usize)).contains(&seen.len()));
    }

    #[test]
    fn galaxies_lie_where_they_are() {
        let sun = [0.0; 3];
        let ours = Galaxy::MilkyWay.shape().unwrap();
        let p = ours.within(sun);
        assert!((p[0] + milkyway::SUN_FROM_CENTRE).abs() < 1.0, "{p:?}");
        assert_eq!(Galaxy::at(sun), Some(Galaxy::MilkyWay));
        let theirs = Galaxy::Andromeda.shape().unwrap();
        assert_eq!(Galaxy::at(theirs.centre), Some(Galaxy::Andromeda));
        assert_eq!(Galaxy::at(theirs.centre.map(|c| c / 2.0)), None);
        for shape in [ours, theirs] {
            let there = shape.within(shape.out([1_000.0, -2_000.0, 300.0]));
            assert!((there[1] + 2_000.0).abs() < 1e-3);
        }
    }

    #[test]
    fn places_of_andromeda_travel_by_their_address() {
        let nav = Nav::new();
        let falls = landfalls();
        let named = andromeda::LANDFALLS.len() + andromeda::SEEN.len();
        assert_eq!(falls.len(), named);
        for fall in falls {
            let star = nav.star_beacon(fall.system).unwrap();
            assert_eq!(nav.beacon(star).unwrap().system, fall.system);
            for (id, _) in nav.beacons_of(fall.system) {
                let frames = [
                    Frame::Beacon(id),
                    Frame::Open {
                        system: fall.system as u32,
                        planet: None,
                        at: [1, 2, 3],
                    },
                ];
                for frame in frames {
                    assert_eq!(nav.system_of(frame), fall.system);
                    let text = serde_json::to_string(&frame).unwrap();
                    assert!(text.contains("\"2."), "{text}");
                    assert_eq!(serde_json::from_str::<Frame>(&text).unwrap(), frame);
                }
            }
            let far = length(nav_position(fall.system));
            assert!((2.3e6..2.8e6).contains(&far), "{} {far}", fall.en);
        }
        // Through a message, whose tag serde looks for first.
        let to = nav.star_beacon(falls[0].system).unwrap();
        let leap = crate::ClientMessage::Leap { ship: 1, to };
        let line = crate::encode(&leap);
        assert_eq!(crate::decode::<crate::ClientMessage>(&line).unwrap(), leap);
    }

    fn nav_position(system: usize) -> [f64; 3] {
        crate::nav::catalog_position(system)
    }

    #[test]
    fn what_was_saved_is_read_as_before_and_nonsense_is_refused() {
        let old = "{\"Beacon\":29}";
        assert_eq!(
            serde_json::from_str::<Frame>(old).unwrap(),
            Frame::Beacon(29)
        );
        assert_eq!(serde_json::to_string(&Frame::Beacon(29)).unwrap(), old);
        for bad in [
            "2147483648",
            "\"\"",
            "\"2.zz\"",
            "\"2.A:0\"",
            "\"7.1:0\"",
            "\"2.1:99\"",
        ] {
            let text = format!("{{\"Beacon\":{bad}}}");
            assert!(serde_json::from_str::<Frame>(&text).is_err(), "{bad}");
        }
        // An address where there is no star: no place at all.
        let nowhere: Frame = serde_json::from_str("{\"Beacon\":\"2.1:0\"}").unwrap();
        let Frame::Beacon(id) = nowhere else {
            panic!("a beacon")
        };
        assert!(Nav::new().beacon(id).is_none());
    }
}
