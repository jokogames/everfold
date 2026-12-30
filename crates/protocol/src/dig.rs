//! Digging: the ground of a world as something one takes from a little at a time.
//!
//! The ground is blocks ([`crate::terrain`]) until someone digs. What is dug is not blocks taken
//! off but strokes: each a small ball of rock gone, wherever it was struck. The rock there is a
//! density, solid where it is above zero; the strokes are cut out of it, melted a little into each
//! other, and what is left is drawn smooth (the client's `dig.rs`). Only the strokes are kept and
//! sent; they may be taken in any order, and at whatever grain the rock is drawn.
//!
//! Strokes are kept by plot: the columns of one chunk of the ground at its finest, sixteen metres
//! a side, in the frame of the ground at its middle. The veins ([`Rock::vein`]) follow from the
//! world's seed and what it is made of ([`crate::minerals`]). Where many meet is a lode: a mound
//! of bare rock above ground, and under it a seam that winds down, its mineral rarer the deeper.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::PlanetKind;
use crate::minerals::{Makeup, Mineral};
use crate::nav::{Frame, Site, conjugate, rotate};
use crate::orbit::{self, V3};
use crate::procgen::Rng;
use crate::terrain::{BLOCK, CHUNK, Terrain, face_direction, face_of, noise};

/// The rock is looked at every so many metres: what is drawn, and what is counted.
pub const LATTICE: f64 = 0.125;
/// Nobody digs deeper than this under the ground, metres.
pub const DEEPEST: f64 = 60.0;
/// Strokes are placed to this, metres.
const STEP: f64 = 1.0 / 32.0;
/// How far a stroke is felt beyond its own radius, metres.
const MARGIN: f64 = 0.2;
/// How sharply strokes melt into each other: the higher, the sharper.
const MELT: f64 = 15.0;
/// Strokes kept in a plot, at most.
pub const MOST_STROKES: usize = 20_000;

/// A tile of the ground, eight plots a side: what a game asks the strokes of at once.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Tile {
    #[serde(with = "crate::universe::wire::beacon")]
    pub body: u32,
    pub face: u8,
    pub x: u32,
    pub y: u32,
}

/// A plot of ground: one chunk of the finest columns.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Plot {
    #[serde(with = "crate::universe::wire::beacon")]
    pub body: u32,
    pub face: u8,
    pub x: u32,
    pub y: u32,
}

impl Plot {
    /// The plot a column of the ground is in.
    pub fn of(frame: Frame) -> Option<Plot> {
        let Frame::Ground { body, face, cell } = frame else {
            return None;
        };
        Some(Plot {
            body,
            face,
            x: cell[0] / CHUNK,
            y: cell[1] / CHUNK,
        })
    }

    /// The frame its strokes are placed in: the ground's, at its middle.
    pub fn frame(self) -> Frame {
        Frame::Ground {
            body: self.body,
            face: self.face,
            cell: [self.x * CHUNK + CHUNK / 2, self.y * CHUNK + CHUNK / 2],
        }
    }

    pub fn tile(self) -> Tile {
        Tile {
            body: self.body,
            face: self.face,
            x: self.x / 8,
            y: self.y / 8,
        }
    }

    /// Whether it is one of that world's, and has neighbours all round on its face of the cube.
    pub fn is_sound(self, terrain: &Terrain) -> bool {
        let across = Terrain::columns(terrain.deepest()) / CHUNK;
        let within = |k: u32| k >= 1 && k + 1 < across;
        self.face < 6 && within(self.x) && within(self.y)
    }

    /// It and the eight round it: a stroke by its edge is felt over there.
    pub fn around(self) -> impl Iterator<Item = Plot> {
        (0..9u32).filter_map(move |k| {
            Some(Plot {
                x: (self.x + k % 3).checked_sub(1)?,
                y: (self.y + k / 3).checked_sub(1)?,
                ..self
            })
        })
    }
}

/// What one digs with.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum Tool {
    /// Struck: a bite of rock, its edges broken.
    #[default]
    Pick,
    /// Held: a small smooth hollow, again and again.
    Laser,
    /// A ship's, from over an asteroid or a comet: most of what it digs goes up in vapour.
    Ship,
    /// Nobody's: what nothing holds any more comes down.
    Fallen,
}

impl Tool {
    /// How much rock it takes at once: a ball of this radius, metres.
    pub fn radius(self) -> f64 {
        match self {
            Tool::Pick => 0.45,
            Tool::Laser => 0.3,
            Tool::Ship => 1.5,
            Tool::Fallen => 0.22,
        }
    }

    /// How far from its middle a stroke changes anything, metres.
    pub fn felt(self) -> f64 {
        self.radius() * 1.2 + MARGIN
    }

    /// From how far, metres from the eyes.
    pub fn reach(self) -> f32 {
        match self {
            Tool::Pick => 3.6,
            Tool::Laser => 9.0,
            Tool::Ship => crate::rules::MINING_RANGE,
            Tool::Fallen => 0.0,
        }
    }

    /// Seconds between two strokes.
    pub fn pace(self) -> f64 {
        match self {
            Tool::Pick => 0.45,
            Tool::Laser => 0.2,
            Tool::Ship => 0.3,
            Tool::Fallen => 0.0,
        }
    }

    /// Of so many points of rock dug, one is kept.
    pub fn waste(self) -> u32 {
        match self {
            Tool::Pick | Tool::Laser | Tool::Fallen => 1,
            Tool::Ship => 20,
        }
    }
}

/// A ball of rock gone: its middle, in the plot's frame, in thirty-seconds of a metre, and the
/// tool that took it.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Stroke(pub i16, pub i16, pub i16, pub Tool);

impl Stroke {
    /// None when it is too far from the plot's middle to be one of its strokes.
    pub fn new(at: V3, tool: Tool) -> Option<Self> {
        let [x, y, z] = at.map(|v| (v / STEP).round());
        let fits = [x, y, z].iter().all(|v| v.abs() < 32_000.0);
        fits.then_some(Stroke(x as i16, y as i16, z as i16, tool))
    }

    pub fn at(self) -> V3 {
        [self.0, self.1, self.2].map(|v| f64::from(v) * STEP)
    }
}

/// A column of the ground at its finest, or at the lattice's own grain where the ground is finer than
/// that ([`Rock::per`]), counted over the whole face.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Fine(pub [i64; 2]);

/// Regions of the ground, each with a lode or none, are this power of two of columns a side.
const SPAN: u32 = 8;
/// Out of a hundred, so many have one.
const OFTEN: u64 = 45;
/// How far a lode keeps from its region's edges, columns: all of it is in its region.
const KEEP: u32 = 44;

/// A place where veins meet.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lode {
    /// The ground at its middle.
    pub frame: Frame,
    pub seed: u64,
    /// How wide its mound is and how high it stands, metres.
    pub wide: f64,
    pub high: f64,
    /// Its minerals, and how deep one gives way to the next.
    pub minerals: [Mineral; 3],
    pub turns: [f64; 2],
}

impl Lode {
    /// How far its seam is aside of its middle, so deep: it winds as it goes down.
    pub fn winds(&self, deep: f64) -> [f64; 2] {
        [11, 12].map(|k| {
            noise(self.seed.wrapping_add(k), [deep / 11.0, 0.37, 0.71])
                * 9.0
                * (deep / 10.0).min(1.0)
        })
    }
}

