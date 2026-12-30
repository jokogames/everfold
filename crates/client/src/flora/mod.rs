//! What grows round the player on the worlds beyond the solar system: grass and flowers at their
//! feet, thickets, woods, and here and there a giant seen from kilometres away.
//!
//! Nothing of it is stored or sent: which life covers a world and where it is thick come from its
//! seed (`mmo_protocol::flora`), the plants themselves too (`species.rs`, `grow.rs`). So everyone
//! walks in the same woods. The ground is cut into patches of four sizes, one for each size of
//! plant; those round the view are planted in the background. Near, each plant is drawn by itself;
//! farther, a patch is one mesh of coarse blocks. Nothing grows where one builds, lands or digs.

mod grow;
pub mod species;

pub use grow::{Form, Soup};

use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use bevy::tasks::{AsyncComputeTaskPool, Task, block_on};
use mmo_protocol::flora::{self, Climate, Life};
use mmo_protocol::nav::{Frame, Site, conjugate, rotate};
use mmo_protocol::procgen::Rng;
use mmo_protocol::terrain::{BLOCK, Terrain, face_direction};
use mmo_protocol::{caves, orbit, ruins, town};

use self::grow::Model;
use self::species::{Species, TIERS};
use crate::graphics::{Graphics, Param};
use crate::player::{Footing, Player};
use crate::ship::{Helmed, Ship};
use crate::sky::MainCamera;
use crate::space::{Cosmos, Rails, Step, WorldPos, dquat, dvec};
use crate::system::SystemThing;
use crate::{InGame, Screen, Session};

pub struct FloraPlugin;

impl Plugin for FloraPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Flora>()
            .init_resource::<Place>()
            .add_systems(OnExit(Screen::Playing), forget)
            .add_systems(
                Update,
                (settle, look_about)
                    .chain()
                    .in_set(Step::Late)
                    .run_if(in_state(Screen::Playing)),
            );
    }
}

/// The patches of a size of plants: how wide they are (the power of two of columns, half a metre
/// each), how many plants there are in one where it is thickest, how far they are seen, and how
/// far each plant is drawn by itself, in its finest blocks then in coarser ones (metres).
struct Tier {
    span: u32,
    full: f32,
    seen: f32,
    fine: f32,
    single: f32,
}

const PATCHES: [Tier; TIERS] = [
    Tier {
        span: 5,
        full: 120.0,
        seen: 44.0,
        fine: 0.0,
        single: 0.0,
    },
    Tier {
        span: 7,
        full: 42.0,
        seen: 210.0,
        fine: 48.0,
        single: 100.0,
    },
    Tier {
        span: 8,
        full: 30.0,
        seen: 1_100.0,
        fine: 120.0,
        single: 280.0,
    },
    Tier {
        span: 11,
        full: 2.6,
        seen: 6_000.0,
        fine: 700.0,
        single: 1_800.0,
    },
];

/// Patches planted at once in the background, and shown for the first time in a frame, at most.
const GROWING: usize = 20;
const SHOWN: usize = 5;

/// A patch: its size, its face of the world, and where on it.
type Key = (usize, u8, u32, u32);

/// One plant of a patch.
#[derive(Clone, Copy, Debug)]
struct Plant {
    species: u16,
    shape: u16,
    /// Its foot, in the patch's frame, metres.
    at: Vec3,
    turn: f32,
    grown: f32,
    /// Its colours against its species'.
    shade: f32,
}

impl Plant {
    fn place(&self) -> Transform {
        Transform::from_translation(self.at)
            .with_rotation(Quat::from_rotation_y(self.turn))
            .with_scale(Vec3::splat(self.grown))
    }
}

struct Patch {
    /// Its plants, once they are known.
    plants: Option<Arc<Vec<Plant>>>,
    planting: Option<Task<Vec<Plant>>>,
    /// Its frame in the site's.
    at: Transform,
    /// What is shown of it: how coarse, and round what (see [`Flora::clear`]).
    entity: Option<Entity>,
    shown: Option<(u8, u64)>,
    /// Its one mesh being made, and what for.
    merging: Option<(Task<Model>, (u8, u64))>,
    /// The trunks one walks into: where in the site's frame, how thick, from where up to where.
    trunks: Vec<(Vec2, f32, Vec2)>,
}

