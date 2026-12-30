//! The player: a person aboard Everlasting Encounter, seen through their own eyes, or from behind (V, the wheel). They walk and run on the
//! deck with ZQSD (WASD on QWERTY, the keys are read by where they sit), jump with Space, and the
//! mouse turns the view. The station's artificial gravity holds them down. Where their ship landed on
//! a world they walk too, on its blocks ([`Footing`]).
//!
//! The character is a figure of simple shapes ([`crate::avatar`]), its limbs swung as it walks,
//! runs and jumps.

use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll, MouseScrollUnit};
use bevy::prelude::*;
use bevy::window::{CursorGrabMode, CursorOptions, PrimaryWindow};
use mmo_protocol::nav::{Frame, Site};
use mmo_protocol::{ClientMessage, Place, platform};

use crate::avatar::{Gait, Limb, OwnArms, Part, Stride, Suited, Swing, spawn_arms, spawn_avatar};
use crate::graphics::{Graphics, Param};
use crate::net::Connection;
use crate::ship::{Helm, Ship, pilot_view};
use crate::sky::MainCamera;
use crate::space::Cosmos;
use crate::station::halls::{Hall, Halls};
use crate::station::{ARRIVAL, ARRIVAL_HEADING, Deck, Insides, Outside, Station};
use crate::voxel::{Grid, Solid, VoxelBody};
use crate::{InGame, Screen, Session};

const RADIUS: f32 = 0.35;
/// The body's height, for what it bumps its head on.
const HEIGHT: f32 = 1.8;
/// The highest step climbed without jumping.
const STEP: f32 = 0.55;
/// Fallen this far below the deck (through a hole someone made), the player is brought back.
const LOST: f32 = -60.0;
const WALK: f32 = 2.6;
/// Running is faster than any person runs: the station is big, and time is precious.
const RUN: f32 = 8.0;
const JUMP: f32 = 4.2;
const GRAVITY: f32 = 9.81;
/// Out of a hole, the jump key held: how fast the thrusters carry one up, metres a second, and
/// how high above the ground they still do.
const LIFT: f32 = 3.4;
const LIFT_OVER: f32 = 0.8;
pub const EYE: f32 = 1.6;
const LOOK_SENSITIVITY: f32 = 0.0025;
/// How often where the player stands is sent while they move: it is how the others see them walk.
const REPORT_EVERY: f32 = 0.1;
/// How the view follows the turns of the ship flown: the share of the way made up, a second.
const VIEW_LAG: f32 = 5.0;
/// On a world, how far one walks from where the ship landed, metres (the server takes 10 km).
const GROUND_REACH: f32 = 8_000.0;

pub struct PlayerPlugin;

impl Plugin for PlayerPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Mouse>()
            .init_resource::<Underfoot>()
            .add_systems(
                OnEnter(Screen::Playing),
                spawn_player.after(crate::station::spawn_station),
            )
            .add_systems(OnExit(Screen::Playing), release_cursor)
            .add_systems(
                Update,
                (
                    grab_cursor,
                    look.run_if(not(crate::ship::piloting)),
                    draw_back.run_if(crate::ship::piloting),
                    find_ground,
                    walk.run_if(
                        not(crate::compas::building)
                            .and_then(not(crate::ship::piloting))
                            .and_then(not(crate::suit::drifting))
                            .and_then(not(crate::town::riding))
                            .and_then(not(crate::ghost::haunting)),
                    ),
                    animate,
                    crate::avatar::animate,
                    crate::avatar::wear,
                    report.run_if(not(crate::ghost::haunting)),
                )
                    .chain()
                    .run_if(in_state(Screen::Playing).and_then(crate::loading::loaded)),
            )
            .add_systems(
                PostUpdate,
                (follow_camera, swing_arms)
                    .chain()
                    .after(crate::space::place_around_origin)
                    .before(bevy::transform::TransformSystems::Propagate)
                    .run_if(in_state(Screen::Playing)),
            )
            .add_systems(
                Update,
                own_body.after(walk).run_if(in_state(Screen::Playing)),
            );
    }
}

/// How far behind the player the view goes when it leaves their eyes, and at most, metres.
const BEHIND: f32 = 4.5;
const FARTHEST: f32 = 12.0;
const NEAREST: f32 = 1.5;
/// At a ship's controls: how near and how far the view is drawn, against its usual place.
const SHIP_NEAREST: f32 = 0.55;
const SHIP_FARTHEST: f32 = 9.0;
/// How fast the view gets where the wheel sends it, a second.
const ZOOM: f32 = 11.0;

/// The dot in the middle of the view, in first person.
#[derive(Component)]
struct Dot;

/// One's arms, before the view in first person: they swing with the steps, one forward while the
/// other goes back, wider and higher as one runs, and go up in a leap.
#[allow(clippy::type_complexity)]
#[allow(clippy::too_many_arguments)]
fn swing_arms(
    time: Res<Time>,
    rig: Option<Res<CameraRig>>,
    compas: Option<Res<crate::compas::Compas>>,
    helm: Option<Res<Helm>>,
    (ghost, kit): (Res<crate::ghost::Ghost>, Res<crate::dig::tool::Kit>),
    mut swing: Local<Swing>,
    bodies: Query<&Player>,
    cameras: Query<&Transform, (With<MainCamera>, Without<OwnArms>, Without<Limb>)>,
    mut arms: Query<(Entity, &mut Transform, &mut Visibility), (With<OwnArms>, Without<Limb>)>,
    mut joints: Query<(&Part, &Limb, &mut Transform)>,
) {
    let (Ok((root, mut at, mut seen)), Ok(camera), Ok(body)) =
        (arms.single_mut(), cameras.single(), bodies.single())
    else {
        return;
    };
    let away = compas.is_some_and(|c| c.active) || helm.is_some_and(|h| h.ship.is_some());
    let inside = rig.is_some_and(|r| r.first_person()) && !away && !ghost.on;
    seen.set_if_neq(crate::ui::shown(inside));
    if !inside {
        return;
    }
    let dt = time.delta_secs();
    let speed = body.velocity.xz().length();
    let ease = |from: f32, to: f32, rate: f32| from + (to - from) * (1.0 - (-rate * dt).exp());
    // (The same stride as the view sways with.)
    swing.phase += dt * speed / (0.7 + speed * 0.06) * std::f32::consts::PI;
    let walks = f32::from(u8::from(body.grounded)) * (speed / 2.5).min(1.0);
    swing.wide = ease(swing.wide, walks, 8.0);
    swing.run = ease(
        swing.run,
        ((speed - 3.0) / 5.0).clamp(0.0, 1.0) * walks,
        6.0,
    );
    swing.air = ease(swing.air, f32::from(u8::from(!body.grounded)), 7.0);
    swing.breath = (time.elapsed_secs() * 1.6).sin();
    *at = *camera;
    // (With a tool, the hands are on it, and go where it goes.)
    let grips = kit.grips(time.elapsed_secs());
    for (part, limb, mut joint) in &mut joints {
        if let Some(grips) = &grips {
            let (right, upper) = match limb {
                Limb::LeftArm => (false, true),
                Limb::RightArm => (true, true),
                Limb::LeftForearm => (false, false),
                Limb::RightForearm => (true, false),
                _ => continue,
            };
            if part.of(root) {
                *joint = grips[usize::from(right)].place(right, upper);
            }
            continue;
        }
        if part.of(root)
            && let Some(place) = swing.place(*limb)
        {
            *joint = place;
        }
    }
}