/// The lode of a region of a world, if it has one there.
fn lode_in(
    terrain: &Terrain,
    makeup: &Makeup,
    body: u32,
    face: u8,
    a: u32,
    b: u32,
) -> Option<Lode> {
    let regions = Terrain::columns(terrain.deepest()) >> SPAN;
    // (The outermost ones have no neighbours on their face.)
    if a == 0 || b == 0 || a + 1 >= regions || b + 1 >= regions {
        return None;
    }
    let mut rng = Rng::new(
        terrain.seed
            ^ 0x10DE_10DE
            ^ (u64::from(a) << 32 | u64::from(b)).wrapping_mul(0x9FB2_1C65_1E98_DF25)
            ^ u64::from(face).wrapping_mul(0xA24B_AED4_963E_E407),
    );
    if rng.next_u64() % 100 >= OFTEN {
        return None;
    }
    let room = u64::from((1u32 << SPAN) - 2 * KEEP);
    let mut spot = |k: u32| (k << SPAN) + KEEP + (rng.next_u64() % room) as u32;
    let cell = [spot(a), spot(b)];
    let deepest = terrain.deepest();
    let (dir, _, ground) = terrain.column(deepest, face, i64::from(cell[0]), i64::from(cell[1]));
    if (terrain.ocean && ground < 3.0)
        || crate::town::away(terrain, dir).is_some_and(|far| far < TOWN)
        || crate::caves::near_a_cave(terrain, dir, 40.0)
    {
        return None;
    }
    // The first of a list is the commonest.
    let mut one = |of: &[Mineral]| {
        let k = (rng.unit().powf(1.5) * of.len() as f32) as usize;
        of[k.min(of.len() - 1)]
    };
    let minerals = [one(makeup.near), one(makeup.middle), one(makeup.deep)];
    Some(Lode {
        frame: Frame::Ground { body, face, cell },
        minerals,
        wide: rng.range64(3.5, 6.0),
        high: rng.range64(1.4, 2.8),
        turns: [rng.range64(6.0, 13.0), rng.range64(24.0, 38.0)],
        seed: rng.next_u64(),
    })
}

/// Pockets of gas: one at most in a cell of so many metres (and columns) a side, in so many out of
/// a hundred, and none less deep than this.
const POCKET_CELL: f64 = 4.0;
const POCKET_COLUMNS: i64 = (POCKET_CELL / BLOCK) as i64;
const POCKETS: u64 = 11;
const POCKETS_UNDER: f64 = 5.0;

/// Geodes: one at most in a plot's width and as much of its depth, in so many out of a hundred, the
/// ground's top this far over its middle at least, metres.
const GEODE_HIGH: f64 = 16.0;
const GEODES: u64 = 17;
const GEODES_UNDER: f64 = 14.0;
/// How thick the mineral is round one, metres.
const SHELL: f64 = 0.5;

/// A hollow in the rock lined with crystals: some are caves one walks in.
#[derive(Clone, Debug)]
pub struct Geode {
    /// Its middle, in the plot's frame; how high that is; how wide it is on average, metres.
    pub at: V3,
    pub height: f64,
    pub wide: f64,
    pub mineral: Mineral,
    seed: u64,
    crystals: Vec<Crystal>,
}

/// A six-sided needle: from its foot in the wall, along, and two ways across.
#[derive(Clone, Debug)]
struct Crystal {
    foot: V3,
    along: V3,
    across: [V3; 3],
    long: f64,
    thick: f64,
}

impl Crystal {
    /// How far within it a point is.
    fn within(&self, at: V3) -> f64 {
        let off = orbit::sub(at, self.foot);
        let s = orbit::dot(off, self.along);
        if s < -0.8 || s > self.long {
            return -1.0;
        }
        let point = ((self.long - s) / (self.long * 0.28)).min(1.0);
        let far = (self.across.iter())
            .map(|a| orbit::dot(off, *a).abs())
            .fold(0.0, f64::max);
        self.thick * point - far
    }
}

impl Geode {
    /// Whether one may stand in it.
    pub fn is_cave(&self) -> bool {
        self.wide > 4.0
    }

    /// How far a point is from its hollow: below zero inside, its crystals left out.
    fn far(&self, at: V3) -> f64 {
        let off = orbit::sub(at, self.at);
        let far = orbit::length(off);
        if far > self.wide * 1.3 + 2.0 {
            return far - self.wide * 1.15;
        }
        let way = orbit::scale(off, 1.4 / far.max(0.01));
        far - self.wide * (1.0 + 0.15 * noise(self.seed, way))
    }

    /// How far within its wall a point is, for a scanner: a thick shell.
    pub fn shell(&self, at: V3) -> f64 {
        0.4 - self.far(at).abs()
    }

    fn crystal(&self, at: V3) -> f64 {
        (self.crystals.iter())
            .map(|c| c.within(at))
            .fold(-1.0, f64::max)
    }
}

/// How far from a city's middle its ground is its people's, metres.
pub const TOWN: f64 = 1_200.0;

/// The lodes within `reach` metres of a direction, or a little farther.
pub fn lodes_near(terrain: &Terrain, makeup: &Makeup, body: u32, dir: V3, reach: f64) -> Vec<Lode> {
    let (face, cell) = terrain.cell_of(dir);
    let wide = f64::from(1u32 << SPAN) * BLOCK;
    let round = (reach / wide).ceil() as i64;
    let mut found = Vec::new();
    for da in -round..=round {
        for db in -round..=round {
            let a = i64::from(cell[0] >> SPAN) + da;
            let b = i64::from(cell[1] >> SPAN) + db;
            if let (Ok(a), Ok(b)) = (u32::try_from(a), u32::try_from(b)) {
                found.extend(lode_in(terrain, makeup, body, face, a, b));
            }
        }
    }
    found
}

/// What the scanner hears through the rock.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Echo {
    Vein(Mineral),
    Geode(Mineral),
    /// A geode one may walk in.
    Cave(Mineral),
    Gas,
}

/// So near, metres, one hears the pockets of gas.
pub const GAS_HEARD: f64 = 12.0;

/// What there is within `hears` metres of a point of the ground (from the world's centre), nearest
/// first, and where: from the centre too.
pub fn echoes(
    terrain: &Terrain,
    makeup: &Makeup,
    body: u32,
    from: V3,
    hears: f64,
) -> Vec<(Echo, V3)> {
    let mut found: Vec<(Echo, V3)> = Vec::new();
    let dir = orbit::scale(from, 1.0 / orbit::length(from));
    for lode in lodes_near(terrain, makeup, body, dir, hears) {
        let (foot, _) = Site::new(*terrain, lode.frame).placed();
        let [a, b] = lode.turns;
        // (In the frame of the plot its seam is drawn in.)
        let Some(plot) = Plot::of(lode.frame) else {
            continue;
        };
        let site = Site::new(*terrain, plot.frame());
        let (origin, turned) = site.placed();
        let middle = rotate(conjugate(turned), orbit::sub(foot, origin));
        for (mineral, deep) in lode
            .minerals
            .into_iter()
            .zip([a / 2.0, (a + b) / 2.0, b + 5.0])
        {
            let [x, z] = lode.winds(deep);
            let at = orbit::add(middle, [x, -deep, z]);
            found.push((Echo::Vein(mineral), orbit::add(origin, rotate(turned, at))));
        }
    }
    // The plots about.
    let (face, cell) = terrain.cell_of(dir);
    let round = (hears / (f64::from(CHUNK) * BLOCK)).ceil() as i64;
    for dx in -round..=round {
        for dy in -round..=round {
            let side = |k: usize, d: i64| u32::try_from(i64::from(cell[k] / CHUNK) + d);
            let (Ok(x), Ok(y)) = (side(0, dx), side(1, dy)) else {
                continue;
            };
            let plot = Plot { body, face, x, y };
            if !plot.is_sound(terrain) {
                continue;
            }
            let rock = Rock::new(terrain, makeup, plot);
            for geode in rock.geodes() {
                let echo = if geode.is_cave() {
                    Echo::Cave(geode.mineral)
                } else {
                    Echo::Geode(geode.mineral)
                };
                found.push((echo, rock.from_centre(geode.at)));
            }
            if dx.abs() <= 1 && dy.abs() <= 1 {
                let here = rotate(conjugate(rock.turn), orbit::sub(from, rock.foot));
                for (at, height, wide) in rock.pockets_near(here, GAS_HEARD) {
                    let p = rock.locate(at);
                    let there = rock.ground(p.fine) - height > POCKETS_UNDER + 1.0;
                    let at = rock.from_centre(at);
                    if there && wide > 0.4 && !found.iter().any(|f| f.1 == at) {
                        found.push((Echo::Gas, at));
                    }
                }
            }
        }
    }
    let far = |at: &V3| orbit::length(orbit::sub(*at, from));
    found.retain(|(_, at)| far(at) < hears);
    found.sort_by(|a, b| far(&a.1).total_cmp(&far(&b.1)));
    found
}