/// The meshes of a species' shape: what the star lights, what gives light.
type Meshes = [Option<Handle<Mesh>>; 2];

/// The life round the player: the site it is seen from, and the patches planted.
#[derive(Resource, Default)]
pub struct Flora {
    site: Option<Site>,
    root: Option<Entity>,
    patches: HashMap<Key, Patch>,
    /// The plants of the world whose beacon it is.
    known: Option<(u32, Arc<species::Flora>)>,
    learning: Option<(u32, Task<species::Flora>)>,
    meshes: HashMap<(usize, u16, u16, u8), Meshes>,
    matter: Option<[Handle<StandardMaterial>; 2]>,
    /// How thick and how far, as the settings have it.
    asked: (f32, f32),
    /// Where nothing grows, in the site's frame: circles round what is built and landed.
    clear: Vec<(Vec2, f32)>,
    /// The same for what is dug, and how many strokes were known then.
    scars: Vec<(Vec2, f32)>,
    struck: Option<usize>,
}

/// What the player's surroundings are like, for what is heard and lit there.
#[derive(Resource, Default, Clone, Copy, Debug)]
pub struct Place {
    /// The life of the world one is on.
    pub life: Option<Life>,
    /// How thick it grows there, 0 to 1.
    pub lush: f32,
    /// How near the sea, 0 to 1.
    pub shore: f32,
    /// How high up it is, 0 at the lowest to 1 on the peaks.
    pub height: f32,
    looked: f64,
}

fn forget(mut flora: ResMut<Flora>, mut place: ResMut<Place>) {
    // (Its entities go with the game's.)
    *flora = Flora::default();
    *place = Place::default();
}

fn direction(face: u8, i: f64, j: f64, n: f64) -> [f64; 3] {
    face_direction(face, (i + 0.5) / n * 2.0 - 1.0, (j + 0.5) / n * 2.0 - 1.0)
}

