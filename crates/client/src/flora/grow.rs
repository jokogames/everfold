//! The plants themselves: each form is grown block by block from its species' seed, then made into
//! faces, with the shade its own leaves give it. The farther it is seen from, the bigger the blocks.

use std::collections::HashMap;
use std::f32::consts::TAU;

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use mmo_protocol::procgen::Rng;

/// How a plant is built.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Form {
    /// A trunk, boughs, round masses of leaves.
    Broad,
    /// Skirts of needles, narrower and narrower.
    Cone,
    /// A bent stem, long leaves falling round its top.
    Palm,
    /// Flat crowns on a forked trunk.
    Parasol,
    /// A stalk and its cap.
    Shroom,
    /// A stalk with shelves all the way up.
    Shelves,
    /// A ribbed column, its arms raised.
    Column,
    /// Blades of glass out of one foot.
    Spires,
    /// A thin stem, great round fruits.
    Lantern,
    /// Forks upon forks, no leaf.
    Coral,
    /// Stems rolled up at their tips.
    Curl,
    /// Straight canes, a tuft on each.
    Reed,
    /// Held up on its roots, over the ground.
    Stilt,
    /// Long strands hanging from its crown.
    Weeper,
    /// Fronds out of its foot.
    Fern,
    /// Leaves, round and close to the ground.
    Bush,
    /// Thick pointed leaves in a rose.
    Blades,
    /// Petals round a heart, on a stem.
    Flower,
    /// Swollen bodies, half open.
    Pod,
    /// Thin blades of grass.
    Grass,
}

/// What it is coloured with.
#[derive(Clone, Copy, Debug)]
pub struct Dress {
    pub bark: [f32; 3],
    pub leaf: [f32; 3],
    /// Its leaves where the light falls.
    pub tip: [f32; 3],
    pub bloom: [f32; 3],
    pub glow: [f32; 3],
    /// How much of it gives light: 0 nothing, 1 all its fruits, caps and veins.
    pub lit: f32,
}

/// What colours a block.
#[derive(Clone, Copy, PartialEq)]
enum Matter {
    Bark,
    Leaf,
    Bloom,
    /// What may give light, if the species does.
    Light,
}

/// A plant being grown, in blocks of `size` metres; its foot at the origin.
pub struct Cells {
    size: f32,
    cells: HashMap<IVec3, ([f32; 3], bool)>,
    dress: Dress,
    seed: i32,
}

/// The faces of something, ready for a mesh.
#[derive(Clone, Default, Debug)]
pub struct Soup {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub colors: Vec<[f32; 4]>,
}

/// A plant's faces: those the star lights, and those that give light.
#[derive(Clone, Default, Debug)]
pub struct Model {
    pub plain: Soup,
    pub lit: Soup,
}

impl Soup {
    pub fn is_empty(&self) -> bool {
        self.positions.is_empty()
    }

    /// The same faces put somewhere, turned and grown, their colours a little darker or lighter.
    pub fn put(&mut self, of: &Soup, at: &Transform, shade: f32) {
        let turned = at.rotation;
        (self.positions).extend(
            of.positions
                .iter()
                .map(|p| at.transform_point(Vec3::from_array(*p)).to_array()),
        );
        (self.normals).extend(
            of.normals
                .iter()
                .map(|n| (turned * Vec3::from_array(*n)).to_array()),
        );
        (self.colors).extend(
            of.colors
                .iter()
                .map(|c| [c[0] * shade, c[1] * shade, c[2] * shade, 1.0]),
        );
    }

    /// Each four corners a face.
    pub fn mesh(self) -> Mesh {
        let faces = self.positions.len() as u32 / 4;
        let indices = (0..faces)
            .flat_map(|f| [0, 1, 2, 0, 2, 3].map(|k| f * 4 + k))
            .collect();
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::RENDER_WORLD,
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, self.colors)
        .with_inserted_indices(Indices::U32(indices))
    }
}

impl Cells {
    fn new(size: f32, dress: Dress, seed: i32) -> Self {
        Cells {
            size,
            cells: HashMap::new(),
            dress,
            seed,
        }
    }

    /// One block, `up` from 0 (in the shade of the rest) to 1 (at the top of it).
    fn put(&mut self, p: IVec3, matter: Matter, up: f32) {
        let chance = (crate::voxel::hash(p + IVec3::splat(self.seed), 11) % 1_000) as f32 / 1_000.0;
        let d = &self.dress;
        let (color, lit) = match matter {
            Matter::Bark => (d.bark, false),
            Matter::Leaf => {
                let t = (up * 0.8 + chance * 0.4 - 0.1).clamp(0.0, 1.0);
                (
                    std::array::from_fn(|k| d.leaf[k] + (d.tip[k] - d.leaf[k]) * t),
                    false,
                )
            }
            Matter::Bloom => (d.bloom, false),
            Matter::Light if chance < d.lit => (d.glow, true),
            Matter::Light => (d.bloom, false),
        };
        let shade = if lit { 1.0 } else { 0.86 + 0.28 * chance };
        self.cells
            .insert(p, (color.map(|c| (c * shade).min(4.0)), lit));
    }

