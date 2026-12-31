//! Regions put in one block, in the game ([`mmo_protocol::world`]). While building, K sets a corner
//! of a frame where the Compas aims, and K again the opposite one: what is between them, however
//! large, becomes a block one has in hand, to set anywhere, at any size, as often as one likes.
//! A whole galaxy does too. The block is a case with what it holds in it, small; its ports are
//! pins on its sides, linked with V as any active block, pressed with E when a switch is behind.
//!
//! What a block holds is asked for once one comes near it, and its miniature made once for all
//! the blocks that hold the same.

use std::collections::{BTreeMap, HashMap, HashSet};

use bevy::prelude::*;
use mmo_protocol::logic::{FIRST, Kind, LAST, Spot, WAYS};
use mmo_protocol::small::{Divided, SPLIT};
use mmo_protocol::world::{GalaxyIn, Id, World as Held, bare};
use mmo_protocol::{ClientMessage, ServerMessage};

use crate::compas::{Aim, Bodies, Compas, Placed, RemoteEdits};
use crate::inventory::Belt;
use crate::lang::t;
use crate::logic::{COLORS, Wiring};
use crate::net::Connection;
use crate::player::{CameraRig, Footing, Player};
use crate::station::Insides;
use crate::tips::Tip;
use crate::ui::{self, ACCENT, BRIGHT, SOFT};
use crate::voxel::{AIR, Finish, Grid, Voxel, VoxelBody, VoxelMaterials};
use crate::{InGame, Screen, Session};

/// The widest a miniature is, in voxels: a larger region is seen coarser.
const WIDEST: i32 = 32;
/// Active blocks drawn as such in a miniature; more of them are only lights.
const MACHINES: usize = 200;
/// How much of its case a miniature fills.
const FILLS: f32 = 0.72;
/// How near a block its miniature is drawn, metres.
const NEAR: f32 = 30.0;
/// How far ahead a corner is set when nothing is aimed at, metres.
const AHEAD: f32 = 2.0;
/// How long the server has to make a block of a region, seconds; then it is told it did not.
const PATIENCE: f64 = 4.0;
/// Those they made that the panel shows, the latest.
const LISTED: usize = 10;

type Place = (Option<u64>, Spot);

#[derive(Resource, Default)]
pub struct Worlds {
    known: BTreeMap<Id, Held>,
    asked: HashSet<Id>,
    /// Those they made, the latest last.
    mine: Vec<(Id, String)>,
    /// The one the block in hand holds.
    pub hand: Option<Id>,
    /// The blocks there are, and what each holds; and what there last was at a place, to undo.
    blocks: HashMap<Place, Id>,
    was: HashMap<Place, Id>,
    /// The first corner of the frame, on which grid.
    first: Option<(Entity, Option<u64>, IVec3)>,
    /// That corner is on the ground: the grid may still be that of what the other one is on.
    loose: bool,
    /// Until when the region asked for is waited for.
    due: Option<f64>,
    /// What is to be said at the bottom of the screen while framing.
    pub hint: Option<String>,
}

/// What the server says of them, waiting to be applied.
#[derive(Resource, Default)]
pub struct WorldNews(pub Vec<ServerMessage>);

impl Worlds {
    pub fn put(&mut self, ship: Option<u64>, at: Spot, id: Id) {
        self.blocks.insert((ship, at), id);
        self.was.insert((ship, at), id);
    }

    /// What was last there.
    pub fn was(&self, ship: Option<u64>, at: Spot) -> Option<Id> {
        self.was.get(&(ship, at)).copied()
    }

    fn held(&self, ship: Option<u64>, at: Spot) -> Option<&Held> {
        self.known.get(self.blocks.get(&(ship, at.block()))?)
    }

    /// Whether a link may start there (`out`), or end there: a gate, or a port of a block.
    pub fn links(&self, grid: &Grid, ship: Option<u64>, at: Spot, out: bool) -> bool {
        if at.port > 0 {
            let port = self
                .held(ship, at)
                .and_then(|w| w.ports.get(usize::from(at.port) - 1));
            return port.is_some_and(|p| p.out == out);
        }
        Kind::of(grid.at_spot(at)).is_some_and(|k| k != Kind::World && (!out || k.speaks()))
    }

    /// Where a link meets a block or a port, in the grid's frame, and how large it is there.
    pub fn place(&self, grid: &Grid, ship: Option<u64>, at: Spot) -> (Vec3, f32) {
        let (middle, side) = grid.spot_box(at.block());
        if at.port == 0 {
            return (middle, side);
        }
        let Some(world) = self.held(ship, at) else {
            return (middle, side);
        };
        match pin(world, at.port) {
            Some((off, wide)) => (middle + off * side, wide * side),
            None => (middle, side),
        }
    }