/// In first person, one's own body is not drawn, and a dot shows what is looked at.
#[allow(clippy::type_complexity)]
fn own_body(
    rig: Option<Res<CameraRig>>,
    compas: Option<Res<crate::compas::Compas>>,
    helm: Option<Res<Helm>>,
    pause: Res<crate::pause::Pause>,
    mut models: Query<&mut Visibility, (With<Model>, Without<Dot>)>,
    mut dots: Query<&mut Visibility, (With<Dot>, Without<Model>)>,
) {
    let away = compas.is_some_and(|c| c.active) || helm.is_some_and(|h| h.ship.is_some());
    let inside = rig.is_some_and(|r| r.first_person()) && !away;
    for mut seen in &mut models {
        seen.set_if_neq(crate::ui::shown(!inside));
    }
    for mut seen in &mut dots {
        seen.set_if_neq(crate::ui::shown(inside && !pause.open));
    }
}

#[derive(Component)]
pub struct Player {
    pub velocity: Vec3,
    pub grounded: bool,
    /// Carried up out of a hole by the thrusters on their back.
    pub lifted: bool,
    /// In a hole deeper than they can jump out of.
    pub sunk: bool,
    /// For how long they have pushed against something without getting anywhere, seconds.
    held_up: f32,
    /// Which way the body faces, radians about the station's up (0 looks along -z).
    pub heading: f32,
}

/// The view: turned about the station's up (yaw), tilted (pitch), at a distance behind the
/// player's eyes (0: from them).
#[derive(Resource)]
pub struct CameraRig {
    pub yaw: f32,
    pub pitch: f32,
    pub distance: f32,
    /// At a ship's controls, how far behind it: 1 is the usual.
    pub away: f32,
    /// How the view is turned on top of that, for who only looks on: come from another frame, its
    /// horizon is not level yet.
    pub tilt: Quat,
}

impl CameraRig {
    pub fn first_person(&self) -> bool {
        self.distance <= 0.0
    }
}

#[derive(Component)]
pub struct Model;

/// Where the player runs to by themselves (the autopilot on foot, a capture scenario), and whether
/// they jump now, over what is in the way.
#[derive(Resource, Default)]
pub struct Autopilot(pub Option<Vec3>, pub bool);

/// The frame someone stands in, the player or another: the station's, or that of the ground a ship
/// landed on (they are then its child: see `ship::place_in_frames`).
#[derive(Component, Clone, Copy, PartialEq, Debug)]
pub struct Footing {
    pub frame: Frame,
    /// Whether that frame is drawn now.
    pub there: bool,
}

impl Footing {
    pub fn new(frame: Frame) -> Self {
        Footing {
            frame,
            there: frame == Frame::Station,
        }
    }
}

/// The ground of the world the player walks on; none aboard the station.
#[derive(Resource, Default)]
pub struct Underfoot(pub Option<Site>);

fn find_ground(
    cosmos: Res<Cosmos>,
    mut underfoot: ResMut<Underfoot>,
    players: Query<&Footing, With<Player>>,
) {
    let Ok(footing) = players.single() else {
        return;
    };
    let wanted = match footing.frame {
        Frame::Ground { body, .. } => Some(body),
        _ => None,
    };
    let known = underfoot.0.as_ref().map(|s| s.frame);
    if known != wanted.map(|_| footing.frame) {
        underfoot.0 = wanted
            .and_then(|body| cosmos.nav.body(body))
            .map(|(_, _, terrain)| Site::new(terrain, footing.frame));
    }
}

/// How high a world's ground is under a footprint: the highest of the blocks under its corners.
pub fn ground_under(site: &Site, min: Vec2, max: Vec2) -> f32 {
    [
        (min.x, min.y),
        (max.x, min.y),
        (min.x, max.y),
        (max.x, max.y),
    ]
    .into_iter()
    .map(|(x, z)| site.height(x, z))
    .fold(f32::NEG_INFINITY, f32::max)
}

#[derive(Resource)]
struct ReportTimer(Timer, Place);

#[allow(clippy::too_many_arguments)]
fn spawn_player(
    mut commands: Commands,
    session: Res<Session>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    stations: Query<Entity, With<Station>>,
    graphics: Res<Graphics>,
) {
    let Ok(station) = stations.single() else {
        return;
    };
    let place = session.welcome.place.unwrap_or(Place {
        position: ARRIVAL.to_array(),
        heading: ARRIVAL_HEADING,
        frame: Frame::Station,
        drift: None,
    });
    commands.insert_resource(CameraRig {
        yaw: place.heading,
        pitch: if graphics.first_person() { 0.0 } else { -0.25 },
        distance: if graphics.first_person() { 0.0 } else { BEHIND },
        away: 1.0,
        tilt: Quat::IDENTITY,
    });
    commands.spawn((
        InGame,
        Dot,
        Visibility::Hidden,
        Pickable::IGNORE,
        Node {
            position_type: PositionType::Absolute,
            left: Val::Percent(50.0),
            top: Val::Percent(50.0),
            width: Val::Px(4.0),
            height: Val::Px(4.0),
            margin: UiRect::all(Val::Px(-2.0)),
            border_radius: BorderRadius::all(Val::Px(2.0)),
            ..default()
        },
        BackgroundColor(Color::srgba(0.93, 0.97, 1.0, 0.55)),
    ));
    commands.insert_resource(ReportTimer(
        Timer::from_seconds(REPORT_EVERY, TimerMode::Repeating),
        place,
    ));
    commands.init_resource::<Autopilot>();
    let player = commands
        .spawn((
            InGame,
            Player {
                velocity: Vec3::ZERO,
                grounded: true,
                lifted: false,
                sunk: false,
                held_up: 0.0,
                heading: place.heading,
            },
            Footing::new(place.frame),
            Transform::from_translation(Vec3::from_array(place.position)),
            Visibility::default(),
        ))
        .with_children(|body| {
            // (Left where they are seen from: the view, see `swing_arms`.)
            body.commands()
                .spawn((InGame, OwnArms, Transform::default(), Visibility::Hidden))
                .with_children(|arms| {
                    spawn_arms(
                        arms,
                        &mut meshes,
                        &mut materials,
                        crate::avatar::Style::of_name(&session.name),
                    );
                })
                .insert_recursive::<Children>(bevy::light::NotShadowCaster);
            body.spawn((
                Model,
                Gait::Idle,
                Stride::default(),
                Suited::default(),
                Transform::from_rotation(Quat::from_rotation_y(place.heading)),
                Visibility::default(),
            ))
            .with_children(|model| {
                spawn_avatar(
                    model,
                    &mut meshes,
                    &mut materials,
                    true,
                    crate::avatar::Style::of_name(&session.name),
                )
            });
        })
        .id();
    commands.entity(station).add_child(player);
}