    fn cell(&self, at: Vec3) -> IVec3 {
        (at / self.size).floor().as_ivec3()
    }

    /// A round mass, with holes if `ragged` (0 to 1).
    fn blob(&mut self, middle: Vec3, r: Vec3, matter: Matter, ragged: f32) {
        let r = r.max(Vec3::splat(self.size * 0.51));
        let (low, high) = (self.cell(middle - r), self.cell(middle + r));
        for x in low.x..=high.x {
            for y in low.y..=high.y {
                for z in low.z..=high.z {
                    let p = IVec3::new(x, y, z);
                    let off = ((p.as_vec3() + 0.5) * self.size - middle) / r;
                    let far = off.length();
                    if far > 1.0 {
                        continue;
                    }
                    let chance = (crate::voxel::hash(p + IVec3::splat(self.seed), 23) % 1_000)
                        as f32
                        / 1_000.0;
                    if far > 0.7 && chance < ragged {
                        continue;
                    }
                    self.put(p, matter, off.y * 0.5 + 0.5);
                }
            }
        }
    }

    /// A stem from a point to another, so thick at each end; `matter` all along.
    fn stem(&mut self, from: Vec3, to: Vec3, thick: [f32; 2], matter: Matter) {
        let steps = ((to - from).length() / self.size * 1.6).ceil().max(1.0) as i32;
        for k in 0..=steps {
            let s = k as f32 / steps as f32;
            let r = thick[0] + (thick[1] - thick[0]) * s;
            let at = from.lerp(to, s);
            if r <= self.size * 0.6 {
                self.put(self.cell(at), matter, s);
            } else {
                self.blob(at, Vec3::splat(r), matter, 0.0);
            }
        }
    }

    /// A leaf: from its stem out and falling, wide in its middle.
    fn frond(&mut self, from: Vec3, way: Vec2, long: f32, rise: f32, wide: f32, matter: Matter) {
        let steps = (long / self.size * 1.5).ceil().max(2.0) as i32;
        let side = Vec3::new(-way.y, 0.0, way.x);
        for k in 0..=steps {
            let s = k as f32 / steps as f32;
            // Up at first, then down under its own weight.
            let high = rise * (s * 2.4 - s * s * 2.6);
            let at = from + Vec3::new(way.x, 0.0, way.y) * long * s + Vec3::Y * high;
            let half = wide * (s * std::f32::consts::PI).sin().max(0.12);
            let across = (half / self.size).round() as i32;
            for i in -across..=across {
                // (Combed: its edge is of single leaflets.)
                if across > 1 && i.abs() == across && k % 2 == 0 {
                    continue;
                }
                let p = self.cell(at + side * i as f32 * self.size);
                self.put(p, matter, 1.0 - s * 0.6);
            }
        }
    }

    /// The same in blocks `k` times bigger, each of the mean colour of what was in it.
    pub fn coarser(&self, k: i32) -> Cells {
        let mut sums: HashMap<IVec3, ([f32; 3], u32, u32)> = HashMap::new();
        // (In order: sums of floats depend on it.)
        let mut all: Vec<_> = self.cells.iter().collect();
        all.sort_by_key(|(p, _)| p.to_array());
        for (p, (color, lit)) in all {
            let sum = (sums.entry(p.div_euclid(IVec3::splat(k)))).or_insert(([0.0; 3], 0, 0));
            for (sum, c) in sum.0.iter_mut().zip(color) {
                *sum += c;
            }
            sum.1 += 1;
            sum.2 += u32::from(*lit);
        }
        // What is thin goes, as long as something is left.
        let least = (k * k) as u32 / 2;
        let some = |least: u32| -> HashMap<IVec3, ([f32; 3], bool)> {
            sums.iter()
                .filter(|(_, (_, n, _))| *n >= least)
                .map(|(p, (c, n, lit))| (*p, (c.map(|c| c / *n as f32), lit * 2 > *n)))
                .collect()
        };
        let mut cells = some(least);
        if cells.len() < 3 {
            cells = some(1);
        }
        Cells {
            size: self.size * k as f32,
            cells,
            dress: self.dress,
            seed: self.seed,
        }
    }

