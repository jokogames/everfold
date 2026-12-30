//! How one plays ([`Mode`]), and the flight of who only looks on.
//!
//! A spectator has no body and no ship: the view alone goes, through anything, as fast as there is
//! room ahead (near a wall at a walk, between two worlds in a few seconds), and from the navigation
//! or a world's menu, there at once. The server is told nothing of it: worlds are the same for
//! everyone from their number alone, so that all there is to see is made here, and nothing of it
//! is kept anywhere.
//!
//! Where the view truly is is held in 64 bits, in the frame of what it goes along with (the
//! ground, a moon, a planet, a star: see [`anchor`]); the player's body, unseen, is only put there
//! every frame, in a frame near enough for 32 bits.

use bevy::input::mouse::{AccumulatedMouseScroll, MouseScrollUnit};
use bevy::math::{DQuat, DVec3};
use bevy::prelude::*;
use mmo_protocol::nav::{self, Anchor, Body, Frame, Nav, Site};
use mmo_protocol::terrain::Terrain;
use mmo_protocol::{Mode, Tester, market, tester, town};

use crate::lang::{french, t};
use crate::player::{CameraRig, Footing, Player, keys_direction};
use crate::ship::{Helm, Ship};
use crate::sky::MainCamera;
use crate::space::{Cosmos, Origin, Step, distance_text, dvec, speed_parts, v3};
use crate::travel::{Autopilot, Leap};
use crate::ui::{self, ACCENT, BRIGHT, SOFT};
use crate::{InGame, Screen, Session};

pub struct GhostPlugin;

impl Plugin for GhostPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Playing>()
            .init_resource::<Ghost>()
            .add_systems(OnEnter(Screen::Playing), (start, spawn_line))
            .add_systems(
                PreUpdate,
                take_keys
                    .after(crate::touch::Fingers)
                    .after(bevy::input::InputSystems)
                    .run_if(in_state(Screen::Playing)),
            )
            .add_systems(
                Update,
                (turn, drift)
                    .chain()
                    .in_set(Step::Physics)
                    .after(crate::compas::apply_remote)
                    .before(crate::ship::fly)
                    .run_if(in_state(Screen::Playing)),
            )
            .add_systems(
                Update,
                line.in_set(Step::Late).run_if(in_state(Screen::Playing)),
            );
    }
}

/// How one plays now, as the server says.
#[derive(Resource, Default)]
pub struct Playing(pub Mode);

impl Playing {
    pub fn said(&mut self, mode: Mode) {
        self.0 = mode;
    }
}

/// Whether one only looks on.
pub fn haunting(ghost: Res<Ghost>) -> bool {
    ghost.on
}

/// The view of who looks on.
#[derive(Resource, Default)]
pub struct Ghost {
    pub on: bool,
    /// Where it is: in this frame, however far from its origin.
    host: Frame,
    at: DVec3,
    /// How fast it goes, against what there is room for (the wheel).
    pace: f32,
    push: Vec3,
    /// Going down to the ground, or up from it.
    glide: Option<Glide>,
    /// F was pressed.
    ground: bool,
    /// What is nearest: its beacon, and how far its surface is.
    near: Option<(u32, f64)>,
    /// How fast it went, metres a second.
    speed: f64,
    /// The body left behind, for when one is back in it.
    body: Option<Left>,
    things: Things,
    /// Just put somewhere by a capture.
    put: bool,
}

impl Ghost {
    /// What the view goes along with, while one only looks on.
    pub fn host(&self) -> Option<Frame> {
        self.on.then_some(self.host)
    }

    /// Put there at once, by a capture.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub fn put(&mut self, host: Frame, at: Vec3) {
        self.host = host;
        self.at = at.as_dvec3();
        self.push = Vec3::ZERO;
        self.glide = None;
        self.put = true;
    }
}

/// How a player was when they went to look on.
struct Left {
    helm: Option<Entity>,
    footing: Footing,
    at: Transform,
    rig: (f32, f32, f32),
    shown: usize,
}

/// Between two heights over the ground right below, metres.
#[derive(Clone, Copy)]
struct Glide {
    from: f64,
    to: f64,
    done: f32,
}

/// What a system has that one can be near, kept while one is in it.
#[derive(Default)]
struct Things {
    of: Option<usize>,
    all: Vec<(u32, Anchor)>,
}