/// Whether the game has the mouse to turn the view, as far as the player asked: a click in the
/// game gives it. Meanwhile it is let go of while Alt is held or a panel is
/// open, and taken again after.
#[derive(Resource, Default)]
pub struct Mouse {
    pub taken: bool,
    /// Held though the window is behind others (for the captures).
    pub kept: bool,
    /// It turns the view now, and its buttons are for what is in the middle of it.
    pub held: bool,
    /// Something is open over the game.
    pub open: bool,
}

#[allow(clippy::too_many_arguments)]
fn grab_cursor(
    buttons: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    interactions: Query<&Interaction>,
    journal: Option<ResMut<crate::journal::Journal>>,
    mut places: ResMut<crate::travel::NavPanel>,
    mut settings: ResMut<crate::settings::Settings>,
    context: Res<crate::context::Context>,
    mut belt: ResMut<crate::inventory::Belt>,
    lift: Res<crate::station::lift::Lift>,
    pause: Res<crate::pause::Pause>,
    (mut counter, mut talk, mut tools): (
        ResMut<crate::market::Counter>,
        ResMut<crate::givers::Talk>,
        ResMut<crate::dig::workshop::Tools>,
    ),
    mut mouse: ResMut<Mouse>,
    mut windows: Query<(&Window, &mut CursorOptions), With<PrimaryWindow>>,
) {
    let (Ok((window, mut cursor)), Some(mut journal)) = (windows.single_mut(), journal) else {
        return;
    };
    let alt = keys.any_pressed([KeyCode::AltLeft, KeyCode::AltRight]);
    let over_ui = interactions.iter().any(|i| *i != Interaction::None);
    let click = buttons.just_pressed(MouseButton::Left) && !over_ui && !alt && window.focused;
    if click {
        mouse.taken = true;
    }
    if !window.focused && !mouse.kept {
        mouse.taken = false;
    }
    // A click in the game, or Escape, also closes what is open over it.
    if click || keys.just_pressed(KeyCode::Escape) {
        if journal.open {
            journal.open = false;
        }
        if places.open {
            places.open = false;
        }
        if settings.open {
            settings.open = false;
        }
        if belt.open {
            belt.open = false;
        }
        if counter.open {
            counter.open = false;
        }
        if talk.open {
            talk.open = false;
        }
        if tools.open {
            tools.open = false;
        }
    }
    let open = journal.open
        || places.open
        || settings.open
        || context.open.is_some()
        || belt.open
        || lift.open
        || counter.open
        || talk.open
        || tools.open
        || pause.open;
    let fingers = crate::touch::on();
    let held = (mouse.taken || fingers) && !alt && !open;
    if mouse.held != held || mouse.open != open {
        mouse.held = held;
        mouse.open = open;
    }
    // (Fingers turn the view themselves: there is no mouse to hold.)
    let wanted = if held && !fingers {
        CursorGrabMode::Locked
    } else {
        CursorGrabMode::None
    };
    // (Asked again at each click: a browser lets go of the mouse by itself.)
    if cursor.grab_mode != wanted || (click && !fingers) {
        cursor.grab_mode = wanted;
        cursor.visible = wanted == CursorGrabMode::None;
    }
}

fn release_cursor(
    mut mouse: ResMut<Mouse>,
    mut windows: Query<&mut CursorOptions, With<PrimaryWindow>>,
) {
    *mouse = Mouse::default();
    if let Ok(mut cursor) = windows.single_mut() {
        cursor.grab_mode = CursorGrabMode::None;
        cursor.visible = true;
    }
}

/// The mouse turns the view while it is held by the game (or while the right button is down).
#[allow(clippy::too_many_arguments)]
fn look(
    motion: Res<AccumulatedMouseMotion>,
    scroll: Res<AccumulatedMouseScroll>,
    buttons: Res<ButtonInput<MouseButton>>,
    mouse: Res<Mouse>,
    compas: Option<Res<crate::compas::Compas>>,
    keys: Res<ButtonInput<KeyCode>>,
    (ghost, suit): (Res<crate::ghost::Ghost>, Res<crate::suit::Suit>),
    mut graphics: ResMut<Graphics>,
    mut rig: ResMut<CameraRig>,
) {
    let building = compas.is_some_and(|c| c.active);
    let held = mouse.held || (buttons.pressed(MouseButton::Right) && !building);
    // (Floating, the view turns every way: `suit.rs`.)
    if held && (!suit.on || ghost.on || building) {
        let moved = motion.delta * graphics.mouse() * LOOK_SENSITIVITY;
        rig.yaw -= moved.x;
        // The Compas, and one's own eyes, may look straight up and down.
        let (low, high) = if building || rig.first_person() {
            (-1.55, 1.55)
        } else {
            (-1.3, 0.9)
        };
        rig.pitch = (rig.pitch - moved.y).clamp(low, high);
    }
    // (Who only looks on has no body to be behind of; the wheel is their speed.)
    if ghost.on {
        return;
    }
    if !building && keys.just_pressed(KeyCode::KeyV) {
        let view = graphics.get(Param::View);
        graphics.set(Param::View, 1 - view);
    }
    // As the settings say, once they do.
    if graphics.is_changed() && graphics.first_person() != rig.first_person() {
        rig.distance = if graphics.first_person() { 0.0 } else { BEHIND };
        rig.pitch = rig.pitch.clamp(-1.3, 0.9);
    }
    // In build mode the wheel moves the Compas itself; over a panel it goes through its rows.
    if building || mouse.open {
        return;
    }
    let lines = notches(&scroll);
    if lines == 0.0 {
        return;
    }
    // Drawn in as far as it goes, the view is from the eyes; and back out of them.
    let next = rig.distance * (1.0 - lines * 0.1);
    if rig.first_person() {
        if lines < 0.0 {
            rig.distance = NEAREST;
            rig.pitch = rig.pitch.clamp(-1.3, 0.9);
            graphics.set(Param::View, 1);
        }
    } else if next < NEAREST {
        rig.distance = 0.0;
        graphics.set(Param::View, 0);
    } else {
        rig.distance = next.min(FARTHEST);
    }
}