    /// The port of a block nearest to what is aimed at, among those wanted.
    pub fn port(
        &self,
        grid: &Grid,
        aim: &Aim,
        wanted: impl Fn(&Held, usize) -> bool,
    ) -> Option<Spot> {
        let block = aim.spot(grid);
        let world = self.held(aim.ship, block)?;
        let point = grid.origin + aim.point * grid.scale;
        (0..world.ports.len())
            .filter(|i| wanted(world, *i))
            .map(|i| Spot {
                port: i as u8 + 1,
                ..block
            })
            .min_by(|a, b| {
                let far = |s: &Spot| self.place(grid, aim.ship, *s).0.distance_squared(point);
                far(a).total_cmp(&far(b))
            })
    }

    /// What a world is called: its name, else what it is.
    fn called(&self, id: Id) -> String {
        match self.known.get(&id) {
            Some(world) => called(world),
            None => format!("n° {id}"),
        }
    }

    /// What the block in hand costs in survival (of what is in it, only what is known here).
    pub fn price(&self) -> Option<u64> {
        let world = self.known.get(&self.hand?)?;
        let paint = mmo_protocol::modes::cost(Kind::World.paint());
        Some(mmo_protocol::modes::world_cost(world, &self.known).saturating_add(paint))
    }

    /// What the block in hand holds, in words.
    pub fn in_hand(&self) -> String {
        match self.hand {
            Some(id) => format!(
                "{}  ·  {}",
                self.called(id),
                t(
                    "K twice: frame another region  ·  I: choose",
                    "K deux fois : encadrer une autre région  ·  I : choisir"
                )
            ),
            None => t(
                "K twice, on two opposite corners: what is between them becomes a block",
                "K deux fois, sur deux coins opposés : ce qu'il y a entre eux devient un bloc",
            )
            .into(),
        }
    }
}

fn called(world: &Held) -> String {
    if let Some(galaxy) = world.galaxy {
        return match galaxy.kind {
            1 => t("The Milky Way", "La Voie lactée").into(),
            2 => t("Andromeda", "Andromède").into(),
            _ => t("A made-up galaxy", "Une galaxie inventée").into(),
        };
    }
    let [x, y, z] = world.size;
    let size = format!("{x} × {y} × {z}");
    if world.name.is_empty() {
        size
    } else {
        format!("{} ({size})", world.name)
    }
}

/// Where a port's pin is on its block, whose side is 1, from its middle; and how wide it is.
fn pin(world: &Held, number: u8) -> Option<(Vec3, f32)> {
    let port = world.ports.get(usize::from(number).checked_sub(1)?)?;
    let size = Vec3::from_array(world.size.map(|n| n as f32));
    let most = size.max_element();
    let mut at = (Vec3::from_array(port.at.middle()) - size / 2.0) / most * FILLS;
    let way = Vec3::from_array(WAYS[usize::from(port.side).min(5)].map(|k| k as f32));
    let axis = way.abs().max_position();
    at[axis] = way[axis] * 0.5;
    Some((at, (FILLS / most * 0.7).clamp(0.012, 0.13)))
}

pub struct WorldsPlugin;

impl Plugin for WorldsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Worlds>()
            .init_resource::<WorldNews>()
            .add_systems(Startup, make_looks)
            .add_systems(OnEnter(Screen::Playing), (start, spawn_panel))
            .add_systems(
                Update,
                (
                    (receive, frame)
                        .chain()
                        .before(crate::compas::act)
                        .before(crate::compas::apply_remote),
                    (show_blocks, light_pins, turn, choose)
                        .chain()
                        .after(crate::compas::apply_remote),
                )
                    .run_if(in_state(Screen::Playing)),
            );
    }
}

fn start(session: Res<Session>, mut worlds: ResMut<Worlds>, mut news: ResMut<WorldNews>) {
    *worlds = Worlds::default();
    news.0.clear();
    let welcome = &session.welcome;
    worlds.mine = welcome.worlds.clone();
    worlds.hand = worlds.mine.last().map(|(id, _)| *id);
    for (at, id) in &welcome.station_blocks {
        worlds.put(None, *at, *id);
    }
    for ship in &welcome.ships {
        for (at, id) in &ship.blocks {
            worlds.put(Some(ship.id), *at, *id);
        }
    }
}

