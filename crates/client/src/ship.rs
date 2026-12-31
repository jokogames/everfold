//! Ships: voxels in a grid of their own, built with the Compas and flown.
//!
//! A ship starts as its piloting post, its core: in build mode, N sets one where the Compas
//! aims, turned the way it looks. The ship grows from it as the Compas sets voxels against it,
//! in the station's paints and a quarter of a metre each, like the station. On foot, E near a
//! core takes the controls (one pilot at a time, the server decides), F leaves them, the
//! player then standing on top of the ship, over the deck.
//!
//! At the controls the ship flies in the station's frame, its thrusters holding it against the
//! deck's gravity: ZQSD pushes forward, back and sideways, Space and C up and down, the mouse
//! turns its nose, A and E roll it, Shift is full thrust. Flight assist brings it to rest when
//! nothing is pushed. Its voxels stop on the station's. Speeds are cheated, as everywhere for now.
//!
//! Every ship is kept by the server and seen by everyone; one being flown by someone else glides
//! to where its pilot last said it was.
//!
//! Shift is a boost, not for ever: it empties in a few seconds and fills again slowly while the
//! ship cruises (`rules::Boost`, which the server counts too). Ships stop on the station's voxels,
//! on the giant station's outside, on each other, on the asteroid, the planets, the moons, the
//! belts' rocks and the portals' rings.
//!
//! Out of the station's frame a ship is in a beacon's (see `mmo_protocol::nav`): it is a child of
//! that beacon's entity. In ultra-boost it is placed in the system on its own, where the warp puts
//! it at every moment.
//!
//! Over a world it may land on, a ship is brought down by itself to the ground and stays there, in a
//! frame of that ground's ([`Frame::Ground`]), until it climbs back; its pilot steps out and walks.
//!
//! Every player is given a ship, a shuttle (`mmo_protocol::starter`), waiting on a pad of the
//! hangar while they are aboard: only they fly it, and it cannot be built on. Taking the controls
//! of a ship in the hangar launches it: it rises over the others, turns to the mouth and flies out
//! by itself, then the controls are the pilot's. Near the great asteroid, the left button fires
//! the mining laser (the server fills the hold); back in the hangar, the hold is unloaded into the
//! player's account. Everyone's lasers are seen.

use crate::lang::t;
use bevy::input::mouse::AccumulatedMouseMotion;
use bevy::math::DVec3;
use bevy::prelude::*;
use mmo_protocol::balance::{self, Build};
use mmo_protocol::market::Good;
use mmo_protocol::nav::{self, Anchor, Frame, Site, Warp};
use mmo_protocol::rules::{self, ASTEROID_CENTER, ASTEROID_RADIUS, ASTEROID_RELIEF};
use mmo_protocol::{ClientMessage, MAX_SHIP_DISTANCE, MAX_SHIP_REACH, ServerMessage, ShipPlace};

use crate::space::{Cosmos, Focus, Rails, Step, WorldPos, dquat, dvec};
use crate::system::{Frames, ShipFrame, SystemThing};
use crate::travel::{Autopilot, Passage, Phase};
use crate::voxel::Solid;
use crate::way;

use crate::net::Connection;
use crate::player::{Footing, Player, blocked, ground_under, in_ships};
use crate::station::{Deck, Insides, Station};
use crate::voxel::{Finish, Grid, Voxel, VoxelBody};
use crate::{InGame, Screen, Session};

/// From where the player stands, how near a ship's core they take its controls (a little short of
/// what the server allows).
const REACH: f32 = rules::BOARD_REACH - 0.5;
/// Metres a second, cruising and boosting (a ship's top speed).
const CRUISE: f32 = rules::CRUISE_SPEED;
const FULL: f32 = rules::MAX_SHIP_SPEED;
/// In a portal's pull: how fast a ship gathers speed, and loses it.
const PULLED_ACCELERATION: f32 = 600.0;
/// Its braking when X stops it, at least, metres a second squared: some four seconds from cruising.
const EASING: f32 = 26.0;
/// The voxels of a ship tested against the giant station's outside and other ships, at most.
const COARSE_PROBES: usize = 300;
/// The launch: how fast a ship rises from its pad, and how fast it leaves by the mouth.
const RISE: f32 = 7.0;
const LAUNCH_SPEED: f32 = 70.0;
/// How long another's laser is drawn after the server last said it was on.
const LASER_SHOWN: f64 = 1.2;
/// Radians a second of roll.
const ROLL: f32 = 1.4;
pub const MOUSE: f32 = 0.0025;
/// How often the pilot says where the ship is.
const REPORT_EVERY: f32 = 0.1;
/// How a ship's push follows what is asked of it (see `Helm::gather`), and its nose the way of a
/// trip: shares a second.
const PUSH_GAIN: f32 = 1.4;
const PUSH_LAG: f32 = 4.5;
/// The most a ship owes of the turn the hand asked for, radians.
const MOST_OWED: f32 = 0.9;
/// The flight assistance, on or off.
pub const ASSIST: KeyCode = KeyCode::KeyY;
const NOSE_LAG: f32 = 2.2;
/// How quickly a ship flown by someone else catches up with where they said it was.
const GLIDE: f32 = 10.0;
/// The voxels tested against the station's, at most, a frame.
const PROBES: usize = 6_000;
/// The core: an active block of cyan light, the one paint no wheel reaches.
const CORE_COLOR: [f32; 3] = [0.25, 1.6, 2.4];

pub struct ShipPlugin;

impl Plugin for ShipPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ShipNews>()
            .init_resource::<HelmInput>()
            .init_resource::<Autopilot>()
            .add_systems(
                OnEnter(Screen::Playing),
                ((start, spawn_beam).after(crate::station::spawn_station),),
            )
            .add_systems(
                Update,
                (
                    news,
                    measure,
                    take_or_leave.run_if(crate::loading::loaded),
                    fly,
                    glide,
                    warp_along,
                    (crate::suit::step_out, crate::suit::float).chain(),
                    place_in_frames,
                    lasers,
                    place_beam,
                )
                    .chain()
                    .in_set(Step::Physics)
                    .after(crate::compas::apply_remote)
                    .run_if(in_state(Screen::Playing)),
            );
    }
}

/// What the server said about ships, waiting to be applied.
#[derive(Resource, Default)]
pub struct ShipNews(pub Vec<ServerMessage>);

#[derive(Component)]
pub struct Ship {
    pub id: u64,
    pub name: String,
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub owner: String,
    pub pilot: Option<String>,
    /// Where its pilot last said it was, when someone else flies it.
    target: Option<Transform>,
    /// How it is turned in space while on a trip's rails: its nose comes round to the way.
    nose: Option<Quat>,
    /// Some of its voxels (all of a small ship), tested against the station's in flight, and
    /// fewer, against the rest.
    pub probes: Vec<Vec3>,
    coarse: Vec<Vec3>,
    /// How far its farthest voxel is from its core, metres.
    pub extent: f32,
    /// How many voxels it has, its core included.
    pub count: usize,
    /// Its owner's starter ship.
    pub starter: bool,
    /// What it is drawn from, if it was given; whether it has not flown yet, and may be drawn
    /// otherwise.
    pub design: Option<mmo_protocol::shipyard::Design>,
    pub fresh: bool,
    /// Built on a world's ground: the frame it truly stands in, that of the ground under its first
    /// voxel. `frame` is then the one of who looks at it when they are on the same world, for it to
    /// be as solid to them as a ship is.
    pub base: Option<Frame>,
    /// How high it stands over the ground of that frame: far under it when begun in a hole.
    pub foot: f32,
    /// Ore in its hold, and how much it takes.
    pub hold: u32,
    pub room: u32,
    /// Until when (game clock) its laser is drawn on the asteroid.
    pub laser_until: f64,
    /// The frame its place is in.
    pub frame: Frame,
    /// Its ultra-boost under way.
    pub warp: Option<Warp>,
    /// A ship of the war: whose. Destroyed, it is out of sight until it is there again.
    pub side: Option<mmo_protocol::arms::Side>,
    pub wrecked: bool,
}

impl Ship {
    /// Whether it is this player's own ship, waiting for them at the station, at Special's
    /// platform or where it landed.
    ///
    /// (Who floats beside theirs finds it by [`crate::suit::mine`].)
    pub fn waits_for(&self, name: &str) -> bool {
        let down = self.frame.has_deck() || matches!(self.frame, Frame::Ground { .. });
        self.starter && self.owner == name && down && self.warp.is_none()
    }
}

/// The beam of light over the player's own ship, seen from across the hangar.
#[derive(Component)]
struct OwnBeam;
const BEAM_HEIGHT: f32 = 34.0;

fn spawn_beam(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    stations: Query<Entity, With<Station>>,
) {
    let Ok(station) = stations.single() else {
        return;
    };
    // A thin bright core in a wider glow.
    for (radius, alpha) in [(0.12, 0.85), (0.55, 0.22)] {
        commands.spawn((
            InGame,
            OwnBeam,
            Mesh3d(meshes.add(Cylinder::new(radius, BEAM_HEIGHT).mesh().resolution(12))),
            MeshMaterial3d(materials.add(StandardMaterial {
                base_color: Color::srgba(0.3, 1.0, 0.5, alpha),
                alpha_mode: AlphaMode::Add,
                unlit: true,
                ..default()
            })),
            Transform::default(),
            Visibility::Hidden,
            bevy::light::NotShadowCaster,
            ChildOf(station),
        ));
    }
}

