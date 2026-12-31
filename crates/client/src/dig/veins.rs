//! What the scanner's pulse lights up: the veins and the geodes about, in their true shape, seen
//! through the rock. Their surface is worked out in the background, a small cube at a time, on a grid
//! coarser than the rock's own; what was dug is not there any more.

use std::sync::Arc;

use bevy::asset::{RenderAssetUsages, embedded_asset};
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::mesh::{Indices, MeshVertexBufferLayoutRef, PrimitiveTopology};
use bevy::pbr::{MaterialPipeline, MaterialPipelineKey};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, CompareFunction, RenderPipelineDescriptor, SpecializedMeshPipelineError,
};
use bevy::shader::ShaderRef;
use bevy::tasks::{AsyncComputeTaskPool, Task, block_on, futures_lite::future};
use mmo_protocol::dig::{Dug, Plot, Rock, Stroke};
use mmo_protocol::minerals::Mineral;
use mmo_protocol::nav::{conjugate, rotate};
use mmo_protocol::orbit::{self, V3};

use super::{Digs, World};
use crate::Screen;

pub struct VeinsPlugin;

impl Plugin for VeinsPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "veins.wgsl");
        app.add_plugins(MaterialPlugin::<VeinsMaterial>::default())
            .init_resource::<Lit>()
            .add_systems(OnExit(Screen::Playing), |mut lit: ResMut<Lit>| {
                *lit = Lit::default();
            })
            .add_systems(
                Update,
                shape
                    .after(super::scanner::listen)
                    .run_if(in_state(Screen::Playing)),
            );
    }
}

#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
pub struct VeinsMaterial {
    #[uniform(0)]
    how: Vec4,
    /// What darkens all the rest, drawn before the veins.
    veil: bool,
}

impl Material for VeinsMaterial {
    fn fragment_shader() -> ShaderRef {
        "embedded://mmo_client/dig/veins.wgsl".into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Premultiplied
    }

    fn depth_bias(&self) -> f32 {
        // (After the sky and the air, before the veins.)
        if self.veil { -400.0 } else { 0.0 }
    }

    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }

    /// Over the rock, whatever is before them.
    fn specialize(
        _: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _: &MeshVertexBufferLayoutRef,
        _: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        if let Some(depth) = &mut descriptor.depth_stencil {
            depth.depth_compare = Some(CompareFunction::Always);
        }
        Ok(())
    }
}

/// The grid's grain, metres, and its cells in a cube, a side.
const GRAIN: f64 = 0.35;
const CELLS: usize = 10;
const SIDE: f64 = GRAIN * CELLS as f64;
/// So near, metres, the thin veins that belong to no lode show too.
const THIN: f64 = 9.0;
/// Cubes worked out at once: few on the web, where they are done between two frames.
const AT_ONCE: usize = if cfg!(target_arch = "wasm32") { 1 } else { 6 };

/// So many tasks done, what they made is drawn: a few times in all.
const OFTEN: usize = if cfg!(target_arch = "wasm32") { 40 } else { 6 };

/// Where to look for what.
#[derive(Clone, Copy, Debug)]
enum Of {
    /// Every vein about, and the lode's: a ball round a point.
    Near(V3),
    /// The lode's seam and its web, but what the first already shows.
    Lode(V3),
    /// A geode of the plot.
    Geode(usize),
}

/// One cube to work out: its plot's rock, its corner in the grid of that plot's frame.
struct Cube {
    dug: Arc<Dug>,
    of: Of,
    corner: [i32; 3],
}

/// The points of a surface, in the site's frame.
#[derive(Default)]
pub struct Shape {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    colors: Vec<[f32; 4]>,
    indices: Vec<u32>,
}

impl Shape {
    fn join(&mut self, other: Shape) {
        let first = self.positions.len() as u32;
        self.positions.extend(other.positions);
        self.normals.extend(other.normals);
        self.colors.extend(other.colors);
        self.indices.extend(other.indices.iter().map(|k| k + first));
    }

    fn mesh(self) -> Mesh {
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::RENDER_WORLD,
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, self.colors)
        .with_inserted_indices(Indices::U32(self.indices))
    }
}

