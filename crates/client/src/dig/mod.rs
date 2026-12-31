//! The ground dug ([`mmo_protocol::dig`]), as one sees it and stands in it. The plots near the player
//! that were dug, or that a lode's mound stands on, are drawn here instead of by
//! [`crate::terrain`]: smooth where they were touched ([`mesh`]), in blocks as before elsewhere.
//! Everything is worked out in the background, piece by piece; a piece keeps its old shape until the
//! new one is there. The tools are in [`tool`].

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use bevy::asset::embedded_asset;
use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::AsBindGroup;
use bevy::shader::ShaderRef;
use bevy::tasks::{AsyncComputeTaskPool, Task, block_on, futures_lite::future};
use mmo_protocol::dig::{self, Dug, Lode, Plot, Rock, Stroke, Tile};
use mmo_protocol::minerals::{self, MINERALS, Makeup};
use mmo_protocol::nav::{Frame, Site, conjugate, rotate};
use mmo_protocol::orbit::{self, V3};
use mmo_protocol::terrain::{BLOCK, CHUNK, Terrain};
use mmo_protocol::{ClientMessage, ServerMessage};

use crate::caves::ground_frame;
use crate::net::Connection;
use crate::player::{Footing, Player};
use crate::ship::{Helmed, Ship};
use crate::space::{Cosmos, Rails, Step, WorldPos, dquat, dvec};
use crate::system::SystemThing;
use crate::terrain::{Covered, Ground};
use crate::{InGame, Screen, Session};

mod bar;
pub mod bore;
mod crystals;
pub mod descent;
mod hands;
mod mesh;
pub mod scanner;
pub mod tool;
mod veins;
pub mod workshop;

use mesh::{PATCHES, Piece, Skin, Soup};

pub struct DigPlugin;

impl Plugin for DigPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "ore.wgsl");
        app.add_plugins((
            MaterialPlugin::<OreMaterial>::default(),
            tool::ToolPlugin,
            bar::BarPlugin,
            descent::DescentPlugin,
            scanner::ScannerPlugin,
            veins::VeinsPlugin,
            workshop::WorkshopPlugin,
            hands::HandsPlugin,
            crystals::CrystalsPlugin,
        ))
        .init_resource::<Digs>()
        .init_resource::<DigNews>()
        .init_resource::<bore::Bore>()
        .add_systems(OnExit(Screen::Playing), forget)
        .add_systems(
            Update,
            (hear, settle, shape, bore::bore)
                .chain()
                .in_set(Step::Late)
                .run_if(in_state(Screen::Playing)),
        );
    }
}

/// Rock as it is drawn: the ground's own material, and the veins over it.
pub type OreMaterial = ExtendedMaterial<StandardMaterial, Ores>;

#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
pub struct Ores {
    #[uniform(100)]
    looks: [Vec4; 60],
}

impl MaterialExtension for Ores {
    fn fragment_shader() -> ShaderRef {
        "embedded://mmo_client/dig/ore.wgsl".into()
    }
}

/// How much brighter than its colour a glowing mineral shines.
const GLOW: f32 = 3.0;

impl Ores {
    fn new() -> Self {
        let mut looks = [Vec4::ZERO; 60];
        for (k, mineral) in MINERALS.iter().enumerate() {
            let look = mineral.look();
            looks[k * 3] = Vec3::from_array(look.color).extend(look.metal);
            looks[k * 3 + 1] = Vec3::from_array(look.second).extend(look.rough);
            looks[k * 3 + 2] = (Vec3::from_array(look.color) * look.glow * GLOW).extend(0.0);
        }
        Ores { looks }
    }
}

/// How near the player what is dug is drawn, metres, and dropped beyond.
const NEAR: f64 = 130.0;
const FAR: f64 = 170.0;
/// The same from a ship over an asteroid or a comet.
const NEAR_FLYING: f64 = 270.0;
/// Pieces worked out at once.
const AT_ONCE: usize = 6;
/// Frames before something new takes the place of what was there: it is on the GPU by then.
const SETTLED: u32 = 3;