/// The beam stands over the ship while the player is on foot.
fn place_beam(
    session: Res<Session>,
    helm: Res<Helm>,
    ships: Query<(&Ship, &Transform), Without<OwnBeam>>,
    mut beams: Query<(&mut Transform, &mut Visibility), With<OwnBeam>>,
) {
    let own = ships.iter().find(|(ship, _)| {
        helm.ship.is_none() && ship.waits_for(&session.name) && ship.frame == Frame::Station
    });
    for (mut at, mut seen) in &mut beams {
        seen.set_if_neq(if own.is_some() {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
        if let Some((_, ship)) = own {
            at.translation = ship.translation + Vec3::Y * (2.0 + BEAM_HEIGHT / 2.0);
        }
    }
}

/// The ore the player has brought back, all told.
#[derive(Resource, Default)]
pub struct Ore(pub u64);

/// A ship's mining laser: a beam of light, child of the ship, hidden when off.
#[derive(Component)]
struct Laser;

/// The paints a ship is drawn with: the station's, then its core's.
#[derive(Resource)]
pub struct ShipGrid {
    template: Grid,
    pub core: Voxel,
    laser_mesh: Handle<Mesh>,
    laser_material: Handle<StandardMaterial>,
}

impl ShipGrid {
    /// How big a voxel is, metres, and the colour of a paint.
    pub fn voxel(&self) -> f32 {
        self.template.scale
    }

    pub fn color(&self, paint: Voxel) -> [f32; 4] {
        self.template.color(paint)
    }

    /// A new ship's grid: its core alone.
    fn new_grid(&self) -> Grid {
        let mut grid = self.template.clone();
        grid.set(IVec3::ZERO, self.core);
        grid
    }
}

/// Whose controls the player holds, or asked for.
#[derive(Resource, Default)]
pub struct Helm {
    /// The ship flown, once the server said so.
    pub ship: Option<Entity>,
    /// The ship whose controls were asked for, waiting for the server's answer.
    pub asked: Option<u64>,
    pub velocity: Vec3,
    /// How hard its engines push now, and how fast it turns about its own axes: neither changes at
    /// once, a ship has weight.
    push: Vec3,
    spin: Vec3,
    /// How fast lasers move it, on top of its own speed ([`crate::laser`]).
    dragged: Vec3,
    since_report: f32,
    last_sent: Option<ShipPlace>,
    /// A line said to the player for a moment: what, and until when.
    pub said: Option<(String, f64)>,
    /// The launch under way: the waypoints left.
    launch: Vec<Vec3>,
    /// The way into the hangar under way, the ship flying itself as at the launch: the points
    /// left, and how fast it goes by each at most.
    berth: Vec<(Vec3, f32)>,
    /// The laser held on the asteroid now, and when mining was last told to the server.
    pub mining: bool,
    /// What its scoop takes in now, of a nebula's gas, and how much a second.
    pub scooping: Option<(Good, f32)>,
    /// What it could take in there.
    pub gas: Option<(Good, f32)>,
    since_mine: f32,
    /// The laser held by a capture scenario, as the left button would.
    pub fire: bool,
    /// Where a capture scenario puts the ship, at once (here only).
    pub teleport: Option<Transform>,
    /// The universe's time when it last flew.
    seen_at: f64,
    /// Not before then is an unload asked again.
    unload_after: f64,
    /// Its boost, as the server counts it.
    pub boost: rules::Boost,
    /// Asked to stop where it is, out of ultra-boost too (as X does).
    pub stop: bool,
    /// Stopped by X, not yet at rest: it brakes gently.
    pub easing: bool,
    /// Its weapons are out: the buttons shoot, and mine no more (`war.rs`).
    pub armed: bool,
    /// What it is built like ([`balance`]), and of what shape of which ship that was worked out.
    pub build: Build,
    built: Option<(Entity, u32)>,
    /// How far the pilot's hand asked it to turn, and it has not yet: pitch and yaw, radians.
    owed: Vec2,
    /// No assistance: it keeps its speed when nothing pushes it (Y).
    pub free: bool,
    /// Its reserve of energy is empty: no boost (`war/mod.rs`).
    pub dry: bool,
    /// How much a blow shakes the view now, 0 to 1.
    pub shake: f32,
    /// Destroyed: when (game clock) its pilot has it again.
    pub wrecked: Option<f64>,
    /// When it was last asked to stop to go elsewhere.
    turned: f64,
}

impl Helm {
    /// What the ship flown is built like, worked out again when its shape changed.
    fn weigh(&mut self, entity: Entity, ship: &Ship, body: &VoxelBody) {
        // (One given has no engines on its hull: its model says.)
        let shape = match ship.design.filter(|_| ship.starter) {
            Some(d) => d.seed.rotate_left(8) ^ u32::from(d.model),
            None => body.shape(),
        };
        if self.built == Some((entity, shape)) {
            return;
        }
        self.built = Some((entity, shape));
        self.build = build_of(ship, body);
    }

    /// The controls of a ship asked for (as E does).
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub fn ask(&mut self, connection: &Connection, ship: u64) {
        self.asked = Some(ship);
        connection.send(ClientMessage::Pilot { ship: Some(ship) });
    }

    /// Its speed brought toward the one wanted, as hard as `rate` at most: the push itself comes
    /// and goes little by little, and eases off as the speed wanted nears.
    fn gather(&mut self, wanted: Vec3, rate: f32, dt: f32) {
        let push = ((wanted - self.velocity) * PUSH_GAIN).clamp_length_max(rate);
        self.push = self.push.lerp(push, 1.0 - (-PUSH_LAG * dt).exp());
        let top = wanted.length().max(self.velocity.length());
        self.velocity = (self.velocity + self.push * dt).clamp_length_max(top);
    }

    /// The same by its thrusters, each way as hard as its build allows: harder to brake, or while
    /// it boosts straight ahead. Eased, it brakes no harder than that.
    fn thrust(&mut self, wanted: Vec3, turned: Quat, load: f32, boost: f32, eased: f32, dt: f32) {
        let back = turned.inverse();
        let speed = back * self.velocity;
        let gap = (back * wanted - speed) * PUSH_GAIN;
        let mut push = Vec3::ZERO;
        for i in 0..3 {
            let way = 2 * i + usize::from(gap[i] > 0.0);
            let rate = if speed[i] * gap[i] < 0.0 {
                self.build.brakes(way, load).min(eased)
            } else {
                self.build.gathers(way, load) * if way == 4 { boost } else { 1.0 }
            };
            push[i] = gap[i].clamp(-rate, rate);
        }
        self.push = (self.push).lerp(turned * push, 1.0 - (-PUSH_LAG * dt).exp());
        let top = wanted.length().max(self.velocity.length());
        self.velocity = (self.velocity + self.push * dt).clamp_length_max(top);
    }

    /// The launch's waypoints still ahead (none once the controls are the pilot's).
    pub fn launching(&self) -> usize {
        self.launch.len()
    }

    /// Into the hangar by itself, along these points, from where it is.
    pub fn berth(&mut self, from: Vec3, way: &[Vec3]) {
        self.berth = berth_path(from, way);
    }

    pub fn berthing(&self) -> bool {
        !self.berth.is_empty()
    }

    /// Not into the hangar after all: at rest where it is.
    pub fn stop_berthing(&mut self) {
        self.berth.clear();
        self.easing = true;
    }
}

/// What a ship is built like.
pub fn build_of(ship: &Ship, body: &VoxelBody) -> Build {
    if ship.starter {
        Build::of(mmo_protocol::arms::fitted(ship.design))
    } else {
        Build::of(body.grid.voxels().map(|(at, v)| (at.to_array(), v)))
    }
}

/// How fast a ship comes to the hangar by itself: in the open, round the corners, inside; and how
/// it gathers speed and brakes (m/s²).
const COMING_HOME: f32 = 110.0;
const ROUND_CORNERS: f32 = 38.0;
const COMING_IN: f32 = 26.0;
const GATHER: f32 = 32.0;

/// A way with its corners rounded, wide in the open and close in the hangar.
fn berth_path(from: Vec3, way: &[Vec3]) -> Vec<(Vec3, f32)> {
    let mut path = Vec::new();
    for (k, &corner) in way.iter().enumerate() {
        let before = if k == 0 { from } else { way[k - 1] };
        // Slow already as it comes by the mouth.
        if before.z < rules::MOUTH_Z && corner.z > rules::MOUTH_Z {
            let t = (rules::MOUTH_Z - before.z) / (corner.z - before.z);
            path.push((before.lerp(corner, t), COMING_IN));
        }
        let Some(&after) = way.get(k + 1) else {
            path.push((corner, 0.0));
            break;
        };
        let (back, on) = (before - corner, after - corner);
        let inside = rules::in_hangar(corner.to_array());
        let (wide, pace) = if inside {
            (12.0, 9.0)
        } else {
            (70.0, ROUND_CORNERS)
        };
        let wide = (back.length().min(on.length()) * 0.45).min(wide);
        let (enter, leave) = (
            corner + back.normalize_or_zero() * wide,
            corner + on.normalize_or_zero() * wide,
        );
        for step in 0..=10 {
            let t = step as f32 / 10.0;
            let at = enter.lerp(corner, t).lerp(corner.lerp(leave, t), t);
            path.push((at, pace));
        }
    }
    path
}

/// How fast it may go along such a path from `at`: slow enough for each point ahead.
fn berth_pace(at: Vec3, path: &[(Vec3, f32)]) -> f32 {
    let mut pace = if rules::in_hangar(at.to_array()) {
        COMING_IN
    } else {
        COMING_HOME
    };
    let (mut last, mut far) = (at, 0.0);
    for &(point, slow) in path {
        far += last.distance(point);
        last = point;
        pace = pace.min((slow * slow + 1.6 * GATHER * far).sqrt());
    }
    pace.max(1.0)
}

/// Whether the player is at a ship's controls.
pub fn piloting(helm: Option<Res<Helm>>) -> bool {
    helm.is_some_and(|h| h.ship.is_some())
}

/// The sticks, set by a capture scenario instead of the keyboard and the mouse: thrust in the
/// ship's frame (-z forward, each axis -1 to 1), turn rates (radians a second about its own x,
/// y, z), full thrust.
#[derive(Resource, Default)]
pub struct HelmInput(pub Option<(Vec3, Vec3, bool)>);

#[cfg(not(target_arch = "wasm32"))]
pub fn place_of(transform: &Transform) -> ShipPlace {
    place_in(transform, Frame::Station)
}

pub fn place_in(transform: &Transform, frame: Frame) -> ShipPlace {
    ShipPlace {
        position: transform.translation.to_array(),
        rotation: transform.rotation.normalize().to_array(),
        frame,
    }
}

fn transform_of(place: &ShipPlace) -> Transform {
    Transform::from_translation(Vec3::from_array(place.position))
        .with_rotation(Quat::from_array(place.rotation).normalize())
}

fn start(
    mut commands: Commands,
    session: Res<Session>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut cosmos: ResMut<Cosmos>,
    stations: Query<Entity, With<Station>>,
    insides: Query<&VoxelBody, With<Insides>>,
) {
    let (Ok(station), Ok(insides)) = (stations.single(), insides.single()) else {
        return;
    };
    let mut template = insides.grid.empty_like();
    let core = template.paint(CORE_COLOR, Finish::Screen);
    // A beam a metre long along -z from its start, scaled to its length.
    let laser_mesh = meshes.add(
        Cuboid::new(0.35, 0.35, 1.0)
            .mesh()
            .build()
            .translated_by(Vec3::new(0.0, 0.0, -0.5)),
    );
    let laser_material = materials.add(StandardMaterial {
        base_color: Color::srgb(1.0, 0.3, 0.9),
        emissive: LinearRgba::rgb(8.0, 1.2, 7.0),
        unlit: true,
        ..default()
    });
    let paints = ShipGrid {
        template,
        core,
        laser_mesh,
        laser_material,
    };
    commands.insert_resource(Ore(session.welcome.ore));
    let mut helm = Helm::default();
    // Where the player was left: aboard, or on a world.
    cosmos.shown = session
        .welcome
        .place
        .map_or(nav::SOL, |p| cosmos.nav.system_of(p.frame));
    for ship in &session.welcome.ships {
        let entity = spawn_ship(&mut commands, station, &paints, ship);
        // Back at the controls they held when they went, wherever that was.
        if ship.pilot.as_deref() == Some(session.name.as_str()) {
            helm.ship = Some(entity);
            cosmos.shown = cosmos.nav.system_of(ship.place.frame);
        }
    }
    commands.insert_resource(paints);
    commands.insert_resource(helm);
}

fn spawn_ship(
    commands: &mut Commands,
    station: Entity,
    paints: &ShipGrid,
    ship: &mmo_protocol::Ship,
) -> Entity {
    let mut grid = if ship.base {
        paints.template.clone()
    } else {
        paints.new_grid()
    };
    let shape = ship.shape();
    let platform = ship.platform.then(|| {
        let (voxels, _) = mmo_protocol::platform::changed(&ship.voxels, &[]);
        voxels.into_iter().collect::<Vec<_>>()
    });
    for &(at, voxel) in platform.as_deref().unwrap_or(&shape) {
        if (voxel as usize) < paints.core as usize && voxel != 0 {
            grid.set(IVec3::from_array(at), voxel);
        }
    }
    grid.divide_all(&ship.small);
    // (Wounds of a fight.)
    for &at in &ship.torn {
        grid.set(IVec3::from_array(at), crate::voxel::AIR);
    }
    let spawned = commands.spawn((
        InGame,
        Ship {
            id: ship.id,
            name: ship.name.clone(),
            owner: ship.owner.clone(),
            pilot: ship.pilot.clone(),
            target: None,
            nose: None,
            probes: Vec::new(),
            coarse: Vec::new(),
            extent: 0.0,
            count: 1,
            starter: ship.starter,
            design: ship.design,
            fresh: ship.fresh,
            base: ship.base.then_some(ship.place.frame),
            foot: ship.place.position[1],
            hold: ship.hold,
            room: rules::HOLD,
            laser_until: 0.0,
            frame: ship.place.frame,
            warp: None,
            side: ship.side,
            wrecked: false,
        },
        VoxelBody::new(grid),
        transform_of(&ship.place),
        Visibility::default(),
        ChildOf(station),
        children![(
            Laser,
            Mesh3d(paints.laser_mesh.clone()),
            MeshMaterial3d(paints.laser_material.clone()),
            Transform::default(),
            Visibility::Hidden,
            bevy::light::NotShadowCaster,
        )],
    ));
    spawned.id()
}

/// The server's news of ships: new ones, gone ones, moved ones, who pilots which.
#[allow(clippy::too_many_arguments)]
fn news(
    mut commands: Commands,
    mut news: ResMut<ShipNews>,
    session: Res<Session>,
    paints: Option<Res<ShipGrid>>,
    mut helm: ResMut<Helm>,
    (mut ore, mut wallet): (ResMut<Ore>, ResMut<crate::market::Wallet>),
    mut autopilot: ResMut<Autopilot>,
    mut cosmos: ResMut<Cosmos>,
    mut passage: ResMut<Passage>,
    time: Res<Time>,
    stations: Query<Entity, With<Station>>,
    mut ships: Query<(Entity, &mut Ship, &mut Transform)>,
    mut players: Query<(&mut Player, &mut Transform, &mut Footing), Without<Ship>>,
) {
    let (Some(paints), Ok(station)) = (paints, stations.single()) else {
        return;
    };
    let now = time.elapsed_secs_f64();
    // The ships drawn again this frame, not to be found among the others yet.
    let mut drawn: std::collections::HashMap<u64, Entity> = std::collections::HashMap::new();
    for message in news.0.drain(..) {
        let find = |id: u64| ships.iter().find(|(_, s, _)| s.id == id).map(|(e, _, _)| e);
        match message {
            ServerMessage::ShipAdded { ship } => {
                if find(ship.id).is_none() {
                    // (A base begins with one voxel; the seed comes up as a tree.)
                    if ship.owner == session.name && ship.base && ship.voxels.len() > 1 {
                        helm.said = Some((
                            t(
                                "It grows at once. It will still be here when you are not.",
                                "Il pousse aussitôt. Il sera encore là quand vous n'y serez plus.",
                            )
                            .into(),
                            now + 7.0,
                        ));
                    } else if ship.owner == session.name && ship.base {
                        helm.said = Some((
                            t(
                                "A base begins here: it stays, and everyone can see it",
                                "Une base commence ici : elle reste, et tout le monde peut la voir",
                            )
                            .into(),
                            now + 6.0,
                        ));
                    } else if ship.owner == session.name
                        && ship.lit.is_empty()
                        && !ship.links.is_empty()
                    {
                        helm.said = Some((
                            t(
                                "Mining drone ready: E on the activator on its roof turns it on",
                                "Drone mineur prêt : E sur l'activateur de son toit pour l'allumer",
                            )
                            .into(),
                            now + 8.0,
                        ));
                    } else if ship.owner == session.name {
                        helm.said = Some((
                            format!(
                                "{} {}",
                                ship.name,
                                t(
                                    ": its helm is in place",
                                    " : son poste de pilotage est posé"
                                )
                            ),
                            now + 4.0,
                        ));
                    }
                    spawn_ship(&mut commands, station, &paints, &ship);
                }
            }
            ServerMessage::Redrawn { ship } => {
                let mut ship = ship;
                let mut flown = false;
                if let Some(old) = drawn.remove(&ship.id).or_else(|| find(ship.id)) {
                    flown = helm.ship == Some(old);
                    // Mended while it is flown: it stays where its pilot has it.
                    if flown && let Ok((_, s, at)) = ships.get(old) {
                        ship.place = place_in(at, s.frame);
                    }
                    commands.entity(old).despawn();
                }
                let new = spawn_ship(&mut commands, station, &paints, &ship);
                if flown {
                    let mine = ship.pilot.as_deref() == Some(session.name.as_str());
                    helm.ship = mine.then_some(new);
                }
                drawn.insert(ship.id, new);
                // Made on the ground one walks on: one stands in its frame from now on, where
                // one was.
                if ship.owner == session.name
                    && let Ok((mut player, mut at, mut footing)) = players.single_mut()
                    && footing.frame != ship.place.frame
                    && let Frame::Ground { body, .. } = ship.place.frame
                    && let Some((_, _, terrain)) = cosmos.nav.body(body)
                    && let Some((there, turn)) = Site::new(terrain, ship.place.frame)
                        .point_of(footing.frame, at.translation.to_array())
                {
                    *footing = Footing::new(ship.place.frame);
                    at.translation = Vec3::from_array(there) + Vec3::Y * 0.3;
                    player.heading += turn;
                    player.grounded = false;
                }
            }
            ServerMessage::ShipRemoved { ship } => {
                if let Some(entity) = find(ship) {
                    if helm.ship == Some(entity) {
                        helm.ship = None;
                    }
                    commands.entity(entity).despawn();
                }
            }
            ServerMessage::ShipMoved { ship, place } => {
                if let Some(entity) = find(ship)
                    && helm.ship != Some(entity)
                    && let Ok((_, mut s, mut at)) = ships.get_mut(entity)
                {
                    if s.frame != place.frame && s.warp.is_none() {
                        // Elsewhere now: there at once.
                        s.frame = place.frame;
                        *at = transform_of(&place);
                    }
                    if s.warp.is_none() {
                        s.target = Some(transform_of(&place));
                    }
                }
            }
            ServerMessage::ShipWarped { ship, warp } => {
                let Some(entity) = find(ship) else {
                    continue;
                };
                if let Ok((_, mut s, _)) = ships.get_mut(entity) {
                    let under_way = s.warp.is_some();
                    s.warp = Some(warp);
                    s.target = None;
                    if !under_way {
                        commands
                            .entity(entity)
                            .remove::<ChildOf>()
                            .insert(WorldPos::default());
                    }
                }
                if helm.ship == Some(entity) {
                    if warp.stop.is_some() {
                        // Stopping on the way.
                        helm.stop = false;
                        autopilot.cancel();
                        let over = now + nav::STOP_SECONDS;
                        helm.said = Some((t("Slowing down", "Décélération").into(), over));
                    } else if autopilot.engaged() {
                        autopilot.phase = Phase::Warping;
                    } else {
                        // Called off while the server was being asked.
                        helm.stop = true;
                    }
                }
            }
            ServerMessage::ShipPlaced { ship, place } => {
                let Some(entity) = find(ship) else {
                    continue;
                };
                let mine = helm.ship == Some(entity);
                let Ok((_, mut s, mut at)) = ships.get_mut(entity) else {
                    continue;
                };
                if mine && cosmos.nav.system_of(place.frame) != cosmos.nav.system_of(s.frame) {
                    // Through the portal: there once the view is covered (below).
                    passage.arrive(place, now);
                    continue;
                }
                s.frame = place.frame;
                s.warp = None;
                s.target = None;
                *at = transform_of(&place);
                commands.entity(entity).remove::<WorldPos>();
                if mine {
                    // Stopped on the way: it still runs on a little.
                    helm.velocity = at.rotation * Vec3::NEG_Z * CRUISE * 0.7;
                    helm.push = Vec3::ZERO;
                    helm.easing = true;
                    helm.last_sent = None;
                    helm.stop = false;
                    autopilot.cancel();
                    helm.said = Some((
                        t("Out of ultra-boost", "Ultra-boost coupé").into(),
                        now + 3.0,
                    ));
                }
            }
            ServerMessage::Piloted { ship, pilot } => {
                let Some(entity) = find(ship) else {
                    continue;
                };
                let mine = pilot.as_deref() == Some(session.name.as_str());
                let mut at = None;
                if let Ok((_, mut s, t)) = ships.get_mut(entity) {
                    s.pilot = pilot.clone();
                    if mine {
                        s.target = None;
                    }
                    at = (s.frame == Frame::Station).then_some(t.translation);
                }
                if mine && helm.asked == Some(ship) {
                    helm.asked = None;
                    helm.ship = Some(entity);
                    helm.velocity = Vec3::ZERO;
                    helm.last_sent = None;
                    if autopilot.phase != Phase::Boarding {
                        autopilot.cancel();
                    }
                    // In the hangar: out by itself, over the others, through the mouth.
                    helm.berth.clear();
                    helm.launch = match at {
                        Some(p) if rules::in_hangar(p.to_array()) => launch_path(p),
                        _ => Vec::new(),
                    };
                } else if !mine && helm.asked == Some(ship) {
                    helm.asked = None;
                    if let Some(other) = pilot {
                        helm.said = Some((
                            format!("{} {other}", t("At the helm:", "Aux commandes :")),
                            now + 3.0,
                        ));
                    }
                } else if !mine && helm.ship == Some(entity) {
                    // The server took them away (a connection that came back, say).
                    helm.ship = None;
                }
            }
            ServerMessage::Hold {
                ship,
                ore: held,
                mining,
            } => {
                if let Some(entity) = find(ship)
                    && let Ok((_, mut s, _)) = ships.get_mut(entity)
                {
                    s.hold = held;
                    if mining {
                        s.laser_until = now + LASER_SHOWN;
                    }
                }
            }
            ServerMessage::Delivered { owner, ore: total } if owner == session.name => {
                let brought = total.saturating_sub(ore.0);
                ore.0 = total;
                wallet.0.ore = total;
                helm.said = Some((
                    format!(
                        "{} +{brought}  ·  {total} {}",
                        t("Drone unloaded:", "Drone déchargé :"),
                        t("all told", "au total")
                    ),
                    now + 5.0,
                ));
            }
            ServerMessage::Account { ore: total } => {
                let brought = total.saturating_sub(ore.0);
                ore.0 = total;
                wallet.0.ore = total;
                // (Told only that some was spent.)
                if brought == 0 {
                    continue;
                }
                helm.said = Some((
                    format!(
                        "+{brought} {}  ·  {total} {}",
                        t("ore unloaded", "minerai déchargé"),
                        t("all told", "au total")
                    ),
                    now + 5.0,
                ));
            }
            _ => {}
        }
    }
    // Out of the portal, at the speed it went in, on.
    if let Some(place) = passage.emerge(now)
        && let Some(entity) = helm.ship
        && let Ok((_, mut s, mut at)) = ships.get_mut(entity)
    {
        s.frame = place.frame;
        s.target = None;
        *at = transform_of(&place);
        let speed = helm.velocity.length();
        helm.velocity = at.rotation * Vec3::NEG_Z * speed;
        helm.last_sent = None;
        cosmos.shown = cosmos.nav.system_of(place.frame);
        if matches!(autopilot.phase, Phase::Jumping | Phase::Approach) {
            autopilot.leg_done(now);
        }
    }
}

/// The way out of the hangar from where a ship is: up over the others, then out by the mouth and
/// on a little (the rules' launch path).
fn launch_path(from: Vec3) -> Vec<Vec3> {
    let mut path: Vec<Vec3> = rules::launch_path(from.to_array())
        .into_iter()
        .map(Vec3::from_array)
        .collect();
    if let Some(last) = path.last().copied() {
        path.push(last + Vec3::new(0.0, 20.0, -120.0));
    }
    path
}

/// A ship's size and the voxels tested in flight, measured again when its shape changed (not at
/// each lamp of its circuits: Special's platform has hundreds of thousands of voxels).
fn measure(
    mut ships: Query<(Entity, &VoxelBody, &mut Ship), Changed<VoxelBody>>,
    mut known: Local<std::collections::HashMap<Entity, u32>>,
) {
    for (entity, body, mut ship) in &mut ships {
        if known.insert(entity, body.shape()) == Some(body.shape()) {
            continue;
        }
        let grid = &body.grid;
        let cells: Vec<IVec3> = grid.voxels().map(|(p, _)| p).collect();
        let stride = cells.len().div_ceil(PROBES).max(1);
        ship.count = cells.len();
        let crates = mmo_protocol::logic::Kind::Crate.paint();
        ship.room = balance::room(grid.voxels().filter(|(_, v)| *v == crates).count());
        ship.extent = cells
            .iter()
            .map(|c| grid.center(*c).length() + grid.scale)
            .fold(0.0, f32::max);
        ship.probes = cells
            .iter()
            .step_by(stride)
            .map(|c| grid.center(*c))
            .collect();
        let stride = cells.len().div_ceil(COARSE_PROBES).max(1);
        ship.coarse = cells
            .iter()
            .step_by(stride)
            .map(|c| grid.center(*c))
            .collect();
    }
}

/// Whether a ship, put there, would have a voxel inside one of the station's.
fn collides(at: &Transform, probes: &[Vec3], station: &Grid) -> bool {
    probes
        .iter()
        .any(|p| station.at_point(at.transform_point(*p)) != crate::voxel::AIR)
}

/// E (or F) on foot near a core: the controls asked for. F at the controls: they are left, the player
/// standing on the ship, if it is over the deck.
#[allow(clippy::too_many_arguments)]
fn take_or_leave(
    keys: Res<ButtonInput<KeyCode>>,
    time: Res<Time>,
    connection: Option<Res<Connection>>,
    session: Res<Session>,
    (deck, activator): (Res<Deck>, Res<crate::logic::Aimed>),
    mut helm: ResMut<Helm>,
    mut rig: ResMut<crate::player::CameraRig>,
    compas: Option<Res<crate::compas::Compas>>,
    (mut autopilot, mut suit): (ResMut<Autopilot>, ResMut<crate::suit::Suit>),
    cosmos: Res<Cosmos>,
    mut players: Query<(&mut Player, &mut Transform, &mut Visibility, &mut Footing)>,
    ships: Boarded,
    insides: Query<&VoxelBody, (With<Insides>, Without<Ship>)>,
) {
    let now = time.elapsed_secs_f64();
    // (E rolls the ship in flight: it only takes the controls, F takes and leaves them.)
    // Landed, E leaves them too; the autopilot does, once there.
    let landed = helm
        .ship
        .and_then(|e| ships.get(e).ok())
        .is_some_and(|(_, s, ..)| matches!(s.frame, Frame::Ground { .. }) && s.warp.is_none());
    // (In the hangar too, when the autopilot brought one to someone aboard: `join.rs`.)
    let berthed = helm
        .ship
        .and_then(|e| ships.get(e).ok())
        .is_some_and(|(_, s, at, _)| {
            s.frame == Frame::Station && rules::in_hangar(at.translation.to_array())
        });
    let pressed = keys.just_pressed(KeyCode::KeyF)
        || ((helm.ship.is_none() && !activator.0 || landed) && keys.just_pressed(KeyCode::KeyE))
        || ((landed || berthed) && autopilot.phase == Phase::StepOut);
    // (Out in their suit, they get back aboard by its thrusters: `suit.rs`.)
    if !pressed || compas.is_some_and(|c| c.active) || suit.on || helm.wrecked.is_some() {
        return;
    }
    let (Ok((mut player, mut body, mut seen, mut footing)), Ok(insides)) =
        (players.single_mut(), insides.single())
    else {
        return;
    };
    let send = |message| {
        if let Some(connection) = &connection {
            connection.send(message);
        }
    };
    if let Some(entity) = helm.ship {
        let Ok((_, ship, at, _)) = ships.get(entity) else {
            helm.ship = None;
            return;
        };
        if !helm.launch.is_empty() {
            return;
        }
        if landed && let Frame::Ground { body: world, .. } = ship.frame {
            let Some((_, _, terrain)) = cosmos.nav.body(world) else {
                return;
            };
            send(ClientMessage::Pilot { ship: None });
            helm.ship = None;
            body.translation = beside_landed(&Site::new(terrain, ship.frame), at, &ships);
            *footing = Footing::new(ship.frame);
            player.velocity = Vec3::ZERO;
            player.grounded = true;
            // Facing the open ground, the ship beside.
            let forward = at.rotation * Vec3::NEG_Z;
            player.heading = (-forward.x).atan2(-forward.z);
            rig.yaw = player.heading;
            rig.pitch = -0.12;
            *seen = Visibility::Inherited;
            autopilot.landed(now);
            return;
        }
        if ship.warp.is_some() {
            helm.said = Some((
                t(
                    "One does not step out in ultra-boost: X stops it",
                    "On ne sort pas en ultra-boost : X pour s'arrêter",
                )
                .into(),
                now + 3.0,
            ));
            return;
        }
        if !ship.frame.has_deck() {
            suit.leave(&mut helm, now);
            return;
        }
        // On the ship's top, straight over its core: the first place the body fits.
        let aboard = ship.frame == Frame::Station;
        let others = ships_in(ship.frame, &ships);
        let core = at.translation;
        let out = (0..400)
            .map(|k| core + Vec3::Y * (k as f32 * 0.25 - 0.5))
            .find(|p| {
                if aboard {
                    !blocked(*p, &insides.grid, &others)
                } else {
                    !in_ships(*p, &others)
                }
            });
        // (Higher over the deck than any roof of it, one is out in space.)
        let over = |p: &Vec3| {
            p.y > -2.0
                && if aboard {
                    p.y < rules::HANGAR_HEIGHT + 5.0 && deck.on_deck(p.x, p.z, 0.35)
                } else {
                    mmo_protocol::platform::is_over(p.to_array())
                }
        };
        match out.filter(over) {
            Some(p) => {
                send(ClientMessage::ShipMoved {
                    ship: ship.id,
                    place: place_in(at, ship.frame),
                });
                *footing = Footing::new(ship.frame);
                if autopilot.phase == Phase::StepOut {
                    autopilot.cancel();
                }
                send(ClientMessage::Pilot { ship: None });
                helm.ship = None;
                body.translation = p;
                player.velocity = Vec3::ZERO;
                player.grounded = false;
                let forward = at.rotation * Vec3::NEG_Z;
                player.heading = (-forward.x).atan2(-forward.z);
                rig.yaw = player.heading;
                rig.pitch = -0.25;
                *seen = Visibility::Inherited;
            }
            None => suit.leave(&mut helm, now),
        }
        return;
    }
    let near = in_reach(
        ships
            .iter()
            .filter(|(_, s, ..)| s.frame == footing.frame && s.warp.is_none())
            .map(|(_, s, t, _)| (s, t.translation)),
        body.translation,
        &session.name,
    );
    if let Some(ship) = near {
        helm.asked = Some(ship.id);
        send(ClientMessage::Pilot {
            ship: Some(ship.id),
        });
    }
}

type Boarded<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static Ship,
        &'static Transform,
        &'static VoxelBody,
    ),
    Without<Player>,
>;

/// The ships standing in a frame, their voxels and where they are.
fn ships_in<'a>(frame: Frame, ships: &'a Boarded) -> Vec<(&'a Grid, &'a Transform)> {
    ships
        .iter()
        .filter(|(_, s, ..)| s.frame == frame && s.warp.is_none())
        .map(|(_, _, t, b)| (&b.grid, t))
        .collect()
}