/// How to get from a plot's frame to the site's, and where the pulse left from there.
#[derive(Clone, Copy)]
struct Seat {
    foot: V3,
    back: [f64; 4],
    from: Vec3,
}

/// What of a plot's ground a pulse goes through.
type Ready = Vec<Cube>;

#[derive(Resource, Default)]
pub struct Lit {
    seat: Option<Seat>,
    plots: Vec<Task<Ready>>,
    cubes: Vec<Cube>,
    tasks: Vec<Task<Shape>>,
    made: Shape,
    /// What waits to be drawn, a little at a time while more comes.
    pending: usize,
    drawn: Vec<Entity>,
    material: Option<[Handle<VeinsMaterial>; 2]>,
    /// How far the pulse is and hears, how much is left of it (0 to 1), and since when.
    pub how: Vec4,
}

impl Lit {
    pub fn clear(&mut self, commands: &mut Commands) {
        for old in self.drawn.drain(..) {
            commands.entity(old).try_despawn();
        }
        (self.seat, self.made, self.pending) = (None, Shape::default(), 0);
        self.plots.clear();
        self.cubes.clear();
        self.tasks.clear();
    }

    /// A pulse leaves from a point of the site's frame.
    pub fn pulse(&mut self, commands: &mut Commands, digs: &Digs, from: Vec3, hears: f64) {
        self.clear(commands);
        let Some(world) = &digs.world else {
            return;
        };
        self.seat = Some(Seat {
            foot: world.foot,
            back: conjugate(world.turn),
            from,
        });
        let out = world.out_of(from.to_array().map(f64::from));
        let here = world.plot_at(out);
        let pool = AsyncComputeTaskPool::get();
        for (plot, what) in about(digs, world, out, here, hears) {
            if !plot.is_sound(&world.terrain) {
                continue;
            }
            let strokes: Vec<(Plot, Vec<Stroke>)> = plot
                .around()
                .filter_map(|p| Some((p, digs.strokes.get(&p)?.clone())))
                .collect();
            let (terrain, makeup) = (world.terrain, world.makeup);
            self.plots.push(pool.spawn(async move {
                let rock = Rock::new(&terrain, &makeup, plot);
                let dug = Dug::new(rock, |p| {
                    (strokes.iter().find(|(of, _)| *of == p)).map(|(_, s)| s.as_slice())
                });
                cubes(Arc::new(dug), out, hears, what)
            }));
        }
    }
}

/// What to look for in a plot.
#[derive(Clone, Copy, Default)]
struct What {
    near: bool,
    lode: bool,
    geodes: bool,
}

/// The plots with something to show within reach.
fn about(digs: &Digs, world: &World, out: V3, here: Plot, hears: f64) -> Vec<(Plot, What)> {
    use mmo_protocol::terrain::{BLOCK, CHUNK};
    let round = (hears / (f64::from(CHUNK) * BLOCK)).ceil() as i64;
    let mut found = vec![(
        here,
        What {
            near: true,
            geodes: true,
            lode: false,
        },
    )];
    for dx in -round..=round {
        for dy in -round..=round {
            let side = |k: u32, d: i64| u32::try_from(i64::from(k) + d);
            if let (Ok(x), Ok(y)) = (side(here.x, dx), side(here.y, dy))
                && (dx, dy) != (0, 0)
            {
                let geodes = What {
                    geodes: true,
                    ..default()
                };
                found.push((Plot { x, y, ..here }, geodes));
            }
        }
    }
    for lode in &digs.lodes {
        let (foot, _) = mmo_protocol::nav::Site::new(world.terrain, lode.frame).placed();
        if orbit::length(orbit::sub(foot, out)) < hears + 12.0
            && let Some(plot) = Plot::of(lode.frame)
        {
            match found.iter_mut().find(|(p, _)| *p == plot) {
                Some((_, what)) => what.lode = true,
                None => found.push((
                    plot,
                    What {
                        lode: true,
                        ..default()
                    },
                )),
            }
        }
    }
    found
}

