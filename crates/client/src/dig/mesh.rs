//! The shape of the ground where it was dug: the rock's density looked at on a fine lattice, and the
//! smooth surface through it (surface nets), a small cube at a time. What was not touched keeps its
//! blocks, as [`crate::terrain`] draws them.

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use mmo_protocol::dig::{Dug, Fine, LATTICE, Rock, Tool};
use mmo_protocol::orbit::{self, V3};
use mmo_protocol::terrain::{BLOCK, CHUNK, Terrain};

/// Patches of a plot, a side; columns of a patch, a side.
pub const PATCHES: usize = 4;
const PATCH: usize = CHUNK as usize / PATCHES;
/// Cells of the lattice in a piece, a side: a piece is as wide as a patch, and as high.
const CELLS: usize = 32;
/// How high a piece is, metres.
pub const LAYER: f64 = CELLS as f64 * LATTICE;
/// Samples of the lattice, a side: the piece's, and one more all round.
const SAMPLES: usize = CELLS + 2;
/// Lattice cells in a column, a side.
const PER_COLUMN: f64 = BLOCK / LATTICE;
/// The ground's own columns known round a plot.
const ROUND: usize = 2;

/// A piece of a plot: its patch, and how many pieces above the mean radius.
pub type Piece = [i32; 3];

/// What of a plot is worked out once: the ground's columns there, a few to each of those that name
/// places.
pub struct Skin {
    /// The plot's first column that names a place, and how many of the ground's are along its side.
    corner: [i64; 2],
    per: i64,
    /// The first of the ground's columns known, and how many along a side.
    first: [i64; 2],
    wide: usize,
    tops: Vec<f64>,
    colors: Vec<[f32; 4]>,
    /// The colour of the bare rock.
    rock: [f32; 3],
}

impl Skin {
    pub fn new(terrain: &Terrain, rock: &Rock) -> Self {
        let plot = rock.plot;
        let corner = [plot.x, plot.y].map(|k| i64::from(k * CHUNK));
        let per = rock.per();
        let first = corner.map(|k| k * per - ROUND as i64);
        let wide = CHUNK as usize * per as usize + 2 * ROUND;
        let columns =
            (0..wide * wide).map(|k| [first[0] + (k % wide) as i64, first[1] + (k / wide) as i64]);
        let level = terrain.deepest() + per.ilog2() as u8;
        let [r, g, b] = terrain.tint;
        let bare = if rock.icy() {
            [0.34 + r * 0.12, 0.42 + g * 0.12, 0.52 + b * 0.12]
        } else {
            [0.05 + r * 0.42, 0.05 + g * 0.42, 0.052 + b * 0.42]
        };
        Skin {
            corner,
            per,
            first,
            wide,
            tops: columns.clone().map(|c| rock.ground(Fine(c))).collect(),
            colors: columns
                .map(|c| crate::terrain::block_color(terrain, level, plot.face, c))
                .collect(),
            rock: bare,
        }
    }

    fn index(&self, Fine(column): Fine) -> usize {
        let within = |k: usize| (column[k] - self.first[k]).clamp(0, self.wide as i64 - 1) as usize;
        within(1) * self.wide + within(0)
    }

    pub fn top(&self, column: Fine) -> f64 {
        self.tops[self.index(column)]
    }

    /// The first column of the plot itself.
    fn corner(&self) -> [i64; 2] {
        self.corner
    }

    /// The patch a column is in, if it is of this plot.
    fn patch(&self, column: [i64; 2]) -> Option<[i32; 2]> {
        let corner = self.corner();
        let at = [0, 1].map(|k| (column[k] - corner[k]).div_euclid(PATCH as i64) as i32);
        at.iter()
            .all(|k| (0..PATCHES as i32).contains(k))
            .then_some(at)
    }

    /// The pieces the ground's own surface goes through in a patch.
    pub fn surface(&self, rock: &Rock, patch: [i32; 2]) -> Vec<Piece> {
        let corner = self.corner();
        let (mut low, mut high) = (f64::INFINITY, f64::NEG_INFINITY);
        let side = PATCH as i64 * self.per;
        for j in -1..=side {
            for i in -1..=side {
                let top = self.top(Fine([
                    corner[0] * self.per + i64::from(patch[0]) * side + i,
                    corner[1] * self.per + i64::from(patch[1]) * side + j,
                ]));
                low = low.min(top);
                high = high.max(top);
            }
        }
        if let Some(lode) = rock.lode() {
            high += lode.high + 1.0;
        }
        let layer = |h: f64| (h / LAYER).floor() as i32;
        (layer(low - 0.2)..=layer(high + 0.2))
            .map(|k| [patch[0], patch[1], k])
            .collect()
    }