/// How many notches the wheel turned, away from the player above zero.
pub fn notches(scroll: &AccumulatedMouseScroll) -> f32 {
    match scroll.unit {
        MouseScrollUnit::Line => scroll.delta.y,
        MouseScrollUnit::Pixel => scroll.delta.y / 40.0,
    }
}

/// At a ship's controls, the wheel draws the view nearer and farther too.
fn draw_back(scroll: Res<AccumulatedMouseScroll>, mouse: Res<Mouse>, mut rig: ResMut<CameraRig>) {
    let lines = notches(&scroll);
    if lines != 0.0 && !mouse.open {
        rig.away = drawn(rig.away, lines);
    }
}

/// So many notches nearer, or farther below zero.
fn drawn(away: f32, lines: f32) -> f32 {
    (away * (-0.13 * lines).exp()).clamp(SHIP_NEAREST, SHIP_FARTHEST)
}

pub fn keys_direction(keys: &ButtonInput<KeyCode>) -> Vec2 {
    // Physical keys: Z/W, S, Q/A, D sit at the same places on AZERTY and QWERTY.
    let mut d = Vec2::ZERO;
    if keys.any_pressed([KeyCode::KeyW, KeyCode::ArrowUp]) {
        d.y += 1.0;
    }
    if keys.any_pressed([KeyCode::KeyS, KeyCode::ArrowDown]) {
        d.y -= 1.0;
    }
    if keys.any_pressed([KeyCode::KeyA, KeyCode::ArrowLeft]) {
        d.x -= 1.0;
    }
    if keys.any_pressed([KeyCode::KeyD, KeyCode::ArrowRight]) {
        d.x += 1.0;
    }
    d.normalize_or_zero()
}