/// The rock of a plot, before anyone dug it.
#[derive(Clone)]
pub struct Rock {
    pub plot: Plot,
    terrain: Terrain,
    makeup: Makeup,
    foot: V3,
    turn: [f64; 4],
    /// The lode of its region, and where its middle is in the plot's frame.
    lode: Option<(Lode, V3)>,
    /// The geodes under it, from the highest.
    geodes: Vec<Geode>,
}

/// A point of a plot: which column it is in (counted over the whole face), of those that name places
/// and of the ground's own, how high it is above the mean radius, and where in the plot's frame.
#[derive(Clone, Copy, Debug)]
pub struct Point {
    pub column: [i64; 2],
    pub fine: Fine,
    pub height: f64,
    pub at: V3,
}

/// What a bit of rock is: a mineral, and how far within its vein (metres; below zero, how far out
/// of it).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vein {
    pub mineral: Mineral,
    pub within: f64,
}

impl Rock {
    pub fn new(terrain: &Terrain, makeup: &Makeup, plot: Plot) -> Self {
        let site = Site::new(*terrain, plot.frame());
        let (foot, turn) = site.placed();
        let region = [(plot.x * CHUNK) >> SPAN, (plot.y * CHUNK) >> SPAN];
        let lode = lode_in(terrain, makeup, plot.body, plot.face, region[0], region[1])
            .and_then(|lode| {
                let (at, _) = site.seen_from_here(lode.frame)?;
                Some((lode, at.map(f64::from)))
            })
            // (Out of reach of all of it, mound and seam.)
            .filter(|(_, at)| at[0].hypot(at[2]) < 40.0);
        let mut rock = Rock {
            plot,
            terrain: *terrain,
            makeup: *makeup,
            foot,
            turn,
            lode,
            geodes: Vec::new(),
        };
        let top = rock.top([plot.x, plot.y].map(|k| i64::from(k * CHUNK + CHUNK / 2)));
        let slice = |depth: f64| ((top - depth) / GEODE_HIGH).floor() as i64;
        rock.geodes = (slice(DEEPEST)..=slice(GEODES_UNDER))
            .rev()
            .filter_map(|k| rock.geode_of(k, top))
            .collect();
        rock
    }

    /// Whether a lode's mound stands on it.
    pub fn mounded(&self) -> bool {
        self.lode.is_some_and(|(lode, at)| {
            let half = f64::from(CHUNK) * BLOCK * 0.62;
            at[0].abs() < half + lode.wide && at[2].abs() < half + lode.wide
        })
    }

    pub fn lode(&self) -> Option<&Lode> {
        self.lode.as_ref().map(|(lode, _)| lode)
    }

    /// The same, and where its middle is in the plot's frame.
    pub fn lode_at(&self) -> Option<(Lode, V3)> {
        self.lode
    }

    /// Whether the veins at a point so deep are its lode's.
    pub fn by_its_lode(&self, at: V3, depth: f64) -> bool {
        self.lode.is_some_and(|(lode, middle)| {
            let [x, z] = lode.winds(depth.max(0.0));
            (at[0] - middle[0] - x).hypot(at[2] - middle[2] - z) < lode.wide + 1.0
        })
    }

    /// A point of the plot's frame, from the world's centre.
    pub fn from_centre(&self, at: V3) -> V3 {
        orbit::add(self.foot, rotate(self.turn, at))
    }

    /// The point of the ground's lattice so many columns (and parts of one) across the face, so high
    /// above the mean radius.
    pub fn point(&self, across: [f64; 2], height: f64) -> Point {
        let n = f64::from(Terrain::columns(self.terrain.deepest()));
        let [s, t] = across.map(|k| k / n * 2.0 - 1.0);
        let out = orbit::scale(
            face_direction(self.plot.face, s, t),
            self.terrain.radius + height,
        );
        Point {
            column: across.map(|k| k.floor() as i64),
            fine: self.fine(across),
            height,
            at: rotate(conjugate(self.turn), orbit::sub(out, self.foot)),
        }
    }

    /// The point somewhere in the plot's frame.
    pub fn locate(&self, at: V3) -> Point {
        let out = self.from_centre(at);
        let far = orbit::length(out);
        let (_, s, t) = face_of(orbit::scale(out, 1.0 / far));
        let n = f64::from(Terrain::columns(self.terrain.deepest()));
        let across = [s, t].map(|k| (k + 1.0) * 0.5 * n);
        Point {
            column: across.map(|k| k.floor() as i64),
            fine: self.fine(across),
            height: far - self.terrain.radius,
            at,
        }
    }

    /// The plot a point is over.
    pub fn plot_under(&self, at: V3) -> Plot {
        let [i, j] = self.locate(at).column;
        let of = |k: i64| (k.max(0) as u32) / CHUNK;
        Plot {
            x: of(i),
            y: of(j),
            ..self.plot
        }
    }

    /// How many times the ground's blocks are halved here: no finer than the lattice.
    fn halved(&self) -> u8 {
        self.terrain.fine.min((BLOCK / LATTICE).log2() as u8)
    }

    /// How many of the ground's own columns there are along the side of one that names a place.
    pub fn per(&self) -> i64 {
        1 << self.halved()
    }

    /// The ground's own column so many columns (and parts of one) across the face.
    pub fn fine(&self, across: [f64; 2]) -> Fine {
        Fine(across.map(|k| (k * self.per() as f64).floor() as i64))
    }

    /// How high the ground stands above the mean radius, there.
    pub fn ground(&self, Fine([i, j]): Fine) -> f64 {
        let level = self.terrain.deepest() + self.halved();
        self.terrain.column(level, self.plot.face, i, j).1
    }

    /// How high a column of those that name places stands above the mean radius: about where the
    /// ground is.
    pub fn top(&self, column: [i64; 2]) -> f64 {
        self.terrain
            .column(self.terrain.deepest(), self.plot.face, column[0], column[1])
            .1
    }

    /// How far inside the mound of its lode a point is (below zero, outside).
    fn mound(&self, at: V3) -> f64 {
        let Some((lode, middle)) = self.lode else {
            return -1.0;
        };
        let off = orbit::sub(at, middle);
        let far = off[0].hypot(off[2]);
        if far > lode.wide || off[1] > lode.high + 1.5 || off[1] < -8.0 {
            return -1.0;
        }
        let grain = |k: u64, s: f64| noise(lode.seed.wrapping_add(k), off.map(|v| v / s));
        let slope = 1.0 - (far / lode.wide).powi(2);
        let top = lode.high * slope - 0.35 + (grain(1, 1.9) * 1.3 + grain(2, 0.7) * 0.4) * slope;
        // (Its sides are steep in places: height alone would tell too much.)
        (top - off[1]) * 0.6
    }

    /// The cell of a point among those that may hold a pocket of gas: as wide as a quarter of a plot,
    /// each keeping its own within it.
    fn cell(p: &Point) -> [i64; 3] {
        let [i, j] = p.column.map(|k| k.div_euclid(POCKET_COLUMNS));
        [i, j, (p.height / POCKET_CELL).floor() as i64]
    }

    /// The pocket of gas of a cell: its middle, how high it is above the mean radius, how wide.
    fn pocket_of(&self, cell: [i64; 3]) -> Option<(V3, f64, f64)> {
        let seed = self.terrain.seed ^ 0x6A5 ^ u64::from(self.plot.face) << 40;
        let of = |k: i64| (k as u64).wrapping_mul(0x9FB2_1C65_1E98_DF25);
        let seed = seed ^ of(cell[0]) ^ of(cell[1]).rotate_left(21) ^ of(cell[2]).rotate_left(42);
        let mut rng = Rng::new(seed);
        if rng.next_u64() % 100 >= POCKETS {
            return None;
        }
        let wide = rng.range64(0.9, 1.65);
        let room = POCKET_CELL / 2.0 - 0.3 - wide;
        let mut off = || rng.range64(-room, room);
        let columns = POCKET_COLUMNS as f64;
        let across = [cell[0], cell[1]].map(|k| (k as f64 + 0.5 + off() / POCKET_CELL) * columns);
        let height = (cell[2] as f64 + 0.5) * POCKET_CELL + off();
        let at = self.point(across, height).at;
        Some((at, height, wide * self.fits(across, height)))
    }