    /// The patches a lode's mound stands on.
    pub fn mounds(&self, rock: &Rock) -> Vec<[i32; 2]> {
        let corner = self.corner();
        let mut found = Vec::new();
        for b in 0..PATCHES as i32 {
            for a in 0..PATCHES as i32 {
                let stands = (0..81).any(|k| {
                    let across = [k % 9, k / 9];
                    let column = [
                        corner[0] + i64::from(a) * PATCH as i64 + across[0],
                        corner[1] + i64::from(b) * PATCH as i64 + across[1],
                    ];
                    let top = self.top(Fine(column.map(|c| c * self.per)));
                    let p = rock.point(column.map(|c| c as f64), top + 0.08);
                    rock.solid(&p, top) > -LATTICE / 2.0 + 1e-6
                });
                if stands {
                    found.push([a, b]);
                }
            }
        }
        found
    }

    /// The pieces of the plot a stroke is felt in.
    pub fn felt(&self, rock: &Rock, at: V3, tool: Tool) -> Vec<Piece> {
        let mut balls = vec![(at, tool.felt() + LATTICE)];
        // (A pocket of gas or a geode it opens is seen whole.)
        for (at, wide) in rock.hollows_near(at, tool.felt()) {
            balls.push((at, wide + 2.0 * LATTICE));
        }
        let mut found: Vec<Piece> = Vec::new();
        for (at, felt) in balls {
            // (No step wider than a piece: they are narrower far from the middle of a face.)
            let n = (felt / 1.1).ceil() as i32;
            let wide = 2 * n + 1;
            for k in 0..wide * wide * wide {
                let off = [k % wide, k / wide % wide, k / (wide * wide)]
                    .map(|k| f64::from(k - n) * felt / f64::from(n));
                let p = rock.locate(orbit::add(at, off));
                if let Some([a, b]) = self.patch(p.column) {
                    let piece = [a, b, (p.height / LAYER).floor() as i32];
                    if !found.contains(&piece) {
                        found.push(piece);
                    }
                }
            }
        }
        found
    }
}

/// Triangles, before they are a mesh.
#[derive(Default)]
pub struct Soup {
    pub positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    /// The colour of the rock or the ground, and how high it is (`ore.wgsl` draws its grain by it).
    colors: Vec<[f32; 4]>,
    /// Which mineral (whole part) and how much it is untouched ground (the rest); how far within the
    /// vein.
    veins: Vec<[f32; 2]>,
    /// Across the ground, metres.
    across: Vec<[f32; 2]>,
    /// Which cell of the lattice each point is of: those of one cell are at one place.
    cells: Vec<u32>,
    pub indices: Vec<u32>,
}

impl Soup {
    pub fn into_mesh(self) -> Mesh {
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::RENDER_WORLD,
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, self.colors)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, self.veins)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, self.across)
        .with_inserted_indices(Indices::U32(self.indices))
    }

    /// A hem round the piece, turned into the rock: blocks beside it do not follow its curves, and
    /// what would show between them is closed.
    pub fn hemmed(mut self) -> Self {
        let mut sides: std::collections::HashMap<(u32, u32), (i32, [u32; 2])> = Default::default();
        for of in self.indices.as_chunks::<3>().0 {
            for (a, b) in [(of[0], of[1]), (of[1], of[2]), (of[2], of[0])] {
                let [p, q] = [a, b].map(|k| self.cells[k as usize]);
                let side = sides.entry((p.min(q), p.max(q))).or_default();
                *side = (side.0 + 1, [a, b]);
            }
        }
        let mut under: std::collections::HashMap<u32, u32> = Default::default();
        for (count, [a, b]) in sides.into_values() {
            // (Nobody dug there: what is beside it may be blocks. Within what is dug, the next piece goes on
            // from the same points, and a hem would stick out of thin rock.)
            let whole = |k: u32| self.veins[k as usize][0].fract() > 0.02;
            if count != 1 || !(whole(a) || whole(b)) {
                continue;
            }
            let [c, d] = [a, b].map(|k| {
                *under.entry(k).or_insert_with(|| {
                    let k = k as usize;
                    let normal = Vec3::from_array(self.normals[k]);
                    let at = Vec3::from_array(self.positions[k]) - normal * 0.14;
                    self.positions.push(at.to_array());
                    self.normals.push(self.normals[k]);
                    self.colors.push(self.colors[k]);
                    self.veins.push(self.veins[k]);
                    self.across.push(self.across[k]);
                    self.cells.push(self.cells[k]);
                    self.positions.len() as u32 - 1
                })
            });
            // (Seen from either side.)
            self.indices.extend([a, b, d, a, d, c, a, d, b, a, c, d]);
        }
        self
    }

    fn point(&mut self, at: Vec3, normal: Vec3, spot: &Spot, mineral: usize) -> u32 {
        self.positions.push(at.to_array());
        self.normals.push(normal.to_array());
        let [r, g, b] = spot.color;
        self.colors.push([r, g, b, spot.high]);
        self.veins
            .push([mineral as f32 + spot.whole * 0.9, spot.within]);
        self.across.push(spot.across);
        self.cells.push(0);
        self.positions.len() as u32 - 1
    }
}