/// The ships' voxels and where the ships are, for walking on them.
type ShipBodies<'w, 's> = Query<
    'w,
    's,
    (&'static VoxelBody, &'static Transform, &'static Ship),
    (Without<Player>, Without<Model>),
>;

/// The way led by the autopilot round what stands before the player: the points left of it.
#[derive(Default)]
struct Round {
    points: Vec<Vec3>,
    looked_at: f64,
}

impl Round {
    /// Where to go now, to get to `target`.
    fn toward(
        &mut self,
        at: Vec3,
        target: Vec3,
        now: f64,
        stand: &impl Fn(Vec2, f32) -> Option<f32>,
    ) -> Vec3 {
        while self
            .points
            .first()
            .is_some_and(|p| p.xz().distance(at.xz()) < 0.35)
        {
            self.points.remove(0);
        }
        if now - self.looked_at > 0.35 {
            self.looked_at = now;
            // As far as is seen of the way to it.
            let gap = target.xz() - at.xz();
            let near = at.xz() + gap.clamp_length_max(14.0);
            let near = Vec3::new(near.x, at.y, near.y);
            self.points = if crate::way::straight(at, near, stand) {
                Vec::new()
            } else {
                crate::way::find(at, target, stand)
            };
        }
        self.points.first().copied().unwrap_or(target)
    }
}

/// Where the player last stood, and whether they ever did since they came there.
#[derive(Default)]
struct Stood {
    last: Option<Vec3>,
    at: Vec3,
    sure: bool,
}

/// Walking, running and jumping on the deck, held down by the station's gravity: stopped by its
/// voxels (walls, things, what players set), climbing steps, standing on what is under the feet,
/// kept off the deck's open edges.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn walk(
    time: Res<Time>,
    mut round: Local<Round>,
    (keys, thumbs): (Res<ButtonInput<KeyCode>>, Res<crate::touch::Thumbs>),
    mut rig: ResMut<CameraRig>,
    deck: Res<Deck>,
    mut autopilot: ResMut<Autopilot>,
    (underfoot, digs, flora): (
        Res<Underfoot>,
        Res<crate::dig::Digs>,
        Res<crate::flora::Flora>,
    ),
    mut players: Query<(&mut Player, &mut Transform, &Footing)>,
    mut models: Query<&mut Transform, (With<Model>, Without<Player>)>,
    bodies: Query<&VoxelBody, With<Insides>>,
    ships: ShipBodies,
    caves: Query<
        (&VoxelBody, &Transform),
        (
            Or<(
                With<crate::caves::CaveBody>,
                With<crate::ruins::RuinBody>,
                With<Hall>,
            )>,
            Without<Player>,
            Without<Model>,
        ),
    >,
    (halls, outside, whole): (
        Res<Halls>,
        Query<(&Solid, &ChildOf)>,
        Query<(), With<Outside>>,
    ),
    mut stood: Local<Stood>,
) {
    let dt = time.delta_secs().min(0.05);
    let (Ok((mut player, mut transform, footing)), Ok(insides)) =
        (players.single_mut(), bodies.single())
    else {
        return;
    };
    // On Special's platform, there is only what ships and bases are made of.
    let open = footing.frame == Frame::platform();
    let grid = &insides.grid;
    let site = underfoot.0.as_ref();
    let ships: Vec<(&Grid, &Transform)> = ships
        .iter()
        .filter(|(_, _, s)| s.frame == footing.frame && s.warp.is_none())
        .map(|(b, t, _)| (&b.grid, t))
        // The rock of the caves, on a world; the halls of the giant station, aboard.
        .chain(
            caves
                .iter()
                .filter(|_| site.is_some() || footing.frame == Frame::Station)
                .map(|(b, t)| (&b.grid, t)),
        )
        .collect();
    let mut at = transform.translation;
    // In one of those halls, nothing else is there; outside, one walks on the giant station.
    let in_hall = footing.frame == Frame::Station && crate::station::halls::within(at);
    if in_hall && halls.awaited(at) {
        return;
    }
    let around: Vec<&Solid> = if footing.frame == Frame::Station && !in_hall {
        outside
            .iter()
            .filter(|(_, of)| whole.contains(of.parent()))
            .map(|(solid, _)| solid)
            .collect()
    } else {
        Vec::new()
    };
    if autopilot.0.is_none() {
        round.points.clear();
    }
    if let Some(site) = site {
        // Never inside the ground.
        let top = digs.ground(site, at + Vec3::Y * STEP);
        if at.y < top - STEP {
            at.y = top;
        }
    } else if !footing.frame.has_deck() {
        return;
    }
    let hits = |p: Vec3| match site {
        Some(site) => {
            let (lo, hi) = (p.xz() - RADIUS, p.xz() + RADIUS);
            digs.footing(site, lo, hi, p.y + STEP + 0.03) > p.y + 0.02
                || digs.in_rock(site, p, RADIUS)
                || flora.blocks(footing.frame, p, RADIUS)
                || in_ships(p, &ships)
        }
        None if open || in_hall => in_ships(p, &ships),
        None => {
            let (min, max) = (
                p + Vec3::new(-RADIUS, 0.02, -RADIUS),
                p + Vec3::new(RADIUS, HEIGHT, RADIUS),
            );
            blocked(p, grid, &ships) || around.iter().any(|s| s.grid.solid_in(min, max))
        }
    };
    let floor = |(min, max): (Vec2, Vec2), from: f32, down_to: f32| match site {
        Some(site) => {
            let ground = digs.footing(site, min, max, from + 0.02);
            on_ships(&ships, (min, max), from, down_to)
                .chain((down_to..=from + 0.02).contains(&ground).then_some(ground))
                .reduce(f32::max)
        }
        None if open || in_hall => on_ships(&ships, (min, max), from, down_to).reduce(f32::max),
        None => floor_under(grid, &ships, (min, max), from, down_to)
            .into_iter()
            .chain(
                around
                    .iter()
                    .filter_map(|s| s.grid.floor_under(min, max, from, down_to)),
            )
            .reduce(f32::max),
    };
    let footprint = |p: Vec3| {
        (
            Vec2::new(p.x - RADIUS, p.z - RADIUS),
            Vec2::new(p.x + RADIUS, p.z + RADIUS),
        )
    };
    // Wanted motion along the deck, relative to where the view looks.
    let forward = Vec3::new(-rig.yaw.sin(), 0.0, -rig.yaw.cos());
    let right = Vec3::new(rig.yaw.cos(), 0.0, -rig.yaw.sin());
    let (wish, running) = match autopilot.0 {
        Some(target) => {
            // Where one can stand, for finding a way round what is there.
            let stand = |p: Vec2, y: f32| {
                let p = Vec3::new(p.x, y, p.y);
                let room = match site {
                    Some(_) => true,
                    None if open => true,
                    None => p.y > HEIGHT || !deck.met([p.x, p.z], RADIUS),
                };
                let top = room
                    .then(|| floor(footprint(p), y + STEP, y - 2.5))
                    .flatten()?;
                (!hits(p.with_y(top))).then_some(top)
            };
            let target = round.toward(at, target, time.elapsed_secs_f64(), &stand);
            let to = Vec3::new(target.x - at.x, 0.0, target.z - at.z);
            (
                to.normalize_or_zero() * (to.length() > 0.3) as u8 as f32,
                true,
            )
        }
        None => {
            let d = if thumbs.stick == Vec2::ZERO {
                keys_direction(&keys)
            } else {
                thumbs.stick.clamp_length_max(1.0)
            };
            (
                forward * d.y + right * d.x,
                keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]),
            )
        }
    };
    let speed = if running && !player.lifted { RUN } else { WALK };
    let target = wish * speed;
    // Quick to start and stop on the ground, slow to change course in the air.
    let grip = match player.grounded {
        true => 12.0,
        false if player.lifted => 7.0,
        false => 2.0,
    };
    let horizontal = Vec3::new(player.velocity.x, 0.0, player.velocity.z);
    let horizontal = horizontal.lerp(target, (grip * dt).min(1.0));
    player.velocity.x = horizontal.x;
    player.velocity.z = horizontal.z;

    let jump = std::mem::take(&mut autopilot.1) || keys.just_pressed(KeyCode::Space);
    if player.grounded && jump {
        player.velocity.y = JUMP;
        player.grounded = false;
    }
    player.velocity.y -= GRAVITY * dt;
    // Nobody stays at the bottom of what was dug: the key held, up to over its edge. (Led by the
    // autopilot, by itself.)
    let dug = site.filter(|site| digs.density(site, at + Vec3::Y * STEP).is_some());
    let under = dug.map_or(-1.0, |site| site.height(at.x, at.z) - at.y);
    // (Told how to get out: deep in it, shut in, or held up by its side.)
    player.sunk = under > 0.7
        || (under > 0.25 && player.held_up > 0.4)
        || dug.is_some_and(|site| digs.pit(site, at));
    let within = under > if player.lifted { -LIFT_OVER } else { STEP };
    player.lifted = (keys.pressed(KeyCode::Space)
        && (within || dug.is_some_and(|site| digs.walled(site, at, RADIUS + 0.5))))
        || (autopilot.0.is_some() && within);
    if player.lifted && player.velocity.y < LIFT {
        player.velocity.y = (player.velocity.y + (GRAVITY + 16.0) * dt).min(LIFT);
    }

    // Moved axis by axis, so a wall stops one and lets the body slide along it.
    let mut next = at;
    let step = player.velocity * dt;
    for axis in [0, 2] {
        let mut moved = next;
        moved[axis] += step[axis];
        let room = match site {
            Some(_) => moved.xz().length() < GROUND_REACH,
            None => true,
        };
        if !room {
            player.velocity[axis] = 0.0;
            continue;
        }
        // Nor into the station's people (but out of one, if ever in).
        let met = |p: Vec3| {
            site.is_none()
                && !open
                && (-HEIGHT..HEIGHT).contains(&p.y)
                && deck.met([p.x, p.z], RADIUS)
        };
        if met(moved) && !met(next) {
            player.velocity[axis] = 0.0;
            continue;
        }
        if !hits(moved) {
            next = moved;
            continue;
        }
        // A step, climbed on the way.
        let (lo, hi) = footprint(moved);
        let climbed = player
            .grounded
            .then(|| floor((lo, hi), moved.y + STEP, moved.y + 0.01))
            .flatten()
            .map(|top| moved.with_y(top))
            .filter(|p| !hits(*p));
        match climbed {
            Some(p) => next = p,
            None => player.velocity[axis] = 0.0,
        }
    }
    let gone = (next - at).xz().length();
    player.held_up = if wish != Vec3::ZERO && gone < WALK * dt * 0.25 {
        player.held_up + dt
    } else {
        0.0
    };
    if step.y > 0.0 {
        let up = next + Vec3::Y * step.y;
        if hits(up) {
            player.velocity.y = 0.0;
        } else {
            next = up;
        }
        player.grounded = false;
    } else {
        let (lo, hi) = footprint(next);
        let down = next.y + step.y;
        match floor((lo, hi), next.y + 0.01, down - 0.01) {
            Some(top) => {
                next.y = top;
                player.velocity.y = 0.0;
                player.grounded = true;
            }
            None => {
                next.y = down;
                player.grounded = false;
            }
        }
    }
    // Off the edge of the station: back to where one last stood (nowhere yet: to the arrival).
    if stood.last.is_none_or(|last| last.distance(at) > 30.0) {
        (stood.at, stood.sure) = (at, false);
    }
    if player.grounded {
        (stood.at, stood.sure) = (next, true);
    }
    let arrival = if open {
        Vec3::from_array(platform::ARRIVAL)
    } else {
        ARRIVAL
    };
    if site.is_none() && next.y < stood.at.y + LOST {
        next = if stood.sure { stood.at } else { arrival };
        player.velocity = Vec3::ZERO;
    }
    stood.last = Some(next);
    transform.translation = next;

    // The body turns toward where it goes.
    if horizontal.length() > 0.3 {
        let wanted = (-horizontal.x).atan2(-horizontal.z);
        let mut turn = (wanted - player.heading).rem_euclid(std::f32::consts::TAU);
        if turn > std::f32::consts::PI {
            turn -= std::f32::consts::TAU;
        }
        player.heading += turn * (10.0 * dt).min(1.0);
        // Led by the autopilot, one looks where one goes.
        if rig.first_person() && autopilot.0.is_some() {
            let turn = (wanted - rig.yaw + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU)
                - std::f32::consts::PI;
            rig.yaw += turn * (3.0 * dt).min(1.0);
        }
    }
    if rig.first_person() && autopilot.0.is_none() {
        player.heading = rig.yaw;
    }
    if let Ok(mut model) = models.single_mut() {
        model.rotation = Quat::from_rotation_y(player.heading);
    }
}