    /// Columns are narrower and askew away from the middle of a face: how much smaller a ball must
    /// be there to keep within its own.
    fn fits(&self, across: [f64; 2], height: f64) -> f64 {
        let at = self.point(across, height).at;
        let side = |k: usize| {
            let mut to = across;
            to[k] += 1.0;
            orbit::sub(self.point(to, height).at, at)
        };
        let (a, b) = (side(0), side(1));
        let (long, wider) = (orbit::length(a), orbit::length(b));
        let area = (long * wider).powi(2) - orbit::dot(a, b).powi(2);
        (area.max(0.0).sqrt() / long.max(wider) / BLOCK).min(1.0)
    }

    /// How far a point is from the pocket of gas about it (below zero, in it), if there is one:
    /// none near the ground, small under it.
    pub fn pocket(&self, p: &Point, top: f64) -> Option<f64> {
        let depth = top - p.height;
        if depth <= POCKETS_UNDER {
            return None;
        }
        let (at, _, wide) = self.pocket_of(Self::cell(p))?;
        let far = orbit::length(orbit::sub(p.at, at));
        Some(far - wide * ((depth - POCKETS_UNDER) / 3.0).min(1.0))
    }

    /// The pockets of gas that come within `reach` metres of a point of the plot: their middles, how
    /// high they are, how wide.
    pub fn pockets_near(&self, at: V3, reach: f64) -> Vec<(V3, f64, f64)> {
        let mut cells: Vec<[i64; 3]> = Vec::new();
        for k in 0..27 {
            let off = [k % 3, k / 3 % 3, k / 9].map(|k| f64::from(k - 1) * (reach + 1.6));
            let cell = Self::cell(&self.locate(orbit::add(at, off)));
            if !cells.contains(&cell) {
                cells.push(cell);
            }
        }
        cells
            .into_iter()
            .filter_map(|cell| self.pocket_of(cell))
            .filter(|(middle, _, wide)| orbit::length(orbit::sub(*middle, at)) < wide + reach)
            .collect()
    }

    /// The geode of the plot whose middle is in the k-th slice above the mean radius.
    fn geode_of(&self, k: i64, top: f64) -> Option<Geode> {
        let of = |k: i64| (k as u64).wrapping_mul(0x9FB2_1C65_1E98_DF25);
        let seed = self.terrain.seed ^ 0x6E0D ^ u64::from(self.plot.face) << 44;
        let mut rng = Rng::new(
            seed ^ of(self.plot.x.into())
                ^ of(self.plot.y.into()).rotate_left(23)
                ^ of(k).rotate_left(41),
        );
        if rng.next_u64() % 100 >= GEODES {
            return None;
        }
        // (Most as wide as a room, one in five a cave.)
        let wide = if rng.next_u64().is_multiple_of(5) {
            rng.range64(4.6, 6.0)
        } else {
            rng.range64(1.7, 3.2)
        };
        let middle = [self.plot.x, self.plot.y].map(|k| f64::from(k * CHUNK + CHUNK / 2));
        let height = (k as f64 + 0.5) * GEODE_HIGH;
        let wide = wide * self.fits(middle, height);
        if top - height - wide < GEODES_UNDER || top - height + wide > DEEPEST - 1.0 {
            return None;
        }
        let at = self.point(middle, height).at;
        let clear = [
            Mineral::Diamond,
            Mineral::Peridot,
            Mineral::Opal,
            Mineral::Gypsum,
            Mineral::Sulfur,
            Mineral::Salt,
            Mineral::Ice,
            Mineral::Copper,
            Mineral::Galena,
        ];
        // What grows as crystals of what there is down here, else the clearest there is anywhere.
        let there: Vec<Mineral> = (self.makeup.deep.iter())
            .chain(self.makeup.middle)
            .chain(self.makeup.near)
            .copied()
            .filter(|m| clear.contains(m))
            .collect();
        let mineral = match there.len() {
            0 => Mineral::Opal,
            n => there[(rng.unit().powf(1.4) * n as f32) as usize % n],
        };
        let count = (wide * wide * 2.2) as usize + 9;
        let crystals = (0..count)
            .map(|_| {
                let up = rng.range64(-1.0, 1.0);
                let turn = rng.range64(0.0, std::f64::consts::TAU);
                let flat = (1.0 - up * up).sqrt();
                let out = [turn.cos() * flat, up, turn.sin() * flat];
                let mut lean = || rng.range64(-0.55, 0.55);
                let along = [lean() - out[0], lean() - out[1], lean() - out[2]];
                let along = orbit::scale(along, 1.0 / orbit::length(along));
                let aside = if along[1].abs() < 0.8 {
                    [0.0, 1.0, 0.0]
                } else {
                    [1.0, 0.0, 0.0]
                };
                let a = orbit::cross(along, aside);
                let a = orbit::scale(a, 1.0 / orbit::length(a));
                let b = orbit::cross(along, a);
                let third = |k: f64| {
                    let (s, c) = (k * std::f64::consts::FRAC_PI_3).sin_cos();
                    orbit::add(orbit::scale(a, c), orbit::scale(b, s))
                };
                let small = rng.unit() as f64;
                Crystal {
                    foot: orbit::add(at, orbit::scale(out, wide * 1.05)),
                    along,
                    across: [third(0.0), third(1.0), third(2.0)],
                    long: wide * (0.28 + 0.5 * small * small),
                    thick: 0.15 + 0.08 * wide.sqrt() + 0.12 * small,
                }
            })
            .collect();
        Some(Geode {
            at,
            height,
            wide,
            mineral,
            seed: rng.next_u64(),
            crystals,
        })
    }

    pub fn geodes(&self) -> &[Geode] {
        &self.geodes
    }

    /// Everything hollow in the rock that comes within `reach` metres of a point: a ball round each.
    pub fn hollows_near(&self, at: V3, reach: f64) -> Vec<(V3, f64)> {
        let pockets = self.pockets_near(at, reach).into_iter();
        let mut found: Vec<(V3, f64)> = pockets.map(|(at, _, wide)| (at, wide)).collect();
        for geode in &self.geodes {
            let wide = geode.wide * 1.15;
            if orbit::length(orbit::sub(geode.at, at)) < wide + reach {
                found.push((geode.at, wide));
            }
        }
        found
    }

    /// The density of the rock at a point, nothing dug: above zero inside. `top`: the ground's over
    /// it ([`Rock::ground`]).
    pub fn solid(&self, p: &Point, top: f64) -> f64 {
        // The blocks' faces fall right between two points of the lattice.
        let mut blocks = (top - p.height).clamp(-LATTICE / 2.0, LATTICE / 2.0);
        if let Some(far) = self.pocket(p, top) {
            blocks = blocks.min(far);
        }
        for geode in &self.geodes {
            let far = geode.far(p.at);
            if far < LATTICE {
                blocks = blocks.min(far.max(geode.crystal(p.at)));
            }
        }
        let mound = self.mound(p.at);
        if mound <= -LATTICE {
            blocks
        } else {
            blocks.max(mound.min(0.5))
        }
    }