    /// Where the skin of the plant goes through a corner of its blocks, and which way it looks
    /// there: not a cube is seen, the blocks are only what it is grown from.
    fn skin(&self, corner: IVec3) -> (Vec3, Vec3) {
        let inside: [bool; 8] = std::array::from_fn(|k| {
            let k = k as i32;
            let cell = corner - IVec3::new(1 - (k & 1), 1 - (k >> 1 & 1), 1 - (k >> 2));
            self.cells.contains_key(&cell)
        });
        let middle = |k: usize| {
            Vec3::new(
                (k & 1) as f32 - 0.5,
                (k >> 1 & 1) as f32 - 0.5,
                (k >> 2) as f32 - 0.5,
            )
        };
        let (mut sum, mut many, mut out) = (Vec3::ZERO, 0.0, Vec3::ZERO);
        for k in 0..8 {
            if inside[k] {
                out -= middle(k);
            }
            for axis in 0..3 {
                let other = k | 1 << axis;
                if other == k || inside[k] == inside[other] {
                    continue;
                }
                // (Nearer the outside, for what is one block thin to keep some body.)
                let (from, to) = if inside[k] { (k, other) } else { (other, k) };
                sum += middle(from).lerp(middle(to), 0.68);
                many += 1.0;
            }
        }
        (
            corner.as_vec3() + sum / f32::max(many, 1.0),
            out.normalize_or_zero(),
        )
    }

    /// The faces that show. The light there is where a face looks: less under leaves, in corners
    /// and underneath.
    pub fn model(&self) -> Model {
        let mut model = Model::default();
        let mut all: Vec<_> = self.cells.iter().collect();
        all.sort_by_key(|(at, _)| at.to_array());
        let there = |p: IVec3| self.cells.contains_key(&p);
        let mut skins: HashMap<IVec3, (Vec3, Vec3)> = HashMap::new();
        for (at, (color, lit)) in all {
            // How much of the plant is over it.
            let over = (1..=7).filter(|k| there(*at + IVec3::Y * *k)).count() as f32;
            let sky = 1.0 - 0.055 * over;
            for axis in 0..3 {
                for way in [-1, 1] {
                    let mut out = IVec3::ZERO;
                    out[axis] = way;
                    let next = *at + out;
                    if there(next) {
                        continue;
                    }
                    let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
                    let mut corner = *at;
                    if way > 0 {
                        corner[axis] += 1;
                    }
                    let faces = match (axis, way) {
                        (1, 1) => 1.0,
                        (1, _) => 0.55,
                        _ => 0.82,
                    };
                    let soup = if *lit {
                        &mut model.lit
                    } else {
                        &mut model.plain
                    };
                    let mut corners = [(0, 0), (1, 0), (1, 1), (0, 1)];
                    if way < 0 {
                        corners.reverse();
                    }
                    for (a, b) in corners {
                        let mut p = corner;
                        p[u] += a;
                        p[v] += b;
                        let (p, looks) = *skins.entry(p).or_insert_with(|| self.skin(p));
                        let normal = (looks + out.as_vec3() * 0.35).normalize_or(out.as_vec3());
                        let (mut du, mut dv) = (IVec3::ZERO, IVec3::ZERO);
                        du[u] = a * 2 - 1;
                        dv[v] = b * 2 - 1;
                        let (s, t) = (there(next + du), there(next + dv));
                        let hidden = if s && t {
                            3
                        } else {
                            i32::from(s) + i32::from(t) + i32::from(there(next + du + dv))
                        };
                        let k = if *lit {
                            1.0
                        } else {
                            faces * sky * (1.0 - 0.14 * hidden as f32)
                        };
                        soup.positions.push((p * self.size).to_array());
                        soup.normals.push(normal.to_array());
                        soup.colors
                            .push([color[0] * k, color[1] * k, color[2] * k, 1.0]);
                    }
                }
            }
        }
        model
    }

    /// How far it goes from its foot across, and how high, metres.
    pub fn reach(&self) -> (f32, f32) {
        self.cells
            .keys()
            .fold((0.0, 0.0), |(wide, high): (f32, f32), p| {
                let p = p.as_vec3() * self.size;
                (wide.max(p.xz().length()), high.max(p.y + self.size))
            })
    }
}

fn round(a: f32) -> Vec2 {
    Vec2::new(a.cos(), a.sin())
}

fn flat(a: f32, r: f32, y: f32) -> Vec3 {
    Vec3::new(a.cos() * r, y, a.sin() * r)
}