/// The corners of a box (station frame) taken into a ship's frame, and the box round them there.
fn local_box(at: &Transform, min: Vec3, max: Vec3) -> (Vec3, Vec3) {
    let inverse = at.compute_affine().inverse();
    let mut lo = Vec3::splat(f32::INFINITY);
    let mut hi = Vec3::splat(f32::NEG_INFINITY);
    for k in 0..8 {
        let corner = Vec3::new(
            if k & 1 == 0 { min.x } else { max.x },
            if k & 2 == 0 { min.y } else { max.y },
            if k & 4 == 0 { min.z } else { max.z },
        );
        let local = inverse.transform_point3(corner);
        lo = lo.min(local);
        hi = hi.max(local);
    }
    (lo, hi)
}

/// Whether the body, its feet at `p` (station frame), would be inside the station's voxels or a
/// ship's.
pub fn blocked(p: Vec3, insides: &Grid, ships: &[(&Grid, &Transform)]) -> bool {
    let (min, max) = (
        p + Vec3::new(-RADIUS, 0.02, -RADIUS),
        p + Vec3::new(RADIUS, HEIGHT, RADIUS),
    );
    insides.solid_in(min, max) || in_ships(p, ships)
}

/// Whether the body, its feet at `p`, would be inside a ship's voxels.
pub fn in_ships(p: Vec3, ships: &[(&Grid, &Transform)]) -> bool {
    let (min, max) = (
        p + Vec3::new(-RADIUS, 0.02, -RADIUS),
        p + Vec3::new(RADIUS, HEIGHT, RADIUS),
    );
    ships.iter().any(|(grid, at)| {
        let (lo, hi) = local_box(at, min, max);
        grid.solid_in(lo, hi)
    })
}

/// The top of the highest voxel of the station or of a ship (standing upright enough) under a
/// footprint, between two heights.
fn floor_under(
    insides: &Grid,
    ships: &[(&Grid, &Transform)],
    (min, max): (Vec2, Vec2),
    from: f32,
    down_to: f32,
) -> Option<f32> {
    insides
        .floor_under(min, max, from, down_to)
        .into_iter()
        .chain(on_ships(ships, (min, max), from, down_to))
        .reduce(f32::max)
}

/// The same, of each ship alone.
fn on_ships<'a>(
    ships: &'a [(&'a Grid, &'a Transform)],
    (min, max): (Vec2, Vec2),
    from: f32,
    down_to: f32,
) -> impl Iterator<Item = f32> + 'a {
    ships.iter().filter_map(move |(grid, at)| {
        if (at.rotation * Vec3::Y).y < 0.95 {
            return None;
        }
        let (lo, hi) = local_box(
            at,
            Vec3::new(min.x, down_to, min.y),
            Vec3::new(max.x, from, max.y),
        );
        let top = grid.floor_under(lo.xz(), hi.xz(), hi.y, lo.y)?;
        let centre = Vec3::new((lo.x + hi.x) / 2.0, top, (lo.z + hi.z) / 2.0);
        let y = at.transform_point(centre).y;
        (y <= from + 0.02).then_some(y.min(from))
    })
}

fn gait_of(player: &Player) -> Gait {
    let speed = Vec2::new(player.velocity.x, player.velocity.z).length();
    if !player.grounded {
        Gait::Jumping
    } else if speed > 0.4 {
        Gait::Moving(speed)
    } else {
        Gait::Idle
    }
}

/// The body's gait, from how it moves (its limbs are swung by [`crate::avatar::animate`]); in the
/// suit, how it lies.
fn animate(
    players: Query<&Player>,
    suit: Res<crate::suit::Suit>,
    mut models: Query<(&mut Gait, &mut Suited, &mut Transform), With<Model>>,
) {
    let (Ok(player), Ok((mut gait, mut suited, mut at))) = (players.single(), models.single_mut())
    else {
        return;
    };
    let wanted = Suited {
        on: suit.on || player.lifted,
        thrust: if player.lifted { 0.8 } else { suit.thrust },
    };
    suited.set_if_neq(wanted);
    if suit.on {
        *gait = Gait::Floating;
        // (Its place is that of its middle.)
        at.rotation = suit.body;
        at.translation = suit.body * Vec3::NEG_Y * crate::suit::MIDDLE;
        return;
    }
    if at.translation != Vec3::ZERO {
        at.translation = Vec3::ZERO;
        at.rotation = Quat::from_rotation_y(player.heading);
    }
    *gait = gait_of(player);
}