    /// The nearest vein at a point so deep under the ground (metres; above it, below zero), if one
    /// is about.
    pub fn vein(&self, at: V3, depth: f64) -> Option<Vein> {
        let out = self.from_centre(at);
        let seed = self.terrain.seed ^ 0x7E11;
        let n = |k: u64, s: f64| noise(seed.wrapping_add(k), out.map(|v| v / s));
        let deep = depth.max(0.0);
        let blur = n(9, 2.5) * 2.0;
        for geode in &self.geodes {
            let far = geode.far(at);
            if far < SHELL + 0.4 {
                // Its crystals, all of it (2: a whole crystal, not a vein), and patches of its walls.
                let within = if geode.crystal(at) > -0.16 {
                    2.0
                } else {
                    (n(3, 0.9) - 0.12).min(SHELL + n(4, 0.6) * 0.2 - far)
                };
                return Some(Vein {
                    mineral: geode.mineral,
                    within,
                });
            }
        }
        if let Some((lode, middle)) = self.lode {
            let [x, z] = lode.winds(deep);
            let dx = at[0] - middle[0] - x;
            let dz = at[2] - middle[2] - z;
            let far = dx.hypot(dz);
            let reach = lode.wide + 1.0;
            if far < reach {
                let open = 1.0 - far / reach;
                let trunk = 0.6 + 0.45 * noise(lode.seed.wrapping_add(13), [deep / 3.5, 0.2, 0.6]);
                let seam = trunk + n(3, 0.9) * 0.35 - far;
                let web = n(4, 3.1).hypot(n(5, 3.1));
                let web = (0.26 * open.sqrt() - web) * 2.0 + n(6, 0.45) * 0.05;
                let d = depth + blur;
                let which = lode.turns.iter().filter(|t| d > **t).count();
                return Some(Vein {
                    mineral: lode.minerals[which],
                    within: seam.max(web),
                });
            }
        }
        // Elsewhere, thin and scattered: the commonest there is.
        let rich = n(20, 38.0);
        if rich < -0.05 {
            return None;
        }
        let web = n(21, 7.0).hypot(n(22, 7.0));
        let list = if depth + blur < 12.0 {
            self.makeup.near
        } else if depth + blur < 34.0 {
            self.makeup.middle
        } else {
            self.makeup.deep
        };
        Some(Vein {
            mineral: list[usize::from(n(23, 55.0) > 0.12).min(list.len() - 1)],
            within: (0.045 + 0.06 * rich.max(0.0) - web) * 4.2,
        })
    }

    /// How far a point so deep is from the lode's thorium, metres, if that is what is there.
    pub fn thorium(&self, at: V3, depth: f64) -> Option<f64> {
        let (lode, middle) = self.lode?;
        let which = lode.turns.iter().filter(|t| depth > **t).count();
        if lode.minerals[which] != Mineral::Thorium {
            return None;
        }
        let [x, z] = lode.winds(depth.max(0.0));
        Some((at[0] - middle[0] - x).hypot(at[2] - middle[2] - z))
    }

    /// What a scanner shows at a point so deep: the veins, a little swollen.
    pub fn shown(&self, at: V3, depth: f64) -> Option<Vein> {
        if depth < -LATTICE && self.mound(at) < 0.0 {
            return None;
        }
        let vein = self.vein(at, depth)?;
        Some(Vein {
            within: (vein.within + 0.12).min(1.0),
            ..vein
        })
    }

    /// Whether the ground is ice rather than stone.
    pub fn icy(&self) -> bool {
        self.terrain.kind == PlanetKind::Ice || self.makeup.near.contains(&Mineral::Ice)
    }
}

/// Rock with nothing dug so far from a stroke holds, whatever else was dug: metres.
const HELD: f64 = 5.0;
/// A piece of more points of the lattice than this stays where it is, held or not (some twenty
/// cubic metres).
const HEAVIEST: usize = 10_000;
/// Rock no farther than this from the air holds nothing: a thread of it breaks.
const FIRM: f64 = 0.05;

/// The rock about some strokes, point by point of the lattice (the very ones that are drawn): what
/// is solid, and which piece it is of.
struct Pieces<'a> {
    dug: &'a mut Dug,
    solid: HashMap<[i64; 3], f64>,
    /// Which search met a point.
    of: HashMap<[i64; 3], usize>,
    /// Whether the piece each search went through is held by the ground.
    held: Vec<bool>,
}

impl Pieces<'_> {
    fn point(&self, k: [i64; 3]) -> Point {
        let per = BLOCK / LATTICE;
        let across = [k[0], k[1]].map(|k| (k as f64 + 0.5) / per);
        self.dug.rock.point(across, (k[2] as f64 + 0.5) * LATTICE)
    }

    fn density(&mut self, k: [i64; 3]) -> f64 {
        if let Some(d) = self.solid.get(&k) {
            return *d;
        }
        let p = self.point(k);
        let top = self.dug.top(p.fine);
        let d = self.dug.density(&p, top);
        self.solid.insert(k, d);
        d
    }

    /// The solid points about a stroke that no search met yet, each searched from: the pieces nothing
    /// holds.
    fn about(&mut self, at: V3, tool: Tool) -> Vec<Vec<[i64; 3]>> {
        let reach = tool.felt() + 1.5 * LATTICE;
        let per = BLOCK / LATTICE;
        let p = self.dug.rock.locate(at);
        let out = self.dug.rock.from_centre(at);
        let (_, s, t) = face_of(orbit::scale(out, 1.0 / orbit::length(out)));
        let n = f64::from(Terrain::columns(self.dug.rock.terrain.deepest()));
        let across = [s, t].map(|k| (k + 1.0) * 0.5 * n);
        // (Columns are narrower away from the middle of a face: more of them are within reach.)
        let wide = self.dug.rock.fits(across, p.height).max(0.3);
        let middle = across.map(|k| (k * per).floor() as i64);
        let middle = [middle[0], middle[1], (p.height / LATTICE).floor() as i64];
        let up = (reach / LATTICE).ceil() as i64;
        let side = (reach / LATTICE / wide).ceil() as i64;
        let (mut seeds, mut loose) = (Vec::new(), Vec::new());
        for i in -side..=side {
            for j in -side..=side {
                for k in -up..=up {
                    let k = [middle[0] + i, middle[1] + j, middle[2] + k];
                    if self.of.contains_key(&k) {
                        continue;
                    }
                    let far = orbit::length(orbit::sub(self.point(k).at, at));
                    if far > reach || far < tool.radius() * 0.6 {
                        continue;
                    }
                    let d = self.density(k);
                    if d > 0.0 {
                        seeds.push((d <= FIRM, k));
                    }
                }
            }
        }
        // (From the firm ones first: what is thin goes with them.)
        seeds.sort_by_key(|(thin, _)| *thin);
        for (thin, k) in seeds {
            if !self.of.contains_key(&k)
                && let Some(piece) = self.search(k, at, thin)
            {
                loose.push(piece);
            }
        }
        loose
    }

    /// The whole of the piece a point is of, unless the ground holds it: looked for outwards first,
    /// which is where the ground soon is.
    fn search(&mut self, from: [i64; 3], at: V3, thin: bool) -> Option<Vec<[i64; 3]>> {
        let search = self.held.len();
        let mut next = std::collections::BinaryHeap::from([(0u64, from)]);
        let mut piece = Vec::new();
        self.of.insert(from, search);
        let mut held = false;
        'all: while let Some((_, k)) = next.pop() {
            piece.push(k);
            if piece.len() > HEAVIEST {
                held = true;
                break;
            }
            if !thin && self.density(k) <= FIRM {
                continue;
            }
            for axis in 0..3 {
                for way in [-1, 1] {
                    let mut beside = k;
                    beside[axis] += way;
                    let d = self.density(beside);
                    if d <= 0.0 {
                        continue;
                    }
                    match self.of.get(&beside) {
                        Some(other) if *other == search => continue,
                        Some(other) => {
                            if d > FIRM && self.held[*other] {
                                held = true;
                                break 'all;
                            }
                            continue;
                        }
                        None => {}
                    }
                    let far = orbit::length(orbit::sub(self.point(beside).at, at));
                    if far > HELD {
                        held = true;
                        break 'all;
                    }
                    self.of.insert(beside, search);
                    next.push(((far * 64.0) as u64, beside));
                }
            }
        }
        self.held.push(held);
        (!held).then_some(piece)
    }

    /// The balls that take a whole piece away.
    fn cover(&mut self, piece: &[[i64; 3]]) -> Vec<(V3, Tool)> {
        let mut left: std::collections::BTreeSet<[i64; 3]> = piece.iter().copied().collect();
        let mut found = Vec::new();
        let off = |k: [i64; 3], by: [i64; 3]| [k[0] + by[0], k[1] + by[1], k[2] + by[2]];
        let ball = |cells: i64, most: i64| -> Vec<[i64; 3]> {
            let side = 2 * cells + 1;
            (0..side * side * side)
                .map(|n| [n % side, n / side % side, n / (side * side)].map(|k| k - cells))
                .filter(|k| k.iter().map(|v| v * v).sum::<i64>() <= most)
                .collect()
        };
        // Its inside, in balls as wide as the laser's, then what is left, in small ones.
        let (wide, small) = (ball(2, 4), ball(1, 2));
        for k in piece {
            if wide.iter().all(|by| left.contains(&off(*k, *by))) {
                found.push((self.point(*k).at, Tool::Laser));
                for by in &wide {
                    left.remove(&off(*k, *by));
                }
            }
        }
        while let Some(&first) = left.first() {
            let takes = |left: &std::collections::BTreeSet<[i64; 3]>, k: [i64; 3]| {
                let of = small.iter().filter(|by| left.contains(&off(k, **by)));
                of.count()
            };
            let best = small
                .iter()
                .map(|by| off(first, *by))
                .max_by_key(|k| takes(&left, *k))
                .unwrap_or(first);
            found.push((self.point(best).at, Tool::Fallen));
            for by in &small {
                left.remove(&off(best, *by));
            }
        }
        found
    }
}
/// A plot as it is now: its rock, and what was dug of it and by its edges.
pub struct Dug {
    pub rock: Rock,
    strokes: Vec<(V3, Tool)>,
    /// The strokes felt in each metre of the plot.
    bins: HashMap<[i32; 3], Vec<u32>>,
    tops: HashMap<Fine, f64>,
}