/// Where one steps out of a ship landed: on the ground beside it, where the body fits.
fn beside_landed(site: &Site, ship: &Transform, ships: &Boarded) -> Vec3 {
    let standing = ships_in(site.frame, ships);
    let reach = rules::boarding_spot([0.0; 3])[0];
    let spots: Vec<Vec3> = (0..12)
        .map(|k| {
            // To its right first, then round it.
            let turn = if k % 2 == 0 { k / 2 } else { 11 - k / 2 };
            let way = Quat::from_rotation_y(turn as f32 / 12.0 * std::f32::consts::TAU);
            let spot = ship.translation + ship.rotation * (way * Vec3::X) * reach;
            let half = Vec2::splat(0.35);
            spot.with_y(ground_under(site, spot.xz() - half, spot.xz() + half))
        })
        .collect();
    spots
        .iter()
        .copied()
        .find(|p| {
            !in_ships(*p, &standing) && (p.y + rules::PAD_HEIGHT - ship.translation.y).abs() < 2.0
        })
        .unwrap_or(spots[0])
}

/// What a ship flies among, in the frame it is in: spheres (the asteroid, planets, moons, the
/// belts' rocks) and a portal's rings (their radius and their tube's).
#[derive(Default)]
pub struct Obstacles {
    pub spheres: Vec<(Vec3, f32)>,
    /// The portal's: where, turned how (in its xy plane).
    rings: Vec<(Transform, f32, f32)>,
}