fn receive(
    time: Res<Time>,
    mut news: ResMut<WorldNews>,
    mut worlds: ResMut<Worlds>,
    mut edits: ResMut<RemoteEdits>,
    compas: Option<ResMut<Compas>>,
    mut autopilot: ResMut<crate::travel::Autopilot>,
) {
    // (One taken off that the server puts back: it holds what it did.)
    for edit in &edits.0 {
        if let Some((ship, at)) = edit.world_at()
            && !worlds.blocks.contains_key(&(ship, at))
            && let Some(id) = worlds.was(ship, at)
        {
            worlds.put(ship, at, id);
        }
    }
    if news.0.is_empty() {
        return;
    }
    let mut compas = compas;
    for message in news.0.drain(..) {
        match message {
            ServerMessage::WorldPut { ship, at, world } => {
                worlds.put(ship, at, world);
                let voxel = Kind::World.paint();
                edits.0.push(if at.is_whole() {
                    mmo_protocol::VoxelEdit {
                        at: at.cell,
                        voxel,
                        ship,
                    }
                    .into()
                } else {
                    mmo_protocol::small::SmallEdit {
                        at: at.cell,
                        small: at.small,
                        voxel,
                        ship,
                    }
                    .into()
                });
            }
            ServerMessage::World { world } => {
                worlds.known.insert(world.id, *world);
            }
            ServerMessage::Made { world } => {
                worlds.due = None;
                let id = world.id;
                worlds.mine.retain(|(i, _)| *i != id);
                worlds.mine.push((id, world.name.clone()));
                worlds.hand = Some(id);
                let words = format!(
                    "{}  ·  {}",
                    called(&world),
                    t(
                        "in a block: right click sets it, R changes its size",
                        "dans un bloc : clic droit le pose, R change sa taille"
                    )
                );
                autopilot.notice = Some((words, time.elapsed_secs_f64() + 5.0));
                worlds.known.insert(id, *world);
                if let Some(compas) = &mut compas {
                    compas.picked = Some(Kind::World.paint());
                }
            }
            ServerMessage::ShipAdded { ship } => {
                for (at, id) in &ship.blocks {
                    worlds.put(Some(ship.id), *at, *id);
                }
            }
            ServerMessage::ShipRemoved { ship } => {
                worlds.blocks.retain(|(of, _), _| *of != Some(ship));
            }
            _ => {}
        }
    }
}

/// An edge of the frame.
#[derive(Component)]
struct Edge;