/// So many seconds down to the ground or up from it.
const GLIDE: f32 = 3.2;
/// How high over the ground one comes down, metres.
const LOW: f64 = 14.0;
/// The feet of who looks on stay so far over a world's ground.
const FLOOR: f64 = 0.6;
/// Metres a second, at least; the share of the room there is gone through in a second.
const SLOWEST: f32 = 14.0;
const SHARE: f64 = 0.7;
/// So near a thing (the station, a sight, a portal), one goes along with it, metres.
const BY_THING: f64 = 40_000.0;
const CITY: f64 = 14_000.0;
/// So near a planet, one goes along with it.
const BY_PLANET: f64 = 5.0e9;
/// The body is hung from the host itself so near its origin; else from a point of space, left
/// behind for another past the second.
const HUNG: f64 = 1.0e5;
const STRAY: f64 = 4.0e4;

fn start(
    session: Res<Session>,
    mut playing: ResMut<Playing>,
    mut ghost: ResMut<Ghost>,
    mut autopilot: ResMut<Autopilot>,
) {
    playing.0 = session.welcome.mode;
    *ghost = Ghost {
        pace: 1.0,
        ..default()
    };
    autopilot.ghost = false;
    autopilot.leap = None;
}

/// The keys that do something to a body, a ship or a block do nothing here; F goes down.
fn take_keys(
    mut keys: ResMut<ButtonInput<KeyCode>>,
    typing: Res<crate::typing::Typing>,
    mut ghost: ResMut<Ghost>,
) {
    if !ghost.on || typing.0.is_some() {
        return;
    }
    if keys.just_pressed(KeyCode::KeyF) {
        ghost.ground = true;
    }
    for key in [
        KeyCode::KeyB,
        KeyCode::KeyE,
        KeyCode::KeyF,
        KeyCode::KeyG,
        KeyCode::KeyJ,
        KeyCode::KeyL,
        KeyCode::KeyN,
        KeyCode::KeyR,
        KeyCode::KeyT,
        KeyCode::KeyV,
        KeyCode::KeyX,
        KeyCode::KeyY,
    ] {
        keys.clear_just_pressed(key);
    }
}

/// Where a point of a frame is, and how that frame is turned.
fn world(nav: &Nav, host: Frame, at: DVec3, now: f64) -> (DVec3, DQuat) {
    let (origin, turn) = nav.frame_at(host, now);
    let turn = DQuat::from_array(turn);
    (dvec(origin) + turn * at, turn)
}

/// The same point in another frame.
fn seen_from(nav: &Nav, host: Frame, place: DVec3, now: f64) -> DVec3 {
    let (origin, turn) = nav.frame_at(host, now);
    DQuat::from_array(turn).inverse() * (place - dvec(origin))
}

/// A look, as a yaw and a pitch, and what must still be turned for the view to be `wanted`: it is
/// then brought level little by little.
pub fn level(wanted: Quat) -> (f32, f32, Quat) {
    let ahead = wanted * Vec3::NEG_Z;
    let pitch = ahead.y.clamp(-1.0, 1.0).asin().clamp(-1.55, 1.55);
    let yaw = if ahead.xz().length_squared() > 1.0e-6 {
        (-ahead.x).atan2(-ahead.z)
    } else {
        // (Straight up or down: by where the top of the view is.)
        let up = wanted * Vec3::Y * -ahead.y.signum();
        (-up.x).atan2(-up.z)
    };
    let look = Quat::from_rotation_y(yaw) * Quat::from_rotation_x(pitch);
    (yaw, pitch, (wanted * look.inverse()).normalize())
}