/// The cubes of a plot's grid that may hold something of what is looked for, the pulse leaving from
/// `out` (from the world's centre).
fn cubes(dug: Arc<Dug>, out: V3, hears: f64, what: What) -> Ready {
    let rock = &dug.rock;
    let from = rock.locate(orbit::add([0.0; 3], local(rock, out))).at;
    let mut found = Vec::new();
    let mut fill = |of: Of, lo: V3, hi: V3, keep: &dyn Fn(V3) -> bool| {
        let [a, b] = [lo, hi].map(|v| v.map(|v| (v / SIDE).floor() as i32));
        for x in a[0]..=b[0] {
            for y in a[1]..=b[1] {
                for z in a[2]..=b[2] {
                    let corner = [x, y, z];
                    let middle = corner.map(|k| (f64::from(k) + 0.5) * SIDE);
                    let far = orbit::length(orbit::sub(middle, from));
                    if far < hears + SIDE * 0.5 && keep(middle) {
                        found.push(Cube {
                            dug: dug.clone(),
                            of,
                            corner,
                        });
                    }
                }
            }
        }
    };
    // (Half the way across a cube.)
    let half = SIDE * 0.87;
    if what.near {
        let round = |at: V3| orbit::length(orbit::sub(at, from)) < THIN + half;
        let of = |k: f64| from.map(|v| v + k * THIN);
        fill(Of::Near(from), of(-1.0), of(1.0), &round);
    }
    if what.lode
        && let Some((lode, middle)) = rock.lode_at()
    {
        let reach = lode.wide + 1.0;
        let seam = |at: V3| {
            let [x, z] = lode.winds((middle[1] - at[1]).max(0.0));
            let off = (at[0] - middle[0] - x).hypot(at[2] - middle[2] - z);
            // (A cube all in the ball round the player is there already.)
            off < reach + half && orbit::length(orbit::sub(at, from)) > THIN - half
        };
        let wide = reach + 9.0;
        let down = mmo_protocol::dig::DEEPEST.min(hears + 4.0);
        let lo = orbit::add(middle, [-wide, -down, -wide]);
        let hi = orbit::add(middle, [wide, lode.high + 1.0, wide]);
        fill(Of::Lode(from), lo, hi, &seam);
    }
    if what.geodes {
        for (k, geode) in rock.geodes().iter().enumerate() {
            let wide = geode.wide * 1.2 + 0.6;
            let shell = |at: V3| {
                let far = orbit::length(orbit::sub(at, geode.at));
                far < wide + half && far > geode.wide * 0.8 - half
            };
            let of = |s: f64| geode.at.map(|v| v + s * wide);
            fill(Of::Geode(k), of(-1.0), of(1.0), &shell);
        }
    }
    // The nearest first.
    found.sort_by(|a, b| {
        let far = |c: &Cube| {
            let middle = c.corner.map(|k| (f64::from(k) + 0.5) * SIDE);
            orbit::length(orbit::sub(middle, from))
        };
        far(b).total_cmp(&far(a))
    });
    found
}

/// A point from the world's centre, in a rock's plot.
fn local(rock: &Rock, out: V3) -> V3 {
    let foot = rock.from_centre([0.0; 3]);
    let axis = |k: usize| {
        let mut one = [0.0; 3];
        one[k] = 1.0;
        orbit::sub(rock.from_centre(one), foot)
    };
    let off = orbit::sub(out, foot);
    [0, 1, 2].map(|k| orbit::dot(off, axis(k)))
}

/// The colour a mineral shows in: its own, as bright as can be.
pub fn color(mineral: Mineral) -> [f32; 3] {
    let of = mineral.look().color;
    let most = of.into_iter().fold(0.05, f32::max);
    of.map(|v| v / most)
}