/// The box the station's deck and its rooms fill, in its frame.
pub const INSIDES: (Vec3, Vec3) = (
    Vec3::new(-125.0, -12.0, -225.0),
    Vec3::new(140.0, 45.0, 95.0),
);

/// How low a ship flies over the ground of an asteroid or a comet, metres.
const LOW: f64 = 14.0;

/// The obstacles of a frame at `now`, for a ship that is `here`.
pub fn obstacles(cosmos: &Cosmos, frame: Frame, now: f64, here: Vec3) -> Obstacles {
    let mut spheres = Vec::new();
    let mut rings = Vec::new();
    match frame {
        Frame::Station => spheres.push((
            Vec3::from_array(ASTEROID_CENTER),
            ASTEROID_RADIUS * (1.0 + ASTEROID_RELIEF),
        )),
        // Landed, it stays where it is.
        Frame::Ground { .. } => {}
        Frame::Beacon(_) | Frame::Open { .. } => {
            let (origin, turn) = cosmos.nav.frame_at(frame, now);
            let back = dquat(turn).inverse();
            let local =
                |at: [f64; 3]| back * (DVec3::from_array(at) - DVec3::from_array(origin)).as_vec3();
            let system = cosmos.system();
            if let Frame::Beacon(id) = frame
                && let Some(beacon) = cosmos.nav.beacon(id)
            {
                match beacon.anchor {
                    Anchor::Belt(belt) => spheres.extend(crate::system::belt_rocks(belt)),
                    Anchor::Portal(_) => {
                        rings.push((Transform::IDENTITY, nav::PORTAL_RADIUS, nav::PORTAL_TUBE));
                    }
                    Anchor::Sight(i) => spheres.extend(crate::sights::solid(i)),
                    _ => {}
                }
            }
            spheres.push((local([0.0; 3]), system.star.radius as f32 * 1.05));
            for (i, planet) in system.planets.iter().enumerate() {
                let at = system.planet_state(i, now).position;
                // Over its highest ground, in its upper air: lower, only landing ships go.
                let ground = mmo_protocol::terrain::Terrain::of(planet);
                // Near an asteroid or a comet, over the ground that is there.
                let low = (ground.small)
                    .then(|| crate::dig::bore::over(cosmos, frame, here, now, 400.0))
                    .flatten()
                    .filter(|o| o.planet == i)
                    .map(|o| ground.top(o.dir) + LOW);
                let over = low.unwrap_or(ground.floor());
                spheres.push((local(at), (planet.radius + over) as f32));
            }
            spheres.extend(crate::market::solid(&cosmos.nav, frame));
            let here = match frame {
                Frame::Beacon(id) => cosmos.nav.beacon(id).map(|b| b.anchor),
                _ => None,
            };
            for (i, moon) in cosmos.nav.moons(cosmos.shown).iter().enumerate() {
                // (Of the crumbs, only the one whose beacon this is.)
                if moon.round() || here == Some(Anchor::Moon(i)) {
                    let at = cosmos.nav.moon_position(cosmos.shown, i, now);
                    let clear = moon.radius * 1.15 + 300.0;
                    spheres.push((local(at), clear as f32));
                }
            }
        }
    }
    Obstacles { spheres, rings }
}