/// The view, behind and above the player, turned by the mouse; in the station's frame, then placed
/// in the scene as the station is.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
pub fn follow_camera(
    (time, graphics): (Res<Time>, Res<Graphics>),
    (mut flown, mut gait, mut aloof): (Local<Option<Quat>>, Local<(f32, f32)>, Local<f32>),
    // Where the wheel sends the view, reached smoothly: behind a ship, behind the player.
    (mut away, mut behind): (Local<Option<f32>>, Local<f32>),
    (rig, compas, helm, travel, suit, ghost): (
        Option<Res<CameraRig>>,
        Option<Res<crate::compas::Compas>>,
        Option<Res<Helm>>,
        Res<crate::travel::Autopilot>,
        Res<crate::suit::Suit>,
        Res<crate::ghost::Ghost>,
    ),
    deck: Res<Deck>,
    stations: Query<&Transform, (With<Station>, Without<MainCamera>, Without<Player>)>,
    (underfoot, digs): (Res<Underfoot>, Res<crate::dig::Digs>),
    players: Query<(&Transform, &Footing, Option<&ChildOf>, &Player), Without<MainCamera>>,
    ships: Query<
        (&Transform, &Ship, Option<&ChildOf>, &VoxelBody),
        (Without<MainCamera>, Without<Player>, Without<Station>),
    >,
    frames: Query<
        &Transform,
        (
            Without<MainCamera>,
            Without<Player>,
            Without<Ship>,
            Without<Station>,
        ),
    >,
    insides: Query<&VoxelBody, With<Insides>>,
    mut cameras: Query<&mut Transform, With<MainCamera>>,
    caves: Query<
        (&VoxelBody, &Transform),
        (
            Or<(
                With<crate::caves::CaveBody>,
                With<crate::ruins::RuinBody>,
                With<Hall>,
            )>,
            Without<MainCamera>,
        ),
    >,
    (outside, whole): (Query<(&Solid, &ChildOf)>, Query<(), With<Outside>>),
) {
    let (Some(rig), Ok(station), Ok((player, footing, parent, body)), Ok(mut camera)) = (
        rig,
        stations.single(),
        players.single(),
        cameras.single_mut(),
    ) else {
        return;
    };
    let shake = helm.as_ref().map_or(0.0, |h| h.shake);
    // At a ship's controls, the view follows the ship.
    // In its frame: the station's, a beacon's, or none in ultra-boost.
    if let Some((at, ship, parent, _)) = helm.and_then(|h| h.ship).and_then(|e| ships.get(e).ok()) {
        let frame = match parent.map(|p| p.parent()) {
            Some(p) => stations
                .get(p)
                .or_else(|_| frames.get(p))
                .copied()
                .unwrap_or_default(),
            None => Transform::IDENTITY,
        };
        // The view comes round after the ship, which is seen turning.
        let turned = frame.rotation * at.rotation;
        let k = 1.0 - (-VIEW_LAG * time.delta_secs()).exp();
        let view = flown.map_or(turned, |v| v.slerp(turned, k)).normalize();
        *flown = Some(view);
        let at = at.with_rotation((frame.rotation.inverse() * view).normalize());
        let near = pilot_view(&at, ship.extent);
        let wished = away.unwrap_or(rig.away);
        let wished = wished + (rig.away - wished) * (1.0 - (-ZOOM * time.delta_secs()).exp());
        *away = Some(wished);
        let from = |k: f32| at.translation + (near.translation - at.translation) * k;
        // Drawn far back, not through what is behind the ship: the hangar's walls, the ground.
        let clear = |at: Vec3| match ship.frame {
            _ if ship.warp.is_some() => true,
            Frame::Station if mmo_protocol::rules::in_hangar(near.translation.to_array()) => {
                mmo_protocol::rules::in_hangar((at + Vec3::Y).to_array())
            }
            Frame::Ground { .. } => {
                (underfoot.0.as_ref()).is_none_or(|site| at.y > site.height(at.x, at.z) + 0.6)
            }
            _ => true,
        };
        let mut k = wished.min(1.0);
        while k < wished && clear(from(k + 0.1)) {
            k += 0.1;
        }
        let mut view = near.with_translation(from(k.min(wished)));
        // Going round a sight, it draws back over the ship, out of what there is to see.
        let wanted = f32::from(u8::from(travel.phase == crate::travel::Phase::Contemplate));
        *aloof += (wanted - *aloof) * (0.6 * time.delta_secs()).min(1.0);
        // (Less high on a small screen, whose instruments would cover it.)
        let up = if crate::touch::on() { 0.45 } else { 0.7 };
        let back = view.rotation * Vec3::new(0.0, up, 1.3);
        view.translation += back * ship.extent * *aloof;
        camera.translation = frame.translation + frame.rotation * view.translation;
        camera.rotation = frame.rotation * view.rotation;
        // (A blow.)
        if shake > 0.0 {
            let t = time.elapsed_secs();
            let sway = Vec2::new((t * 53.0).sin(), (t * 67.0).cos()) * 0.012 * shake * shake;
            camera.rotation *= Quat::from_rotation_y(sway.x) * Quat::from_rotation_x(sway.y);
        }
        return;
    }
    *flown = None;
    *aloof = 0.0;
    let look = rig.tilt * Quat::from_rotation_y(rig.yaw) * Quat::from_rotation_x(rig.pitch);
    // The frame the player stands in: the station's, or that of a world's ground.
    let frame = parent
        .and_then(|p| frames.get(p.parent()).ok())
        .copied()
        .unwrap_or(*station);
    // In build mode, the view is the Compas's own.
    if let Some(compas) = compas.filter(|c| c.active) {
        camera.translation = frame.translation + frame.rotation * compas.at;
        camera.rotation = frame.rotation * look;
        return;
    }
    let floats = suit.on && !ghost.on;
    let target = if floats {
        player.translation + suit.look * Vec3::Y * crate::suit::EYES
    } else {
        player.translation + Vec3::Y * EYE
    };
    if floats && rig.first_person() {
        camera.translation = frame.translation + frame.rotation * target;
        camera.rotation = frame.rotation * look;
        return;
    }
    if rig.first_person() {
        *behind = 0.0;
        // From the eyes, swaying a little with the steps.
        let speed = body.velocity.xz().length();
        let dt = time.delta_secs();
        let (phase, sway) = &mut *gait;
        *phase += dt * speed / (0.7 + speed * 0.06) * std::f32::consts::PI;
        let wanted = if body.grounded {
            (speed / RUN).min(1.0)
        } else {
            0.0
        };
        *sway += (wanted - *sway) * (8.0 * dt).min(1.0);
        let most = graphics.pick(Param::HeadBob, &[0.0, 0.025, 0.05]) * *sway;
        let side = Quat::from_rotation_y(rig.yaw) * Vec3::X;
        let eyes = target
            + Vec3::Y * (0.05 - phase.sin().abs() * most)
            + side * (phase.sin() * most * 0.5);
        camera.translation = frame.translation + frame.rotation * eyes;
        camera.rotation = frame.rotation * look;
        return;
    }
    // Pulled in when a wall stands between the player and the camera.
    let back = look * Vec3::Z;
    // (From the player outward: never to the far side of a wall.)
    let mut distance = 0.6;
    *behind += (rig.distance - *behind) * (1.0 - (-ZOOM * time.delta_secs()).exp());
    let wished = *behind;
    while distance < wished {
        let at = target + back * (distance + 0.25);
        // In a room, under its ceiling, above its floor: not inside a wall, a roof, the deck or
        // something standing on it.
        let inside = if floats {
            let clear = |(place, _, _, body): (&Transform, &Ship, _, &VoxelBody)| {
                let local = place.compute_affine().inverse().transform_point3(at);
                body.grid.at_point(local) == crate::voxel::AIR
            };
            ships
                .iter()
                .filter(|(place, s, ..)| {
                    s.frame == footing.frame
                        && s.warp.is_none()
                        && place.translation.distance(at) < s.extent + 1.0
                })
                .all(clear)
                && (footing.frame != Frame::Station
                    || outside
                        .iter()
                        .filter(|(_, of)| whole.contains(of.parent()))
                        .all(|(solid, _)| solid.grid.at_point(at) == crate::voxel::AIR))
        } else if let Some(site) = &underfoot.0 {
            !digs.solid(site, at - Vec3::Y * 0.3)
                && !digs.solid(site, at)
                && caves.iter().all(|(body, place)| {
                    let local = place.compute_affine().inverse().transform_point3(at);
                    body.grid.at_point(local) == crate::voxel::AIR
                })
        } else if footing.frame == Frame::platform() {
            ships
                .iter()
                .filter(|(_, s, ..)| s.frame == footing.frame && s.warp.is_none())
                .all(|(place, _, _, body)| {
                    let local = place.compute_affine().inverse().transform_point3(at);
                    body.grid.at_point(local) == crate::voxel::AIR
                })
        } else if crate::station::halls::within(target) {
            crate::station::halls::within(at)
                && caves.iter().all(|(body, place)| {
                    body.grid.at_point(at - place.translation) == crate::voxel::AIR
                })
        } else if deck.room_at(target.x, target.z).is_none() {
            outside
                .iter()
                .filter(|(_, of)| whole.contains(of.parent()))
                .all(|(solid, _)| solid.grid.at_point(at) == crate::voxel::AIR)
        } else {
            deck.room_at(at.x, at.z)
                .is_some_and(|room| at.y < room.ceiling - 0.25 && at.y > 0.15)
                && deck.on_deck(at.x, at.z, 0.25)
                && insides
                    .single()
                    .is_ok_and(|body| body.grid.at_point(at) == crate::voxel::AIR)
        };
        if !inside {
            break;
        }
        distance += 0.25;
    }
    let distance = distance.min(wished.max(0.6));
    let local = Transform::from_translation(target + back * distance).with_rotation(look);
    camera.translation = frame.translation + frame.rotation * local.translation;
    camera.rotation = frame.rotation * local.rotation;
}