/// K: a corner of the frame, then the other; the undo key lets it go.
#[allow(clippy::too_many_arguments)]
fn frame(
    mut commands: Commands,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    rig: Res<CameraRig>,
    compas: Option<Res<Compas>>,
    connection: Option<Res<Connection>>,
    looks: Res<Looks>,
    mut worlds: ResMut<Worlds>,
    bodies: Bodies,
    edges: Query<Entity, With<Edge>>,
    (time, mut autopilot, feet): (
        Res<Time>,
        ResMut<crate::travel::Autopilot>,
        Query<&Footing, With<Player>>,
    ),
    mut drawn: Local<Option<(Entity, IVec3, IVec3)>>,
) {
    let compas = compas.filter(|c| c.active);
    if worlds.first.is_some() && (compas.is_none() || keys.clear_just_pressed(KeyCode::Backspace)) {
        worlds.first = None;
    }
    if worlds
        .first
        .is_some_and(|(body, _, _)| bodies.get(body).is_err())
    {
        worlds.first = None;
    }
    let now = time.elapsed_secs_f64();
    if worlds.due.is_some_and(|due| now > due) {
        worlds.due = None;
        let words = t(
            "The server did not make this block: too far, too many, or it holds someone else's",
            "Le serveur n'a pas fait ce bloc : trop loin, déjà trop de blocs, ou il contient celui de quelqu'un d'autre",
        );
        autopilot.notice = Some((words.into(), now + 5.0));
    }
    let asked = keys.just_pressed(KeyCode::KeyK);
    let mut wanted = None;
    if let Some(compas) = compas.filter(|_| asked || worlds.first.is_some()) {
        let look = Quat::from_rotation_y(rig.yaw) * Quat::from_rotation_x(rig.pitch) * Vec3::NEG_Z;
        // What is aimed at, else the cell a little ahead, on the grid framed already.
        let ahead = |body: Entity| {
            let (_, there, at, _) = bodies.get(body).ok()?;
            let point = compas.at + look * AHEAD;
            let local = at.compute_affine().inverse().transform_point3(point);
            let cell = ((local - there.grid.origin) / there.grid.scale).floor();
            Some(cell.as_ivec3())
        };
        let aimed = compas.aimed().map(|aim| (aim.body, aim.ship, aim.cell));
        let here = feet.single().map(|f| f.frame).unwrap_or_default();
        let ground = compas
            .ground_cell(&bodies, here)
            .map(|(body, id, cell)| (body, Some(id), cell));
        // (A ship as it was given is not to be copied: the server says no.)
        let given = |body: Entity| {
            let ship = bodies.get(body).ok().and_then(|(_, _, _, ship)| ship);
            ship.is_some_and(|s| s.starter)
        };
        // From the ground to what the other corner is on: the same place, in its grid.
        if let (true, Some((body, _, a)), Some((to, ship, _))) = (worlds.loose, worlds.first, aimed)
            && body != to
            && !given(to)
            && let (Ok((_, from, at, _)), Ok((_, there, its, _))) =
                (bodies.get(body), bodies.get(to))
        {
            let middle = from.grid.origin + (a.as_vec3() + 0.5) * from.grid.scale;
            let middle = its
                .compute_affine()
                .inverse()
                .transform_point3(at.transform_point(middle));
            let cell = ((middle - there.grid.origin) / there.grid.scale).floor();
            worlds.first = Some((to, ship, cell.as_ivec3()));
            worlds.loose = false;
        }
        match worlds.first {
            None => {
                let refused = match aimed {
                    Some((body, _, _)) if given(body) => Some(t(
                        "The ship you were given cannot be put in a block: aim at something built",
                        "Le vaisseau de départ ne se met pas dans un bloc : visez une construction",
                    )),
                    Some(_) => None,
                    None if ground.is_some() => None,
                    None if compas.on_ground() => Some(t(
                        "The ground alone does not go in a block: set one here, then K on it",
                        "Le sol seul ne se met pas dans un bloc : posez d'abord un bloc ici, puis K dessus",
                    )),
                    None => Some(t(
                        "Nothing within 10 m: come closer to a block, aim at it, then K",
                        "Rien à moins de 10 m : approchez-vous d'un bloc, visez-le, puis K",
                    )),
                };
                if let Some(words) = refused {
                    autopilot.notice = Some((words.into(), now + 5.0));
                } else {
                    worlds.loose = aimed.is_none();
                    worlds.first = aimed.or(ground);
                }
            }
            Some((body, ship, a)) => {
                let there = aimed
                    .or(ground)
                    .filter(|(b, _, _)| *b == body)
                    .map(|(_, _, cell)| cell);
                if let Some(b) = there.or_else(|| ahead(body)) {
                    wanted = Some((body, a.min(b), a.max(b)));
                    let (low, high) = (a.min(b), a.max(b));
                    let empty = asked
                        && bodies.get(body).is_ok_and(|(_, there, _, _)| {
                            !there
                                .grid
                                .voxels()
                                .any(|(at, _)| at.cmpge(low).all() && at.cmple(high).all())
                        });
                    if empty {
                        let words = t(
                            "Nothing built in this frame: take in at least a block, then K",
                            "Rien de construit dans ce cadre : prenez au moins un bloc dedans, puis K",
                        );
                        autopilot.notice = Some((words.into(), now + 5.0));
                    } else if asked {
                        worlds.due = Some(now + PATIENCE);
                        if let Some(connection) = &connection {
                            connection.send(ClientMessage::MakeWorld {
                                ship,
                                from: a.to_array(),
                                to: b.to_array(),
                                name: String::new(),
                            });
                        }
                        worlds.first = None;
                        wanted = None;
                    }
                }
            }
        }
    }
    let words = wanted.map(|(body, low, high)| {
        let n = high - low + 1;
        let metre = bodies.get(body).map_or(0.25, |(_, b, _, _)| b.grid.scale);
        let m = n.as_vec3() * metre;
        format!(
            "{} × {} × {}  ·  {:.1} × {:.1} × {:.1} m  ·  {}",
            n.x,
            n.y,
            n.z,
            m.x,
            m.y,
            m.z,
            t(
                "K: put it all in a block  ·  Backspace: give up",
                "K : tout mettre dans un bloc  ·  Retour : annuler"
            )
        )
    });
    if worlds.hint != words {
        worlds.hint = words;
    }
    if *drawn == wanted {
        return;
    }
    *drawn = wanted;
    for edge in &edges {
        commands.entity(edge).despawn();
    }
    let Some((body, low, high)) = wanted else {
        return;
    };
    let Ok((_, there, _, _)) = bodies.get(body) else {
        return;
    };
    let grid = &there.grid;
    let (a, b) = (
        grid.origin + low.as_vec3() * grid.scale,
        grid.origin + (high + 1).as_vec3() * grid.scale,
    );
    let (middle, half) = ((a + b) / 2.0, (b - a) / 2.0 + 0.01);
    let wide = (half.max_element() * 0.01).clamp(0.012, 0.3);
    for axis in 0..3 {
        for (u, v) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
            let mut at = Vec3::ZERO;
            at[(axis + 1) % 3] = u * half[(axis + 1) % 3];
            at[(axis + 2) % 3] = v * half[(axis + 2) % 3];
            let mut size = Vec3::splat(wide);
            size[axis] = half[axis] * 2.0 + wide;
            commands.spawn((
                Edge,
                InGame,
                ChildOf(body),
                Mesh3d(looks.cube.clone()),
                MeshMaterial3d(looks.edge.clone()),
                Transform::from_translation(middle + at).with_scale(size),
                bevy::light::NotShadowCaster,
            ));
        }
    }
}

/// What pins and frames are drawn with, and the miniatures made.
#[derive(Resource)]
struct Looks {
    cube: Handle<Mesh>,
    edge: Handle<StandardMaterial>,
    /// Told, telling; off, on.
    pins: [[Handle<StandardMaterial>; 2]; 2],
    minis: HashMap<Id, Mini>,
}

struct Mini {
    meshes: Vec<(Finish, Handle<Mesh>)>,
    /// The middle of its box, and its longest side, in its own metres.
    middle: Vec3,
    long: f32,
}

fn make_looks(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let mut glow = |[r, g, b]: [f32; 3]| {
        materials.add(StandardMaterial {
            base_color: Color::linear_rgb(r, g, b),
            unlit: true,
            ..default()
        })
    };
    let (told, tells) = ([0.1, 0.9, 1.0], [1.0, 0.5, 0.08]);
    let pins = [told, tells].map(|c| [glow(c.map(|c| c * 0.16)), glow(c)]);
    let edge = glow([1.0, 0.75, 0.2]);
    commands.insert_resource(Looks {
        cube: meshes.add(Cuboid::new(1.0, 1.0, 1.0)),
        edge,
        pins,
        minis: HashMap::new(),
    });
}