/// What the server says of the digging, waiting to be applied.
#[derive(Resource, Default)]
pub struct DigNews(pub Vec<ServerMessage>);

/// Where the digging is seen from: a world, its ground's frame.
struct World {
    body: u32,
    terrain: Terrain,
    makeup: Makeup,
    site: Site,
    foot: V3,
    turn: [f64; 4],
    root: Entity,
}

impl World {
    /// A point of the site's frame, from the world's centre.
    fn out_of(&self, at: V3) -> V3 {
        orbit::add(self.foot, rotate(self.turn, at))
    }

    fn plot_at(&self, out: V3) -> Plot {
        let (face, cell) = self
            .terrain
            .cell_of(orbit::scale(out, 1.0 / orbit::length(out)));
        Plot {
            body: self.body,
            face,
            x: cell[0] / CHUNK,
            y: cell[1] / CHUNK,
        }
    }
}

/// The ground dug, as far as this game knows.
#[derive(Resource, Default)]
pub struct Digs {
    world: Option<World>,
    strokes: HashMap<Plot, Vec<Stroke>>,
    /// The tiles asked for, and those known.
    asked: HashMap<Tile, bool>,
    /// The plots something is felt in, dug there or right beside.
    felt: HashSet<Plot>,
    plots: HashMap<Plot, Plotted>,
    /// The lodes near.
    pub lodes: Vec<Lode>,
    /// The plots made ready for a tool about to strike there.
    pub aimed: HashSet<Plot>,
    looked_at: Option<Vec3>,
    /// Strokes just given by anyone, for their dust: where, in the site's frame.
    pub fresh: Vec<(Vec3, Stroke, u64)>,
    material: Option<Handle<OreMaterial>>,
}

enum Plotted {
    Coming(Task<(Dug, Skin)>, Vec<(Plot, Stroke)>),
    There(Box<Smooth>),
}

/// A plot drawn here.
struct Smooth {
    dug: Dug,
    skin: Arc<Skin>,
    /// How to get to its frame from the world's centre.
    foot: V3,
    turn: [f64; 4],
    root: Entity,
    blocks: Option<(Entity, Handle<Mesh>)>,
    /// The patches drawn smooth, and those that will be once their pieces are there.
    smooth: [bool; PATCHES * PATCHES],
    wanted: [bool; PATCHES * PATCHES],
    pieces: HashMap<Piece, Shaped>,
    age: u32,
    /// Shown instead of the ground's own chunk.
    ready: bool,
}

#[derive(Default)]
struct Shaped {
    drawn: Option<(Entity, Handle<Mesh>)>,
    task: Option<Task<Option<Soup>>>,
    /// Something changed since it was last started.
    stale: bool,
    done: bool,
    age: u32,
}

fn patch(piece: Piece) -> usize {
    piece[1] as usize * PATCHES + piece[0] as usize
}

impl Smooth {
    fn want(&mut self, pieces: Vec<Piece>) {
        for piece in pieces {
            let k = patch(piece);
            if !self.wanted[k] {
                self.wanted[k] = true;
                for piece in self.skin.surface(&self.dug.rock, [piece[0], piece[1]]) {
                    self.pieces.entry(piece).or_default().stale = true;
                }
            }
            self.pieces.entry(piece).or_default().stale = true;
        }
    }

    fn strike(&mut self, of: Plot, stroke: Stroke) {
        let before = self.dug.strokes().len();
        self.dug.add(of, &[stroke]);
        if let Some(&(at, tool)) = self.dug.strokes().get(before) {
            let pieces = self.skin.felt(&self.dug.rock, at, tool);
            self.want(pieces);
        }
    }

    fn local(&self, out: V3) -> V3 {
        rotate(conjugate(self.turn), orbit::sub(out, self.foot))
    }
}