/// Where the player stands, sent now and then while it changes.
fn report(
    time: Res<Time>,
    mut timer: ResMut<ReportTimer>,
    connection: Option<Res<Connection>>,
    helm: Option<Res<Helm>>,
    suit: Res<crate::suit::Suit>,
    players: Query<(&Player, &Transform, &Footing)>,
) {
    let (Some(connection), Ok((player, transform, footing))) = (connection, players.single())
    else {
        return;
    };
    let seated = helm.is_some_and(|h| h.ship.is_some());
    if !timer.0.tick(time.delta()).just_finished() || seated {
        return;
    }
    let place = Place {
        position: transform.translation.to_array(),
        heading: if suit.on { 0.0 } else { player.heading },
        frame: footing.frame,
        drift: suit.on.then(|| suit.body.normalize().to_array()),
    };
    let last = timer.1;
    let turned = match (last.drift, place.drift) {
        (Some(a), Some(b)) => Quat::from_array(a).angle_between(Quat::from_array(b)) > 0.02,
        (a, b) => a.is_some() != b.is_some(),
    };
    if Vec3::from_array(last.position).distance(transform.translation) > 0.02
        || (last.heading - place.heading).abs() > 0.02
        || last.frame != place.frame
        || turned
    {
        connection.send(ClientMessage::Moved { place });
        timer.1 = place;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::voxel::Finish;

    #[test]
    fn the_wheel_draws_the_view_back_and_in_again() {
        let back = drawn(1.0, -3.0);
        assert!(back > 1.3);
        assert!((drawn(back, 3.0) - 1.0).abs() < 1e-5);
        assert_eq!(drawn(1.0, -500.0), SHIP_FARTHEST);
        assert_eq!(drawn(1.0, 500.0), SHIP_NEAREST);
    }

    /// A station floor under y = 0, and a ship: a slab of 2 by 2 metres, its top 1 m up.
    fn scene() -> (Grid, Grid, Transform) {
        let mut station = Grid::new(0.25);
        let stone = station.paint([0.5, 0.5, 0.5], Finish::Matte);
        for z in -40..40 {
            for x in -40..40 {
                station.set(IVec3::new(x, -1, z), stone);
            }
        }
        let mut ship = station.empty_like();
        for z in -4..4 {
            for x in -4..4 {
                ship.set(IVec3::new(x, 0, z), stone);
            }
        }
        // Its core's centre 0.875 m up: its top at 1 m.
        let at = Transform::from_xyz(5.0, 0.875, 0.0);
        (station, ship, at)
    }

    #[test]
    fn a_ship_stops_the_body_and_is_stood_on() {
        let (station, ship, at) = scene();
        let ships = [(&ship, &at)];
        assert!(!blocked(Vec3::new(0.0, 0.0, 0.0), &station, &ships));
        assert!(blocked(Vec3::new(5.0, 0.0, 0.0), &station, &ships));
        assert!(!blocked(Vec3::new(5.0, 1.0, 0.0), &station, &ships));
        let footprint = (Vec2::new(4.8, -0.2), Vec2::new(5.2, 0.2));
        let top = floor_under(&station, &ships, footprint, 1.5, -1.0).unwrap_or(-9.0);
        assert!((top - 1.0).abs() < 1e-3, "{top}");
        // Beside it, the deck.
        let beside = (Vec2::new(-0.2, -0.2), Vec2::new(0.2, 0.2));
        assert_eq!(floor_under(&station, &ships, beside, 1.5, -1.0), Some(0.0));
    }

    #[test]
    fn a_turned_ship_is_met_where_it_turned() {
        let (station, ship, at) = scene();
        // A quarter turn about its core: the slab is square, so it stands the same.
        let turned = at.with_rotation(Quat::from_rotation_y(std::f32::consts::FRAC_PI_2));
        let ships = [(&ship, &turned)];
        assert!(blocked(Vec3::new(5.5, 0.0, 0.5), &station, &ships));
        assert!(!blocked(Vec3::new(7.0, 0.0, 0.0), &station, &ships));
        // Tipped on its side, it is not stood on.
        let tipped = at.with_rotation(Quat::from_rotation_z(1.2));
        let ships = [(&ship, &tipped)];
        let footprint = (Vec2::new(4.8, -0.2), Vec2::new(5.2, 0.2));
        assert_eq!(floor_under(&station, &ships, footprint, 3.0, 0.5), None);
    }
}