/// A block's miniature and its pins, all under one entity.
#[derive(Component)]
struct Case {
    of: Place,
    world: Id,
}
#[derive(Component)]
struct Pin {
    of: Place,
    out: bool,
}
/// A galaxy, which turns in its case.
#[derive(Component)]
struct Turning;

/// The miniatures of the blocks near, made the first time and asked for when not known.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn show_blocks(
    mut commands: Commands,
    time: Res<Time>,
    connection: Option<Res<Connection>>,
    materials: Res<VoxelMaterials>,
    placed: Res<Placed>,
    compas: Option<Res<Compas>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut looks: ResMut<Looks>,
    mut worlds: ResMut<Worlds>,
    players: Query<&Transform, With<Player>>,
    bodies: Query<
        (
            Entity,
            &VoxelBody,
            &Transform,
            Option<&crate::ship::Ship>,
            Has<Insides>,
        ),
        Without<Player>,
    >,
    cases: Query<(Entity, &Case, &ChildOf)>,
    mut next: Local<f64>,
) {
    let now = time.elapsed_secs_f64();
    if worlds.blocks.is_empty() && cases.is_empty() {
        return;
    }
    if now < *next && !worlds.is_changed() {
        return;
    }
    *next = now + 0.3;
    let eyes = match (compas.filter(|c| c.active), players.single()) {
        (Some(compas), _) => compas.at,
        (None, Ok(at)) => at.translation,
        _ => return,
    };
    let grids: HashMap<Option<u64>, _> = bodies
        .iter()
        .filter(|(_, _, _, ship, insides)| ship.is_some() || *insides)
        .map(|(e, body, at, ship, _)| {
            let local = at.compute_affine().inverse().transform_point3(eyes);
            (ship.map(|s| s.id), (e, &body.grid, local))
        })
        .collect();
    // Those taken off are no more.
    let gone: Vec<Place> = worlds
        .blocks
        .keys()
        .filter(|(ship, at)| {
            grids
                .get(ship)
                .is_some_and(|(_, grid, _)| Kind::of(grid.at_spot(*at)) != Some(Kind::World))
        })
        .copied()
        .collect();
    for place in gone {
        worlds.blocks.remove(&place);
    }
    let near: HashMap<Place, Id> = worlds
        .blocks
        .iter()
        .filter(|((ship, at), _)| {
            grids
                .get(ship)
                .is_some_and(|(_, grid, eyes)| grid.spot_box(*at).0.distance(*eyes) < NEAR)
        })
        .map(|(place, id)| (*place, *id))
        .collect();
    let mut there = HashSet::new();
    for (entity, case, parent) in &cases {
        let body = grids.get(&case.of.0).map(|(e, _, _)| *e);
        if near.get(&case.of) == Some(&case.world) && body == Some(parent.parent()) {
            there.insert(case.of);
        } else {
            commands.entity(entity).despawn();
        }
    }
    let mut made = false;
    for (place, id) in near {
        if there.contains(&place) {
            continue;
        }
        let Some(world) = worlds.known.get(&id) else {
            if let (true, Some(connection)) = (worlds.asked.insert(id), &connection) {
                connection.send(ClientMessage::AskWorld { world: id });
            }
            continue;
        };
        let Some((body, grid, _)) = grids.get(&place.0) else {
            continue;
        };
        // (One a frame: a large region takes a moment.)
        if let std::collections::hash_map::Entry::Vacant(room) = looks.minis.entry(id) {
            if made {
                *next = now;
                continue;
            }
            made = true;
            let station = grids.get(&None).map(|(_, grid, _)| *grid);
            let mini = make_mini(world, grid, station, &placed, &mut meshes);
            room.insert(mini);
        }
        let mini = &looks.minis[&id];
        let (middle, side) = grid.spot_box(place.1);
        let k = FILLS / mini.long;
        commands
            .spawn((
                Case {
                    of: place,
                    world: id,
                },
                InGame,
                ChildOf(*body),
                Transform::from_translation(middle).with_scale(Vec3::splat(side)),
                Visibility::default(),
            ))
            .with_children(|case| {
                let mut inside = case.spawn((Transform::default(), Visibility::default()));
                if world.galaxy.is_some() {
                    inside.insert(Turning);
                }
                inside.with_children(|inside| {
                    for (finish, mesh) in &mini.meshes {
                        let mut part = inside.spawn((
                            Mesh3d(mesh.clone()),
                            Transform::from_translation(-mini.middle * k)
                                .with_scale(Vec3::splat(k)),
                            bevy::light::NotShadowCaster,
                        ));
                        materials.put_on(&mut part, *finish);
                    }
                });
                for (port, number) in world.ports.iter().zip(1..=u8::MAX) {
                    let Some((at, wide)) = pin(world, number) else {
                        continue;
                    };
                    case.spawn((
                        Pin {
                            of: (
                                place.0,
                                Spot {
                                    port: number,
                                    ..place.1
                                },
                            ),
                            out: port.out,
                        },
                        Mesh3d(looks.cube.clone()),
                        MeshMaterial3d(looks.pins[usize::from(port.out)][0].clone()),
                        Transform::from_translation(at).with_scale(Vec3::splat(wide)),
                        bevy::light::NotShadowCaster,
                    ));
                }
            });
    }
}