/// What grows in a patch.
fn plants_of(
    key: Key,
    body: u32,
    terrain: &Terrain,
    flora: &species::Flora,
    thick: f32,
) -> Vec<Plant> {
    let (tier, face, a, b) = key;
    let patch = &PATCHES[tier];
    let wide = 1u32 << patch.span;
    let n = f64::from(Terrain::columns(terrain.deepest()));
    let first = [a << patch.span, b << patch.span];
    let mut rng = Rng::new(
        flora::seed_of(terrain)
            ^ (u64::from(a) << 32 | u64::from(b)).wrapping_mul(0x9E37_79B9_7F4A_7C15)
            ^ ((tier as u64 + 11) << 8 | u64::from(face)).wrapping_mul(0xA24B_AED4_963E_E407),
    );
    let middle = direction(
        face,
        f64::from(first[0] + wide / 2),
        f64::from(first[1] + wide / 2),
        n,
    );
    let half = f64::from(wide) * BLOCK * 0.75;
    // Not in the city; its fields are its own.
    let far_town = town::away(terrain, middle);
    if far_town.is_some_and(|far| far < 380.0 + half) {
        return Vec::new();
    }
    // The ground, here and there in the patch: its height and its slope.
    const GRID: usize = 5;
    let step = f64::from(wide) / (GRID - 1) as f64;
    let mut heights = [[0.0; GRID]; GRID];
    for (j, row) in heights.iter_mut().enumerate() {
        for (i, high) in row.iter_mut().enumerate() {
            let at = [i, j].map(|k| k as f64 * step);
            let dir = direction(
                face,
                f64::from(first[0]) + at[0],
                f64::from(first[1]) + at[1],
                n,
            );
            *high = terrain.elevation(dir);
        }
    }
    let ground = |i: f64, j: f64| {
        let (x, y) = (i / step, j / step);
        let (k, l) = ((x as usize).min(GRID - 2), (y as usize).min(GRID - 2));
        let (u, v) = (x - k as f64, y - l as f64);
        let (p, q) = (heights[l], heights[l + 1]);
        let low = p[k] + (p[k + 1] - p[k]) * u;
        let high = q[k] + (q[k + 1] - q[k]) * u;
        let run = step * BLOCK;
        let across = (p[k + 1] - p[k]) / run;
        let up = (q[k] - p[k]) / run;
        (
            low + (high - low) * v,
            1.0 / (1.0 + across * across + up * up).sqrt(),
        )
    };
    let holes: Vec<_> = caves::caves_near(terrain, body, middle, half + 60.0)
        .iter()
        .map(|c| (c.dir, caves::HILL_RADIUS + 5.0))
        .chain(
            // Ruins are overgrown, but no tree stands in them.
            ruins::ruins_near(terrain, body, middle, half + ruins::REACH)
                .iter()
                .map(|r| (r.dir, ruins::REACH * [0.0, 0.35, 0.8, 1.6][tier])),
        )
        .collect();
    let site = Site::new(*terrain, patch_frame(key, body));
    let (foot, turn) = site.placed();
    let back = conjugate(turn);
    let kinds = &flora.tiers[tier];
    let many = patch.full * thick * (0.35 + 0.75 * flora.life.thickness());
    let many = many as usize + usize::from(rng.unit() < many.fract());
    let mut plants = Vec::new();
    for _ in 0..many {
        // (Always as many draws, for what is refused not to move the others.)
        let (u, v) = (rng.unit(), rng.unit());
        let (chance, which, shape) = (rng.unit(), rng.unit(), rng.next_u64());
        let (turned, grown, shade) = (rng.unit(), rng.unit(), rng.unit());
        let (i, j) = (
            f64::from(u) * f64::from(wide),
            f64::from(v) * f64::from(wide),
        );
        let (high, slope) = ground(i, j);
        let (i, j) = (f64::from(first[0]) + i, f64::from(first[1]) + j);
        let dir = direction(face, i, j, n);
        let climate = flora::climate(terrain, flora.life, dir, high, slope);
        // Thickets and clearings: the small fill what the great leave.
        let open = match tier {
            0 => 0.35 + 0.65 * climate.lush,
            1 => climate.lush * (0.35 + 0.8 * climate.patch),
            2 => climate.lush * climate.lush * (0.25 + 1.0 * climate.patch),
            _ => climate.lush,
        };
        if climate.lush < 0.05 || chance > open {
            continue;
        }
        let apart = |of: [f64; 3]| orbit::length(orbit::sub(dir, of)) * terrain.radius;
        if holes.iter().any(|(of, room)| apart(*of) < *room) {
            continue;
        }
        let shares: Vec<f32> = kinds.iter().map(|s| s.at_home(&climate)).collect();
        let mut left = which * shares.iter().sum::<f32>();
        let chosen = (shares.iter())
            .position(|share| {
                left -= share;
                left <= 0.0
            })
            .unwrap_or(0);
        let top = terrain.top(dir);
        let out = orbit::scale(dir, terrain.radius + top);
        let at = rotate(back, orbit::sub(out, foot));
        plants.push(Plant {
            species: chosen as u16,
            shape: (shape % kinds[chosen].shapes.len() as u64) as u16,
            at: Vec3::from_array(at.map(|v| v as f32)),
            turn: turned * std::f32::consts::TAU,
            // Mostly near its species' size, a few far smaller.
            grown: if grown < 0.18 {
                0.4 + grown * 1.6
            } else {
                0.72 + 0.62 * grown
            },
            shade: 0.8 + 0.4 * shade,
        });
    }
    plants
}

/// The frame of the ground at a patch's middle.
fn patch_frame((tier, face, a, b): Key, body: u32) -> Frame {
    let span = PATCHES[tier].span;
    let half = 1u32 << (span - 1);
    Frame::Ground {
        body,
        face,
        cell: [(a << span) + half, (b << span) + half],
    }
}

/// All the plants of a patch in one.
fn merge(flora: &species::Flora, tier: usize, level: u8, plants: &[Plant]) -> Model {
    let mut all = Model::default();
    for plant in plants {
        let model =
            &flora.tiers[tier][plant.species as usize].shapes[plant.shape as usize][level as usize];
        let at = plant.place();
        all.plain.put(&model.plain, &at, plant.shade);
        all.lit.put(&model.lit, &at, 1.0);
    }
    all
}