/// Out of one's body, and back into it.
#[allow(clippy::too_many_arguments)]
fn turn(
    time: Res<Time>,
    session: Res<Session>,
    playing: Res<Playing>,
    origin: Res<Origin>,
    mut cosmos: ResMut<Cosmos>,
    mut ghost: ResMut<Ghost>,
    mut autopilot: ResMut<Autopilot>,
    mut helm: ResMut<Helm>,
    mut rig: ResMut<CameraRig>,
    mut night: ResMut<crate::town::Night>,
    ships: Query<&Ship>,
    cameras: Query<&Transform, (With<MainCamera>, Without<Player>)>,
    mut players: Query<(&mut Player, &mut Transform, &mut Footing)>,
) {
    let wanted = playing.0 == Mode::Spectator;
    if wanted == ghost.on {
        return;
    }
    let (Ok((mut player, mut at, mut footing)), Ok(camera)) =
        (players.single_mut(), cameras.single())
    else {
        return;
    };
    let now = session.universe_time(&time);
    autopilot.cancel();
    autopilot.leap = None;
    autopilot.ghost = wanted;
    player.velocity = Vec3::ZERO;
    player.grounded = true;
    if wanted {
        ghost.on = true;
        ghost.glide = None;
        ghost.push = Vec3::ZERO;
        ghost.pace = 1.0;
        ghost.body = Some(Left {
            helm: helm.ship.take(),
            footing: *footing,
            at: *at,
            rig: (rig.yaw, rig.pitch, rig.distance),
            shown: cosmos.shown,
        });
        helm.asked = None;
        night.get_off();
        rig.distance = 0.0;
        if tester(&session.name) == Some(Tester::Observer) {
            // Who comes only to look begins before the station.
            autopilot.leap = Some(Leap::Beacon(0));
        }
        // From where the view was.
        let host = Frame::Open {
            system: cosmos.shown as u32,
            planet: None,
            at: [0; 3],
        };
        let place =
            origin.0 + camera.translation.as_dvec3() - DVec3::Y * f64::from(crate::player::EYE);
        (ghost.host, ghost.at) = (host, place);
        let (yaw, pitch, tilt) = level(camera.rotation);
        (rig.yaw, rig.pitch, rig.tilt) = (yaw, pitch, tilt);
        // (Hung there at once: the view is in no other frame meanwhile.)
        let here = Frame::Open {
            system: cosmos.shown as u32,
            planet: None,
            at: place.to_array().map(|v| v.round() as i64),
        };
        *footing = Footing {
            frame: here,
            there: true,
        };
        at.translation = seen_from(&cosmos.nav, here, place, now).as_vec3();
        return;
    }
    ghost.on = false;
    rig.tilt = Quat::IDENTITY;
    let Some(left) = ghost.body.take() else {
        return;
    };
    (rig.yaw, rig.pitch, rig.distance) = left.rig;
    *at = left.at;
    *footing = left.footing;
    cosmos.shown = left.shown;
    if let Some(ship) = left.helm
        && let Ok(flown) = ships.get(ship)
        && flown.pilot.as_deref() == Some(session.name.as_str())
    {
        helm.ship = Some(ship);
        let there = flown.warp.map_or(flown.frame, |w| w.from);
        cosmos.shown = cosmos.nav.system_of(there);
    }
}

/// The frame of a thing, by its beacon.
fn frame_of(nav: &Nav, id: u32) -> Frame {
    nav.beacon(id).map_or(Frame::Beacon(id), |b| b.frame(id))
}

/// How wide a thing is about its middle, roughly, metres.
fn girth(anchor: Anchor) -> f64 {
    match anchor {
        Anchor::Station => 500.0,
        Anchor::Platform(_) => 60.0,
        Anchor::Sight(i) => f64::from(mmo_protocol::sights::SIGHTS[i].stand) * 0.3,
        _ => 200.0,
    }
}

/// A world one can be near: its beacon, where its middle is, how wide it is, its ground.
struct World {
    id: u32,
    body: Body,
    middle: DVec3,
    terrain: Terrain,
}

impl World {
    /// Which way a point is from its middle, in its own turning frame.
    fn toward(&self, nav: &Nav, system: usize, place: DVec3, now: f64) -> DVec3 {
        let spin = DQuat::from_array(nav.body_spin(system, self.body, now));
        spin.inverse() * (place - self.middle).normalize_or(DVec3::Y)
    }

    /// How far its ground is from its middle, right under a point.
    fn ground(&self, nav: &Nav, system: usize, place: DVec3, now: f64) -> f64 {
        let radius = self.terrain.radius;
        if !self.terrain.landable() {
            return radius * 1.03;
        }
        if place.distance(self.middle) > radius * 1.5 {
            return radius;
        }
        radius + self.terrain.top(v3(self.toward(nav, system, place, now)))
    }

    /// Its ground straight below a point (or another way from its middle, in its own frame).
    fn below(&self, dir: DVec3) -> Frame {
        let (face, cell) = self.terrain.cell_of(v3(dir));
        Frame::Ground {
            body: self.id,
            face,
            cell,
        }
    }
}