impl Digs {
    /// What its frame is drawn under.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub fn root(&self) -> Option<Entity> {
        self.world.as_ref().map(|w| w.root)
    }

    /// How many strokes are known: changed, the ground has.
    pub fn struck(&self) -> usize {
        self.strokes.values().map(Vec::len).sum()
    }

    /// Where the ground of that site's world was dug, in the site's frame: circles, one at most
    /// in each square of two metres.
    pub fn scars(&self, site: &Site) -> Vec<(Vec2, f32)> {
        let Frame::Ground { body, .. } = site.frame else {
            return Vec::new();
        };
        let mut squares = HashSet::new();
        for (plot, strokes) in self.strokes.iter().filter(|(p, _)| p.body == body) {
            let Some((at, turn)) = site.seen_from_here(plot.frame()) else {
                continue;
            };
            let at = Vec3::from_array(at);
            if at.length() > 3_000.0 {
                continue;
            }
            let turn = Quat::from_array(turn);
            for stroke in strokes {
                let p = at + turn * Vec3::from_array(stroke.at().map(|v| v as f32));
                squares.insert((p.xz() / 2.0).round().as_ivec2());
            }
        }
        let mut squares: Vec<IVec2> = squares.into_iter().collect();
        squares.sort_by_key(|s| s.to_array());
        squares
            .into_iter()
            .map(|s| (s.as_vec2() * 2.0, 1.6))
            .collect()
    }

    pub fn site(&self) -> Option<&Site> {
        self.world.as_ref().map(|w| &w.site)
    }

    /// The density of the rock at a point of the site's frame: above zero inside. None where the ground
    /// is its blocks alone.
    pub fn density(&self, site: &Site, at: Vec3) -> Option<f64> {
        let world = self.world.as_ref().filter(|w| w.site.frame == site.frame)?;
        let out = world.out_of(at.to_array().map(f64::from));
        match self.plots.get(&world.plot_at(out))? {
            Plotted::There(plot) if plot.ready => {
                let p = plot.dug.rock.locate(plot.local(out));
                Some(plot.dug.density(&p, plot.skin.top(p.fine)))
            }
            _ => None,
        }
    }

    /// Whether a point is in rock, or in the ground's blocks.
    pub fn solid(&self, site: &Site, at: Vec3) -> bool {
        match self.density(site, at) {
            Some(d) => d > 0.0,
            None => at.y < site.height(at.x, at.z),
        }
    }

    /// How high the ground is under a point, or over it when it is inside: the first surface met.
    /// In blocks, their top.
    pub fn ground(&self, site: &Site, at: Vec3) -> f32 {
        const PACE: f32 = 0.09;
        let Some(first) = self.density(site, at) else {
            return site.height(at.x, at.z);
        };
        let (inside, way) = if first > 0.0 {
            (true, 1.0)
        } else {
            (false, -1.0)
        };
        let mut from = at;
        for _ in 0..34 {
            let next = from + Vec3::Y * way * PACE;
            if self.solid(site, next) != inside {
                let (mut a, mut b) = (from, next);
                for _ in 0..5 {
                    let middle = a.midpoint(b);
                    if self.solid(site, middle) == inside {
                        a = middle;
                    } else {
                        b = middle;
                    }
                }
                return a.midpoint(b).y;
            }
            from = next;
        }
        from.y
    }

    /// The ground under someone standing there whose feet may climb to `from`: the highest under
    /// them. Rock leaves more room about the feet than blocks do.
    pub fn footing(&self, site: &Site, min: Vec2, max: Vec2, from: f32) -> f32 {
        let middle = (min + max) / 2.0;
        if self
            .density(site, Vec3::new(middle.x, from, middle.y))
            .is_none()
        {
            return crate::player::ground_under(site, min, max);
        }
        let half = (max - min) * 0.3;
        [
            Vec2::ZERO,
            half,
            -half,
            Vec2::new(half.x, -half.y),
            Vec2::new(-half.x, half.y),
        ]
        .into_iter()
        .map(|off| self.ground(site, Vec3::new(middle.x + off.x, from, middle.y + off.y)))
        .fold(f32::NEG_INFINITY, f32::max)
    }

    /// Whether dug rock stands beside someone there, higher than they step.
    pub fn walled(&self, site: &Site, feet: Vec3, reach: f32) -> bool {
        (0..8).any(|k| {
            let (z, x) = (k as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
            self.density(site, feet + Vec3::new(x * reach, 0.6, z * reach))
                .is_some_and(|d| d > 0.0)
        })
    }

    /// Whether someone there is in a hole they cannot jump out of: rock nearly all round, higher
    /// than that.
    pub fn pit(&self, site: &Site, feet: Vec3) -> bool {
        let shut = (0..8).filter(|k| {
            let (z, x) = (*k as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
            (1..=5).any(|far| {
                let far = far as f32 * 0.4;
                self.density(site, feet + Vec3::new(x * far, 0.95, z * far))
                    .is_some_and(|d| d > 0.0)
            })
        });
        shut.count() >= 7
    }

    /// Whether someone standing there has rock at their knees, their chest or their head.
    pub fn in_rock(&self, site: &Site, feet: Vec3, radius: f32) -> bool {
        if self.density(site, feet).is_none() {
            return false;
        }
        let r = radius * 0.7;
        [0.75, 1.25, 1.7].into_iter().any(|high| {
            [(0.0, 0.0), (r, 0.0), (-r, 0.0), (0.0, r), (0.0, -r)]
                .into_iter()
                .any(|(x, z)| self.solid(site, feet + Vec3::new(x, high, z)))
        })
    }

    /// The vein at a point, and where to strike it: its plot, and the point in that plot's frame.
    pub fn at(&self, at: Vec3) -> Option<(Plot, V3, Option<minerals::Mineral>)> {
        let world = self.world.as_ref()?;
        let out = world.out_of(at.to_array().map(f64::from));
        let plot = world.plot_at(out);
        let (local, vein) = match self.plots.get(&plot) {
            Some(Plotted::There(there)) => {
                let local = there.local(out);
                let p = there.dug.rock.locate(local);
                let depth = there.skin.top(p.fine) - p.height;
                (local, there.dug.rock.vein(local, depth))
            }
            _ => {
                let (foot, turn) = Site::new(world.terrain, plot.frame()).placed();
                (rotate(conjugate(turn), orbit::sub(out, foot)), None)
            }
        };
        let mineral = vein.filter(|v| v.within > 0.0).map(|v| v.mineral);
        Some((plot, local, mineral))
    }
}

fn forget(mut digs: ResMut<Digs>, mut covered: ResMut<Covered>, mut news: ResMut<DigNews>) {
    *digs = Digs::default();
    *covered = Covered::default();
    news.0.clear();
}

/// The plots a stroke is felt in.
fn felt_in(terrain: &Terrain, plot: Plot, site: &(V3, [f64; 4]), stroke: Stroke) -> [Plot; 4] {
    let at = stroke.at();
    let felt = stroke.3.felt();
    [(1.0, 1.0), (1.0, -1.0), (-1.0, 1.0), (-1.0, -1.0)].map(|(x, z)| {
        let out = orbit::add(
            site.0,
            rotate(site.1, orbit::add(at, [x * felt, 0.0, z * felt])),
        );
        let (face, cell) = terrain.cell_of(orbit::scale(out, 1.0 / orbit::length(out)));
        Plot {
            body: plot.body,
            face,
            x: cell[0] / CHUNK,
            y: cell[1] / CHUNK,
        }
    })
}

/// What was dug, by anyone.
fn hear(
    mut news: ResMut<DigNews>,
    digs: ResMut<Digs>,
    cosmos: Res<Cosmos>,
    mut kit: ResMut<tool::Kit>,
    mut covered: ResMut<Covered>,
    mut commands: Commands,
) {
    if news.0.is_empty() {
        return;
    }
    let digs = digs.into_inner();
    for message in std::mem::take(&mut news.0) {
        match message {
            ServerMessage::Haul { got } => kit.hauled(&got),
            ServerMessage::Holes { tile, plots } => {
                let Some((_, _, terrain)) = cosmos.nav.body(tile.body) else {
                    continue;
                };
                let known = digs.asked.insert(tile, true) == Some(true);
                if known {
                    // (Told again: some of it was filled.) All of it is made anew.
                    digs.strokes.retain(|plot, _| plot.tile() != tile);
                    let near = |plot: &Plot| plot.around().any(|p| p.tile() == tile);
                    digs.plots.retain(|plot, plotted| {
                        let keep = !near(plot);
                        if !keep {
                            drop_plot(&mut commands, &mut covered, *plot, plotted);
                        }
                        keep
                    });
                }
                for (plot, strokes) in plots {
                    let site = Site::new(terrain, plot.frame()).placed();
                    for stroke in &strokes {
                        digs.felt.extend(felt_in(&terrain, plot, &site, *stroke));
                    }
                    for (beside, plotted) in &mut digs.plots {
                        if beside.around().any(|p| p == plot) {
                            give(plotted, plot, &strokes);
                        }
                    }
                    digs.strokes.insert(plot, strokes);
                }
                digs.looked_at = None;
            }
            ServerMessage::Dug { plot, stroke, by } => {
                if digs.asked.get(&plot.tile()) != Some(&true) {
                    continue;
                }
                let Some((_, _, terrain)) = cosmos.nav.body(plot.body) else {
                    continue;
                };
                digs.strokes.entry(plot).or_default().push(stroke);
                let site = Site::new(terrain, plot.frame()).placed();
                for felt in felt_in(&terrain, plot, &site, stroke) {
                    if digs.felt.insert(felt) {
                        digs.looked_at = None;
                    }
                }
                for beside in plot.around() {
                    if let Some(plotted) = digs.plots.get_mut(&beside) {
                        give(plotted, plot, &[stroke]);
                    }
                }
                if let Some(world) = digs.world.as_ref().filter(|w| w.body == plot.body) {
                    let out = orbit::add(site.0, rotate(site.1, stroke.at()));
                    let at = rotate(conjugate(world.turn), orbit::sub(out, world.foot));
                    let at = Vec3::from_array(at.map(|v| v as f32));
                    if digs.fresh.len() < 40 {
                        digs.fresh.push((at, stroke, by));
                    }
                }
            }
            _ => {}
        }
    }
}

/// More strokes for a plot, there or still coming.
fn give(plotted: &mut Plotted, of: Plot, strokes: &[Stroke]) {
    match plotted {
        Plotted::Coming(_, late) => late.extend(strokes.iter().map(|s| (of, *s))),
        Plotted::There(plot) => {
            for stroke in strokes {
                plot.strike(of, *stroke);
            }
        }
    }
}

fn drop_plot(commands: &mut Commands, covered: &mut Covered, plot: Plot, plotted: &mut Plotted) {
    covered.chunks.remove(&(plot.face, plot.x, plot.y));
    if let Plotted::There(smooth) = plotted {
        commands.entity(smooth.root).try_despawn();
    }
}

/// Which plots are drawn here, by where the player is.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn settle(
    mut commands: Commands,
    (session, time, cosmos): (Res<Session>, Res<Time>, Res<Cosmos>),
    digs: ResMut<Digs>,
    mut covered: ResMut<Covered>,
    connection: Option<Res<Connection>>,
    (flown, piloted): (
        Query<&Ship, With<Helmed>>,
        Query<(&Ship, &Transform), With<Helmed>>,
    ),
    walkers: Query<&Footing, With<Player>>,
    cameras: Query<&GlobalTransform, With<crate::sky::MainCamera>>,
    roots: Query<&GlobalTransform>,
    grounds: Query<&Ground>,
    mut materials: ResMut<Assets<OreMaterial>>,
    plain: Res<Assets<StandardMaterial>>,
) {
    let digs = digs.into_inner();
    let above = piloted
        .single()
        .ok()
        .filter(|(ship, _)| ship.warp.is_none())
        .and_then(|(ship, at)| {
            let now = session.universe_time(&time);
            let over = bore::over(&cosmos, ship.frame, at.translation, now, 600.0)?;
            bore::hovering(&cosmos, &over, digs.world.as_ref().map(|w| w.site.frame))
        });
    let (near, beyond) = if above.is_some() {
        (NEAR_FLYING, NEAR_FLYING + 60.0)
    } else {
        (NEAR, FAR)
    };
    let frame = ground_frame(&flown, &walkers).or(above);
    if digs.world.as_ref().map(|w| w.site.frame) != frame {
        if let Some(world) = digs.world.take() {
            commands.entity(world.root).try_despawn();
        }
        digs.plots.clear();
        digs.lodes.clear();
        digs.aimed.clear();
        digs.looked_at = None;
        *covered = Covered::default();
        let world = frame.and_then(|frame| {
            let Frame::Ground { body, .. } = frame else {
                return None;
            };
            let (system, of, terrain) = cosmos.nav.body(body)?;
            let makeup = minerals::makeup(&cosmos.nav, body)?;
            let ground = grounds.iter().find(|g| g.body == of)?;
            if system != cosmos.shown {
                return None;
            }
            Some((body, frame, of, terrain, makeup, ground.material.clone()))
        });
        let Some((body, frame, of, terrain, makeup, material)) = world else {
            return;
        };
        let (at, turn) = cosmos.nav.frame_at(frame, session.universe_time(&time));
        let root = commands
            .spawn((
                InGame,
                SystemThing,
                Rails::Frame(frame),
                WorldPos(dvec(at)),
                Transform::from_rotation(dquat(turn)),
                Visibility::default(),
            ))
            .id();
        let site = Site::new(terrain, frame);
        let (foot, turn) = site.placed();
        covered.body = Some(of);
        digs.material = Some(materials.add(OreMaterial {
            base: plain.get(&material).cloned().unwrap_or_default(),
            extension: Ores::new(),
        }));
        digs.world = Some(World {
            body,
            terrain,
            makeup,
            site,
            foot,
            turn,
            root,
        });
        return;
    }
    let Some(world) = &digs.world else {
        return;
    };
    // Where the view is, on the world.
    let (Ok(camera), Ok(place)) = (cameras.single(), roots.get(world.root)) else {
        return;
    };
    let here = place
        .affine()
        .inverse()
        .transform_point3(camera.translation());
    if !here.is_finite() || here.length() > 20_000.0 {
        return;
    }
    let moved = digs.looked_at.is_none_or(|at| at.distance(here) > 4.0);
    let coming = digs.aimed.iter().any(|plot| !digs.plots.contains_key(plot));
    if !moved && !coming {
        return;
    }
    digs.looked_at = Some(here);
    let out = world.out_of(here.to_array().map(f64::from));
    let dir = orbit::scale(out, 1.0 / orbit::length(out));
    let under = orbit::scale(dir, world.terrain.radius + world.terrain.top(dir));
    // (High above it, nothing of it shows.)
    let high = orbit::length(orbit::sub(out, under));
    let far = |frame: Frame| {
        let (foot, _) = Site::new(world.terrain, frame).placed();
        orbit::length(orbit::sub(foot, under)).max(high)
    };

    // The strokes of the tiles about, asked for once.
    let wide = f64::from(CHUNK) * BLOCK;
    let round = (near / wide).ceil() as i64;
    let middle = world.plot_at(out);
    if high < near
        && let Some(connection) = &connection
    {
        // (A tile is eight plots wide: none is stepped over.)
        for dx in (-round..=round).step_by(4) {
            for dy in (-round..=round).step_by(4) {
                let (Ok(x), Ok(y)) = (
                    u32::try_from(i64::from(middle.x) + dx),
                    u32::try_from(i64::from(middle.y) + dy),
                ) else {
                    continue;
                };
                let tile = Plot { x, y, ..middle }.tile();
                if let std::collections::hash_map::Entry::Vacant(new) = digs.asked.entry(tile) {
                    new.insert(false);
                    connection.send(ClientMessage::Holes { tile });
                }
            }
        }
    }

    digs.lodes = dig::lodes_near(&world.terrain, &world.makeup, world.body, dir, 400.0);
    let mut wanted: HashSet<Plot> = digs.aimed.clone();
    for lode in &digs.lodes {
        let Some(plot) = Plot::of(lode.frame).filter(|_| far(lode.frame) < near) else {
            continue;
        };
        // The plots its mound may stand on.
        let Frame::Ground { cell, .. } = lode.frame else {
            continue;
        };
        let reach = (lode.wide / BLOCK).ceil() as u32 + 2;
        for (a, b) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
            let side = |k: usize, up: u32| (cell[k] + up * 2 * reach - reach) / CHUNK;
            wanted.insert(Plot {
                x: side(0, a),
                y: side(1, b),
                ..plot
            });
        }
    }
    wanted.extend(
        digs.felt
            .iter()
            .filter(|p| p.body == world.body && far(p.frame()) < near),
    );
    let (body, terrain, makeup) = (world.body, world.terrain, world.makeup);
    let kept: HashSet<Plot> = digs
        .plots
        .keys()
        .filter(|p| wanted.contains(*p) || far(p.frame()) < beyond)
        .copied()
        .collect();
    digs.plots.retain(|plot, plotted| {
        let keep = kept.contains(plot);
        if !keep {
            drop_plot(&mut commands, &mut covered, *plot, plotted);
        }
        keep
    });
    let pool = AsyncComputeTaskPool::get();
    for plot in wanted {
        if plot.body != body || digs.plots.contains_key(&plot) || !plot.is_sound(&terrain) {
            continue;
        }
        let strokes: Vec<(Plot, Vec<Stroke>)> = plot
            .around()
            .filter_map(|p| Some((p, digs.strokes.get(&p)?.clone())))
            .collect();
        let task = pool.spawn(async move {
            let rock = Rock::new(&terrain, &makeup, plot);
            let skin = Skin::new(&terrain, &rock);
            let dug = Dug::new(rock, |p| {
                strokes
                    .iter()
                    .find(|(of, _)| *of == p)
                    .map(|(_, s)| s.as_slice())
            });
            (dug, skin)
        });
        digs.plots.insert(plot, Plotted::Coming(task, Vec::new()));
    }
}