/// A world drawn small.
fn make_mini(
    world: &Held,
    like: &Grid,
    station: Option<&Grid>,
    placed: &Placed,
    meshes: &mut Assets<Mesh>,
) -> Mini {
    let (grid, size) = match world.galaxy {
        Some(galaxy) => (galaxy_grid(like, galaxy), Vec3::splat(WIDEST as f32)),
        None => region_grid(world, like, station, placed),
    };
    Mini {
        meshes: grid
            .meshes()
            .into_iter()
            .map(|(finish, mesh)| (finish, meshes.add(mesh)))
            .collect(),
        middle: grid.origin + size / 2.0 * grid.scale,
        long: size.max_element() * grid.scale,
    }
}

/// A region, each voxel of it one of the grid or many in one, and its size in those.
fn region_grid(world: &Held, like: &Grid, station: Option<&Grid>, placed: &Placed) -> (Grid, Vec3) {
    let size = IVec3::from_array(world.size.map(|n| n.min(i32::MAX as u32) as i32));
    // (Rounded up; a box may be as long as there are cells.)
    let n = (size.max_element() - 1) / WIDEST + 1;
    let mut grid = like.empty_like();
    let small = Divided::new(&world.small);
    let gates = world
        .voxels
        .iter()
        .filter(|(_, v)| Kind::of(*v).is_some())
        .count();
    // Too many machines, or too small: what they are painted with only shines. (Their own paints
    // are changed for it: a palette has no room for as many again.)
    let lights = n > 1 || gates > MACHINES;
    if lights {
        for paint in FIRST..=LAST {
            if let Some(kind) = Kind::of(paint) {
                grid.repaint(paint, bright(COLORS[kind.index()]), Finish::Glow);
            }
        }
    }
    let put = |grid: &mut Grid, at: IVec3, voxel: Voxel| {
        let at = at / n;
        if voxel != AIR && voxel != SPLIT && grid.get(at) == AIR {
            grid.set(at, voxel);
        }
    };
    if let (Some(low), Some(station)) = (world.station, station) {
        let low = IVec3::from_array(low);
        let said: HashSet<[i32; 3]> = world.voxels.iter().map(|(at, _)| *at).collect();
        for (cell, voxel) in station.voxels() {
            let at = cell - low;
            let inside = at.cmpge(IVec3::ZERO).all() && at.cmplt(size).all();
            // (What was set there since is not as it was built.)
            if inside && !said.contains(&at.to_array()) && !placed.has(cell.to_array()) {
                put(&mut grid, at, voxel);
            }
        }
    }
    for (at, voxel) in &world.voxels {
        let cell = IVec3::from_array(*at);
        let node = small.get(*at).filter(|_| *voxel == SPLIT);
        match node {
            Some(node) if !lights => grid.divide(cell, bare(node)),
            Some(node) => {
                let first = bare(node).leaves().into_iter().find(|(_, v)| *v != AIR);
                put(&mut grid, cell, first.map_or(AIR, |(_, v)| v));
            }
            None => put(&mut grid, cell, *voxel),
        }
    }
    (grid, size.as_vec3() / n as f32)
}

fn bright(c: [f32; 3]) -> [f32; 4] {
    let most = c[0].max(c[1]).max(c[2]).max(1e-3);
    [c[0] / most, c[1] / most, c[2] / most, 1.0]
}

/// A galaxy as one sees them from afar: a bright heart, its bar, and arms that wind round it.
fn galaxy_grid(like: &Grid, galaxy: GalaxyIn) -> Grid {
    let mut grid = like.empty_like();
    let mut paint = |c: [f32; 3]| grid.paint([c[0], c[1], c[2]], Finish::Glow);
    let (heart, warm, blue, pink) = (
        paint([1.0, 0.85, 0.6]),
        paint([0.75, 0.6, 0.5]),
        paint([0.4, 0.6, 1.0]),
        paint([1.0, 0.35, 0.55]),
    );
    // How many arms, how tightly they wind, how long the bar is.
    let (arms, wound, bar) = match galaxy.kind {
        1 => (4.0, 3.1, 5.0),
        2 => (2.0, 4.6, 2.5),
        _ => (
            2.0 + (galaxy.seed % 4) as f32,
            2.0 + (galaxy.seed / 4 % 7) as f32 * 0.4,
            (galaxy.seed / 28 % 3) as f32 * 2.5,
        ),
    };
    let half = WIDEST / 2;
    let turn = std::f32::consts::TAU;
    for x in 0..WIDEST {
        for z in 0..WIDEST {
            let p = Vec2::new((x - half) as f32 + 0.5, (z - half) as f32 + 0.5);
            let r = p.length();
            // (Always the same for the same galaxy.)
            let grain = (x * 7919 + z * 104_729 + (galaxy.seed % 9973) as i32 * 31) as f32;
            let noise = (grain * 0.618_034).fract();
            let height = (3.4 - r * 0.7).max(0.0) as i32;
            let in_bar = p.x.abs() < bar && p.y.abs() < 1.6;
            for y in -height..=height {
                if r < 4.2 && (r * r + (y * y) as f32 * 2.0) < 17.0 {
                    grid.set(IVec3::new(x, half + y, z), heart);
                }
            }
            if in_bar {
                grid.set(IVec3::new(x, half, z), heart);
            }
            if !(3.0..half as f32).contains(&r) {
                continue;
            }
            let phase = (p.y.atan2(p.x) - wound * (r / 4.0).ln()) * arms / turn;
            let off = (phase - phase.round()).abs();
            let thick = 0.24 - 0.006 * r;
            let voxel = if off < thick * 0.5 {
                if noise > 0.9 { pink } else { blue }
            } else if off < thick {
                blue
            } else if r < 8.0 && noise > 0.45 {
                warm
            } else {
                continue;
            };
            if noise < 1.15 - r / half as f32 * 0.6 {
                grid.set(IVec3::new(x, half, z), voxel);
            }
        }
    }
    grid
}