/// What is about a point of a system.
#[derive(Default)]
struct About {
    /// The nearest surface: its beacon if it has one, and how far.
    near: Option<(u32, f64)>,
    /// The nearest world, and how high over its ground.
    world: Option<(World, f64)>,
    /// The nearest thing.
    thing: Option<(u32, f64)>,
    /// The planet whose surroundings one is in.
    planet: Option<u8>,
}

fn about(nav: &Nav, system: usize, things: &Things, place: DVec3, now: f64) -> About {
    let mut found = About::default();
    let mut planets: Vec<(usize, DVec3)> = Vec::new();
    let mut nearest = f64::INFINITY;
    let mut world: Option<(World, f64)> = None;
    for &(id, anchor) in &things.all {
        let clear = match anchor {
            Anchor::Star => {
                let clear = place.length() - nav.system(system).star.radius * 1.5;
                // The trading post there, and its rock.
                let far = |(frame, at, wide): (Frame, [f32; 3], f32)| {
                    let (middle, turn) = nav.frame_at(frame, now);
                    let turned = DQuat::from_array(turn) * Vec3::from_array(at).as_dvec3();
                    let there = dvec(middle) + turned;
                    (place.distance(there) - f64::from(wide)).max(0.0)
                };
                let post = market::post(nav, system)
                    .filter(|(frame, _)| *frame != Frame::Station)
                    .map(|(frame, at)| far((frame, at, market::POST_SIZE)));
                let rock = market::rock(nav, system).map(far);
                let built = post.into_iter().chain(rock).fold(f64::INFINITY, f64::min);
                if found.thing.is_none_or(|(_, c)| built < c) && built.is_finite() {
                    found.thing = Some((id, built));
                }
                clear.min(built)
            }
            Anchor::Companion(i) => {
                let there = nav.system(system).companion_state(i, now).position;
                let radius = nav.system(system).companions[i].star.radius;
                place.distance(dvec(there)) - radius * 1.5
            }
            Anchor::Planet(_) | Anchor::Moon(_) => {
                let Some(body) = anchor.body() else {
                    continue;
                };
                if let Body::Moon(m) = body {
                    // (Of the worlds far away, their planet is enough.)
                    let planet = nav.moons(system)[m].planet;
                    let near = planets
                        .iter()
                        .find(|(i, _)| *i == planet)
                        .is_some_and(|(_, at)| place.distance(*at) < crate::space::ABOUT);
                    if !near {
                        continue;
                    }
                }
                let middle = dvec(nav.body_position(system, body, now));
                if let Body::Planet(i) = body {
                    planets.push((i, middle));
                }
                let terrain = nav.body_terrain(system, body);
                let here = World {
                    id,
                    body,
                    middle,
                    terrain,
                };
                let clear = place.distance(middle) - here.ground(nav, system, place, now);
                if world.as_ref().is_none_or(|(_, c)| clear < *c) {
                    world = Some((here, clear));
                }
                clear
            }
            Anchor::Town => continue,
            _ => {
                let there = dvec(nav.frame_at(frame_of(nav, id), now).0);
                let clear = (place.distance(there) - girth(anchor)).max(0.0);
                if found.thing.is_none_or(|(_, c)| clear < c) {
                    found.thing = Some((id, clear));
                }
                clear
            }
        };
        if clear < nearest {
            nearest = clear;
            found.near = Some((id, clear));
        }
    }
    found.planet = planets
        .iter()
        .map(|(i, at)| (*i, place.distance(*at)))
        .filter(|(_, far)| *far < BY_PLANET)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, _)| i as u8);
    found.world = world;
    found
}

/// What the view goes along with, there: a thing, the ground, a moon, a planet, else the star.
fn anchor(nav: &Nav, system: usize, about: &About, host: Frame, place: DVec3, now: f64) -> Frame {
    // What one is with is left a little farther than it is taken.
    let keeps = |mine: bool| if mine { 1.5 } else { 1.0 };
    if let Some((id, clear)) = about.thing {
        let frame = frame_of(nav, id);
        if clear < BY_THING * keeps(host == frame) {
            return frame;
        }
    }
    if let Some((world, high)) = &about.world {
        let on_it = matches!(host, Frame::Ground { body, .. } if body == world.id);
        let air = (world.terrain.radius * 0.15).min(1.0e5);
        // By the party city, in its own frame: it is made anew in any other.
        let town = town::placed();
        if world.id == town.planet {
            let far = seen_from(nav, town.frame, place, now).length();
            if far < CITY * keeps(host == town.frame) {
                return town.frame;
            }
        }
        if world.terrain.landable() && *high < air * keeps(on_it) {
            let aside = seen_from(nav, host, place, now);
            // (The frame is upright where it was taken only.)
            if on_it && aside.with_y(0.0).length() < high.max(3_000.0) {
                return host;
            }
            return world.below(world.toward(nav, system, place, now));
        }
        let moon = Frame::Beacon(world.id);
        if matches!(world.body, Body::Moon(_))
            && *high < world.terrain.radius * 20.0 * keeps(host == moon)
        {
            return moon;
        }
    }
    Frame::Open {
        system: system as u32,
        planet: about.planet,
        at: [0; 3],
    }
}