/// What a point of the surface is of.
#[derive(Clone, Copy, Default)]
struct Spot {
    color: [f32; 3],
    /// 1 on ground nobody dug.
    whole: f32,
    mineral: usize,
    within: f32,
    high: f32,
    across: [f32; 2],
}

/// The grain of the rock comes round again every so many metres (`ore.wgsl`).
const AGAIN: f64 = 64.0;

/// How much darker the sides of the blocks are than their tops.
const SIDE: f32 = 0.82;

/// Where a point is for the rock's grain.
fn grain(skin: &Skin, across: [f64; 2], height: f64) -> ([f32; 2], f32) {
    let corner = skin.corner();
    let far = [0, 1].map(|k| {
        let start = (corner[k] as f64 * BLOCK).rem_euclid(AGAIN);
        (start + (across[k] - corner[k] as f64) * BLOCK) as f32
    });
    let base = (skin.top(Fine(corner.map(|k| k * skin.per))) / AGAIN).floor();
    (far, (height - base * AGAIN) as f32)
}

fn vec3(v: V3) -> Vec3 {
    Vec3::from_array(v.map(|k| k as f32))
}

fn smoothstep(a: f64, b: f64, x: f64) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    (t * t * (3.0 - 2.0 * t)) as f32
}

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    std::array::from_fn(|k| a[k] + (b[k] - a[k]) * t)
}

/// The box a piece is in, in the plot's frame, and a little round it.
pub fn bounds(rock: &Rock, skin: &Skin, piece: Piece) -> (V3, V3) {
    let corner = skin.corner();
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for k in 0..8 {
        let bit = |b: i32| f64::from(u8::from(k & b != 0));
        let across = [
            corner[0] as f64 + (f64::from(piece[0]) + bit(1)) * PATCH as f64,
            corner[1] as f64 + (f64::from(piece[1]) + bit(2)) * PATCH as f64,
        ];
        let at = rock
            .point(across, (f64::from(piece[2]) + bit(4)) * LAYER)
            .at;
        for i in 0..3 {
            lo[i] = lo[i].min(at[i] - 0.3);
            hi[i] = hi[i].max(at[i] + 0.3);
        }
    }
    (lo, hi)
}