/// A ship's middle kept out of the obstacles, `clear` metres off them, sliding along: where it
/// ends, its speed losing what went into them.
pub fn keep_out(
    obstacles: &Obstacles,
    clear: f32,
    mut position: Vec3,
    velocity: &mut Vec3,
) -> Vec3 {
    for &(center, radius) in &obstacles.spheres {
        let off = position - center;
        let room = radius + clear;
        if off.length_squared() < room * room {
            let out = off.normalize_or(Vec3::Y);
            position = center + out * room;
            *velocity -= out * velocity.dot(out).min(0.0);
        }
    }
    for (gate, radius, tube) in &obstacles.rings {
        // The nearest point of the ring's middle circle (in its own xy plane).
        let local = gate.rotation.inverse() * (position - gate.translation);
        let on = local.xy().normalize_or(Vec2::X) * *radius;
        let near = gate.translation + gate.rotation * on.extend(0.0);
        let off = position - near;
        let room = tube + clear;
        if off.length_squared() < room * room {
            let out = off.normalize_or(Vec3::Z);
            position = near + out * room;
            *velocity -= out * velocity.dot(out).min(0.0);
        }
    }
    position
}

/// A ship's voxels against another body's: a grid, and how to go from the ship's frame to it.
struct Against<'a> {
    grid: &'a Grid,
    into: bevy::math::Affine3A,
}

fn collides_with(at: &Transform, probes: &[Vec3], against: &Against) -> bool {
    probes.iter().any(|p| {
        let there = against.into.transform_point3(at.transform_point(*p));
        against.grid.at_point(there) != crate::voxel::AIR
    })
}

type OtherShip<'a> = (
    Entity,
    &'a Ship,
    &'a Transform,
    &'a VoxelBody,
    Option<&'a ChildOf>,
);