/// The surface in a cube.
fn march(cube: &Cube, seat: &Seat) -> Shape {
    /// Samples a side: one more all round, for the normals and the cubes beside.
    const N: usize = CELLS + 2;
    let rock = &cube.dug.rock;
    let place = |k: [f64; 3]| -> V3 {
        [0, 1, 2].map(|a| (f64::from(cube.corner[a]) * CELLS as f64 + k[a] - 1.0) * GRAIN)
    };
    let index = |i: usize, j: usize, k: usize| (j * N + k) * N + i;
    let mut within = vec![-1.0f32; N * N * N];
    let mut minerals = vec![None::<Mineral>; N * N * N];
    let mut any = false;
    for k in 0..N {
        for i in 0..N {
            // (Straight up a plot, the ground's column stays the same or nearly.)
            let middle = rock.locate(place([i as f64, N as f64 / 2.0, k as f64]));
            let top = rock.ground(middle.fine);
            for j in 0..N {
                let at = place([i as f64, j as f64, k as f64]);
                let p = rock.locate(at);
                let found = match cube.of {
                    Of::Geode(k) => {
                        let geode = &rock.geodes()[k];
                        Some((geode.mineral, geode.shell(at)))
                    }
                    Of::Near(from) | Of::Lode(from) => rock.shown(at, top - p.height).map(|vein| {
                        let far = orbit::length(orbit::sub(at, from));
                        let ball = match cube.of {
                            Of::Near(_) => THIN - far,
                            _ if !rock.by_its_lode(at, top - p.height) => -1.0,
                            _ => far - THIN,
                        };
                        (vein.mineral, vein.within.min(ball))
                    }),
                };
                let Some((mineral, mut value)) = found else {
                    continue;
                };
                if value > 0.0
                    && !matches!(cube.of, Of::Geode(_))
                    && cube.dug.density(&p, top) <= 0.0
                {
                    value = -0.12;
                }
                any |= value > 0.0;
                within[index(i, j, k)] = value.clamp(-1.0, 1.0) as f32;
                minerals[index(i, j, k)] = Some(mineral);
            }
        }
    }
    let mut shape = Shape::default();
    if !any {
        return shape;
    }
    const CORNERS: [[usize; 3]; 8] = [
        [0, 0, 0],
        [1, 0, 0],
        [0, 1, 0],
        [1, 1, 0],
        [0, 0, 1],
        [1, 0, 1],
        [0, 1, 1],
        [1, 1, 1],
    ];
    let mut points = vec![u32::MAX; N * N * N];
    for k in 0..N - 1 {
        for j in 0..N - 1 {
            for i in 0..N - 1 {
                let of = CORNERS.map(|[a, b, c]| index(i + a, j + b, k + c));
                let v = of.map(|k| within[k]);
                let inside = v.iter().filter(|v| **v > 0.0).count();
                if inside == 0 || inside == 8 {
                    continue;
                }
                let (mut sum, mut count) = (Vec3::ZERO, 0.0);
                for a in 0..8 {
                    for bit in [1, 2, 4] {
                        let b = a | bit;
                        if b != a && (v[a] > 0.0) != (v[b] > 0.0) {
                            let t = v[a] / (v[a] - v[b]);
                            let [p, q] =
                                [a, b].map(|k| UVec3::from(CORNERS[k].map(|c| c as u32)).as_vec3());
                            sum += p.lerp(q, t);
                            count += 1.0;
                        }
                    }
                }
                let slope = |axis: usize| -> f32 {
                    (0..8)
                        .map(|k| if CORNERS[k][axis] == 1 { v[k] } else { -v[k] })
                        .sum()
                };
                let out = -Vec3::new(slope(0), slope(1), slope(2));
                let best = (0..8).max_by(|a, b| v[*a].total_cmp(&v[*b])).unwrap_or(0);
                let [r, g, b] = minerals[of[best]].map_or([1.0; 3], color);
                let p = sum / count + Vec3::new(i as f32, j as f32, k as f32);
                let centre = rock.from_centre(place(p.to_array().map(f64::from)));
                let turn = |v: V3| rotate(seat.back, v);
                let here = turn(orbit::sub(centre, seat.foot)).map(|v| v as f32);
                let normal = orbit::sub(
                    rock.from_centre(out.to_array().map(f64::from)),
                    rock.from_centre([0.0; 3]),
                );
                let normal = Vec3::from_array(turn(normal).map(|v| v as f32));
                points[index(i, j, k)] = shape.positions.len() as u32;
                shape.positions.push(here);
                shape.normals.push(normal.normalize_or(Vec3::Y).to_array());
                let far = Vec3::from_array(here).distance(seat.from);
                shape.colors.push([r, g, b, far / 100.0]);
            }
        }
    }
    // A face across each edge the surface goes through; those of the cubes beside are theirs.
    for k in 1..N - 1 {
        for j in 1..N - 1 {
            for i in 1..N - 1 {
                let here = within[index(i, j, k)] > 0.0;
                for (axis, step) in [[1, 0, 0], [0, 1, 0], [0, 0, 1]].into_iter().enumerate() {
                    let there = within[index(i + step[0], j + step[1], k + step[2])] > 0.0;
                    if here == there {
                        continue;
                    }
                    let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
                    let cell = |du: usize, dv: usize| {
                        let mut c = [i, j, k];
                        c[u] -= du;
                        c[v] -= dv;
                        points[index(c[0], c[1], c[2])]
                    };
                    let [a, b, c, d] = [cell(1, 1), cell(0, 1), cell(0, 0), cell(1, 0)];
                    if here {
                        shape.indices.extend([a, b, c, a, c, d]);
                    } else {
                        shape.indices.extend([a, c, b, a, d, c]);
                    }
                }
            }
        }
    }
    shape
}