/// The pins lit as their ports are.
fn light_pins(
    wiring: Res<Wiring>,
    looks: Res<Looks>,
    mut pins: Query<(&Pin, &mut MeshMaterial3d<StandardMaterial>)>,
) {
    if pins.is_empty() {
        return;
    }
    for (pin, mut material) in &mut pins {
        let look = &looks.pins[usize::from(pin.out)][usize::from(wiring.ports.contains(&pin.of))];
        if material.0 != *look {
            material.0 = look.clone();
        }
    }
}

fn turn(time: Res<Time>, mut turning: Query<&mut Transform, With<Turning>>) {
    for mut at in &mut turning {
        at.rotation =
            Quat::from_rotation_x(0.95) * Quat::from_rotation_y(time.elapsed_secs() * 0.3);
    }
}

// ---- What to put in the block in hand ----

#[derive(Component)]
struct Panel;
#[derive(Component)]
struct Choices;

#[derive(Component, Clone, Copy, PartialEq)]
enum Choice {
    Made(Id),
    Galaxy(u8),
}

/// Over the catalogue, when the block in hand is one that holds a world: which.
fn spawn_panel(mut commands: Commands) {
    commands
        .spawn((
            InGame,
            Panel,
            Visibility::Hidden,
            Interaction::default(),
            GlobalZIndex(7),
            Node {
                position_type: PositionType::Absolute,
                left: Val::Percent(50.0),
                margin: UiRect::left(Val::Px(-410.0)),
                top: Val::Px(10.0),
                width: Val::Px(820.0),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(7.0),
                ..ui::panel(UiRect::all(Val::Px(11.0)))
            },
            ui::paper(ACCENT),
        ))
        .with_children(|panel| {
            panel.spawn(ui::label(
                t(
                    "What the block holds  ·  K twice while building frames a region, of any size",
                    "Ce que contient le bloc  ·  K deux fois en construisant encadre une région, sans limite de taille",
                ),
                13.0,
                600,
                SOFT,
            ));
            panel.spawn((
                Choices,
                Node {
                    flex_wrap: FlexWrap::Wrap,
                    column_gap: Val::Px(7.0),
                    row_gap: Val::Px(6.0),
                    ..default()
                },
            ));
        });
}