/// The frame the unseen body hangs from: the host if it is near, else a point of space about.
fn hung(nav: &Nav, ghost: &Ghost, was: Frame, about: &About, system: usize, now: f64) -> Frame {
    if ghost.at.length() < HUNG && !matches!(ghost.host, Frame::Open { .. }) {
        return ghost.host;
    }
    let (place, _) = world(nav, ghost.host, ghost.at, now);
    if let Frame::Open {
        system: s, planet, ..
    } = was
        && s as usize == system
        && planet == about.planet
        && seen_from(nav, was, place, now).length() < STRAY
    {
        return was;
    }
    let round = Frame::Open {
        system: system as u32,
        planet: about.planet,
        at: [0; 3],
    };
    let at = seen_from(nav, round, place, now);
    Frame::Open {
        system: system as u32,
        planet: about.planet,
        at: at.to_array().map(|v| v.round() as i64),
    }
}

/// The flight.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn drift(
    time: Res<Time>,
    session: Res<Session>,
    (keys, scroll): (Res<ButtonInput<KeyCode>>, Res<AccumulatedMouseScroll>),
    (thumbs, mouse): (Res<crate::touch::Thumbs>, Res<crate::player::Mouse>),
    typing: Res<crate::typing::Typing>,
    mut cosmos: ResMut<Cosmos>,
    mut ghost: ResMut<Ghost>,
    mut autopilot: ResMut<Autopilot>,
    mut rig: ResMut<CameraRig>,
    ships: Query<&Ship>,
    mut players: Query<(&mut Transform, &mut Footing), With<Player>>,
) {
    if !ghost.on {
        return;
    }
    let Ok((mut body, mut footing)) = players.single_mut() else {
        return;
    };
    let ghost = &mut *ghost;
    let now = session.universe_time(&time);
    let clock = time.elapsed_secs_f64();
    let dt = time.delta_secs().min(0.05);

    let leapt = autopilot.leap.take().is_some_and(|leap| {
        let spot = autopilot.spot.take();
        let base = autopilot.base.take();
        let gone = go(&mut cosmos, ghost, &mut rig, &ships, leap, spot, base, now);
        autopilot.cancel();
        gone
    }) || std::mem::take(&mut ghost.put);
    let system = cosmos.shown;
    let nav = &cosmos.nav;
    if ghost.things.of != Some(system) {
        ghost.things = Things {
            of: Some(system),
            all: nav
                .beacons_of(system)
                .into_iter()
                .map(|(id, b)| (id, b.anchor))
                .collect(),
        };
    }

    // How the view was turned, whatever frame it is in after.
    let turned = |frame: Frame| DQuat::from_array(nav.frame_at(frame, now).1);
    let look = rig.tilt * Quat::from_rotation_y(rig.yaw) * Quat::from_rotation_x(rig.pitch);
    let hangs = if leapt { ghost.host } else { footing.frame };
    let view = turned(hangs) * look.as_dquat();

    let (mut place, _) = world(nav, ghost.host, ghost.at, now);
    let mut around = about(nav, system, &ghost.things, place, now);

    // Down to the ground, or up from it.
    if std::mem::take(&mut ghost.ground) {
        match &around.world {
            Some((world, high))
                if world.terrain.landable() && *high < world.terrain.radius * 30.0 =>
            {
                let down = *high > 400.0;
                if down || !matches!(ghost.host, Frame::Ground { .. }) {
                    ghost.host = world.below(world.toward(nav, system, place, now));
                    ghost.at = seen_from(nav, ghost.host, place, now);
                }
                ghost.glide = Some(Glide {
                    from: high.max(1.0),
                    to: if down {
                        LOW
                    } else {
                        world.terrain.radius * 0.6
                    },
                    done: 0.0,
                });
            }
            _ => {
                let none = t(
                    "No ground near here to go down to",
                    "Aucun sol où descendre près d'ici",
                );
                autopilot.notice = Some((none.into(), clock + 3.0));
            }
        }
    }

    // What is asked of it.
    let mut wish = Vec3::ZERO;
    if typing.0.is_none() {
        let d = if thumbs.stick == Vec2::ZERO {
            keys_direction(&keys)
        } else {
            thumbs.stick
        };
        let up = f32::from(u8::from(keys.pressed(KeyCode::Space)))
            - f32::from(u8::from(keys.any_pressed([
                KeyCode::KeyC,
                KeyCode::ControlLeft,
                KeyCode::ControlRight,
            ])));
        wish = Vec3::new(d.x, up, -d.y).clamp_length_max(1.0);
    }
    if mouse.held && scroll.delta.y != 0.0 {
        let lines = match scroll.unit {
            MouseScrollUnit::Line => scroll.delta.y,
            MouseScrollUnit::Pixel => scroll.delta.y / 40.0,
        };
        ghost.pace = (ghost.pace * 1.25f32.powf(lines)).clamp(0.05, 12.0);
    }
    if wish != Vec3::ZERO {
        ghost.glide = None;
    }
    ghost.push = ghost.push.lerp(wish, 1.0 - (-9.0 * dt).exp());
    if ghost.push.length_squared() < 1.0e-6 {
        ghost.push = Vec3::ZERO;
    }

    let before = ghost.at;
    if let Some(glide) = &mut ghost.glide {
        glide.done += dt / GLIDE;
        let k = f64::from(glide.done.min(1.0));
        let k = k * k * (3.0 - 2.0 * k);
        // (By as many times in as much time: slow only near the ground.)
        ghost.at.y = glide.from * (glide.to / glide.from).powf(k);
        let wanted = if glide.to > glide.from { -1.2 } else { -0.12 };
        let near = matches!(footing.frame, Frame::Ground { .. });
        if near {
            rig.pitch += (wanted - rig.pitch) * (2.0 * dt).min(1.0);
        }
        if glide.done >= 1.0 {
            ghost.glide = None;
        }
        (place, _) = world(nav, ghost.host, ghost.at, now);
    } else if ghost.push != Vec3::ZERO {
        let room = around.near.map_or(1.0e12, |(_, clear)| clear.max(0.0));
        let faster = if keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]) {
            10.0
        } else {
            1.0
        };
        let speed =
            (room * SHARE).clamp(f64::from(SLOWEST), 1.0e13) * f64::from(ghost.pace) * faster;
        // (Never through a world within a frame.)
        let most = (room * 0.3).max(f64::from(SLOWEST) * 10.0 * f64::from(dt));
        let step = (speed * f64::from(dt)).min(most);
        let ahead = view * Vec3::new(ghost.push.x, 0.0, ghost.push.z).as_dvec3();
        let up = turned(hangs) * (rig.tilt * Vec3::Y * ghost.push.y).as_dvec3();
        place += (ahead + up) * step;
        ghost.at = seen_from(nav, ghost.host, place, now);
    }

    // Not into a world, nor a star.
    if let Some((world, _)) = &around.world {
        let off = place - world.middle;
        let low = world.ground(nav, system, place, now) + FLOOR;
        if off.length() < low {
            place = world.middle + off.normalize_or(DVec3::Y) * low;
            ghost.at = seen_from(nav, ghost.host, place, now);
        }
    }
    let star = nav.system(system).star.radius * 1.4;
    if place.length() < star {
        place = place.normalize_or(DVec3::Y) * star;
        ghost.at = seen_from(nav, ghost.host, place, now);
    }
    ghost.speed = if leapt || dt <= 0.0 {
        0.0
    } else {
        ghost.at.distance(before) / f64::from(dt)
    };

    // What it goes along with from there.
    around = about(nav, system, &ghost.things, place, now);
    if ghost.glide.is_none() {
        let host = anchor(nav, system, &around, ghost.host, place, now);
        if host != ghost.host {
            ghost.at = seen_from(nav, host, place, now);
            ghost.host = host;
        }
    }
    ghost.near = around.near;
    let frame = hung(nav, ghost, footing.frame, &around, system, now);
    if frame != hangs {
        let (yaw, pitch, tilt) = level((turned(frame).inverse() * view).as_quat().normalize());
        (rig.yaw, rig.pitch, rig.tilt) = (yaw, pitch, tilt);
    }
    if frame != footing.frame {
        *footing = Footing { frame, there: true };
    }
    body.translation = seen_from(nav, frame, place, now).as_vec3();
    // Its horizon comes level.
    rig.tilt = rig
        .tilt
        .slerp(Quat::IDENTITY, 1.0 - (-2.2 * dt).exp())
        .normalize();
}