/// At the controls: the ship pushed and turned (or flown by the autopilot), stopped by what it
/// meets, its place told to the server.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn fly(
    time: Res<Time>,
    session: Res<Session>,
    keys: Res<ButtonInput<KeyCode>>,
    buttons: Res<ButtonInput<MouseButton>>,
    motion: Res<AccumulatedMouseMotion>,
    input: Res<HelmInput>,
    cosmos: Res<Cosmos>,
    (mouse, thumbs, bore): (
        Res<crate::player::Mouse>,
        Res<crate::touch::Thumbs>,
        Res<crate::dig::bore::Bore>,
    ),
    connection: Option<Res<Connection>>,
    mut helm: ResMut<Helm>,
    mut autopilot: ResMut<Autopilot>,
    mut passage: ResMut<Passage>,
    mut ships: Query<(&Ship, &mut Transform, Option<&ChildOf>, &VoxelBody), With<Helmed>>,
    others: Query<OtherShip, Without<Helmed>>,
    (insides, solids, stations, fired, graphics): (
        Query<&VoxelBody, With<Insides>>,
        Query<(&Solid, &GlobalTransform)>,
        Query<&GlobalTransform, With<Station>>,
        Res<crate::laser::Fired>,
        Res<crate::graphics::Graphics>,
    ),
    mut players: Query<(&mut Visibility, &mut Footing), With<Player>>,
) {
    // The body is in the seat: out of sight; back when the controls are left, however.
    if let Ok((mut seen, mut footing)) = players.single_mut() {
        if helm.ship.is_some() && footing.frame != Frame::Station {
            *footing = Footing::new(Frame::Station);
        }
        seen.set_if_neq(if helm.ship.is_some() {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        });
    }
    let Some(entity) = helm.ship else {
        if !autopilot.on_foot() {
            autopilot.cancel();
        }
        return;
    };
    // (Marked as the ship flown a frame after the controls are taken.)
    let (Ok((ship, mut at, parent, body)), Ok(insides)) = (ships.get_mut(entity), insides.single())
    else {
        return;
    };
    helm.weigh(entity, ship, body);
    let load = ship.hold as f32;
    autopilot.handles = Some(crate::travel::Handles {
        brakes: helm.build.stops(load),
        turns: helm.build.turns(load)[1],
    });
    let dt = time.delta_secs().min(0.05);
    let now = time.elapsed_secs_f64();
    let universe = session.universe_time(&time);
    helm.mining = false;
    helm.scooping = None;
    // Destroyed: nothing answers until it is there again.
    if helm.wrecked.is_some() {
        helm.velocity = Vec3::ZERO;
        helm.push = Vec3::ZERO;
        helm.spin = Vec3::ZERO;
        return;
    }
    let send = |message| {
        if let Some(connection) = &connection {
            connection.send(message);
        }
    };
    // X stops whatever the ship is doing.
    let stop = std::mem::take(&mut helm.stop) || keys.just_pressed(KeyCode::KeyX);
    if stop {
        autopilot.then = None;
    }
    // In ultra-boost the warp flies it, until it is there or stopped; down to a world or up from it
    // too, but nothing stops it in the air.
    if let Some(warp) = &ship.warp {
        helm.velocity = Vec3::ZERO;
        if stop && !cosmos.nav.may_stop(warp, universe) {
            helm.said = Some((
                t(
                    "Crossing the atmosphere: it cannot be stopped",
                    "Traversée de l'atmosphère : impossible d'arrêter",
                )
                .into(),
                now + 3.0,
            ));
        } else if (stop || autopilot.then.is_some())
            && warp.stop.is_none()
            && (stop || now - helm.turned > 0.5)
            && cosmos.nav.may_stop(warp, universe)
        {
            // (Going elsewhere too: it stops first.)
            helm.turned = now;
            send(ClientMessage::Stop { ship: ship.id });
        }
        return;
    }
    // Through the portal: straight on, then held while in between.
    if passage.holds(now) {
        if stop {
            autopilot.cancel();
        }
        if !passage.in_tunnel(now) {
            at.translation += helm.velocity * dt;
            if nav::in_portal(at.translation.to_array()) && passage.ask(now) {
                // Where it is first, for the server to know it in the ring.
                helm.since_report = REPORT_EVERY;
                report(&mut helm, &connection, ship.id, &at, ship.frame, dt);
                send(ClientMessage::Jump { ship: ship.id });
            }
        }
        return;
    }
    if let Some((to, stay)) = autopilot.then.take() {
        autopilot.engage(&cosmos, to, ship.frame, at.translation, now);
        if stay {
            autopilot.stay_by();
        }
    }
    if let Some(put) = helm.teleport.take() {
        if put.translation != at.translation {
            helm.velocity = Vec3::ZERO;
        }
        *at = put;
    }
    let frame = ship.frame;
    let before = std::mem::replace(&mut helm.seen_at, universe);
    let slow = crate::dig::bore::carry(&cosmos, frame, &mut at, before, universe);

    // Launching: the ship flies itself out of the hangar, its nose turning to the mouth.
    if let Some(&next) = helm.launch.first() {
        if stop && autopilot.engaged() {
            autopilot.cancel();
            helm.said = Some((crate::travel::turned_off().into(), now + 2.5));
        }
        autopilot.hold();
        let rising = helm.launch.len() == 3;
        let top = if rising { RISE } else { LAUNCH_SPEED };
        let to = next - at.translation;
        helm.gather(to.normalize_or_zero() * top, 22.0, dt);
        at.translation += helm.velocity * dt;
        // Round the corners, not stopped at them.
        if to.length() < if rising { 2.5 } else { 12.0 }
            || to.dot(helm.velocity) < 0.0 && to.length() < 30.0
        {
            helm.launch.remove(0);
        }
        // Its nose comes round as it gets under way.
        let k = (helm.velocity.length() / 5.0).min(1.0) * 1.6 * dt;
        at.rotation = at.rotation.slerp(Quat::IDENTITY, k.min(1.0));
        report(&mut helm, &connection, ship.id, &at, frame, dt);
        return;
    }

    // Coming into the hangar by itself (`join.rs`), as it left it: no push, only the way.
    if frame != Frame::Station || autopilot.engaged() {
        helm.berth.clear();
    }
    if helm.berthing() {
        if stop {
            helm.stop_berthing();
        } else {
            let pace = berth_pace(at.translation, &helm.berth)
                .min(helm.velocity.length().max(4.0) + GATHER * dt);
            let mut left = pace * dt;
            let mut way = Vec3::ZERO;
            while let Some(&(next, _)) = helm.berth.first() {
                let to = next - at.translation;
                way = to.normalize_or(way);
                if to.length() > left {
                    at.translation += way * left;
                    break;
                }
                left -= to.length();
                at.translation = next;
                helm.berth.remove(0);
            }
            helm.velocity = if helm.berth.is_empty() {
                Vec3::ZERO
            } else {
                way * pace
            };
            // Its nose along the way, level when it goes straight up or down.
            if way.xz().length() > 0.25 {
                let along = Transform::IDENTITY.looking_to(way, Vec3::Y).rotation;
                at.rotation = at.rotation.slerp(along, (2.5 * dt).min(1.0));
            }
            report(&mut helm, &connection, ship.id, &at, frame, dt);
            return;
        }
    }

    // Out of the hangar (or not in it): the trip begun on foot goes on.
    if autopilot.phase == Phase::Boarding {
        autopilot.depart(&cosmos, frame, at.translation, now);
    }
    if let Frame::Ground { body, .. } = frame {
        // Landed: it stays there until asked to climb.
        helm.velocity = Vec3::ZERO;
        if !autopilot.engaged() {
            if keys.just_pressed(KeyCode::Space) {
                autopilot.climb(body);
            }
        } else if stop {
            autopilot.cancel();
            helm.said = Some((crate::travel::turned_off().into(), now + 2.5));
        } else {
            let velocity = helm.velocity;
            autopilot.steer(
                &cosmos,
                frame,
                &at,
                velocity,
                universe,
                now,
                dt,
                &mut |message| send(message),
                ship.id,
                &|_, reach| reach,
            );
        }
        return;
    }

    let pulled = frame != Frame::Station
        && matches!(frame, Frame::Beacon(id) if cosmos.nav.beacon(id).is_some_and(|b| matches!(b.anchor, Anchor::Portal(_))))
        && at.translation.length() < nav::PORTAL_ZONE;
    let turns = Vec3::from_array(helm.build.turns(load));
    // How eagerly it follows the hand: a heavy ship comes into its turn, and out of it, slowly.
    let agile = (turns.x.min(turns.y) * 2.0).clamp(1.2, 4.5);
    if keys.just_pressed(ASSIST) && !autopilot.engaged() {
        helm.free = !helm.free;
        let said = if helm.free {
            t(
                "Flight assistance off: the ship keeps its speed",
                "Assistance de vol coupée : le vaisseau garde son élan",
            )
        } else {
            t(
                "Flight assistance on: the ship brakes by itself",
                "Assistance de vol active : le vaisseau freine seul",
            )
        };
        helm.said = Some((said.into(), now + 3.0));
    }
    let (mut wish, mut turn, mut full) = match input.0 {
        Some(sticks) => sticks,
        None => {
            let held = mouse.held;
            let mut wish = Vec3::ZERO;
            let axis = |plus: &[KeyCode], minus: &[KeyCode]| {
                keys.any_pressed(plus.iter().copied()) as i32 as f32
                    - keys.any_pressed(minus.iter().copied()) as i32 as f32
            };
            wish.z = axis(
                &[KeyCode::KeyS, KeyCode::ArrowDown],
                &[KeyCode::KeyW, KeyCode::ArrowUp],
            );
            wish.x = axis(
                &[KeyCode::KeyD, KeyCode::ArrowRight],
                &[KeyCode::KeyA, KeyCode::ArrowLeft],
            );
            if thumbs.stick != Vec2::ZERO {
                wish.x = thumbs.stick.x;
                wish.z = -thumbs.stick.y;
            }
            wish.y = axis(
                &[KeyCode::Space],
                &[KeyCode::KeyC, KeyCode::ControlLeft, KeyCode::ControlRight],
            );
            let mut turn = Vec3::ZERO;
            // (Turned as fast as the ship can, until it is where the hand asked.)
            if held && dt > 0.0 {
                let moved = motion.delta * graphics.mouse() * MOUSE;
                helm.owed = (helm.owed - Vec2::new(moved.y, moved.x)).clamp_length_max(MOST_OWED);
            }
            turn.x = helm.owed.x * agile;
            turn.y = helm.owed.y * agile;
            // A and E on AZERTY (Q and E on QWERTY).
            turn.z = axis(&[KeyCode::KeyQ], &[KeyCode::KeyE]) * ROLL;
            let full = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
            (wish, turn, full)
        }
    };

    // How far a way is clear before the ship: of the bodies, of the station and all that is
    // outside it, of the other ships.
    let spheres = obstacles(&cosmos, frame, universe, at.translation);
    let here = at.translation;
    let own = parent.map(|p| p.parent());
    let place = stations.single().ok().filter(|_| frame == Frame::Station);
    let free = |way: Vec3, reach: f32| {
        let mut clear = reach;
        for (center, radius) in &spheres.spheres {
            clear = clear.min(way::to_ball(here, way, *center, radius + ship.extent * 2.0));
        }
        for (other, s, t, _, theirs) in &others {
            if other != entity && s.warp.is_none() && theirs.map(|p| p.parent()) == own {
                let room = s.extent + ship.extent * 1.5;
                clear = clear.min(way::to_ball(here, way, t.translation, room));
            }
        }
        let Some(station) = place else {
            return clear;
        };
        // The middle and four points about it: a ship is wide.
        let (a, b) = way.any_orthonormal_pair();
        let wide = ship.extent * 1.4;
        let mut meet = |grid: &Grid, into: bevy::math::Affine3A, min: Vec3, max: Vec3| {
            let dir = into.transform_vector3(way);
            let middle = into.transform_point3(here);
            let room = Vec3::splat(wide);
            if way::through_box(middle, dir, min - room, max + room)
                .is_none_or(|(enter, _)| enter > clear)
            {
                return;
            }
            for aside in [Vec3::ZERO, a, -a, b, -b] {
                let from = into.transform_point3(here + aside * wide);
                let Some((enter, leave)) = way::through_box(from, dir, min, max) else {
                    continue;
                };
                let last = leave.min(clear);
                if enter >= last {
                    continue;
                }
                if let Some((cell, _)) = grid.raycast(from + dir * enter, dir, last - enter) {
                    clear = clear.min((grid.center(cell) - from).dot(dir).max(0.0));
                }
            }
        };
        for (solid, global) in &solids {
            let into = global.affine().inverse() * station.affine();
            meet(&solid.grid, into, solid.min, solid.max);
        }
        let (min, max) = INSIDES;
        meet(&insides.grid, bevy::math::Affine3A::IDENTITY, min, max);
        clear
    };

    // The autopilot flies instead, until it is done or the pilot takes over.
    let mut rotation = at.rotation;
    if autopilot.engaged() {
        if stop || (input.0.is_none() && wish != Vec3::ZERO) {
            autopilot.cancel();
            helm.said = Some((crate::travel::turned_off().into(), now + 2.5));
        } else if let Some((w, r, f)) = autopilot.steer(
            &cosmos,
            frame,
            &at,
            helm.velocity,
            universe,
            now,
            dt,
            &mut |message| send(message),
            ship.id,
            &free,
        ) {
            wish = w;
            turn = Vec3::ZERO;
            helm.owed = Vec2::ZERO;
            rotation = r;
            full = f;
        }
        // (A leap's begins when the server takes the ship: see `news`. Begun on asking, a refusal
        // would be a white flash for nothing.)
        if autopilot.phase == Phase::Jumping && nav::in_portal(at.translation.to_array()) && pulled
        {
            passage.begin(now);
        }
    } else if pulled && wish.z < 0.0 && nav::in_portal(at.translation.to_array()) {
        // Flown into the ring by hand.
        passage.begin(now);
    }
    // It comes into a turn, and out of it.
    let turn = turn.clamp(-turns, turns);
    let spin = helm.spin.lerp(turn, 1.0 - (-3.5 * agile * dt).exp());
    helm.spin = spin;
    if helm.owed != Vec2::ZERO {
        helm.owed -= spin.xy() * dt;
    }
    let rotation = (rotation
        * Quat::from_rotation_y(spin.y * dt)
        * Quat::from_rotation_x(spin.x * dt)
        * Quat::from_rotation_z(spin.z * dt))
    .normalize();

    // Cruising, or boosting while the boost lasts; in a portal's pull, faster still.
    let boosting = full && helm.boost.left > 0.0 && !pulled && !helm.dry;
    let top = if pulled && full {
        nav::PORTAL_SPEED
    } else if boosting {
        FULL
    } else {
        CRUISE
    };
    // (Low over an asteroid, no faster than its ground allows.)
    let top = slow.map_or(top, |slow| top.min(slow));
    let wanted = rotation * wish.clamp(Vec3::splat(-1.0), Vec3::ONE) * top;
    // Stopped by X, it slows down gently, until its pilot flies it again.
    helm.easing = (helm.easing || stop) && wish == Vec3::ZERO && helm.velocity.length() > 0.5;
    let speed = helm.velocity.length();
    if pulled {
        // (The portal draws everything alike.)
        let gathers = full || wanted.length() + 0.5 < speed;
        let rate = if gathers {
            PULLED_ACCELERATION
        } else {
            rules::CRUISE_ACCELERATION
        };
        helm.gather(wanted, rate, dt);
    } else {
        // Not assisted, only what is asked of it changes its speed; but it slows down to what it may.
        let wanted = if !helm.free || helm.easing || autopilot.engaged() {
            wanted
        } else if speed > top + 1.0 {
            helm.velocity.clamp_length_max(top)
        } else {
            adrift(rotation.inverse() * helm.velocity, wish, top, rotation)
        };
        let eased = if helm.easing {
            EASING.max(speed * 0.3)
        } else {
            f32::INFINITY
        };
        let boost = if boosting { balance::BOOST_HELP } else { 1.0 };
        helm.thrust(wanted, rotation, load, boost, eased, dt);
    }
    let speed = helm.velocity.length();
    helm.boost.step(
        !pulled && speed > CRUISE * rules::BOOSTING_ABOVE.min(1.05),
        dt,
    );
    // Drawn or driven by the lasers that meet it.
    let lasers = fired.on(entity);
    helm.dragged = Vec3::from_array(mmo_protocol::laser::eased(
        helm.dragged.to_array(),
        lasers.unwrap_or_default().to_array(),
        dt,
    ));
    if lasers.is_some() && helm.said.as_ref().is_none_or(|(_, until)| *until < now) {
        let said = t("Held by a laser", "Pris dans un laser");
        helm.said = Some((said.into(), now + 1.0));
    }
    let mut position = at.translation + (helm.velocity + helm.dragged) * dt;
    let limit = MAX_SHIP_DISTANCE * 0.99;
    if position.length() > limit {
        position = position.normalize() * limit;
        helm.velocity = Vec3::ZERO;
    }
    // Kept off the asteroid, the planets, the moons, the rocks and the rings, sliding along.
    let obstacles = obstacles(&cosmos, frame, universe, position);
    let mut velocity = helm.velocity;
    position = keep_out(&obstacles, ship.extent, position, &mut velocity);
    helm.velocity = velocity;

    // The laser, held on the asteroid within range; the hold, unloaded in the hangar.
    let held = (mouse.held && buttons.pressed(MouseButton::Left) && !helm.armed) || helm.fire;
    let home = frame == Frame::Station;
    let rock = may_mine(frame, position);
    helm.gas = mmo_protocol::gas::banks(&cosmos.nav, frame)
        .filter(|_| !rock)
        .and_then(|banks| banks.taken(position.to_array()));
    if held && (rock || helm.gas.is_some()) && ship.hold < ship.room {
        helm.mining = rock;
        helm.scooping = helm.gas;
        helm.since_mine += dt;
        if helm.since_mine >= rules::MINING_TICK {
            helm.since_mine = 0.0;
            send(ClientMessage::Mine { ship: ship.id });
        }
    } else if held && bore.near {
        // (The ground of an asteroid or a comet: `dig/bore.rs`.)
        helm.mining = true;
    } else {
        helm.since_mine = rules::MINING_TICK;
    }
    if home && ship.hold > 0 && rules::in_hangar(position.to_array()) && now > helm.unload_after {
        helm.unload_after = now + 2.0;
        send(ClientMessage::Unload { ship: ship.id });
    }

    // Stopped by the station's voxels and the giant station's, and by the other ships in the same
    // frame; a ship already in them (something was built through it) flies out freely.
    let here = *at;
    let parent = parent.map(|p| p.parent());
    let mut against: Vec<Against> = Vec::new();
    for (other, s, t, body, theirs) in &others {
        if other == entity
            || s.warp.is_some()
            || theirs.map(|p| p.parent()) != parent
            || t.translation.distance(position) > s.extent + ship.extent + 4.0
        {
            continue;
        }
        let into = Transform::from_translation(t.translation)
            .with_rotation(t.rotation)
            .compute_affine()
            .inverse();
        against.push(Against {
            grid: &body.grid,
            into,
        });
    }
    if home && let Ok(station) = stations.single() {
        for (solid, global) in &solids {
            let into = global.affine().inverse() * station.affine();
            let inside = into.transform_point3(position);
            let reach = Vec3::splat(ship.extent + solid.grid.scale);
            if inside.cmpge(solid.min - reach).all() && inside.cmple(solid.max + reach).all() {
                against.push(Against {
                    grid: &solid.grid,
                    into,
                });
            }
        }
    }
    let grid = if home { Some(&insides.grid) } else { None };
    let probes = &ship.probes;
    let coarse = &ship.coarse;
    let hit = |t: &Transform| {
        grid.is_some_and(|g| collides(t, probes, g))
            || against.iter().any(|a| collides_with(t, coarse, a))
    };
    let try_at = |translation: Vec3, rotation: Quat| Transform {
        translation,
        rotation,
        scale: Vec3::ONE,
    };
    let (translation, rotation) = if hit(&here) || !hit(&try_at(position, rotation)) {
        (position, rotation)
    } else if !hit(&try_at(position, here.rotation)) {
        (position, here.rotation)
    } else {
        // Along whichever axes are free, so it slides on what it touches.
        let mut slid = here.translation;
        for axis in 0..3 {
            let mut moved = slid;
            moved[axis] = position[axis];
            if hit(&try_at(moved, here.rotation)) {
                helm.velocity[axis] = 0.0;
                helm.dragged[axis] = 0.0;
            } else {
                slid = moved;
            }
        }
        let turned = if hit(&try_at(slid, rotation)) {
            here.rotation
        } else {
            rotation
        };
        (slid, turned)
    };
    at.translation = translation;
    at.rotation = rotation;
    report(&mut helm, &connection, ship.id, &at, frame, dt);
}