/// The surface in a piece, its strokes given.
pub fn build(dug: &Dug, skin: &Skin, piece: Piece) -> Option<Soup> {
    let rock = &dug.rock;
    let corner = skin.corner();
    // Where a sample is: the lattice's points are in the middle of its cells.
    let first =
        [0, 1].map(|k| corner[k] as f64 + f64::from(piece[k]) * PATCH as f64 - 0.5 / PER_COLUMN);
    let across = |i: f64, j: f64| [first[0] + i / PER_COLUMN, first[1] + j / PER_COLUMN];
    let height = |k: f64| f64::from(piece[2]) * LAYER + (k - 0.5) * LATTICE;
    let index = |i: usize, j: usize, k: usize| (k * SAMPLES + j) * SAMPLES + i;
    let mut values = vec![0.0f32; SAMPLES * SAMPLES * SAMPLES];
    let (mut air, mut full) = (false, false);
    for j in 0..SAMPLES {
        for i in 0..SAMPLES {
            let out = across(i as f64, j as f64);
            let top = skin.top(rock.fine(out));
            for k in 0..SAMPLES {
                let p = rock.point(out, height(k as f64));
                let d = dug.density(&p, top) as f32;
                values[index(i, j, k)] = d;
                if d > 0.0 {
                    full = true;
                } else {
                    air = true;
                }
            }
        }
    }
    if !air || !full {
        return None;
    }

    // The way along each of the lattice's axes here, for the slopes.
    let middle = SAMPLES as f64 / 2.0;
    let at = |i: f64, j: f64, k: f64| rock.point(across(i, j), height(k)).at;
    let here = at(middle, middle, middle);
    let way = |p: V3| vec3(orbit::sub(p, here));
    let (a, b, h) = (
        way(at(middle + 1.0, middle, middle)),
        way(at(middle, middle + 1.0, middle)),
        way(at(middle, middle, middle + 1.0)),
    );
    let turns = a.cross(b).dot(h).signum();
    let (over_a, over_b, over_h) = (b.cross(h) * turns, h.cross(a) * turns, a.cross(b) * turns);

    // A point in each cell the surface goes through.
    const CUBES: usize = SAMPLES - 1;
    let cube = |i: usize, j: usize, k: usize| (k * CUBES + j) * CUBES + i;
    let mut found: Vec<Option<(Vec3, Vec3, Spot)>> = vec![None; CUBES * CUBES * CUBES];
    for k in 0..CUBES {
        for j in 0..CUBES {
            for i in 0..CUBES {
                let of: [f32; 8] = std::array::from_fn(|c| {
                    values[index(i + (c & 1), j + (c >> 1 & 1), k + (c >> 2))]
                });
                let inside = of.iter().filter(|v| **v > 0.0).count();
                if inside == 0 || inside == 8 {
                    continue;
                }
                let mut sum = Vec3::ZERO;
                let mut edges = 0.0;
                for c in 0..8usize {
                    for axis in 0..3 {
                        let d = c | 1 << axis;
                        if d == c || (of[c] > 0.0) == (of[d] > 0.0) {
                            continue;
                        }
                        let mut p = Vec3::new((c & 1) as f32, (c >> 1 & 1) as f32, (c >> 2) as f32);
                        p[axis] = of[c] / (of[c] - of[d]);
                        sum += p;
                        edges += 1.0;
                    }
                }
                let mut p = sum / edges;
                let slope = |bit: usize| -> f32 {
                    (0..8)
                        .map(|c| if c & bit == 0 { -of[c] } else { of[c] })
                        .sum()
                };
                let normal = -(over_a * slope(1) + over_b * slope(2) + over_h * slope(4));
                let place = |p: Vec3| {
                    let out = across(i as f64 + f64::from(p.x), j as f64 + f64::from(p.y));
                    (out, rock.point(out, height(k as f64 + f64::from(p.z))))
                };
                let (out, mut point) = place(p);
                let spot = look(dug, skin, (out, place(Vec3::splat(0.5)).0), &point);
                if spot.whole > 0.0 {
                    // (The blocks' faces, edges and corners all go through the middle of the lattice's
                    // cells: what nobody dug keeps them sharp, right where the blocks beside have them.)
                    p = p.lerp(Vec3::splat(0.5), spot.whole);
                    point = place(p).1;
                }
                let normal = normal.normalize_or(Vec3::Y);
                found[cube(i, j, k)] = Some((vec3(point.at), normal, spot));
            }
        }
    }

    // A square across each edge of the lattice that goes from rock to air.
    let mut soup = Soup::default();
    let mut made: std::collections::HashMap<(usize, usize, usize), u32> = Default::default();
    let faces = [over_a, over_b, over_h].map(|n| n.normalize_or(Vec3::Y));
    for k in 0..=CELLS {
        for j in 0..=CELLS {
            for i in 0..=CELLS {
                let s = [i, j, k];
                let from = values[index(i, j, k)] > 0.0;
                for axis in 0..3 {
                    let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
                    // (Each edge is one piece's; those that come in from the pieces before are drawn by
                    // both, for the ones before may be blocks.)
                    if s[u] == 0 || s[v] == 0 || (axis == 2 && k == 0) {
                        continue;
                    }
                    let mut t = s;
                    t[axis] += 1;
                    let to = values[index(t[0], t[1], t[2])] > 0.0;
                    if from == to {
                        continue;
                    }
                    let corners = [(1, 1), (0, 1), (0, 0), (1, 0)].map(|(du, dv)| {
                        let mut c = s;
                        c[u] -= du;
                        c[v] -= dv;
                        cube(c[0], c[1], c[2])
                    });
                    let spots = corners.map(|c| found[c].expect("the surface goes through it"));
                    let best = spots
                        .iter()
                        .max_by(|p, q| p.2.within.total_cmp(&q.2.within))
                        .map_or(0, |p| p.2.mineral);
                    let mut of = [0; 4];
                    for (n, c) in corners.into_iter().enumerate() {
                        let (at, normal, mut spot) = spots[n];
                        if spot.mineral != best && spot.within > 0.0 {
                            // (Where two veins touch, one gives way to the other.)
                            spot.within = 0.02;
                        }
                        // (What nobody dug is lit as the blocks it is made of, face by face, for the
                        // same wall to look the same where both are drawn.)
                        let side = if spot.whole > 0.0 {
                            axis * 2 + usize::from(from)
                        } else {
                            6
                        };
                        of[n] = *made.entry((c, best, side)).or_insert_with(|| {
                            let mut lit = normal;
                            if side < 6 {
                                let out = if from { faces[axis] } else { -faces[axis] };
                                lit = normal.lerp(out, spot.whole).normalize_or(out);
                                if axis < 2 {
                                    let dark = 1.0 - (1.0 - SIDE) * spot.whole;
                                    spot.color = spot.color.map(|c| c * dark);
                                }
                            }
                            let k = soup.point(at, lit, &spot, best);
                            soup.cells[k as usize] = c as u32;
                            k
                        });
                    }
                    // Counter-clockwise seen from the air.
                    if from == (turns > 0.0) {
                        soup.indices
                            .extend([of[0], of[1], of[2], of[0], of[2], of[3]]);
                    } else {
                        soup.indices
                            .extend([of[0], of[2], of[1], of[0], of[3], of[2]]);
                    }
                }
            }
        }
    }
    (!soup.indices.is_empty()).then_some(soup)
}