fn choice(what: Choice, name: String) -> impl Bundle {
    let tip = match what {
        Choice::Made(_) => Tip::new(
            t("A region of yours", "Une région à toi"),
            t(
                "Each block of it works by itself. Its pins are linked with V.",
                "Chaque bloc posé travaille pour lui-même. Ses broches se relient avec V.",
            ),
        ),
        Choice::Galaxy(_) => Tip::new(
            t("A whole galaxy", "Une galaxie entière"),
            t(
                "It weighs next to nothing: only its name is kept. Outside creative, a million \
                 raw ore.",
                "Elle ne pèse presque rien : seul son nom est gardé. Hors créatif, un million de \
                 minerais bruts.",
            ),
        ),
    };
    (
        what,
        tip,
        Button,
        Node {
            padding: UiRect::axes(Val::Px(11.0), Val::Px(6.0)),
            border: UiRect::all(Val::Px(1.0)),
            border_radius: BorderRadius::all(Val::Px(7.0)),
            ..default()
        },
        BackgroundColor(ui::WELL),
        BorderColor::all(SOFT.with_alpha(0.3)),
        children![(Pickable::IGNORE, ui::label(name, 13.0, 600, BRIGHT))],
    )
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn choose(
    mut commands: Commands,
    belt: Res<Belt>,
    connection: Option<Res<Connection>>,
    mut worlds: ResMut<Worlds>,
    mut panels: Query<&mut Visibility, With<Panel>>,
    places: Query<Entity, With<Choices>>,
    mut choices: Query<(&Choice, Ref<Interaction>, &mut BorderColor)>,
    mut made: Local<Vec<(Choice, String)>>,
) {
    let open = belt.open && belt.slots[belt.at] == Kind::World.paint();
    for mut seen in &mut panels {
        seen.set_if_neq(ui::shown(open));
    }
    let Ok(place) = places.single() else {
        return;
    };
    if !open {
        return;
    }
    let mine = worlds.mine.iter().rev().take(LISTED).map(|(id, _)| *id);
    let mine: Vec<Id> = mine.collect();
    for id in &mine {
        if !worlds.known.contains_key(id)
            && !worlds.asked.contains(id)
            && let Some(connection) = &connection
        {
            worlds.asked.insert(*id);
            connection.send(ClientMessage::AskWorld { world: *id });
        }
    }
    let galaxies = [
        (1, t("The Milky Way", "La Voie lactée")),
        (2, t("Andromeda", "Andromède")),
        (0, t("A made-up galaxy", "Une galaxie inventée")),
    ];
    // (A galaxy made already is not offered twice, but for the made-up ones: each is another.)
    let is_kind = |id: &Id, kind: u8| {
        let galaxy = worlds.known.get(id).and_then(|w| w.galaxy);
        galaxy.is_some_and(|g| g.kind == kind)
    };
    let wanted: Vec<(Choice, String)> = mine
        .iter()
        .map(|id| (Choice::Made(*id), worlds.called(*id)))
        .chain(
            galaxies
                .into_iter()
                .filter(|(kind, _)| *kind == 0 || !mine.iter().any(|id| is_kind(id, *kind)))
                .map(|(kind, name)| (Choice::Galaxy(kind), format!("+ {name}"))),
        )
        .collect();
    if *made != wanted || choices.is_empty() {
        commands.entity(place).despawn_related::<Children>();
        commands.entity(place).with_children(|row| {
            for (what, name) in &wanted {
                row.spawn(choice(*what, name.clone()));
            }
        });
        *made = wanted;
        return;
    }
    for (what, interaction, mut edge) in &mut choices {
        let held = matches!(what, Choice::Made(id) if worlds.hand == Some(*id));
        edge.set_if_neq(BorderColor::all(match (held, *interaction) {
            (true, _) => ACCENT,
            (false, Interaction::None) => SOFT.with_alpha(0.3),
            _ => SOFT.with_alpha(0.8),
        }));
        if *interaction != Interaction::Pressed || !interaction.is_changed() {
            continue;
        }
        match what {
            Choice::Made(id) => worlds.hand = Some(*id),
            Choice::Galaxy(kind) => {
                // (Another one each time, among those made up.)
                let seed = if *kind == 0 {
                    worlds.mine.last().map_or(1, |(id, _)| u64::from(*id) + 1) * 2_654_435_761
                } else {
                    0
                };
                if let Some(connection) = &connection {
                    let galaxy = GalaxyIn { kind: *kind, seed };
                    connection.send(ClientMessage::MakeGalaxy { galaxy });
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mmo_protocol::world::Port;

    fn like() -> Grid {
        let mut grid = Grid::new(0.25);
        crate::station::futurist::Paints::new(&mut grid);
        crate::logic::paints(&mut grid);
        grid
    }

    #[test]
    fn a_miniature_fits_its_case_whatever_its_size() {
        let voxels = vec![([0; 3], 1), ([99, 9, 0], Kind::Or.paint())];
        let world = Held {
            size: [100, 10, 1],
            voxels,
            ..Held::default()
        };
        let (grid, size) = region_grid(&world, &like(), None, &Placed::default());
        assert!(size.max_element() <= WIDEST as f32);
        assert_eq!(grid.voxels().count(), 2);
        // Far too many to be drawn as machines: a light.
        let light = grid.get(IVec3::new(99, 9, 0) / 4);
        assert_eq!(grid.finish(light), Finish::Glow);
        assert_eq!(grid.get(IVec3::ZERO), 1);
    }

    #[test]
    fn galaxies_are_not_alike() {
        let of = |kind, seed| {
            let grid = galaxy_grid(&like(), GalaxyIn { kind, seed });
            let mut cells: Vec<_> = grid.voxels().map(|(p, v)| (p.to_array(), v)).collect();
            cells.sort();
            cells
        };
        let all = [of(1, 0), of(2, 0), of(0, 7), of(0, 12)];
        for (i, a) in all.iter().enumerate() {
            assert!((200..3000).contains(&a.len()), "{}", a.len());
            assert!(all[i + 1..].iter().all(|b| a != b));
        }
        assert_eq!(of(0, 7), all[2]);
    }

    #[test]
    fn pins_are_on_the_side_their_gate_is() {
        let port = |cell: [i32; 3], side| Port {
            at: cell.into(),
            out: false,
            side,
        };
        let world = Held {
            size: [4, 2, 1],
            ports: vec![port([0, 0, 0], 0), port([3, 1, 0], 3)],
            ..Held::default()
        };
        let (a, wide) = pin(&world, 1).unwrap();
        assert_eq!(a.x, -0.5);
        assert!(a.y < 0.0 && a.y > -0.5 && wide < 0.2);
        let (b, _) = pin(&world, 2).unwrap();
        assert!(b.y == 0.5 && b.x > 0.0);
        assert!(pin(&world, 3).is_none() && pin(&world, 0).is_none());
    }
}