/// The speed wanted of a ship that keeps its own (in its axes) where nothing is asked of it.
fn adrift(speed: Vec3, wish: Vec3, top: f32, turned: Quat) -> Vec3 {
    let mut wanted = speed;
    for i in 0..3 {
        if wish[i].abs() > 0.05 {
            wanted[i] = wish[i].clamp(-1.0, 1.0) * top;
        }
    }
    turned * wanted.clamp_length_max(top)
}

/// Where the ship is, told to the server a few times a second while it moves.
pub fn report(
    helm: &mut Helm,
    connection: &Option<Res<Connection>>,
    ship: u64,
    at: &Transform,
    frame: Frame,
    dt: f32,
) {
    helm.since_report += dt;
    if helm.since_report < REPORT_EVERY {
        return;
    }
    helm.since_report = 0.0;
    let place = place_in(at, frame);
    if helm.last_sent == Some(place) {
        return;
    }
    helm.last_sent = Some(place);
    if let Some(connection) = connection {
        connection.send(ClientMessage::ShipMoved { ship, place });
    }
}

/// The ship the player flies.
#[derive(Component)]
pub struct Helmed;

/// Ships in ultra-boost, placed where their warp puts them (the pilot's at the floating origin);
/// at its end, at their arrival in the beacon's frame.
fn warp_along(
    mut commands: Commands,
    time: Res<Time>,
    session: Res<Session>,
    cosmos: Res<Cosmos>,
    mut helm: ResMut<Helm>,
    mut autopilot: ResMut<Autopilot>,
    mut ships: Query<(
        Entity,
        &mut Ship,
        &mut Transform,
        &GlobalTransform,
        Option<&mut WorldPos>,
    )>,
) {
    let k = 1.0 - (-NOSE_LAG * time.delta_secs()).exp();
    let universe = session.universe_time(&time);
    let now = time.elapsed_secs_f64();
    for (entity, mut ship, mut at, seen, position) in &mut ships {
        let Some(warp) = ship.warp else {
            ship.nose = None;
            continue;
        };
        let Some(arrival) = cosmos.nav.arrival_place(&warp, ship.id) else {
            ship.warp = None;
            continue;
        };
        // (Stopping, it is there when the server says where that is.)
        if warp.stop.is_none() && universe >= warp.end() {
            ship.warp = None;
            ship.frame = arrival.frame;
            ship.target = None;
            *at = transform_of(&arrival);
            let boosted = warp.way == nav::Way::Boost;
            // (Before Special's platform, it faces it; on the ground, it is as it stands there.)
            if !matches!(warp.way, nav::Way::Land { .. })
                && let Some(nose) = ship.nose.take()
                && arrival.frame != Frame::platform()
            {
                // Turned as it came.
                let (_, frame) = cosmos.nav.frame_at(arrival.frame, universe);
                at.rotation = (dquat(frame).inverse() * nose).normalize();
            }
            commands.entity(entity).remove::<WorldPos>();
            if helm.ship == Some(entity) {
                // Out of ultra-boost it still runs on a little.
                let left = if boosted { CRUISE * 0.7 } else { 0.0 };
                helm.velocity = at.rotation * Vec3::NEG_Z * left;
                helm.push = Vec3::ZERO;
                helm.spin = Vec3::ZERO;
                helm.last_sent = None;
                if autopilot.phase == Phase::Warping {
                    autopilot.leg_done(now);
                }
            }
            continue;
        }
        let (there, turn) = cosmos.nav.warp_pose(&warp, universe);
        match position {
            Some(mut p) => p.0 = dvec(there),
            None => {
                commands.entity(entity).insert(WorldPos(dvec(there)));
            }
        }
        // From how it was turned before, round to its way.
        let nose = ship.nose.unwrap_or_else(|| seen.rotation());
        let nose = nose.slerp(dquat(turn), k).normalize();
        ship.nose = Some(nose);
        at.rotation = nose;
    }
}

/// Every ship hangs from its frame's entity: the station's, or its beacon's when that beacon is in
/// the system drawn, or a point of open space's, there as long as a ship is; a ship elsewhere is out of sight. The view's floating origin follows the
/// ship flown.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn place_in_frames(
    mut commands: Commands,
    time: Res<Time>,
    session: Res<Session>,
    cosmos: Res<Cosmos>,
    mut frames: ResMut<Frames>,
    helm: Res<Helm>,
    mut focus: ResMut<Focus>,
    stations: Query<Entity, With<Station>>,
    beacons: Query<(), With<ShipFrame>>,
    mut ships: Query<(
        Entity,
        &mut Ship,
        &mut Transform,
        Option<&ChildOf>,
        &mut Visibility,
        Has<Helmed>,
    )>,
    mut people: Query<(Entity, &mut Footing, Option<&ChildOf>, Has<Player>)>,
) {
    let Ok(station) = stations.single() else {
        return;
    };
    let mut used: Vec<Frame> = Vec::new();
    // The entity of a frame out in space or on the ground, made when there is none yet. (Once the
    // system drawn is the one shown: the frames of the last one go with it.)
    let mut frame_of = |commands: &mut Commands, frames: &mut Frames, frame: Frame| {
        if cosmos.nav.system_of(frame) != cosmos.shown || frames.drawn != Some(cosmos.shown) {
            return None;
        }
        used.push(frame);
        let entity = *frames.open.entry(frame).or_insert_with(|| {
            let universe = session.universe_time(&time);
            let (at, turn) = cosmos.nav.frame_at(frame, universe);
            commands
                .spawn((
                    InGame,
                    SystemThing,
                    ShipFrame,
                    Rails::Frame(frame),
                    WorldPos(dvec(at)),
                    Transform::from_rotation(dquat(turn)),
                    Visibility::default(),
                ))
                .id()
        });
        Some(entity)
    };
    // The ground one is on: the bases of that world are seen from its frame.
    let ground = match helm.ship {
        Some(flown) => ships.get(flown).ok().map(|s| s.1.frame),
        None => people
            .iter()
            .find(|(.., player)| *player)
            .map(|(_, f, ..)| f.frame),
    };
    let site = ground.and_then(|frame| match frame {
        Frame::Ground { body, .. } => Some(Site::new(cosmos.nav.body(body)?.2, frame)),
        _ => None,
    });
    for (entity, mut ship, mut at, parent, mut seen, helmed) in &mut ships {
        if let Some(own) = ship.base {
            let (frame, place) = base_seen(site.as_ref(), own, ship.foot);
            if ship.frame != frame {
                ship.frame = frame;
                *at = place;
            }
        }
        let ship = &*ship;
        let mine = helm.ship == Some(entity);
        if mine != helmed {
            if mine {
                commands.entity(entity).insert(Helmed);
            } else {
                commands.entity(entity).remove::<Helmed>();
            }
        }
        if ship.warp.is_some() {
            let here = cosmos
                .nav
                .system_of(ship.warp.map_or(Frame::Station, |w| w.from));
            seen.set_if_neq(if here == cosmos.shown {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            });
            if mine {
                focus.0 = Some(entity);
            }
            continue;
        }
        let wanted = match ship.frame {
            Frame::Station if cosmos.shown == nav::SOL => Some(station),
            Frame::Station => None,
            Frame::Beacon(id) => frames
                .beacons
                .get(&id)
                .copied()
                .filter(|e| beacons.contains(*e)),
            Frame::Open { .. } | Frame::Ground { .. } => {
                frame_of(&mut commands, &mut frames, ship.frame)
            }
        };
        seen.set_if_neq(if wanted.is_some() && !ship.wrecked {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
        let wanted = wanted.unwrap_or(station);
        if parent.map(|p| p.parent()) != Some(wanted) {
            commands.entity(entity).insert(ChildOf(wanted));
        }
        if mine {
            focus.0 = Some(wanted);
        }
    }
    // People too: aboard the station, or on the ground where their ship landed.
    for (entity, mut footing, parent, player) in &mut people {
        let wanted = match footing.frame {
            Frame::Station => (cosmos.shown == nav::SOL).then_some(station),
            // (Special's platform: where its beacon's ships are.)
            Frame::Beacon(id) => frames
                .beacons
                .get(&id)
                .copied()
                .filter(|e| beacons.contains(*e)),
            frame => frame_of(&mut commands, &mut frames, frame),
        };
        if footing.there != wanted.is_some() {
            footing.there = wanted.is_some();
        }
        let wanted = wanted.unwrap_or(station);
        if parent.map(|p| p.parent()) != Some(wanted) {
            commands.entity(entity).insert(ChildOf(wanted));
        }
        if player && helm.ship.is_none() {
            focus.0 = Some(wanted);
        }
    }
    frames.open.retain(|frame, entity| {
        let kept = used.contains(frame);
        if !kept {
            commands.entity(*entity).despawn();
        }
        kept
    });
}

/// Ships flown by others, gliding to where their pilots say they are.
fn glide(time: Res<Time>, helm: Res<Helm>, mut ships: Query<(Entity, &Ship, &mut Transform)>) {
    let k = (GLIDE * time.delta_secs()).min(1.0);
    for (entity, ship, mut at) in &mut ships {
        if helm.ship == Some(entity) || ship.warp.is_some() {
            continue;
        }
        if let Some(target) = ship.target {
            at.translation = at.translation.lerp(target.translation, k);
            at.rotation = at.rotation.slerp(target.rotation, k);
        }
    }
}

type Beam = (&'static mut Transform, &'static mut Visibility);

/// Every ship's laser: on the asteroid while its pilot fires it, from its nose to the rock.
fn lasers(
    time: Res<Time>,
    helm: Res<Helm>,
    bore: Res<crate::dig::bore::Bore>,
    ships: Query<(Entity, &Ship, &Transform, &Children)>,
    mut beams: Query<Beam, (With<Laser>, Without<Ship>)>,
) {
    let now = time.elapsed_secs_f64();
    for (entity, ship, at, children) in &ships {
        let (rock, radius) = rock_in(ship.frame).unwrap_or_default();
        let on = if helm.ship == Some(entity) {
            helm.mining
        } else {
            ship.laser_until > now
        };
        for child in children.iter() {
            let Ok((mut beam, mut seen)) = beams.get_mut(child) else {
                continue;
            };
            seen.set_if_neq(if on {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            });
            if !on {
                continue;
            }
            // In the ship's frame: from its nose toward the rock's middle, ending at its ground.
            let nose = Vec3::new(0.0, -0.2, -5.0);
            let start = at.transform_point(nose);
            let to = rock - start;
            let (local, length) = match bore.beam.filter(|_| helm.ship == Some(entity)) {
                // (On the ground it digs, straight before it.)
                Some(met) => (Vec3::NEG_Z, met.distance(nose).max(1.0)),
                None => (
                    at.rotation.inverse() * to.normalize_or(Vec3::NEG_Z),
                    (to.length() - radius * 0.9).max(1.0),
                ),
            };
            let flicker = 1.0 + 0.25 * ((now * 37.0).sin() as f32);
            *beam = Transform::from_translation(nose)
                .looking_to(local, Vec3::Y)
                .with_scale(Vec3::new(flicker, flicker, length));
        }
    }
}

/// The view from behind and above the ship flown, farther for a bigger ship: in the station's
/// frame.
pub fn pilot_view(at: &Transform, extent: f32) -> Transform {
    let r = extent.max(1.0);
    let local = Vec3::new(0.0, 0.8 + r * 0.55, 3.0 + r * 2.2);
    Transform::from_translation(at.translation + at.rotation * local)
        .with_rotation(at.rotation * Quat::from_rotation_x(-0.12))
}

/// The rock there is to mine in a frame: its middle, its radius.
pub fn rock_in(frame: Frame) -> Option<(Vec3, f32)> {
    if frame == Frame::Station {
        let radius = ASTEROID_RADIUS * (1.0 + ASTEROID_RELIEF);
        return Some((Vec3::from_array(ASTEROID_CENTER), radius));
    }
    let Some(sight) = crate::sights::sight_of(frame) else {
        return crate::market::rock_of(frame);
    };
    Some((Vec3::ZERO, mmo_protocol::sights::SIGHTS[sight].ore?))
}

/// Whether a ship there can mine.
pub fn may_mine(frame: Frame, at: Vec3) -> bool {
    rock_in(frame).is_some_and(|(rock, radius)| at.distance(rock) <= radius + rules::MINING_RANGE)
}

/// Within the reach of a ship's voxels to place them: the bounds a ship may grow to.
pub fn within_reach(cell: IVec3) -> bool {
    cell.abs().max_element() <= MAX_SHIP_REACH
}

/// Of the ships in the frame one stands in (the station's, or a world's ground), the one whose
/// controls one could take, or would see taken: the nearest within reach that is not someone
/// else's own, nor a base.
pub fn in_reach<'a>(
    ships: impl Iterator<Item = (&'a Ship, Vec3)>,
    from: Vec3,
    name: &str,
) -> Option<&'a Ship> {
    ships
        .filter(|(s, _)| s.warp.is_none() && s.base.is_none())
        .filter(|(s, _)| !s.starter || s.owner == name)
        .map(|(s, at)| (s, at.distance(from)))
        .filter(|(_, d)| *d < REACH)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(s, _)| s)
}