/// The stain of gas on rock.
const GAS: [f32; 3] = [0.42, 0.46, 0.06];

/// What the rock is at a point of its surface.
fn look(
    dug: &Dug,
    skin: &Skin,
    (out, cell): ([f64; 2], [f64; 2]),
    p: &mmo_protocol::dig::Point,
) -> Spot {
    let rock = &dug.rock;
    // (Between two columns, it is the side of the higher one: a wall is the ground's, not rock
    // standing over the lower.)
    let half = 0.5 / PER_COLUMN;
    let k = [(-half, -half), (half, -half), (-half, half), (half, half)]
        .map(|(a, b)| skin.index(rock.fine([cell[0] + a, cell[1] + b])))
        .into_iter()
        .max_by(|a, b| skin.tops[*a].total_cmp(&skin.tops[*b]))
        .unwrap_or_default();
    let depth = skin.tops[k] - p.height;
    let ground = skin.colors[k];
    let ground = [ground[0], ground[1], ground[2]];
    let hollow = dug.hollow(p.at);
    let whole = if depth < -0.1 {
        0.0
    } else {
        // (Nor in the hollows of the deep: nobody dug them, and their walls are rock.)
        smoothstep(0.02, 0.1, hollow) * (1.0 - smoothstep(4.0, 4.8, depth))
    };
    // Under the ground, a little of what lies on it.
    let soil = ground.map(|c| c * 0.72);
    let bare = if depth < -0.1 {
        mix(skin.rock, ground, 0.25)
    } else {
        mix(soil, skin.rock, smoothstep(0.2, 0.7, depth))
    };
    // (Gas behind it stains the rock: who looks sees it coming.)
    let bare = match rock.pocket(p, skin.tops[k]) {
        Some(far) => mix(bare, GAS, smoothstep(-1.3, -0.15, -far) * 0.75),
        None => bare,
    };
    let vein = (whole < 0.99).then(|| rock.vein(p.at, depth)).flatten();
    let (across, high) = grain(skin, out, p.height);
    Spot {
        color: mix(bare, ground, whole),
        whole,
        mineral: vein.map_or(0, |v| v.mineral.index()),
        within: vein.map_or(-1.0, |v| v.within.clamp(-1.0, 2.0) as f32 - whole),
        high,
        across,
    }
}