impl Dug {
    /// `of` gives the strokes of a plot, this one or one beside it.
    pub fn new<'a>(rock: Rock, of: impl Fn(Plot) -> Option<&'a [Stroke]>) -> Self {
        let mut dug = Dug {
            strokes: Vec::new(),
            bins: HashMap::new(),
            tops: HashMap::new(),
            rock,
        };
        for plot in dug.rock.plot.around() {
            if let Some(strokes) = of(plot).filter(|s| !s.is_empty()) {
                dug.add(plot, strokes);
            }
        }
        dug
    }

    /// More strokes, of this plot or of one beside it.
    pub fn add(&mut self, of: Plot, strokes: &[Stroke]) {
        let there =
            (of != self.rock.plot).then(|| Site::new(self.rock.terrain, of.frame()).placed());
        // (Beyond this, nothing of it is felt here.)
        let half = f64::from(CHUNK) * BLOCK * 0.75 + 2.0;
        for stroke in strokes {
            let mut at = stroke.at();
            if let Some((foot, turn)) = there {
                let out = orbit::add(foot, rotate(turn, at));
                at = rotate(conjugate(self.rock.turn), orbit::sub(out, self.rock.foot));
                if at[0].abs() > half || at[2].abs() > half {
                    continue;
                }
            }
            self.push(at, stroke.3);
        }
    }

    fn push(&mut self, at: V3, tool: Tool) {
        let index = self.strokes.len() as u32;
        self.strokes.push((at, tool));
        let felt = tool.felt();
        let lo = at.map(|v| (v - felt).floor() as i32);
        let hi = at.map(|v| (v + felt).floor() as i32);
        for x in lo[0]..=hi[0] {
            for y in lo[1]..=hi[1] {
                for z in lo[2]..=hi[2] {
                    self.bins.entry([x, y, z]).or_default().push(index);
                }
            }
        }
    }

    /// Only what is felt in a box of the plot's frame: little enough to be handed to a task.
    pub fn part(&self, lo: V3, hi: V3) -> Dug {
        let mut part = Dug {
            rock: self.rock.clone(),
            strokes: Vec::new(),
            bins: HashMap::new(),
            tops: HashMap::new(),
        };
        for (at, tool) in &self.strokes {
            let felt = tool.felt();
            if (0..3).all(|k| at[k] + felt > lo[k] && at[k] - felt < hi[k]) {
                part.push(*at, *tool);
            }
        }
        part
    }

    /// Everything dug that is felt here: where in the plot's frame, and with what.
    pub fn strokes(&self) -> &[(V3, Tool)] {
        &self.strokes
    }

    pub fn is_whole(&self) -> bool {
        self.strokes.is_empty()
    }

    /// How far a point is from what is dug (below zero, in it); far, when nothing is near.
    pub fn hollow(&self, at: V3) -> f64 {
        let Some(near) = self.bins.get(&at.map(|v| v.floor() as i32)) else {
            return 1.0;
        };
        let mut rough = None;
        let mut sum = 0.0;
        for k in near {
            let (middle, tool) = self.strokes[*k as usize];
            let off = orbit::length(orbit::sub(at, middle));
            let radius = tool.radius();
            if off > tool.felt() {
                continue;
            }
            let radius = match tool {
                Tool::Laser | Tool::Ship | Tool::Fallen => radius,
                Tool::Pick => {
                    let rough = *rough.get_or_insert_with(|| {
                        let out = self.rock.from_centre(at);
                        noise(0xB17E, out.map(|v| v / 0.33))
                    });
                    radius * (1.0 + rough * 0.3)
                }
            };
            sum += (-MELT * (off - radius)).exp();
        }
        if sum <= 0.0 {
            1.0
        } else {
            (-sum.ln() / MELT).min(1.0)
        }
    }

    /// The density at a point, its column's top known.
    pub fn density(&self, p: &Point, top: f64) -> f64 {
        let solid = self.rock.solid(p, top);
        if solid <= 0.0 || self.strokes.is_empty() {
            return solid;
        }
        // (Outside, a stroke takes nothing; inside, the nearer wall counts.)
        solid.min(self.hollow(p.at))
    }

    /// How high a column stands, kept once worked out.
    pub fn top(&mut self, column: Fine) -> f64 {
        if let Some(top) = self.tops.get(&column) {
            return *top;
        }
        let top = self.rock.ground(column);
        self.tops.insert(column, top);
        top
    }

    /// Works out every column of the plot, and those just round it.
    pub fn know_all(&mut self) {
        let per = self.rock.per();
        let first = [self.rock.plot.x, self.rock.plot.y].map(|k| i64::from(k * CHUNK) * per);
        for i in -2..i64::from(CHUNK) * per + 2 {
            for j in -2..i64::from(CHUNK) * per + 2 {
                self.top(Fine([first[0] + i, first[1] + j]));
            }
        }
    }

    /// The same, asked of a plot shared: of a column not known, worked out again.
    pub fn known_top(&self, column: Fine) -> f64 {
        self.tops
            .get(&column)
            .copied()
            .unwrap_or_else(|| self.rock.ground(column))
    }

    /// The density somewhere in the plot's frame.
    pub fn density_at(&self, at: V3) -> f64 {
        let p = self.rock.locate(at);
        self.density(&p, self.known_top(p.fine))
    }

    /// The pockets of gas a stroke is the first to open: where, how wide.
    fn opened_by(&mut self, stroke: Stroke) -> Vec<(V3, f64)> {
        let near = self.rock.pockets_near(stroke.at(), stroke.3.radius());
        let mut opened = Vec::new();
        for (at, height, wide) in near {
            let p = self.rock.locate(at);
            let share = ((self.top(p.fine) - height - POCKETS_UNDER) / 3.0).min(1.0);
            let wide = wide * share;
            let meets = |middle: V3, tool: Tool| {
                orbit::length(orbit::sub(middle, at)) < wide + tool.radius()
            };
            let before = self
                .strokes
                .iter()
                .any(|(middle, tool)| meets(*middle, *tool));
            if wide > 0.4 && !before && meets(stroke.at(), stroke.3) {
                opened.push((at, wide));
            }
        }
        opened
    }

    /// What nothing holds any more about some strokes (of this plot): the strokes that take it away,
    /// each with the plot it is of.
    pub fn loose(&mut self, strokes: &[Stroke]) -> Vec<(Plot, Stroke)> {
        let mut pieces = Pieces {
            dug: self,
            solid: HashMap::new(),
            of: HashMap::new(),
            held: Vec::new(),
        };
        let mut balls = Vec::new();
        for stroke in strokes {
            for piece in pieces.about(stroke.at(), stroke.3) {
                balls.extend(pieces.cover(&piece));
            }
        }
        let rock = &self.rock;
        (balls.into_iter())
            .filter_map(|(at, tool)| {
                let plot = rock.plot_under(at);
                let at = if plot == rock.plot {
                    at
                } else {
                    let (foot, turn) = Site::new(rock.terrain, plot.frame()).placed();
                    rotate(conjugate(turn), orbit::sub(rock.from_centre(at), foot))
                };
                Some((plot, Stroke::new(at, tool)?))
            })
            .collect()
    }

    /// A stroke of this plot taken: how many points of the lattice of each mineral went with it, and
    /// how many of plain rock. Nothing, and it is not kept, when there was no rock there.
    pub fn strike(&mut self, stroke: Stroke) -> Option<Taken> {
        let middle = stroke.at();
        if self.strokes.contains(&(middle, stroke.3)) {
            return None;
        }
        let felt = stroke.3.felt();
        let cells = (felt / LATTICE).ceil() as i32;
        let mut inside = Vec::new();
        for x in -cells..=cells {
            for y in -cells..=cells {
                for z in -cells..=cells {
                    let off = [x, y, z].map(|k| f64::from(k) * LATTICE);
                    if orbit::length(off) > felt {
                        continue;
                    }
                    let p = self.rock.locate(orbit::add(middle, off));
                    let top = self.top(p.fine);
                    if self.density(&p, top) > 0.0 {
                        inside.push((p, top));
                    }
                }
            }
        }
        if inside.is_empty() {
            return None;
        }
        let opened = self.opened_by(stroke);
        self.add(self.rock.plot, &[stroke]);
        let mut taken = Taken {
            opened,
            ..Taken::default()
        };
        for (p, top) in inside {
            if self.density(&p, top) > 0.0 {
                continue;
            }
            match self.rock.vein(p.at, top - p.height) {
                Some(vein) if vein.within > 0.0 => {
                    *taken.minerals.entry(vein.mineral).or_default() += 1;
                }
                _ => taken.rock += 1,
            }
        }
        (taken.rock > 0 || !taken.minerals.is_empty()).then_some(taken)
    }
}