/// The plants of a patch that stand clear of what is built.
fn left(plants: &[Plant], at: &Transform, clear: &[(Vec2, f32)], more: f32) -> Vec<Plant> {
    plants
        .iter()
        .filter(|p| {
            let spot = at.transform_point(p.at).xz();
            clear.iter().all(|(c, r)| c.distance(spot) > r + more)
        })
        .copied()
        .collect()
}

/// A number for the circles that touch a patch: none is zero.
fn holes(clear: &[(Vec2, f32)], at: Vec2, reach: f32) -> u64 {
    let mut hash = std::hash::DefaultHasher::new();
    let mut some = false;
    for (c, r) in clear {
        if c.distance(at) < reach + r {
            some = true;
            for v in [c.x, c.y, *r] {
                ((v * 2.0).round() as i32).hash(&mut hash);
            }
        }
    }
    if some { hash.finish() | 1 } else { 0 }
}

impl Flora {
    /// Whether someone standing there (in the site's frame) is in a trunk.
    pub fn blocks(&self, frame: Frame, at: Vec3, radius: f32) -> bool {
        self.site.as_ref().is_some_and(|s| s.frame == frame)
            && self.patches.values().any(|p| {
                p.trunks.iter().any(|(c, r, y)| {
                    c.distance_squared(at.xz()) < (r + radius) * (r + radius)
                        && at.y < y.y
                        && at.y + 1.7 > y.x
                })
            })
    }

    /// The plant met first by a look (in the frame of the ground one is on): how far, and which.
    pub fn met(&self, frame: Frame, from: Vec3, way: Vec3) -> Option<(f32, Met<'_>)> {
        self.site.as_ref().filter(|s| s.frame == frame)?;
        let (_, known) = self.known.as_ref()?;
        let mut best: Option<(f32, Met)> = None;
        for ((tier, ..), patch) in &self.patches {
            let near = patch.shown.is_some_and(|(level, _)| level < 2);
            let (Some(plants), true) = (&patch.plants, near) else {
                continue;
            };
            for plant in plants.iter() {
                let species = &known.tiers[*tier][plant.species as usize];
                let foot = patch.at.transform_point(plant.at);
                let (wide, high) = (species.reach.0 * plant.grown, species.reach.1 * plant.grown);
                let middle = foot + Vec3::Y * high * 0.6;
                let along = (middle - from).dot(way);
                let least = (wide * 0.55).max(0.08) + along * 0.004;
                let off = middle - from - way * along;
                let hit = along > 0.4
                    && off.xz().length() < least
                    && off.y.abs() < (high * 0.45).max(least);
                if hit && along < 260.0 && best.as_ref().is_none_or(|(d, _)| along < *d) {
                    best = Some((
                        along,
                        Met {
                            species,
                            life: known.life,
                            high,
                            at: foot,
                        },
                    ));
                }
            }
        }
        best
    }

    /// Whether the plants at one's feet are there (for the captures).
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub fn grown(&self) -> bool {
        (self.patches.values()).all(|p| p.planting.is_none() && p.merging.is_none())
            && !self.patches.is_empty()
    }
}

/// A plant looked at.
pub struct Met<'a> {
    pub species: &'a Species,
    pub life: Life,
    pub high: f32,
    pub at: Vec3,
}