/// The blocks of the patches nobody touched.
pub fn blocks(rock: &Rock, skin: &Skin, smooth: &[bool; PATCHES * PATCHES]) -> Soup {
    let mut soup = Soup::default();
    let corner = skin.corner();
    let per = skin.per;
    let (n, patch_of) = (CHUNK as i64 * per, PATCH * per as usize);
    let up = vec3(orbit::sub(
        rock.point(corner.map(|c| c as f64 + f64::from(CHUNK) / 2.0), 1.0)
            .at,
        rock.point(corner.map(|c| c as f64 + f64::from(CHUNK) / 2.0), 0.0)
            .at,
    ));
    // Which way round the corners go, seen from above.
    let at = |i: i64, j: i64, h: f64| {
        let across = [
            corner[0] as f64 + i as f64 / per as f64,
            corner[1] as f64 + j as f64 / per as f64,
        ];
        vec3(rock.point(across, h).at)
    };
    let (o, x, y) = (at(0, 0, 0.0), at(1, 0, 0.0), at(0, 1, 0.0));
    let turned = (x - o).cross(y - o).dot(up) < 0.0;
    let mut quad = |of: [Vec3; 4], normal: Vec3, color: [f32; 3]| {
        let first = soup.positions.len() as u32;
        let spot = Spot {
            color,
            whole: 1.0,
            within: -1.0,
            ..default()
        };
        for p in of {
            soup.point(p, normal, &spot, 0);
        }
        let order = if turned {
            [0, 2, 1, 0, 3, 2]
        } else {
            [0, 1, 2, 0, 2, 3]
        };
        soup.indices.extend(order.map(|k| first + k));
    };
    for j in 0..n {
        for i in 0..n {
            let patch = j as usize / patch_of * PATCHES + i as usize / patch_of;
            if smooth[patch] {
                continue;
            }
            let k = skin.index(Fine([corner[0] * per + i, corner[1] * per + j]));
            let top = skin.tops[k];
            let [r, g, b, _] = skin.colors[k];
            let color = [r, g, b];
            let round = [(i, j), (i + 1, j), (i + 1, j + 1), (i, j + 1)];
            quad(round.map(|(i, j)| at(i, j, top)), up, color);
            let sides = [
                (0, 1, k - skin.wide, [i, j - 1], j == 0),
                (1, 2, k + 1, [i + 1, j], i == n - 1),
                (2, 3, k + skin.wide, [i, j + 1], j == n - 1),
                (3, 0, k - 1, [i - 1, j], i == 0),
            ];
            for (a, b, next, beside, edge) in sides {
                let (a, b) = (round[a], round[b]);
                let side = |low: f64, high: f64| {
                    [
                        at(a.0, a.1, low),
                        at(b.0, b.1, low),
                        at(b.0, b.1, high),
                        at(a.0, a.1, high),
                    ]
                };
                let low = skin.tops[next].min(top);
                if low < top {
                    let of = side(low, top);
                    let mut out = (of[1] - of[0]).cross(up).normalize_or(up);
                    if turned {
                        out = -out;
                    }
                    quad(of, out, color.map(|c| c * SIDE));
                }
                // (Nor is there a slit where the smooth rock rounds off a block it meets.)
                let met = !edge && {
                    let [x, y] = beside;
                    smooth[y as usize / patch_of * PATCHES + x as usize / patch_of]
                };
                if met || edge {
                    quad(side(low - 3.0 * BLOCK, low), up, color);
                }
            }
        }
    }
    if soup.indices.is_empty() {
        // (A mesh of nothing cannot be drawn: one triangle no one sees.)
        for _ in 0..3 {
            let spot = Spot::default();
            let k = soup.point(Vec3::ZERO, Vec3::Y, &spot, 0);
            soup.indices.push(k);
        }
    }
    soup
}

#[cfg(test)]
mod tests {
    use super::*;
    use mmo_protocol::dig::{Plot, Stroke, lodes_near};
    use mmo_protocol::minerals::makeup;
    use mmo_protocol::nav::Nav;
    use std::collections::HashMap;

    fn plot() -> (Terrain, Rock) {
        let nav = Nav::new();
        let body = nav.beacons.iter().position(|b| b.en == "Mars").unwrap() as u32;
        let (_, _, terrain) = nav.body(body).unwrap();
        let makeup = makeup(&nav, body).unwrap();
        let lode = lodes_near(&terrain, &makeup, body, [0.6, 0.0, 0.8], 900.0)[0];
        let plot = Plot::of(lode.frame).unwrap();
        (terrain, Rock::new(&terrain, &makeup, plot))
    }