/// A plant of a form, about `high` metres high in blocks of `size`.
pub fn grow(form: Form, high: f32, size: f32, dress: Dress, seed: u64) -> Cells {
    use Matter::{Bark, Bloom, Leaf, Light};
    let mut rng = Rng::new(seed);
    let mut c = Cells::new(size, dress, (seed % 9_973) as i32);
    let turn = rng.range(0.0, TAU);
    // It leans a little, and bends.
    let lean = round(rng.range(0.0, TAU)) * high * rng.range(0.0, 0.12);
    let axis = |s: f32| Vec3::new(lean.x * s * s, high * s, lean.y * s * s);
    // Its foot goes down in the ground, which is not level.
    let root = Vec3::Y * (-high * 0.04 - size * 1.5);
    match form {
        Form::Broad | Form::Stilt | Form::Weeper => {
            let trunk = high * rng.range(0.028, 0.05);
            let fork = rng.range(0.42, 0.62);
            if form == Form::Stilt {
                // On its roots, the trunk starting over them.
                let many = 5 + (rng.next_u64() % 4) as i32;
                let knee = high * rng.range(0.2, 0.32);
                for k in 0..many {
                    let a = turn + k as f32 * TAU / many as f32 + rng.range(-0.2, 0.2);
                    let r = high * rng.range(0.14, 0.24);
                    let bend = flat(a, r * 0.75, knee * 0.7);
                    c.stem(Vec3::Y * knee, bend, [trunk * 0.7, trunk * 0.5], Bark);
                    c.stem(bend, flat(a, r, root.y), [trunk * 0.5, trunk * 0.4], Bark);
                }
                c.stem(Vec3::Y * knee, axis(fork), [trunk, trunk * 0.8], Bark);
            } else {
                c.stem(root, axis(fork), [trunk * 1.35, trunk * 0.8], Bark);
                // Its roots show.
                for k in 0..4 {
                    let a = turn + k as f32 * 1.6;
                    let foot = flat(a, trunk * 3.2, root.y);
                    c.stem(
                        Vec3::Y * trunk * 1.6,
                        foot,
                        [trunk * 0.7, trunk * 0.4],
                        Bark,
                    );
                }
            }
            let boughs = 3 + (rng.next_u64() % 4) as i32;
            let crown = high * rng.range(0.17, 0.25);
            c.stem(axis(fork), axis(0.86), [trunk * 0.75, trunk * 0.4], Bark);
            let mut masses = vec![(axis(0.86), crown * 1.1)];
            for k in 0..boughs {
                let a = turn + k as f32 * TAU / boughs as f32 + rng.range(-0.4, 0.4);
                let from = axis(fork + rng.range(-0.08, 0.12));
                let to = from + flat(a, high * rng.range(0.16, 0.3), high * rng.range(0.08, 0.26));
                c.stem(from, to, [trunk * 0.55, trunk * 0.3], Bark);
                masses.push((to, crown * rng.range(0.7, 1.05)));
            }
            for (at, r) in &masses {
                let squash = rng.range(0.55, 0.8);
                c.blob(*at, Vec3::new(*r, r * squash, *r), Leaf, 0.28);
            }
            // Fruits or flowers in the leaves; strands hanging under them.
            for (at, r) in &masses {
                for _ in 0..3 + rng.next_u64() % 4 {
                    let a = rng.range(0.0, TAU);
                    let spot = *at + flat(a, r * rng.range(0.5, 0.9), -r * rng.range(0.2, 0.5));
                    c.blob(spot, Vec3::splat(size * 0.8), Light, 0.0);
                    if form == Form::Weeper || rng.unit() < 0.25 {
                        let far = rng.range(0.4, 0.85) * spot.y;
                        c.stem(spot, spot - Vec3::Y * far, [size * 0.3; 2], Leaf);
                    }
                }
                if form == Form::Weeper {
                    for k in 0..9 {
                        let from = *at + flat(turn + k as f32 * 0.7, r * 0.95, 0.0);
                        let far = rng.range(0.45, 0.9) * from.y;
                        c.stem(from, from - Vec3::Y * far, [size * 0.3; 2], Leaf);
                        c.put(c.cell(from - Vec3::Y * far), Light, 0.5);
                    }
                }
            }
        }
        Form::Cone => {
            let trunk = high * 0.03;
            c.stem(root, axis(0.95), [trunk, trunk * 0.4], Bark);
            let skirts = 5 + (rng.next_u64() % 5) as i32;
            let wide = high * rng.range(0.14, 0.26);
            let bare = rng.range(0.1, 0.3);
            for k in 0..skirts {
                let s = k as f32 / skirts as f32;
                let y = bare + (1.0 - bare) * s;
                let r = wide * (1.0 - s).powf(0.8) + size;
                let deep = high * (1.0 - bare) / skirts as f32;
                let layers = (deep / size).ceil() as i32;
                for l in 0..layers {
                    let t = l as f32 / layers as f32;
                    let at = axis(y) + Vec3::Y * deep * t;
                    c.blob(
                        at,
                        Vec3::new(r * (1.0 - t * 0.7), size * 0.6, r * (1.0 - t * 0.7)),
                        Leaf,
                        0.35,
                    );
                }
                if rng.unit() < 0.7 {
                    let a = rng.range(0.0, TAU);
                    c.put(c.cell(axis(y) + flat(a, r * 0.9, 0.0)), Light, 1.0);
                }
            }
            c.blob(axis(1.0), Vec3::splat(size), Light, 0.0);
        }
        Form::Palm => {
            let trunk = high * rng.range(0.02, 0.035);
            let bend = lean * 2.2;
            let at = |s: f32| Vec3::new(bend.x * s * s, high * 0.86 * s, bend.y * s * s);
            for k in 0..8 {
                let (a, b) = (k as f32 / 8.0, (k + 1) as f32 / 8.0);
                let from = if k == 0 { root } else { at(a) };
                c.stem(from, at(b), [trunk * 1.2, trunk], Bark);
            }
            let many = 7 + (rng.next_u64() % 6) as i32;
            let long = high * rng.range(0.28, 0.42);
            for k in 0..many {
                let a = turn + k as f32 * TAU / many as f32 + rng.range(-0.15, 0.15);
                let rise = high * rng.range(0.08, 0.2);
                c.frond(at(1.0), round(a), long, rise, long * 0.16, Leaf);
            }
            for k in 0..3 + rng.next_u64() % 4 {
                let spot = at(0.97) + flat(k as f32 * 1.9, trunk * 2.4, -trunk * 1.5);
                c.blob(spot, Vec3::splat(trunk * 1.2), Light, 0.0);
            }
        }
        Form::Parasol => {
            let trunk = high * rng.range(0.025, 0.04);
            let fork = rng.range(0.35, 0.55);
            c.stem(root, axis(fork), [trunk * 1.2, trunk], Bark);
            let many = 2 + (rng.next_u64() % 4) as i32;
            for k in 0..many {
                let a = turn + k as f32 * TAU / many as f32;
                let to = axis(1.0) * Vec3::new(1.0, rng.range(0.82, 1.0), 1.0)
                    + flat(a, high * rng.range(0.12, 0.32), 0.0);
                c.stem(axis(fork), to, [trunk * 0.8, trunk * 0.4], Bark);
                let r = high * rng.range(0.2, 0.32);
                c.blob(to, Vec3::new(r, high * 0.05 + size, r), Leaf, 0.3);
                for _ in 0..5 {
                    let spot = to + flat(rng.range(0.0, TAU), r * rng.unit(), size * 1.5);
                    c.put(c.cell(spot + Vec3::Y * high * 0.04), Light, 1.0);
                }
            }
        }
        Form::Shroom => {
            let caps = if rng.unit() < 0.3 { 3 } else { 1 };
            for k in 0..caps {
                let own = if k == 0 { 1.0 } else { rng.range(0.4, 0.7) };
                let foot = if k == 0 {
                    Vec3::ZERO
                } else {
                    flat(turn + k as f32 * 2.3, high * 0.22, 0.0)
                };
                let tall = high * own;
                let stalk = tall * rng.range(0.05, 0.1);
                let top = foot + Vec3::new(lean.x, tall * 0.82, lean.y) * own;
                c.stem(foot + root, top, [stalk * 1.3, stalk], Bark);
                let r = tall * rng.range(0.26, 0.44);
                let bell = rng.range(0.35, 0.9);
                // The cap: a dome, hollow underneath, its gills there.
                let (low, up) = (c.cell(top - r), c.cell(top + r));
                for x in low.x..=up.x {
                    for y in low.y..=up.y {
                        for z in low.z..=up.z {
                            let p = IVec3::new(x, y, z);
                            let off = (p.as_vec3() + 0.5) * size - top;
                            let q = off / Vec3::new(r, r * bell, r);
                            let far = q.length();
                            if far > 1.0 || q.y < -0.12 {
                                continue;
                            }
                            let under = q.y < 0.02;
                            let spokes = ((off.z.atan2(off.x) * 9.0).sin() > 0.0) || far < 0.35;
                            if under {
                                if spokes {
                                    c.put(p, Light, 0.2);
                                }
                                continue;
                            }
                            let shell = 1.0 - (2.0 * size / r).min(0.6);
                            if far < shell {
                                continue;
                            }
                            // Warts on it.
                            let cell =
                                IVec3::new(x.div_euclid(3), y.div_euclid(3), z.div_euclid(3));
                            let wart =
                                crate::voxel::hash(cell + IVec3::splat(c.seed), 31) % 100 < 13;
                            c.put(p, if wart { Bloom } else { Leaf }, q.y);
                        }
                    }
                }
                // A ring round its stalk.
                let ring = foot + (top - foot) * 0.68;
                c.blob(
                    ring,
                    Vec3::new(stalk * 2.0, size * 0.6, stalk * 2.0),
                    Bloom,
                    0.2,
                );
            }
        }
        Form::Shelves => {
            let trunk = high * rng.range(0.035, 0.06);
            c.stem(root, axis(1.0), [trunk * 1.3, trunk * 0.5], Bark);
            let many = 6 + (rng.next_u64() % 7) as i32;
            for k in 0..many {
                let s = 0.18 + 0.82 * k as f32 / many as f32;
                let a = turn + k as f32 * 2.1;
                let r = high * (0.24 - 0.15 * s) * rng.range(0.8, 1.2);
                let at = axis(s) + flat(a, r * 0.55, 0.0);
                c.blob(at, Vec3::new(r, size * 0.8, r), Leaf, 0.08);
                c.blob(
                    at - Vec3::Y * size,
                    Vec3::new(r * 0.7, size * 0.55, r * 0.7),
                    Light,
                    0.3,
                );
            }
        }
        Form::Column => {
            let r = high * rng.range(0.06, 0.1);
            let arms = (rng.next_u64() % 5) as i32;
            let mut limbs = vec![(root, axis(1.0), r)];
            for k in 0..arms {
                let a = turn + k as f32 * 2.2;
                let s = rng.range(0.3, 0.6);
                let elbow = axis(s) + flat(a, r * rng.range(2.4, 3.6), r * 0.4);
                c.stem(axis(s), elbow, [r * 0.62; 2], Leaf);
                let up = elbow + Vec3::Y * high * rng.range(0.16, 0.36);
                limbs.push((elbow, up, r * 0.62));
            }
            for (from, to, r) in limbs {
                c.stem(from, to, [r, r * 0.8], Leaf);
                // Its ribs, in rows of spines, and a flower at its top.
                let steps = ((to - from).length() / size / 2.0) as i32;
                for k in 0..steps {
                    let at = from.lerp(to, k as f32 / steps.max(1) as f32);
                    if at.y > 0.0 {
                        for i in 0..5 {
                            let a = turn + i as f32 * TAU / 5.0;
                            c.put(c.cell(at + flat(a, r + size * 0.5, 0.0)), Bark, 1.0);
                        }
                    }
                }
                c.blob(to + Vec3::Y * r, Vec3::splat(r * 0.6), Light, 0.0);
            }
        }
        Form::Spires => {
            let many = 3 + (rng.next_u64() % 6) as i32;
            for k in 0..many {
                let a = turn + k as f32 * 2.4;
                let own = if k == 0 { 1.0 } else { rng.range(0.3, 0.8) };
                let out = if k == 0 { 0.06 } else { rng.range(0.15, 0.5) };
                let foot = flat(a, high * 0.05 * k as f32 * 0.6, root.y);
                let tip = flat(a, high * own * out, high * own);
                let r = high * own * rng.range(0.045, 0.08);
                let steps = ((tip - foot).length() / size * 1.6) as i32;
                for i in 0..=steps {
                    let s = i as f32 / steps.max(1) as f32;
                    let thick = r * if s > 0.7 { (1.0 - s) / 0.3 } else { 1.0 };
                    // (Banded: clear glass, then glass that gives light.)
                    let matter = if (s * 7.0).fract() < 0.22 {
                        Light
                    } else {
                        Leaf
                    };
                    c.blob(foot.lerp(tip, s), Vec3::splat(thick), matter, 0.0);
                }
            }
        }
        Form::Lantern => {
            let stem = high * 0.016;
            let many = 1 + (rng.next_u64() % 4) as i32;
            for k in 0..many {
                let a = turn + k as f32 * 2.0;
                let own = if k == 0 { 1.0 } else { rng.range(0.45, 0.85) };
                let up = flat(a, high * 0.05 * k as f32, high * own * 0.92);
                c.stem(root, up, [stem * 1.6, stem], Bark);
                let hang = up + flat(a, high * 0.1, high * 0.03);
                c.stem(up, hang, [stem; 2], Bark);
                let r = high * rng.range(0.06, 0.13) * own;
                let at = hang - Vec3::Y * r * 1.1;
                c.blob(at, Vec3::new(r, r * 1.25, r), Light, 0.0);
                c.blob(
                    at + Vec3::Y * r,
                    Vec3::new(r * 0.8, r * 0.4, r * 0.8),
                    Leaf,
                    0.0,
                );
                for l in 0..4 {
                    let s = 0.15 + l as f32 * 0.17;
                    let way = round(a + l as f32 * 2.4);
                    let from = root.lerp(up, s);
                    c.frond(from, way, high * 0.17, high * 0.05, high * 0.035, Leaf);
                }
            }
        }
        Form::Coral => {
            let thick = high * rng.range(0.035, 0.055);
            let mut tips = vec![(root, Vec3::Y, high * 0.34, thick)];
            for level in 0..4 {
                let mut next = Vec::new();
                for (from, way, long, thick) in tips {
                    let to = from + way * long;
                    let matter = if level < 2 { Bark } else { Leaf };
                    c.stem(from, to, [thick, thick * 0.75], matter);
                    if level == 3 {
                        c.blob(to, Vec3::splat(thick * 1.1), Light, 0.0);
                        continue;
                    }
                    let forks = 2 + i32::from(rng.unit() < 0.45);
                    let first = rng.range(0.0, TAU);
                    for k in 0..forks {
                        let a = first + k as f32 * TAU / forks as f32;
                        let open = rng.range(0.45, 0.85);
                        let way = (way + flat(a, open, 0.12)).normalize();
                        next.push((to, way, long * rng.range(0.62, 0.8), thick * 0.7));
                    }
                }
                tips = next;
            }
        }
        Form::Curl => {
            let many = 1 + (rng.next_u64() % 5) as i32;
            for k in 0..many {
                let a = turn + k as f32 * TAU / many as f32;
                let own = high * if k == 0 { 1.0 } else { rng.range(0.4, 0.8) };
                let way = round(a);
                let thick = own * 0.032;
                let r = own * rng.range(0.13, 0.2);
                // Up, then rolled into itself.
                let hub_y = own - r;
                let bow = own * 0.16;
                let stalk = |s: f32| {
                    let out = bow * (s * std::f32::consts::PI).sin();
                    Vec3::new(-way.x * out, hub_y * s, -way.y * out)
                };
                for i in 0..10 {
                    let (s, t) = (i as f32 / 10.0, (i + 1) as f32 / 10.0);
                    let from = if i == 0 { root } else { stalk(s) };
                    c.stem(from, stalk(t), [thick * (1.3 - 0.4 * s); 2], Bark);
                    // Little leaves all along.
                    for side in [-1.0f32, 1.0] {
                        let out = Vec3::new(-way.y, 0.2, way.x) * side * own * 0.07;
                        c.stem(stalk(t), stalk(t) + out, [size * 0.4; 2], Leaf);
                    }
                }
                let hub = Vec3::new(way.x * r, hub_y, way.y * r);
                for i in 0..46 {
                    let s = i as f32 / 46.0;
                    let angle = std::f32::consts::PI - s * TAU * 1.6;
                    let r = r * (1.0 - s * 0.85);
                    let at = hub
                        + Vec3::new(way.x, 0.0, way.y) * angle.cos() * r
                        + Vec3::Y * angle.sin() * r;
                    let matter = if i % 5 == 0 { Light } else { Leaf };
                    c.blob(at, Vec3::splat(thick * (1.0 - s * 0.4)), matter, 0.0);
                }
            }
        }
        Form::Reed => {
            let many = 5 + (rng.next_u64() % 8) as i32;
            for k in 0..many {
                let a = turn + k as f32 * 2.4;
                let r = high * 0.05 * (k as f32).sqrt();
                let own = high * rng.range(0.6, 1.0);
                let foot = flat(a, r, root.y);
                let top = flat(a, r * 1.6, own);
                c.stem(foot, top, [high * 0.012; 2], Bark);
                for l in 0..3 {
                    let s = rng.range(0.4, 0.95);
                    let way = round(rng.range(0.0, TAU));
                    let from = foot.lerp(top, s);
                    c.frond(from, way, high * 0.13, high * 0.02 * l as f32, size, Leaf);
                }
                c.blob(top, Vec3::new(size, high * 0.045, size), Light, 0.0);
            }
        }
        Form::Fern => {
            let many = 6 + (rng.next_u64() % 7) as i32;
            for k in 0..many {
                let a = turn + k as f32 * TAU / many as f32 + rng.range(-0.2, 0.2);
                let long = high * rng.range(0.9, 1.4);
                let rise = high * rng.range(1.0, 1.5);
                c.frond(root * 0.5, round(a), long, rise, long * 0.15, Leaf);
            }
            for _ in 0..2 {
                let a = rng.range(0.0, TAU);
                c.stem(
                    root * 0.5,
                    flat(a, high * 0.12, high),
                    [size * 0.4; 2],
                    Bark,
                );
                c.blob(flat(a, high * 0.12, high), Vec3::splat(size), Light, 0.0);
            }
        }
        Form::Bush => {
            for k in 0..3 + (rng.next_u64() % 4) as i32 {
                let a = turn + k as f32 * 2.4;
                let r = high * rng.range(0.35, 0.55);
                let at = flat(a, high * 0.32 * (k as f32).sqrt() * 0.6, r * 0.7);
                c.blob(at, Vec3::new(r, r * 0.8, r), Leaf, 0.3);
                for _ in 0..5 {
                    let b = rng.range(0.0, TAU);
                    let up = rng.range(0.1, 0.75);
                    let spot = at + flat(b, r * (1.0 - up * up).sqrt(), r * 0.8 * up);
                    c.put(c.cell(spot), Light, 1.0);
                }
            }
        }
        Form::Blades => {
            for ring in 0..3 {
                let many = 5 + ring * 2;
                for k in 0..many {
                    let a = turn + (k as f32 + ring as f32 * 0.5) * TAU / many as f32;
                    let long = high * (0.7 + 0.2 * ring as f32);
                    let up = high * (1.0 - 0.27 * ring as f32);
                    let tip = flat(a, long * (0.25 + 0.28 * ring as f32), up);
                    c.stem(root * 0.5, tip, [high * 0.07, size * 0.3], Leaf);
                    c.put(c.cell(tip), Bloom, 1.0);
                }
            }
            if rng.unit() < 0.5 {
                c.stem(Vec3::ZERO, Vec3::Y * high * 1.5, [size * 0.6; 2], Bark);
                c.blob(
                    Vec3::Y * high * 1.5,
                    Vec3::new(high * 0.08, high * 0.22, high * 0.08),
                    Light,
                    0.1,
                );
            }
        }
        Form::Flower => {
            let heads = 1 + (rng.next_u64() % 3) as i32;
            for h in 0..heads {
                let own = high * if h == 0 { 1.0 } else { rng.range(0.5, 0.8) };
                let top = flat(turn + h as f32 * 2.3, high * 0.14 * h as f32, own * 0.85);
                c.stem(root * 0.5, top, [high * 0.025; 2], Bark);
                let petals = 5 + (rng.next_u64() % 4) as i32;
                let long = own * rng.range(0.22, 0.38);
                let open = rng.range(-0.1, 0.9);
                for k in 0..petals {
                    let a = turn + k as f32 * TAU / petals as f32;
                    c.frond(top, round(a), long, own * 0.2 * open, long * 0.3, Bloom);
                }
                c.blob(top + Vec3::Y * size, Vec3::splat(long * 0.2), Light, 0.0);
                for l in 0..3 {
                    let way = round(turn + l as f32 * 2.1 + h as f32);
                    c.frond(
                        Vec3::Y * own * 0.12,
                        way,
                        own * 0.3,
                        own * 0.12,
                        own * 0.06,
                        Leaf,
                    );
                }
            }
        }
        Form::Pod => {
            for k in 0..1 + (rng.next_u64() % 4) as i32 {
                let own = high * if k == 0 { 1.0 } else { rng.range(0.4, 0.75) };
                let foot = flat(turn + k as f32 * 2.2, high * 0.4 * (k as f32).sqrt(), 0.0);
                let r = own * rng.range(0.28, 0.4);
                let middle = foot + Vec3::Y * own * 0.42;
                c.blob(middle, Vec3::new(r, own * 0.5, r), Leaf, 0.0);
                // Its mouth, and what is in it.
                c.blob(
                    middle + Vec3::Y * own * 0.42,
                    Vec3::new(r * 0.55, own * 0.14, r * 0.55),
                    Light,
                    0.0,
                );
                for l in 0..6 {
                    let a = l as f32 * TAU / 6.0;
                    let lip = middle + flat(a, r * 0.6, own * 0.42);
                    c.stem(
                        lip,
                        lip + flat(a, r * 0.4, own * 0.16),
                        [size * 0.4; 2],
                        Bloom,
                    );
                }
            }
        }
        Form::Grass => {
            for k in 0..5 + (rng.next_u64() % 5) as i32 {
                let a = turn + k as f32 * 2.4;
                let r = high * 0.12 * (k as f32).sqrt();
                let own = high * rng.range(0.5, 1.0);
                let foot = flat(a, r, root.y);
                c.stem(foot, flat(a, r + own * 0.3, own), [size * 0.3; 2], Leaf);
                if k == 0 && rng.unit() < 0.5 {
                    c.put(c.cell(flat(a, r + own * 0.3, own + size)), Light, 1.0);
                }
            }
        }
    }
    c
}