/// There at once: to a beacon (down on a spot of it, or by a base there), or to a point.
#[allow(clippy::too_many_arguments)]
fn go(
    cosmos: &mut Cosmos,
    ghost: &mut Ghost,
    rig: &mut CameraRig,
    ships: &Query<&Ship>,
    leap: Leap,
    spot: Option<[f32; 3]>,
    base: Option<u64>,
    now: f64,
) -> bool {
    ghost.glide = None;
    ghost.push = Vec3::ZERO;
    let mut face = |yaw: f32, pitch: f32| {
        rig.yaw = yaw;
        rig.pitch = pitch;
        rig.tilt = Quat::IDENTITY;
    };
    match leap {
        Leap::Beacon(to) => {
            let Some(beacon) = cosmos.nav.beacon(to) else {
                return false;
            };
            let (system, station) = (beacon.system, beacon.anchor == Anchor::Station);
            let arrival = Vec3::from_array(nav::arrival_base(beacon)).as_dvec3();
            let frame = beacon.frame(to);
            let built = base
                .and_then(|id| ships.iter().find(|s| s.id == id))
                .and_then(|s| s.base);
            let ground = cosmos.nav.ground_of(to);
            let picked = spot
                .filter(|_| cosmos.nav.landable(to))
                .and_then(|dir| Some((dir, cosmos.nav.body(ground)?.2)))
                .map(|(dir, terrain)| {
                    let (face, cell) = terrain.cell_of(dir.map(f64::from));
                    Frame::Ground {
                        body: ground,
                        face,
                        cell,
                    }
                });
            cosmos.shown = system;
            if let Some(site) = built.or(picked) {
                ghost.host = site;
                let back = if built.is_some() { 26.0 } else { 0.0 };
                ghost.at = DVec3::new(0.0, LOW, back);
                face(0.0, if built.is_some() { -0.4 } else { -0.12 });
            } else {
                ghost.host = frame;
                ghost.at = arrival;
                face(if station { std::f32::consts::PI } else { 0.0 }, 0.0);
            }
        }
        Leap::Point(frame, at, stop) => {
            let (place, _) = world(&cosmos.nav, ghost.host, ghost.at, now);
            let from = seen_from(&cosmos.nav, frame, place, now);
            let back = (from - at.as_dvec3()).normalize_or(DVec3::Z);
            cosmos.shown = cosmos.nav.system_of(frame);
            ghost.host = frame;
            ghost.at = at.as_dvec3() + back * f64::from(stop.max(4.0));
            let to = -back.as_vec3();
            face(
                (-to.x).atan2(-to.z),
                to.y.clamp(-1.0, 1.0).asin().clamp(-1.5, 1.5),
            );
        }
    }
    // (Above the ground, wherever that is.)
    if let Frame::Ground { body, .. } = ghost.host
        && let Some((_, _, terrain)) = cosmos.nav.body(body)
    {
        let site = Site::new(terrain, ghost.host);
        let high = f64::from(site.height(ghost.at.x as f32, ghost.at.z as f32));
        ghost.at.y = ghost.at.y.max(high + 3.0);
    }
    true
}