/// Where a base is drawn: in the frame of who looks, on the same world, or in its own.
fn base_seen(site: Option<&Site>, own: Frame, foot: f32) -> (Frame, Transform) {
    let foot = Vec3::Y * foot;
    let seen = site.and_then(|s| Some((s.frame, s.seen_from_here(own)?)));
    match seen {
        Some((frame, (origin, turn))) => {
            let turn = Quat::from_array(turn).normalize();
            let at = Vec3::from_array(origin) + turn * foot;
            (frame, Transform::from_translation(at).with_rotation(turn))
        }
        None => (own, Transform::from_translation(foot)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ship_comes_into_the_hangar_by_the_mouth_and_slows_down() {
        let from = Vec3::new(95.0, 170.0, -1_588.0);
        let mut way = Vec::new();
        while let Some(next) =
            mmo_protocol::drive::to_hangar(way.last().copied().unwrap_or(from).to_array())
        {
            way.push(Vec3::from(next));
        }
        let path = berth_path(from, &way);
        assert_eq!(path.last(), Some(&(way[way.len() - 1], 0.0)));
        let (mut last, mut k) = (from, 0);
        for &(point, _) in &path {
            let steps = (last.distance(point) / 2.0).ceil() as usize;
            for step in 1..=steps {
                let at = last.lerp(point, step as f32 / steps as f32);
                // In by the mouth, clear of the floor, the ceiling and its sides.
                if (at.z - rules::MOUTH_Z).abs() < 3.0 {
                    assert!((20.0..32.0).contains(&at.y), "{at:?}");
                    assert!(berth_pace(at, &path[k..]) < 40.0, "{at:?}");
                }
            }
            last = point;
            k += 1;
        }
        assert!(rules::in_hangar(last.to_array()));
        assert!(berth_pace(last, &path[path.len() - 1..]) <= 1.0);
    }

    #[test]
    fn a_base_begun_in_a_hole_is_seen_down_there_from_any_frame() {
        let nav = nav::Nav::new();
        let own = Frame::Ground {
            body: 5,
            face: 2,
            cell: [6_108_526, 1_716_433],
        };
        let terrain = nav.body(5).unwrap().2;
        let there = Site::new(terrain, own);
        for foot in [mmo_protocol::BASE_FOOT, -43.0] {
            // From elsewhere on that world, where the server has it.
            let here = Site::new(terrain, there.frame_under(9.0, -14.0));
            assert_ne!(here.frame, own);
            let (frame, at) = base_seen(Some(&here), own, foot);
            assert_eq!(frame, here.frame);
            let (wanted, _) = here.point_of(own, [0.0, foot, 0.0]).unwrap();
            assert!(at.translation.distance(Vec3::from_array(wanted)) < 0.01);
            // And in its own frame, from anywhere else.
            let (frame, at) = base_seen(None, own, foot);
            assert_eq!((frame, at.translation), (own, Vec3::Y * foot));
        }
    }

    #[test]
    fn a_place_goes_and_comes_back() {
        let at = Transform::from_xyz(6.0, 0.125, -150.0)
            .with_rotation(Quat::from_rotation_y(std::f32::consts::FRAC_PI_2));
        let back = transform_of(&place_of(&at));
        assert!(back.translation.distance(at.translation) < 1e-6);
        assert!(back.rotation.angle_between(at.rotation) < 1e-4);
        assert!(place_of(&at).is_sane());
    }

    #[test]
    fn a_ship_meets_the_station_by_its_voxels() {
        let mut station = Grid::new(0.25);
        let stone = station.paint([0.5, 0.5, 0.5], Finish::Matte);
        // A floor under y = 0.
        for z in -20..20 {
            for x in -20..20 {
                station.set(IVec3::new(x, -1, z), stone);
            }
        }
        let ship = station.empty_like();
        let probes = vec![ship.center(IVec3::ZERO), ship.center(IVec3::new(0, -1, 4))];
        // Its lowest voxel resting on the floor: clear.
        let resting = Transform::from_xyz(0.125, 0.375, 0.125);
        assert!(!collides(&resting, &probes, &station));
        // A quarter of a metre lower: into the floor.
        let sunk = Transform::from_xyz(0.125, 0.125, 0.125);
        assert!(collides(&sunk, &probes, &station));
        // Tipped tail down, its tail voxel goes into the floor.
        let tipped = resting.with_rotation(Quat::from_rotation_x(0.3));
        assert!(collides(&tipped, &probes, &station));
    }

    #[test]
    fn a_ship_is_kept_out_of_rocks_and_of_the_portal_s_ring() {
        let rocks = Obstacles {
            spheres: vec![(Vec3::ZERO, 100.0)],
            rings: Vec::new(),
        };
        // Into the rock at a slant: put back on it, only what went inward lost.
        let mut velocity = Vec3::new(-50.0, 20.0, 0.0);
        let at = keep_out(&rocks, 10.0, Vec3::new(90.0, 0.0, 0.0), &mut velocity);
        assert!((at.x - 110.0).abs() < 1e-3);
        assert!(velocity.distance(Vec3::new(0.0, 20.0, 0.0)) < 1e-3);
        let portal = Obstacles {
            spheres: Vec::new(),
            rings: vec![(Transform::IDENTITY, nav::PORTAL_RADIUS, nav::PORTAL_TUBE)],
        };
        // Through its middle freely, not through its ring.
        let mut velocity = Vec3::NEG_Z * 100.0;
        assert_eq!(
            keep_out(&portal, 10.0, Vec3::ZERO, &mut velocity),
            Vec3::ZERO
        );
        let on_ring = Vec3::new(nav::PORTAL_RADIUS, 0.0, 500.0);
        let out = keep_out(&portal, 10.0, on_ring, &mut velocity);
        assert!(out.z > nav::PORTAL_TUBE && velocity.length() < 1.0);
    }

    #[test]
    fn two_ships_meet_by_their_voxels() {
        let mut other = Grid::new(0.25);
        let steel = other.paint([0.5, 0.5, 0.5], Finish::Matte);
        other.set(IVec3::ZERO, steel);
        let place = Transform::from_xyz(40.0, 5.0, -8.0);
        let against = Against {
            grid: &other,
            into: place.compute_affine().inverse(),
        };
        let probes = [other.center(IVec3::ZERO)];
        assert!(collides_with(&place, &probes, &against));
        let beside = Transform::from_xyz(40.6, 5.0, -8.0);
        assert!(!collides_with(&beside, &probes, &against));
    }

    #[test]
    fn the_view_is_behind_and_above() {
        let at = Transform::from_xyz(0.0, 10.0, 0.0);
        let view = pilot_view(&at, 4.0);
        assert!(view.translation.z > 8.0 && view.translation.y > 11.0);
        // Looking along the ship's forward, a little down.
        let look = view.rotation * Vec3::NEG_Z;
        assert!(look.z < -0.95 && look.y < 0.0);
    }
}