/// The cubes made, a few at a time, and drawn as they come.
fn shape(
    mut commands: Commands,
    digs: Res<Digs>,
    lit: ResMut<Lit>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<VeinsMaterial>>,
    cameras: Query<Entity, With<crate::sky::MainCamera>>,
) {
    let lit = lit.into_inner();
    let Some(seat) = lit.seat else {
        return;
    };
    let root = digs.root();
    if lit.how.z <= 0.0 || root.is_none() {
        lit.clear(&mut commands);
        return;
    }
    let how = lit.how;
    let [material, veil] = lit
        .material
        .get_or_insert_with(|| [false, true].map(|veil| materials.add(VeinsMaterial { how, veil })))
        .clone();
    for of in [&material, &veil] {
        if let Some(mut material) = materials.get_mut(of) {
            material.how = how;
        }
    }
    if lit.drawn.is_empty()
        && let Ok(eye) = cameras.single()
    {
        // (A ball round the eye, seen from within.)
        let mut ball = Mesh::from(Sphere::new(2.0))
            .with_inverted_winding()
            .expect("triangles");
        let points = ball.count_vertices();
        ball.insert_attribute(
            Mesh::ATTRIBUTE_COLOR,
            vec![[0.0, 0.0, 0.0, -1.0f32]; points],
        );
        let ball = commands
            .spawn((
                ChildOf(eye),
                Mesh3d(meshes.add(ball)),
                MeshMaterial3d(veil),
                Transform::default(),
                Visibility::default(),
                NotShadowCaster,
                NotShadowReceiver,
            ))
            .id();
        lit.drawn.push(ball);
    }
    let mut come = Vec::new();
    lit.plots.retain_mut(|task| {
        let ready = block_on(future::poll_once(task));
        let waits = ready.is_none();
        come.extend(ready.into_iter().flatten());
        waits
    });
    if !come.is_empty() {
        lit.cubes.extend(come);
    }
    let (made, pending) = (&mut lit.made, &mut lit.pending);
    lit.tasks.retain_mut(|task| {
        let ready = block_on(future::poll_once(task));
        let waits = ready.is_none();
        if let Some(shape) = ready {
            made.join(shape);
            *pending += 1;
        }
        waits
    });
    let pool = AsyncComputeTaskPool::get();
    while lit.tasks.len() < AT_ONCE {
        // (Several to a task: most are empty.)
        let left = lit.cubes.len();
        let many = if cfg!(target_arch = "wasm32") { 1 } else { 12 };
        let some = lit.cubes.split_off(left.saturating_sub(many));
        if some.is_empty() {
            break;
        }
        lit.tasks.push(pool.spawn(async move {
            let mut all = Shape::default();
            for cube in some.iter().rev() {
                all.join(march(cube, &seat));
            }
            all
        }));
    }
    let done = lit.tasks.is_empty() && lit.plots.is_empty() && lit.cubes.is_empty();
    if (done || lit.pending >= OFTEN) && !lit.made.indices.is_empty() {
        lit.pending = 0;
        let shape = std::mem::take(&mut lit.made);
        let drawn = commands
            .spawn((
                ChildOf(root.expect("looked at above")),
                Mesh3d(meshes.add(shape.mesh())),
                MeshMaterial3d(material),
                Transform::default(),
                Visibility::default(),
                NotShadowCaster,
                NotShadowReceiver,
            ))
            .id();
        lit.drawn.push(drawn);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mmo_protocol::dig::lodes_near;
    use mmo_protocol::minerals::makeup;
    use mmo_protocol::nav::Nav;

    #[test]
    fn a_pulse_shows_the_lode_beside_and_not_what_was_dug() {
        let nav = Nav::new();
        let body = nav.beacons.iter().position(|b| b.en == "Mars").unwrap() as u32;
        let (_, _, terrain) = nav.body(body).unwrap();
        let makeup = makeup(&nav, body).unwrap();
        let lode = lodes_near(&terrain, &makeup, body, [0.6, 0.0, 0.8], 900.0)[0];
        let plot = Plot::of(lode.frame).unwrap();
        let rock = Rock::new(&terrain, &makeup, plot);
        let (_, middle) = rock.lode_at().unwrap();
        let from = orbit::add(middle, [12.0, 1.0, 0.0]);
        let out = rock.from_centre(from);
        let seat = Seat {
            foot: rock.from_centre([0.0; 3]),
            back: [0.0, 0.0, 0.0, 1.0],
            from: Vec3::ZERO,
        };
        let what = What {
            near: true,
            lode: true,
            geodes: true,
        };
        let shown = |strokes: &[Stroke]| {
            let dug = Dug::new(rock.clone(), |p| (p == plot).then_some(strokes));
            let began = std::time::Instant::now();
            let cubes = cubes(Arc::new(dug), out, 26.0, what);
            let mut all = Shape::default();
            for cube in &cubes {
                all.join(march(cube, &seat));
            }
            println!("{} cubes, {:?}", cubes.len(), began.elapsed());
            all
        };
        let whole = shown(&[]);
        assert!(whole.indices.len() > 3_000, "{}", whole.indices.len());
        // Its faces look out of it, all of them made of points that are there.
        let mut agree = 0;
        for of in whole.indices.as_chunks::<3>().0 {
            let p = of.map(|k| Vec3::from_array(whole.positions[k as usize]));
            let n = of
                .map(|k| Vec3::from_array(whole.normals[k as usize]))
                .iter()
                .sum::<Vec3>();
            agree += usize::from((p[1] - p[0]).cross(p[2] - p[0]).dot(n) >= 0.0);
        }
        assert!(agree * 100 > whole.indices.len() / 3 * 93, "{agree}");
        // The seam's middle, dug away, is not shown any more.
        let [x, z] = lode.winds(3.0);
        let seam = orbit::add(middle, [x, -3.0, z]);
        let near = |shape: &Shape| {
            let seam = Vec3::from_array(
                rotate(
                    [0.0, 0.0, 0.0, 1.0],
                    orbit::sub(rock.from_centre(seam), seat.foot),
                )
                .map(|v| v as f32),
            );
            (shape.positions.iter())
                .filter(|p| Vec3::from_array(**p).distance(seam) < 1.0)
                .count()
        };
        assert!(near(&whole) > 0);
        let strokes: Vec<Stroke> = (0..27)
            .filter_map(|k| {
                let off = [k % 3, k / 3 % 3, k / 9].map(|k| f64::from(k - 1) * 1.1);
                Stroke::new(orbit::add(seam, off), mmo_protocol::dig::Tool::Ship)
            })
            .collect();
        assert_eq!(near(&shown(&strokes)), 0);
    }
}