// ---- What is said of it ----

#[derive(Component)]
struct Line;
#[derive(Component, Clone, Copy, PartialEq)]
enum Says {
    Speed,
    Near,
}

fn spawn_line(mut commands: Commands) {
    commands.spawn((
        InGame,
        Line,
        Visibility::Hidden,
        Pickable::IGNORE,
        Node {
            position_type: PositionType::Absolute,
            width: Val::Percent(100.0),
            bottom: Val::Px(16.0),
            justify_content: JustifyContent::Center,
            ..default()
        },
        children![(
            Pickable::IGNORE,
            Node {
                align_items: AlignItems::Center,
                column_gap: Val::Px(12.0),
                ..ui::panel(UiRect::axes(Val::Px(14.0), Val::Px(6.0)))
            },
            ui::veil(ACCENT),
            children![
                ui::kicker(t("SPECTATOR", "SPECTATEUR"), ACCENT),
                (Says::Speed, ui::label("", 14.0, 600, BRIGHT)),
                (Says::Near, ui::label("", 13.0, 500, SOFT)),
            ],
        )],
    ));
}

fn line(
    time: Res<Time>,
    cosmos: Res<Cosmos>,
    ghost: Res<Ghost>,
    mouse: Res<crate::player::Mouse>,
    mut lines: Query<&mut Visibility, With<Line>>,
    mut texts: Query<(&Says, &mut Text)>,
    mut since: Local<f32>,
) {
    for mut seen in &mut lines {
        seen.set_if_neq(ui::shown(ghost.on && !mouse.open));
    }
    *since += time.delta_secs();
    if !ghost.on || *since < 0.12 {
        return;
    }
    *since = 0.0;
    for (says, mut text) in &mut texts {
        let words = match says {
            Says::Speed if ghost.speed < 0.5 => t("Still", "Immobile").to_string(),
            Says::Speed => {
                // (It obeys no law: past light, how many times.)
                let light = ghost.speed / crate::relativity::LIGHT;
                if light >= 1.0 {
                    let of = t("times light", "fois la lumière");
                    format!("{light:.0} {of}")
                } else {
                    let (number, unit) = speed_parts(ghost.speed);
                    format!("{number} {}", unit.to_lowercase())
                }
            }
            Says::Near => ghost
                .near
                .and_then(|(id, clear)| Some((cosmos.nav.beacon(id)?, clear)))
                .map_or(String::new(), |(beacon, clear)| {
                    // (Nothing else of a star's comes so near.)
                    let name = if beacon.anchor == Anchor::Star && clear < 1.0e6 {
                        t("Trading post", "Comptoir")
                    } else {
                        beacon.name(french())
                    };
                    format!("{name} · {}", distance_text(clear))
                }),
        };
        ui::set_text(&mut text, words);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_view_is_the_same_once_level() {
        for (x, y, z) in [(0.3, 1.2, 0.0), (-0.8, -2.5, 0.7), (1.2, 0.1, -2.0)] {
            let view = Quat::from_euler(EulerRot::YXZ, y, x, z);
            let (yaw, pitch, tilt) = level(view);
            let again = tilt * Quat::from_rotation_y(yaw) * Quat::from_rotation_x(pitch);
            assert!(again.angle_between(view) < 1.0e-2, "{view} {again}");
        }
    }

    #[test]
    fn one_goes_along_with_what_is_near() {
        let nav = Nav::new();
        let now = 1.0e6;
        let of = |system: usize| Things {
            of: Some(system),
            all: (nav.beacons_of(system).into_iter())
                .map(|(id, b)| (id, b.anchor))
                .collect(),
        };
        let things = of(nav::SOL);
        let far = Frame::default();
        let with = |place: DVec3| {
            let about = about(&nav, nav::SOL, &things, place, now);
            anchor(&nav, nav::SOL, &about, far, place, now)
        };
        // By the station, then out of its reach.
        let (station, _) = world(&nav, Frame::Station, DVec3::new(0.0, 0.0, 900.0), now);
        assert_eq!(with(station), Frame::Station);
        // Low over a world one can land on, its ground right below.
        let id = (0u32..)
            .zip(&nav.beacons)
            .find(|(id, b)| b.system == nav::SOL && b.anchor.body().is_some() && nav.landable(*id))
            .map(|(id, _)| id)
            .unwrap();
        let (_, body, terrain) = nav.body(id).unwrap();
        let middle = dvec(nav.body_position(nav::SOL, body, now));
        let up = DVec3::new(0.4, 0.3, -0.8).normalize();
        let place = middle + up * (terrain.radius + 20_000.0);
        let host = with(place);
        assert!(matches!(host, Frame::Ground { body, .. } if body == id));
        let local = seen_from(&nav, host, place, now);
        assert!(local.with_y(0.0).length() < 200.0, "{local}");
        assert!(local.y > 5_000.0 && local.y < 40_000.0, "{local}");
        let (back, _) = world(&nav, host, local, now);
        assert!(back.distance(place) < 0.01);
        // Between the worlds, only the star is left.
        let lost = with(DVec3::new(0.0, 3.0e12, 0.0));
        assert!(matches!(lost, Frame::Open { planet: None, .. }));
    }
}