/// What a stroke took, in points of the lattice (two litres each).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Taken {
    pub rock: u32,
    pub minerals: std::collections::BTreeMap<Mineral, u32>,
    /// The pockets of gas it opened: where in the plot's frame, how wide.
    pub opened: Vec<(V3, f64)>,
}

/// Points of the lattice that make one of a mineral as it is held and sold, and one of raw ore.
pub const POINTS: u32 = 48;
pub const ROCK_POINTS: u32 = 120;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::minerals::makeup;
    use crate::nav::Nav;

    fn world(name: &str) -> (u32, Terrain, Makeup) {
        let nav = Nav::new();
        let body = nav.beacons.iter().position(|b| b.en == name).unwrap() as u32;
        let (_, _, terrain) = nav.body(body).unwrap();
        (body, terrain, makeup(&nav, body).unwrap())
    }

    fn some_lode(body: u32, terrain: &Terrain, makeup: &Makeup) -> Lode {
        let l = (0.3f64 * 0.3 + 0.8 * 0.8 + 0.4 * 0.4).sqrt();
        let dir = [0.3, 0.8, 0.4].map(|v| v / l);
        lodes_near(terrain, makeup, body, dir, 800.0)[0]
    }

    /// How deep under a plot's middle the rock starts, once dug.
    fn floor(dug: &Dug, x: f64, z: f64) -> f64 {
        (0..800)
            .map(|k| 4.0 - f64::from(k) * 0.05)
            .find(|y| dug.density_at([x, *y, z]) > 0.0)
            .unwrap()
    }

    #[test]
    fn lodes_are_common_and_their_rare_minerals_are_deep() {
        let (body, terrain, makeup) = world("Mars");
        let dir = [0.6, 0.0, 0.8];
        let lodes = lodes_near(&terrain, &makeup, body, dir, 1_000.0);
        assert!((60..200).contains(&lodes.len()), "{}", lodes.len());
        for lode in lodes.iter().take(12) {
            assert!(makeup.near.contains(&lode.minerals[0]));
            assert!(makeup.deep.contains(&lode.minerals[2]));
            let rock = Rock::new(&terrain, &makeup, Plot::of(lode.frame).unwrap());
            assert_eq!(rock.lode(), Some(lode));
            assert!(rock.mounded());
        }
    }

    /// For trying it: `cargo test -p mmo-protocol where_to_dig -- --ignored --nocapture`.
    #[test]
    #[ignore = "prints where lodes are"]
    fn where_to_dig() {
        for name in [
            "Mercury",
            "Mars",
            "Io",
            "Europa",
            "Titan",
            "Ceres",
            "Vesta",
            "Psyche",
            "Eros",
            "Halley's Comet",
        ] {
            let (body, terrain, makeup) = world(name);
            let lode = some_lode(body, &terrain, &makeup);
            println!("{name}: {:?} {:?}", lode.frame, lode.minerals);
            // Where ships come out by it, and how far that is.
            let nav = Nav::new();
            let base = crate::nav::arrival_base(nav.beacon(body).unwrap());
            let out = nav.beacon_world(body, 0.0);
            let far = orbit::length(orbit::sub(out, nav.middle(body, 0.0)));
            let (highest, radius) = (terrain.max_height(), terrain.radius);
            println!(
                "  arrivals {base:?}, {:.0} m high, {highest:.0} at most",
                far - radius
            );
        }
    }

    #[test]
    fn pockets_of_gas_are_hollow_and_opened_once() {
        let (body, terrain, makeup) = world("Mars");
        let lode = some_lode(body, &terrain, &makeup);
        let plot = Plot::of(lode.frame).unwrap();
        let rock = Rock::new(&terrain, &makeup, plot);
        let top = rock.top(rock.locate([0.0; 3]).column);
        let mut found = Vec::new();
        for k in 3..14 {
            found.extend(rock.pockets_near([0.0, -4.0 * f64::from(k), 0.0], 7.0));
        }
        found.dedup();
        // Some on the way down, not everywhere.
        assert!((2..60).contains(&found.len()), "{}", found.len());
        let (at, _, wide) = found
            .into_iter()
            .find(|(at, height, _)| top - height > 10.0 && at[0].abs() < 6.0 && at[2].abs() < 6.0)
            .unwrap();
        let mut dug = Dug::new(rock, |_| None);
        assert!(dug.density_at(at) < 0.0);
        let beside = |far: f64| [at[0], at[1] + wide + far, at[2]];
        assert!(dug.density_at(beside(0.3)) > 0.0);
        let stroke = |far: f64| Stroke::new(beside(far), Tool::Laser).unwrap();
        assert!(dug.strike(stroke(0.6)).unwrap().opened.is_empty());
        let taken = dug.strike(stroke(0.15)).unwrap();
        assert_eq!(taken.opened.len(), 1);
        let again = Stroke::new([at[0] + wide + 0.1, at[1], at[2]], Tool::Laser).unwrap();
        assert!(dug.strike(again).unwrap().opened.is_empty());
    }

    #[test]
    fn the_scanner_hears_what_there_is() {
        let (body, terrain, makeup) = world("Mars");
        let lode = some_lode(body, &terrain, &makeup);
        let (foot, _) = Site::new(terrain, lode.frame).placed();
        let heard = echoes(&terrain, &makeup, body, foot, 70.0);
        let near = echoes(&terrain, &makeup, body, foot, 26.0);
        assert!(near.len() < heard.len());
        assert!(near.iter().any(|(e, _)| *e == Echo::Vein(lode.minerals[0])));
        assert!(
            heard
                .iter()
                .any(|(e, _)| matches!(e, Echo::Geode(_) | Echo::Cave(_)))
        );
        for (echo, at) in heard {
            let far = orbit::length(orbit::sub(at, foot));
            assert!(far < 70.0 && (echo != Echo::Gas || far < GAS_HEARD + 2.0));
        }
    }

    #[test]
    fn geodes_are_hollow_lined_with_crystals_and_all_in_their_plot() {
        for name in ["Mars", "Mercury", "Europa", "Eros"] {
            let (body, terrain, makeup) = world(name);
            let first = Plot::of(some_lode(body, &terrain, &makeup).frame).unwrap();
            let (mut found, mut caves) = (0, 0);
            for k in 0..400u32 {
                let plot = Plot {
                    x: first.x + k % 20,
                    y: first.y + k / 20,
                    ..first
                };
                if !plot.is_sound(&terrain) {
                    continue;
                }
                let dug = Dug::new(Rock::new(&terrain, &makeup, plot), |_| None);
                for geode in dug.rock.geodes() {
                    found += 1;
                    caves += u32::from(geode.is_cave());
                    if found > 12 {
                        continue;
                    }
                    let mut hollow = 0;
                    let mut crystal = 0;
                    for j in 0..1_000 {
                        let off = [j % 10, j / 10 % 10, j / 100]
                            .map(|v| (f64::from(v) - 4.5) / 4.5 * geode.wide * 1.2);
                        let at = orbit::add(geode.at, off);
                        let far = orbit::length(off);
                        // (A pocket of gas may be right beside.)
                        let gas = dug
                            .rock
                            .pockets_near(at, 0.3)
                            .iter()
                            .any(|(middle, _, wide)| {
                                orbit::length(orbit::sub(*middle, at)) < wide + 0.3
                            });
                        let solid = dug.density_at(at) > 0.0;
                        if gas {
                            continue;
                        } else if !solid {
                            hollow += 1;
                            assert!(far < geode.wide * 1.2 + 0.2, "{far} {}", geode.wide);
                            assert_eq!(dug.rock.plot_under(at), plot);
                        } else if far < geode.wide * 0.8 {
                            crystal += 1;
                            let p = dug.rock.locate(at);
                            let depth = dug.rock.ground(p.fine) - p.height;
                            let vein = dug.rock.vein(at, depth).unwrap();
                            assert_eq!(vein.mineral, geode.mineral);
                            assert!(vein.within > 0.0);
                        }
                    }
                    assert!(hollow > 120, "{hollow}");
                    assert!(crystal > 0);
                }
            }
            println!("{name}: {found} geodes, {caves} caves");
            assert!(
                (40..400).contains(&found) && caves > 3,
                "{name} {found} {caves}"
            );
        }
    }

    #[test]
    fn a_seam_goes_all_the_way_down() {
        let (body, terrain, makeup) = world("Mercury");
        let lode = some_lode(body, &terrain, &makeup);
        let rock = Rock::new(&terrain, &makeup, Plot::of(lode.frame).unwrap());
        let (_, middle) = rock.lode.unwrap();
        for depth in [1.0, 5.0, 20.0, 45.0, 58.0] {
            let ore = (0..40 * 40)
                .filter(|k| {
                    let off = [f64::from(k % 40) - 20.0, f64::from(k / 40) - 20.0];
                    let at = [
                        middle[0] + off[0] * 0.5,
                        middle[1] - depth,
                        middle[2] + off[1] * 0.5,
                    ];
                    rock.vein(at, depth).is_some_and(|v| v.within > 0.0)
                })
                .count();
            // A share of the rock round it, neither none nor all.
            println!("{depth}: {ore}");
            assert!((8..500).contains(&ore), "{depth}: {ore}");
        }
    }

    #[test]
    fn a_point_is_where_it_says() {
        let (body, terrain, makeup) = world("Mars");
        let lode = some_lode(body, &terrain, &makeup);
        let rock = Rock::new(&terrain, &makeup, Plot::of(lode.frame).unwrap());
        let first = [rock.plot.x, rock.plot.y].map(|k| f64::from(k * CHUNK));
        for (a, b, h) in [(0.125, 0.125, 3.0), (31.9, 4.4, -20.0), (16.5, 16.5, 0.0)] {
            let p = rock.point([first[0] + a, first[1] + b], h);
            let q = rock.locate(p.at);
            assert_eq!((p.column, p.fine), (q.column, q.fine));
            assert!((p.height - q.height).abs() < 1e-6);
            assert_eq!(rock.plot_under(p.at), rock.plot);
        }
    }

    #[test]
    fn digging_takes_rock_and_what_is_in_it_whatever_the_order() {
        let (body, terrain, makeup) = world("Mars");
        let lode = some_lode(body, &terrain, &makeup);
        let plot = Plot::of(lode.frame).unwrap();
        let rock = || Rock::new(&terrain, &makeup, plot);
        let (_, middle) = rock().lode.unwrap();
        let mut dug = Dug::new(rock(), |_| None);
        let before = floor(&dug, middle[0], middle[2]);
        // In the air: nothing.
        let sky = Stroke::new([middle[0], before + 3.0, middle[2]], Tool::Pick).unwrap();
        assert_eq!(dug.strike(sky), None);
        let mut strokes = Vec::new();
        let mut all = Taken::default();
        for k in 0..20 {
            let at = [middle[0], before - 0.2 * f64::from(k), middle[2]];
            let stroke = Stroke::new(at, Tool::Pick).unwrap();
            if let Some(taken) = dug.strike(stroke) {
                strokes.push(stroke);
                all.rock += taken.rock;
                for (m, n) in taken.minerals {
                    *all.minerals.entry(m).or_default() += n;
                }
            }
        }
        println!("{all:?}");
        let ore = all.minerals.values().sum::<u32>();
        // The heart of the seam: much of it is ore, and there is some to sell.
        assert!(ore > 4 * POINTS, "{all:?}");
        let after = floor(&dug, middle[0], middle[2]);
        assert!(after < before - 3.5, "{before} {after}");
        // The same hole, the strokes taken backward.
        strokes.reverse();
        let other = Dug::new(rock(), |p| (p == plot).then_some(strokes.as_slice()));
        assert!((floor(&other, middle[0], middle[2]) - after).abs() < 1e-9);
        // Again at the same place: nothing is left to take.
        assert_eq!(dug.strike(strokes[5]), None);
    }

    #[test]
    fn a_stroke_by_the_edge_is_the_same_hole_from_both_sides() {
        let (body, terrain, makeup) = world("Mars");
        let lode = some_lode(body, &terrain, &makeup);
        let plot = Plot::of(lode.frame).unwrap();
        let beside = Plot {
            x: plot.x + 1,
            ..plot
        };
        let a = Rock::new(&terrain, &makeup, plot);
        let edge = [f64::from(beside.x * CHUNK), f64::from(plot.y * CHUNK) + 9.1];
        let top = a.ground(a.fine(edge));
        let at = a.point([edge[0] - 0.2, edge[1]], top - 0.2).at;
        let strokes = [Stroke::new(at, Tool::Laser).unwrap()];
        let of = |p: Plot| (p == plot).then_some(strokes.as_slice());
        let b = Dug::new(Rock::new(&terrain, &makeup, beside), of);
        let a = Dug::new(a, of);
        assert!(!b.is_whole());
        for k in 0..60 {
            let across = [edge[0] - 0.7 + f64::from(k % 8) * 0.2, edge[1]];
            let h = top - f64::from(k / 8) * 0.1 - 0.05;
            let (p, q) = (a.rock.point(across, h), b.rock.point(across, h));
            let top = a.rock.ground(p.fine);
            let (d, e) = (a.density(&p, top), b.density(&q, top));
            assert!((d - e).abs() < 1e-3, "{d} {e}");
        }
    }
}