/// What grows round the view is there, and nothing else.
#[allow(clippy::too_many_arguments)]
fn settle(
    mut commands: Commands,
    session: Res<Session>,
    time: Res<Time>,
    cosmos: Res<Cosmos>,
    graphics: Res<Graphics>,
    digs: Res<crate::dig::Digs>,
    mut flora: ResMut<Flora>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    cameras: Query<&GlobalTransform, With<MainCamera>>,
    roots: Query<&GlobalTransform>,
    flown: Query<&Ship, With<Helmed>>,
    walkers: Query<&Footing, With<Player>>,
    builds: Query<(&Ship, &Transform)>,
) {
    let flora = &mut *flora;
    let frame = crate::caves::ground_frame(&flown, &walkers);
    let (thick, far): (f32, f32) = graphics.pick(
        Param::Plants,
        &[(0.0, 0.0), (0.45, 0.6), (1.0, 1.0), (1.45, 1.5)],
    );
    // (A phone and a browser have less to spare.)
    let far = if cfg!(any(target_arch = "wasm32", target_os = "android")) {
        far * 0.6
    } else {
        far
    };
    let world = frame.and_then(|frame| match frame {
        Frame::Ground { body, .. } if thick > 0.0 => {
            let (system, _, terrain) = cosmos.nav.body(body)?;
            let life = terrain.life?;
            (system == cosmos.shown).then_some((body, frame, terrain, life))
        }
        _ => None,
    });
    let seen_from = flora.site.as_ref().map(|s| s.frame);
    if seen_from != world.map(|w| w.1) || flora.asked != (thick, far) {
        if let Some(root) = flora.root.take() {
            commands.entity(root).try_despawn();
        }
        flora.patches.clear();
        flora.clear.clear();
        flora.struck = None;
        flora.asked = (thick, far);
        flora.site = world.map(|(_, frame, terrain, _)| Site::new(terrain, frame));
    }
    let Some((body, frame, terrain, life)) = world else {
        return;
    };
    let pool = AsyncComputeTaskPool::get();
    if flora.known.as_ref().is_none_or(|(of, _)| *of != body) {
        match &mut flora.learning {
            Some((of, task)) if *of == body => {
                if task.is_finished() {
                    let known = block_on(task);
                    flora.known = Some((body, Arc::new(known)));
                    flora.meshes.clear();
                    flora.learning = None;
                }
            }
            _ => {
                let task = pool.spawn(async move { species::Flora::of(&terrain, life) });
                flora.learning = Some((body, task));
            }
        }
        return;
    }
    let matter = flora
        .matter
        .get_or_insert_with(|| {
            [
                materials.add(StandardMaterial {
                    perceptual_roughness: 0.9,
                    reflectance: 0.15,
                    ..default()
                }),
                materials.add(StandardMaterial {
                    unlit: true,
                    ..default()
                }),
            ]
        })
        .clone();
    let root = *flora.root.get_or_insert_with(|| {
        let (at, turn) = cosmos.nav.frame_at(frame, session.universe_time(&time));
        commands
            .spawn((
                InGame,
                SystemThing,
                Rails::Frame(frame),
                WorldPos(dvec(at)),
                Transform::from_rotation(dquat(turn)),
                Visibility::default(),
            ))
            .id()
    });
    let (Ok(camera), Ok(place)) = (cameras.single(), roots.get(root)) else {
        // (Placed at the next frame.)
        return;
    };
    let (Some(site), Some((_, known))) = (&flora.site, &flora.known) else {
        return;
    };
    let eye = place
        .affine()
        .inverse()
        .transform_point3(camera.translation());
    if !eye.is_finite() || eye.length() > 25_000.0 {
        return;
    }
    let Frame::Ground { face, cell, .. } = site.frame_under(eye.x, eye.z) else {
        return;
    };
    // What is built and landed there, and what is dug: nothing grows on it.
    let mut clear: Vec<(Vec2, f32)> = builds
        .iter()
        .filter(|(s, _)| s.frame == site.frame && s.warp.is_none())
        .map(|(s, at)| (at.translation.xz(), s.extent + 1.5))
        .collect();
    let struck = digs.struck();
    if flora.struck != Some(struck) {
        flora.scars = digs.scars(site);
        flora.struck = Some(struck);
    }
    clear.extend(&flora.scars);
    flora.clear = clear;

    // The patches in sight, the nearest first.
    let up = (eye.y - site.height(eye.x, eye.z)).max(0.0);
    let columns = i64::from(Terrain::columns(terrain.deepest()));
    let mut wanted: Vec<(f32, Key)> = Vec::new();
    for (tier, patch) in PATCHES.iter().enumerate() {
        let wide = (1u32 << patch.span) as f32 * BLOCK as f32;
        let seen = patch.seen * far;
        if up > seen {
            continue;
        }
        let reach = (seen / wide).ceil() as i64;
        let here = cell.map(|v| i64::from(v) >> patch.span);
        // Where one is in one's own patch, in patches from its middle.
        let within = cell.map(|v| (v & ((1 << patch.span) - 1)) as f32);
        let within = within.map(|v| v / (1u32 << patch.span) as f32 - 0.5);
        for i in -reach..=reach {
            for j in -reach..=reach {
                let (a, b) = (here[0] + i, here[1] + j);
                let off = Vec2::new(i as f32 - within[0], j as f32 - within[1]) * wide;
                let away = off.length().hypot(up);
                if a >= 0 && b >= 0 && a < columns >> patch.span && b < columns >> patch.span
                    // (A patch goes at once when it is dropped: not on the edge of sight.)
                    && away < seen + wide * 0.5
                {
                    wanted.push((away, (tier, face, a as u32, b as u32)));
                }
            }
        }
    }
    let keys: HashSet<Key> = wanted.iter().map(|w| w.1).collect();
    flora.patches.retain(|key, patch| {
        let keep = keys.contains(key);
        if !keep && let Some(entity) = patch.entity {
            commands.entity(entity).try_despawn();
        }
        keep
    });
    // (Each size by how wide its patches are: the grass at one's feet does not wait for the woods
    // on the horizon, nor the great trees for all the grass.)
    let share = |(away, key): &(f32, Key)| away / PATCHES[key.0].seen;
    wanted.sort_by(|a, b| share(a).total_cmp(&share(b)).then(a.1.cmp(&b.1)));
    let mut growing = (flora.patches.values())
        .filter(|p| p.planting.is_some() || p.merging.is_some())
        .count();
    let mut new = 0;
    for (away, key) in wanted {
        let tier = key.0;
        let Some(patch) = flora.patches.get_mut(&key) else {
            if growing < GROWING
                && let Some((at, turn)) = site.seen_from_here(patch_frame(key, body))
            {
                growing += 1;
                let known = known.clone();
                flora.patches.insert(
                    key,
                    Patch {
                        plants: None,
                        planting: Some(
                            pool.spawn(
                                async move { plants_of(key, body, &terrain, &known, thick) },
                            ),
                        ),
                        at: Transform::from_translation(Vec3::from_array(at))
                            .with_rotation(Quat::from_array(turn).normalize()),
                        entity: None,
                        shown: None,
                        merging: None,
                        trunks: Vec::new(),
                    },
                );
            }
            continue;
        };
        if let Some(task) = &mut patch.planting {
            if !task.is_finished() {
                continue;
            }
            patch.plants = Some(Arc::new(block_on(task)));
            patch.planting = None;
        }
        let Some(plants) = patch.plants.clone() else {
            continue;
        };
        if plants.is_empty() {
            continue;
        }
        let of = &PATCHES[tier];
        let wide = (1u32 << of.span) as f32 * BLOCK as f32;
        // How coarse: a little late to change, both ways.
        let was = patch.shown.map(|s| s.0);
        let late = |limit: f32, finer: bool| limit * far + if finer { wide * 0.2 } else { 0.0 };
        let level = if tier == 0 || away < late(of.fine, was == Some(0)) {
            0
        } else if away < late(of.single, was.is_some_and(|w| w <= 1)) {
            1
        } else {
            2
        };
        let hole = holes(&flora.clear, patch.at.translation.xz(), wide * 0.75);
        let want = (level, hole);
        if patch.shown == Some(want) {
            patch.merging = None;
            continue;
        }
        let room = [0.0, 0.8, 3.0, 12.0][tier];
        let one = tier == 0 || level == 2;
        let mut body_of = None;
        if one {
            match &mut patch.merging {
                Some((task, what)) if *what == want => {
                    if !task.is_finished() || new >= SHOWN {
                        continue;
                    }
                    body_of = Some(block_on(task));
                    patch.merging = None;
                }
                _ => {
                    if growing < GROWING {
                        growing += 1;
                        let some = left(&plants, &patch.at, &flora.clear, room);
                        let known = known.clone();
                        let task = pool.spawn(async move { merge(&known, tier, level, &some) });
                        patch.merging = Some((task, want));
                    }
                    continue;
                }
            }
        } else if new >= SHOWN {
            continue;
        }
        new += 1;
        patch.merging = None;
        if let Some(old) = patch.entity.take() {
            commands.entity(old).try_despawn();
        }
        patch.trunks.clear();
        let whole = commands
            .spawn((ChildOf(root), patch.at, Visibility::default()))
            .id();
        let shaded = tier > 0 && level < 2;
        if let Some(model) = body_of {
            for (soup, matter) in [model.plain, model.lit].into_iter().zip(&matter) {
                show(&mut commands, whole, soup, matter, &mut meshes);
            }
        } else {
            for plant in left(&plants, &patch.at, &flora.clear, room) {
                let species = &known.tiers[tier][plant.species as usize];
                let own = (tier, plant.species, plant.shape, level);
                let model = &species.shapes[plant.shape as usize][level as usize];
                let own = flora.meshes.entry(own).or_insert_with(|| {
                    [&model.plain, &model.lit]
                        .map(|s| (!s.is_empty()).then(|| meshes.add(s.clone().mesh())))
                });
                let place = plant.place();
                for (k, (mesh, matter)) in own.iter().zip(&matter).enumerate() {
                    let Some(mesh) = mesh else {
                        continue;
                    };
                    let mut part = commands.spawn((
                        ChildOf(whole),
                        Mesh3d(mesh.clone()),
                        MeshMaterial3d(matter.clone()),
                        place,
                    ));
                    if !shaded || k == 1 {
                        part.insert(NotShadowCaster);
                    }
                }
                if let Some(thick) = species.trunk.filter(|_| level == 0) {
                    let foot = patch.at.transform_point(plant.at);
                    patch.trunks.push((
                        foot.xz(),
                        thick * plant.grown,
                        Vec2::new(foot.y - 3.0, foot.y + species.reach.1 * plant.grown * 0.4),
                    ));
                }
            }
        }
        patch.entity = Some(whole);
        patch.shown = Some(want);
    }
}