/// The plots' pieces, made and made again as they are dug.
fn shape(
    mut commands: Commands,
    digs: ResMut<Digs>,
    mut covered: ResMut<Covered>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut seen: Query<&mut Visibility>,
) {
    let digs = digs.into_inner();
    let (Some(world), Some(material)) = (&digs.world, &digs.material) else {
        return;
    };
    let pool = AsyncComputeTaskPool::get();
    let mut busy = digs
        .plots
        .values()
        .map(|plotted| match plotted {
            Plotted::There(plot) => plot.pieces.values().filter(|p| p.task.is_some()).count(),
            Plotted::Coming(..) => 0,
        })
        .sum::<usize>();
    for (key, plotted) in &mut digs.plots {
        if let Plotted::Coming(task, late) = plotted {
            if !task.is_finished() {
                continue;
            }
            let (dug, skin) = block_on(future::poll_once(task)).expect("finished");
            let Some((at, turn)) = world.site.seen_from_here(key.frame()) else {
                continue;
            };
            let root = commands
                .spawn((
                    ChildOf(world.root),
                    Transform::from_translation(Vec3::from_array(at))
                        .with_rotation(Quat::from_array(turn).normalize()),
                    Visibility::Hidden,
                ))
                .id();
            let (foot, back) = Site::new(world.terrain, key.frame()).placed();
            let mut plot = Smooth {
                dug,
                skin: Arc::new(skin),
                foot,
                turn: back,
                root,
                blocks: None,
                smooth: [false; PATCHES * PATCHES],
                wanted: [false; PATCHES * PATCHES],
                pieces: HashMap::new(),
                age: 0,
                ready: false,
            };
            let mut pieces: HashSet<Piece> = HashSet::new();
            for (at, tool) in plot.dug.strokes() {
                pieces.extend(plot.skin.felt(&plot.dug.rock, *at, *tool));
            }
            for mound in plot.skin.mounds(&plot.dug.rock) {
                pieces.extend(plot.skin.surface(&plot.dug.rock, mound));
            }
            plot.want(pieces.into_iter().collect());
            for (of, stroke) in std::mem::take(late) {
                plot.strike(of, stroke);
            }
            *plotted = Plotted::There(Box::new(plot));
        }
        let Plotted::There(plot) = plotted else {
            continue;
        };
        plot.age = plot.age.saturating_add(1);
        for (piece, shaped) in &mut plot.pieces {
            shaped.age = shaped.age.saturating_add(1);
            if let Some(task) = &mut shaped.task
                && task.is_finished()
            {
                let soup = block_on(future::poll_once(task)).expect("finished");
                shaped.task = None;
                busy -= 1;
                if !std::mem::replace(&mut shaped.done, true) {
                    shaped.age = 0;
                }
                match (soup, &shaped.drawn) {
                    // (The same mesh, changed: the old one is drawn until then.)
                    (Some(soup), Some((_, mesh))) => {
                        let _ = meshes.insert(mesh, soup.into_mesh());
                        // (Its bounds are worked out again.)
                        if let Some((entity, _)) = &shaped.drawn {
                            commands
                                .entity(*entity)
                                .remove::<bevy::camera::primitives::Aabb>();
                        }
                    }
                    (Some(soup), None) => {
                        let mesh = meshes.add(soup.into_mesh());
                        let entity = commands
                            .spawn((
                                ChildOf(plot.root),
                                Mesh3d(mesh.clone()),
                                MeshMaterial3d(material.clone()),
                                Transform::default(),
                            ))
                            .id();
                        shaped.drawn = Some((entity, mesh));
                    }
                    (None, Some((entity, _))) => {
                        commands.entity(*entity).try_despawn();
                        shaped.drawn = None;
                    }
                    (None, None) => {}
                }
            }
            if shaped.stale && shaped.task.is_none() && busy < AT_ONCE {
                shaped.stale = false;
                busy += 1;
                let (lo, hi) = mesh::bounds(&plot.dug.rock, &plot.skin, *piece);
                let (part, skin, piece) = (plot.dug.part(lo, hi), plot.skin.clone(), *piece);
                shaped.task = Some(
                    pool.spawn(async move { mesh::build(&part, &skin, piece).map(Soup::hemmed) }),
                );
            }
        }
        // A patch leaves its blocks once all its pieces are there.
        let mut changed = plot.blocks.is_none();
        for k in 0..PATCHES * PATCHES {
            if plot.wanted[k]
                && !plot.smooth[k]
                && plot
                    .pieces
                    .iter()
                    .filter(|(p, _)| patch(**p) == k)
                    .all(|(_, s)| s.done && (s.age >= SETTLED || !plot.ready))
            {
                plot.smooth[k] = true;
                changed = true;
            }
        }
        if changed {
            let soup = mesh::blocks(&plot.dug.rock, &plot.skin, &plot.smooth);
            match &plot.blocks {
                Some((_, mesh)) => {
                    let _ = meshes.insert(mesh, soup.into_mesh());
                }
                None => {
                    let mesh = meshes.add(soup.into_mesh());
                    let entity = commands
                        .spawn((
                            ChildOf(plot.root),
                            Mesh3d(mesh.clone()),
                            MeshMaterial3d(material.clone()),
                            Transform::default(),
                            Visibility::Inherited,
                        ))
                        .id();
                    plot.blocks = Some((entity, mesh));
                }
            }
            plot.age = 0;
        }
        let chunk = (key.face, key.x, key.y);
        if !plot.ready {
            if plot.smooth == plot.wanted && plot.age >= SETTLED {
                plot.ready = true;
                covered.chunks.insert(chunk, true);
                if let Ok(mut root) = seen.get_mut(plot.root) {
                    *root = Visibility::Inherited;
                }
            }
        } else if let Some((blocks, _)) = &plot.blocks
            && let Ok(mut blocks) = seen.get_mut(*blocks)
        {
            // Far off, the ground's coarser chunks are there instead of its blocks.
            let near = covered.chunks.get(&chunk).copied().unwrap_or(true);
            blocks.set_if_neq(if near {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            });
        }
    }
}