    #[test]
    fn a_hole_is_closed_and_faces_the_air() {
        let (terrain, rock) = plot();
        let skin = Skin::new(&terrain, &rock);
        let column = skin.corner().map(|c| c + 12);
        let top = skin.top(Fine(column.map(|c| c * skin.per)));
        let middle = rock.point(column.map(|c| c as f64), top - 0.5).at;
        let stroke = Stroke::new(middle, Tool::Laser).unwrap();
        let plot = rock.plot;
        let dug = Dug::new(rock, |p| {
            (p == plot).then_some(std::slice::from_ref(&stroke))
        });
        let mut edges: HashMap<([i32; 3], [i32; 3]), i32> = HashMap::new();
        let mut seen = 0;
        for piece in skin.felt(&dug.rock, stroke.at(), Tool::Laser) {
            let (lo, hi) = bounds(&dug.rock, &skin, piece);
            let part = dug.part(lo, hi);
            let Some(soup) = build(&part, &skin, piece) else {
                continue;
            };
            seen += 1;
            for of in soup.indices.as_chunks::<3>().0 {
                let p = of.map(|k| Vec3::from_array(soup.positions[k as usize]));
                let normal = of
                    .map(|k| Vec3::from_array(soup.normals[k as usize]))
                    .iter()
                    .sum::<Vec3>();
                let out = (p[1] - p[0]).cross(p[2] - p[0]);
                // (Thin triangles at the blocks' own corners may lean a little.)
                assert!(out.normalize_or_zero().dot(normal.normalize()) > -0.3);
                let key = |v: Vec3| (v * 512.0).round().as_ivec3().to_array();
                for (a, b) in [(0, 1), (1, 2), (2, 0)] {
                    *edges.entry((key(p[a]), key(p[b]))).or_default() += 1;
                }
            }
        }
        assert!(seen > 0);
        // Near the hole's middle, each edge is met by another the other way.
        let near = |v: [i32; 3]| {
            let v = IVec3::from_array(v).as_vec3() / 512.0;
            v.distance(vec3(stroke.at())) < 0.6
        };
        let open = edges
            .iter()
            .filter(|((a, b), n)| {
                near(*a) && near(*b) && edges.get(&(*b, *a)).copied().unwrap_or(0) != **n
            })
            .count();
        assert_eq!(open, 0, "of {}", edges.len());
    }

    #[test]
    fn what_nobody_dug_is_drawn_right_where_its_blocks_are() {
        let (terrain, rock) = plot();
        let skin = Skin::new(&terrain, &rock);
        let mounds = skin.mounds(&rock);
        let dug = Dug::new(rock, |_| None);
        let (mut points, mut sides) = (0, 0);
        for k in 0..(PATCHES * PATCHES) as i32 {
            let patch = [k % PATCHES as i32, k / PATCHES as i32];
            if mounds.contains(&patch) {
                continue;
            }
            for piece in skin.surface(&dug.rock, patch) {
                let Some(soup) = build(&dug, &skin, piece) else {
                    continue;
                };
                for (at, normal) in soup.positions.iter().zip(&soup.normals) {
                    let p = dug.rock.locate(at.map(f64::from));
                    if skin.top(p.fine) - p.height > 3.9 {
                        continue;
                    }
                    let off = (p.height / LATTICE - (p.height / LATTICE).round()).abs();
                    assert!(
                        off < 0.02,
                        "{off} {normal:?} {}",
                        skin.top(p.fine) - p.height
                    );
                    points += 1;
                    // Lit as a face of a block: from above, or from one of its four sides.
                    let up = normal[1].abs();
                    assert!(!(0.2..0.97).contains(&up), "{normal:?}");
                    sides += usize::from(up < 0.2);
                }
            }
        }
        assert!(points > 1_000 && sides > 0, "{points} {sides}");
    }

    #[test]
    fn blocks_give_way_to_what_is_dug() {
        let (terrain, rock) = plot();
        let skin = Skin::new(&terrain, &rock);
        let mut smooth = [false; PATCHES * PATCHES];
        let all = blocks(&rock, &skin, &smooth).indices.len();
        smooth[5] = true;
        let fewer = blocks(&rock, &skin, &smooth).indices.len();
        assert!(fewer < all && fewer > all / 2);
        // The mound stands on some of the plot, not on all of it.
        let stands = skin.mounds(&rock).len();
        assert!((1..PATCHES * PATCHES).contains(&stands), "{stands}");
    }
}