fn show(
    commands: &mut Commands,
    under: Entity,
    soup: Soup,
    matter: &Handle<StandardMaterial>,
    meshes: &mut Assets<Mesh>,
) {
    if !soup.is_empty() {
        commands.spawn((
            ChildOf(under),
            Mesh3d(meshes.add(soup.mesh())),
            MeshMaterial3d(matter.clone()),
            Transform::default(),
            NotShadowCaster,
        ));
    }
}

/// What it is like where the player is, looked at twice a second.
fn look_about(
    time: Res<Time>,
    cosmos: Res<Cosmos>,
    mut place: ResMut<Place>,
    mut site: Local<Option<Site>>,
    flown: Query<&Ship, With<Helmed>>,
    walkers: Query<(&Footing, &Transform), With<Player>>,
) {
    let now = time.elapsed_secs_f64();
    if now - place.looked < 0.5 && now >= place.looked {
        return;
    }
    let (frame, at) = match (flown.single(), walkers.single()) {
        (Ok(ship), _) if ship.warp.is_none() => (ship.frame, Vec3::ZERO),
        (Err(_), Ok((footing, at))) => (footing.frame, at.translation),
        _ => {
            *place = Place::default();
            return;
        }
    };
    let world = match frame {
        Frame::Ground { body, .. } => cosmos.nav.body(body),
        _ => None,
    };
    let Some((_, _, terrain)) = world else {
        *place = Place::default();
        return;
    };
    if site.as_ref().is_none_or(|s| s.frame != frame) {
        *site = Some(Site::new(terrain, frame));
    }
    let Some(Frame::Ground { face, cell, .. }) = site.as_ref().map(|s| s.frame_under(at.x, at.z))
    else {
        return;
    };
    let n = f64::from(Terrain::columns(terrain.deepest()));
    let dir = direction(face, cell[0].into(), cell[1].into(), n);
    let high = terrain.elevation(dir);
    let climate: Option<Climate> =
        (terrain.life).map(|life| flora::climate(&terrain, life, dir, high, 1.0));
    *place = Place {
        life: terrain.life,
        lush: climate.map_or(0.0, |c| c.lush),
        shore: if terrain.ocean {
            (1.0 - (high / 22.0) as f32).clamp(0.0, 1.0)
        } else {
            0.0
        },
        height: (high / terrain.relief) as f32 * 0.5 + 0.5,
        looked: now,
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use mmo_protocol::flora::{KNOWN, LIVES};
    use mmo_protocol::nav::Nav;

    fn world(name: &str) -> (u32, Terrain) {
        let nav = Nav::new();
        let id = nav.beacons.iter().position(|b| b.en == name).unwrap() as u32;
        (id, nav.body(id).unwrap().2)
    }

    /// Every kind of life has all its plants, each with faces, none too heavy to draw.
    #[test]
    fn every_life_grows() {
        for (name, life) in KNOWN {
            let (_, terrain) = world(name);
            let flora = species::Flora::of(&terrain, life);
            let mut forms = HashSet::new();
            for (tier, kinds) in flora.tiers.iter().enumerate() {
                let mut faces = Vec::new();
                for s in kinds {
                    forms.insert(s.form);
                    for shape in &s.shapes {
                        let [fine, mid, far] = shape;
                        let n = |m: &Model| (m.plain.positions.len() + m.lit.positions.len()) / 4;
                        assert!(n(fine) > 0, "{name} {:?}", s.form);
                        let most = [900, 9_000, 16_000, 30_000][tier];
                        assert!(n(fine) < most, "{name} {tier} {:?}: {}", s.form, n(fine));
                        if tier > 0 {
                            assert!(n(mid) > 0 && n(far) > 0, "{name} {:?}", s.form);
                            assert!(n(far) <= n(mid) && n(mid) <= n(fine));
                        }
                        faces.push([n(fine), n(mid), n(far)]);
                    }
                }
                let mean = |k: usize| faces.iter().map(|f| f[k]).sum::<usize>() / faces.len();
                println!("{life:?} {tier}: {} {} {} faces", mean(0), mean(1), mean(2));
            }
            assert!(forms.len() >= 9, "{life:?}: {forms:?}");
        }
    }

    /// The same on every machine, and from every site; another world has other plants.
    #[test]
    fn a_wood_is_the_same_for_everyone() {
        let (id, terrain) = world(KNOWN[0].0);
        let flora = species::Flora::of(&terrain, LIVES[0]);
        let mut many = [0; TIERS];
        let mut kinds = HashSet::new();
        for tier in 0..TIERS {
            let span = PATCHES[tier].span;
            let n = Terrain::columns(terrain.deepest()) >> span;
            for k in 0..40 {
                let key = (tier, 2, n / 3 + k * 31 % n / 4, n / 2 + k * 17 % n / 4);
                let a = plants_of(key, id, &terrain, &flora, 1.0);
                let b = plants_of(key, id, &terrain, &flora, 1.0);
                assert_eq!(a.len(), b.len());
                let wide = (1u32 << span) as f32 * 0.5;
                for (a, b) in a.iter().zip(&b) {
                    assert!(a.at == b.at && a.species == b.species);
                    assert!(a.at.xz().length() < wide, "{}", a.at);
                    kinds.insert((tier, a.species));
                }
                many[tier] += a.len();
            }
        }
        assert!(many[..3].iter().all(|n| *n > 40), "{many:?}");
        assert!(kinds.len() > 20, "{}", kinds.len());
        let (_, other) = world(KNOWN[1].0);
        let other = species::Flora::of(&other, KNOWN[1].1);
        assert_ne!(flora.tiers[2][0].name, other.tiers[2][0].name);
    }

    #[test]
    fn nothing_grows_where_one_builds() {
        let plants = [Plant {
            species: 0,
            shape: 0,
            at: Vec3::new(3.0, 0.0, 0.0),
            turn: 0.0,
            grown: 1.0,
            shade: 1.0,
        }];
        let at = Transform::from_xyz(10.0, 0.0, 0.0);
        assert_eq!(left(&plants, &at, &[], 0.0).len(), 1);
        assert_eq!(
            left(&plants, &at, &[(Vec2::new(12.0, 0.0), 2.0)], 0.0).len(),
            0
        );
        assert_eq!(holes(&[], Vec2::ZERO, 10.0), 0);
        assert_ne!(holes(&[(Vec2::ONE, 2.0)], Vec2::ZERO, 10.0), 0);
        assert_eq!(holes(&[(Vec2::splat(90.0), 2.0)], Vec2::ZERO, 10.0), 0);
    }
}
