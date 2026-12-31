//! Out of one's ship in space, floating in one's suit.
//!
//! F at the controls, anywhere there is no deck under the ship: it comes to rest, and its pilot is
//! outside beside it, a visor over their face and thrusters on their back ([`crate::avatar`] draws
//! them, for everyone). The view turns every way, ZQSD, Space and C push along it, Shift pushes
//! harder; let go of, the suit comes to rest by itself, and slowly brings its wearer back level
//! with their ship.
//!
//! Nobody is lost out there: E beside a ship's hull takes its controls, and from anywhere else has
//! the suit fly back to it by itself, round what stands in the way, and board it. It goes no
//! farther than [`rules::SUIT_RANGE`] on its own.
//!
//! In the hangar one falls back on one's feet; over Special's platform, by touching its deck. On
//! foot there with one's ship left outside, E takes one back to it the same way.
//!
//! While one floats, the player's place is that of the body's middle, not of its feet.

use bevy::ecs::system::SystemParam;
use bevy::input::mouse::AccumulatedMouseMotion;
use bevy::math::Affine3A;
use bevy::prelude::*;
use mmo_protocol::nav::Frame;
use mmo_protocol::rules::{self, ASTEROID_CENTER, ASTEROID_RADIUS};
use mmo_protocol::{ClientMessage, MAX_SHIP_DISTANCE, platform};

use crate::asteroid::Asteroid;
use crate::ghost::level;
use crate::graphics::Graphics;
use crate::lang::t;
use crate::net::Connection;
use crate::player::{CameraRig, Footing, Mouse, Player};
use crate::ship::{Helm, INSIDES, Obstacles, Ship, keep_out, obstacles, place_in};
use crate::space::{Cosmos, distance_text, speed_parts};
use crate::station::{Insides, Station};
use crate::travel::{Autopilot, Passage, Phase};
use crate::ui::{self, ACCENT, BRIGHT, GO, Icon, Icons, SOFT, icon, kicker, label};
use crate::voxel::{Grid, Solid, VoxelBody};
use crate::{InGame, Screen, Session, way};

/// Half the body's width and depth, and how far from its middle its feet are.
const HALF: f32 = 0.32;
pub const MIDDLE: f32 = 0.9;
/// Where the eyes are, up the body from its middle.
pub const EYES: f32 = 0.7;
/// How hard the thrusters push, metres a second squared: at ease, and in a hurry.
const PUSH: f32 = 9.0;
const HARD: f32 = 24.0;
/// How the push follows what is asked, the view the mouse, the body the view: shares a second.
const PUSH_LAG: f32 = 6.0;
const SPIN_LAG: f32 = 16.0;
const BODY_LAG: f32 = 5.0;
const LEVEL_LAG: f32 = 0.8;
/// The ship this slow, its pilot may step out.
const AT_REST: f32 = 0.6;
/// Flying back without getting any nearer for so long, one goes through what is in the way: a
/// suit never leaves its wearer out there.
const STUCK: f64 = 8.0;

pub struct SuitPlugin;

impl Plugin for SuitPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Suit>()
            .add_systems(OnEnter(Screen::Playing), (start, spawn_panel))
            .add_systems(Update, read.run_if(in_state(Screen::Playing)));
    }
}

/// What E does for who is out of their ship.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Offer {
    #[default]
    Nothing,
    /// The hull is at hand.
    Board,
    /// Back to the ship, this many metres off.
    Return(f32),
    /// On the way there; E stops it.
    Returning(f32),
}

impl Offer {
    /// What the prompt of E says of it.
    pub fn line(self) -> String {
        let far = |far: f32| distance_text(f64::from(far));
        match self {
            Offer::Nothing => String::new(),
            Offer::Board => t("Get aboard", "Monter à bord").into(),
            Offer::Return(m) => {
                format!(
                    "{}  ·  {}",
                    t("Back to the ship", "Revenir au vaisseau"),
                    far(m)
                )
            }
            Offer::Returning(m) => {
                let on = t("On the way back", "Retour au vaisseau");
                format!("{on}  ·  {}  ·  {}", far(m), t("Stop", "Arrêter"))
            }
        }
    }
}

#[derive(Resource, Default)]
pub struct Suit {
    /// Floating.
    pub on: bool,
    /// Which way one looks, and how the body lies (it follows), in the frame one is in.
    pub look: Quat,
    pub body: Quat,
    pub velocity: Vec3,
    push: Vec3,
    spin: Vec2,
    /// How hard the thrusters blow, from 0 to 1.
    pub thrust: f32,
    /// How far the ship's hull is, if it is there.
    pub away: Option<f32>,
    pub offer: Offer,
    /// The ship that E goes back to, while it offers to.
    pub goal: Option<Entity>,
    /// Since when: the key that let one out does not bring one back in.
    begun: f64,
    /// Asked to step out, the ship not yet at rest.
    leaving: bool,
    /// The ship left, the one to go back to.
    ship: Option<u64>,
    back: Option<Back>,
}

/// On the way back to the ship.
#[derive(Clone, Copy)]
struct Back {
    /// The nearest it was, and since when it is no nearer.
    nearest: f32,
    since: f64,
    /// Its controls were asked for: when, how many times.
    asked: f64,
    tries: u32,
}

impl Back {
    fn begun(now: f64) -> Self {
        Back {
            nearest: f32::INFINITY,
            since: now,
            asked: f64::NEG_INFINITY,
            tries: 0,
        }
    }
}

impl Suit {
    /// Out of the ship flown, once it is at rest.
    pub fn leave(&mut self, helm: &mut Helm, now: f64) {
        self.leaving = true;
        helm.stop = true;
        if helm.velocity.length() > AT_REST {
            helm.said = Some((
                t(
                    "The ship comes to rest, then you step out",
                    "Le vaisseau s'arrête, puis vous sortez",
                )
                .into(),
                now + 3.0,
            ));
        }
    }

    fn float(&mut self, look: Quat, now: f64) {
        *self = Suit {
            on: true,
            begun: now,
            look,
            body: look,
            ship: self.ship,
            ..default()
        };
    }

    /// On one's feet, or in a seat.
    fn end(&mut self) {
        *self = Suit {
            ship: self.ship,
            ..default()
        };
    }
}

/// Whether the player floats in their suit.
pub fn drifting(suit: Res<Suit>) -> bool {
    suit.on
}

fn start(session: Res<Session>, mut suit: ResMut<Suit>) {
    *suit = Suit::default();
    if let Some(turn) = session.welcome.place.and_then(|p| p.drift) {
        suit.float(Quat::from_array(turn).normalize(), 0.0);
    }
}

// ---- What a body meets ----

type Ships<'w, 's> = Query<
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

/// All that is solid where one floats.
#[derive(SystemParam)]
#[allow(clippy::type_complexity)]
pub struct Matter<'w, 's> {
    cosmos: Res<'w, Cosmos>,
    ships: Ships<'w, 's>,
    insides: Query<'w, 's, &'static VoxelBody, (With<Insides>, Without<Ship>)>,
    solids: Query<'w, 's, (&'static Solid, &'static GlobalTransform)>,
    stations: Query<'w, 's, &'static GlobalTransform, With<Station>>,
    rocks: Query<'w, 's, &'static Transform, (With<Asteroid>, Without<Player>, Without<Ship>)>,
}

struct Wall<'a> {
    grid: &'a Grid,
    into: Affine3A,
    bounds: Option<(Vec3, Vec3)>,
}

/// The same, near a point of a frame.
struct Around<'a> {
    walls: Vec<Wall<'a>>,
    balls: Obstacles,
}

impl Matter<'_, '_> {
    /// What is within `reach` of a point; the ship `but` left out.
    fn around(
        &self,
        frame: Frame,
        at: Vec3,
        reach: f32,
        but: Option<Entity>,
        universe: f64,
    ) -> Around<'_> {
        let mut walls: Vec<Wall> = self
            .ships
            .iter()
            .filter(|(e, s, there, _)| {
                Some(*e) != but
                    && s.frame == frame
                    && s.warp.is_none()
                    && there.translation.distance(at) < s.extent + reach
            })
            .map(|(_, _, there, body)| Wall {
                grid: &body.grid,
                into: there.compute_affine().inverse(),
                bounds: None,
            })
            .collect();
        let mut balls = obstacles(&self.cosmos, frame, universe, at);
        if frame == Frame::Station
            && let (Ok(station), Ok(insides)) = (self.stations.single(), self.insides.single())
        {
            walls.push(Wall {
                grid: &insides.grid,
                into: Affine3A::IDENTITY,
                bounds: Some(INSIDES),
            });
            for (solid, global) in &self.solids {
                let into = global.affine().inverse() * station.affine();
                let here = into.transform_point3(at);
                let room = Vec3::splat(reach);
                if here.cmpge(solid.min - room).all() && here.cmple(solid.max + room).all() {
                    walls.push(Wall {
                        grid: &solid.grid,
                        into,
                        bounds: Some((solid.min, solid.max)),
                    });
                }
            }
            // A ship keeps off its highest ground: one's hand may touch the rock.
            if let (Ok(rock), Some(ball)) = (self.rocks.single(), balls.spheres.first_mut()) {
                let off = at - Vec3::from_array(ASTEROID_CENTER);
                let dir = rock.rotation.inverse() * off.normalize_or(Vec3::Y);
                ball.1 = ASTEROID_RADIUS * crate::asteroid::ground(dir) + 0.4;
            }
        }
        Around { walls, balls }
    }
}

impl Around<'_> {
    /// Whether the body there, lying so, is in something.
    fn hits(&self, middle: Vec3, body: Quat) -> bool {
        let along = body * Vec3::Y * (MIDDLE - HALF);
        [middle, middle + along, middle - along].iter().any(|p| {
            self.walls.iter().any(|w| {
                let p = w.into.transform_point3(*p);
                w.grid.solid_in(p - HALF, p + HALF)
            })
        })
    }

    /// How far a way is clear.
    fn free(&self, from: Vec3, dir: Vec3, reach: f32) -> f32 {
        let mut clear = reach;
        for (center, radius) in &self.balls.spheres {
            clear = clear.min(way::to_ball(from, dir, *center, radius + 3.0));
        }
        let (a, b) = dir.any_orthonormal_pair();
        for wall in &self.walls {
            let along = wall.into.transform_vector3(dir);
            for aside in [Vec3::ZERO, a, -a, b, -b] {
                let mut from = wall.into.transform_point3(from + aside * 1.2);
                let mut gone = 0.0;
                if let Some((min, max)) = wall.bounds {
                    let Some((enter, _)) = way::through_box(from, along, min, max) else {
                        continue;
                    };
                    gone = enter;
                    from += along * enter;
                }
                if gone < clear
                    && let Some((cell, _)) = wall.grid.raycast(from, along, clear - gone)
                {
                    let met = gone + (wall.grid.center(cell) - from).dot(along).max(0.0);
                    clear = clear.min(met);
                }
            }
        }
        clear
    }
}

/// How far a point is from a ship's hull.
fn from_hull(ship: &Ship, there: &Transform, at: Vec3) -> f32 {
    let off = there.compute_affine().inverse().transform_point3(at);
    let middle = off.length();
    if middle > ship.extent + 60.0 || ship.probes.is_empty() {
        return (middle - ship.extent).max(0.0);
    }
    let near = |p: &Vec3| p.distance_squared(off);
    ship.probes
        .iter()
        .map(near)
        .fold(f32::INFINITY, f32::min)
        .sqrt()
        .min(middle)
}

/// Whether a ship there may be taken by this player.
fn free_to(ship: &Ship, frame: Frame, name: &str) -> bool {
    ship.frame == frame
        && ship.warp.is_none()
        && ship.base.is_none()
        && ship.pilot.is_none()
        && (!ship.starter || ship.owner == name)
}

/// The ship to go back to from a frame: the one left, else one's own; none in the hangar.
pub fn mine<'a, T>(
    ships: impl Iterator<Item = (&'a Ship, T)>,
    left: Option<u64>,
    frame: Frame,
    name: &str,
    at: impl Fn(&T) -> Vec3,
) -> Option<(&'a Ship, T)> {
    ships
        .filter(|(s, there)| {
            free_to(s, frame, name)
                && (left == Some(s.id) || s.owner == name)
                && !(frame == Frame::Station && rules::in_hangar(at(there).to_array()))
        })
        .min_by_key(|(s, _)| (left != Some(s.id), !s.starter))
}

// ---- Out of the ship ----

/// The ship at rest: its pilot is outside, beside it, where there is room.
#[allow(clippy::too_many_arguments)]
pub fn step_out(
    time: Res<Time>,
    session: Res<Session>,
    connection: Option<Res<Connection>>,
    passage: Res<Passage>,
    matter: Matter,
    mut helm: ResMut<Helm>,
    mut suit: ResMut<Suit>,
    mut players: Query<(&mut Transform, &mut Footing, &mut Visibility), With<Player>>,
) {
    if !suit.leaving {
        return;
    }
    let now = time.elapsed_secs_f64();
    let ship = helm.ship.and_then(|e| matter.ships.get(e).ok());
    let (Some((_, ship, at, _)), Ok((mut body, mut footing, mut seen))) =
        (ship, players.single_mut())
    else {
        suit.leaving = false;
        return;
    };
    let moving = helm.velocity.length() > AT_REST;
    // (Flown again meanwhile, or on its way elsewhere: its pilot stays.)
    if ship.warp.is_some()
        || matches!(ship.frame, Frame::Ground { .. })
        || passage.holds(now)
        || helm.launching() > 0
        || helm.berthing()
        || (moving && !helm.easing)
    {
        suit.leaving = false;
        return;
    }
    if moving {
        return;
    }
    let universe = session.universe_time(&time);
    if crate::dig::bore::carried(&matter.cosmos, ship.frame, at.translation, universe) {
        suit.leaving = false;
        let said = t(
            "The ground turns below: land to step out",
            "Le sol tourne dessous : posez-vous pour sortir",
        );
        helm.said = Some((said.into(), now + 3.0));
        return;
    }
    let reach = ship.extent + 4.0;
    let around = matter.around(ship.frame, at.translation, reach + 4.0, None, universe);
    let (spot, look) = beside(&around, at, reach);
    if let Some(connection) = &connection {
        connection.send(ClientMessage::ShipMoved {
            ship: ship.id,
            place: place_in(at, ship.frame),
        });
        connection.send(ClientMessage::Pilot { ship: None });
    }
    suit.ship = Some(ship.id);
    suit.float(look, now);
    // Pushed off gently.
    suit.velocity = (spot - at.translation).normalize_or_zero() * 0.8;
    *footing = Footing::new(ship.frame);
    body.translation = spot;
    *seen = Visibility::Inherited;
    helm.ship = None;
    helm.velocity = Vec3::ZERO;
    helm.said = Some((
        t("Out in your suit", "Vous voilà dehors, en combinaison").into(),
        now + 2.0,
    ));
}

/// Where one steps out of a ship at `at`, and how one looks: at its side, half toward it.
fn beside(around: &Around, at: &Transform, reach: f32) -> (Vec3, Quat) {
    let up = at.rotation * Vec3::Y;
    let ahead = at.rotation * Vec3::NEG_Z;
    let ways = [
        Vec3::X,
        Vec3::NEG_X,
        Vec3::Y,
        Vec3::NEG_Y,
        Vec3::Z,
        Vec3::NEG_Z,
    ];
    let out = ways.into_iter().find_map(|side| {
        let side = at.rotation * side;
        // From outside in, to its hull; the last place before it.
        let steps = (reach / 0.25) as i32;
        let mut spot = None;
        for k in (0..=steps).rev() {
            let p = at.translation + side * (k as f32 * 0.25);
            if around.hits(p, at.rotation) {
                break;
            }
            spot = Some(p + side * 1.6);
        }
        spot.filter(|p| !around.hits(*p, at.rotation))
            .map(|p| (p, side))
    });
    let (spot, side) = out.unwrap_or((
        at.translation + at.rotation * Vec3::X * reach,
        at.rotation * Vec3::X,
    ));
    let toward = (ahead - side * 0.9).normalize_or(ahead);
    let up = if toward.cross(up).length() > 0.2 {
        up
    } else {
        at.rotation * Vec3::X
    };
    (spot, Transform::default().looking_to(toward, up).rotation)
}

/// The view turned little by little about where it looks, for `up` to be up again: less the more
/// one looks along it.
fn levelled(look: Quat, up: Vec3, share: f32) -> Quat {
    let seen = look.inverse() * up;
    let roll = (-seen.x).atan2(seen.y);
    let flat = seen.xy().length_squared().min(1.0);
    (look * Quat::from_rotation_z(roll * flat * share)).normalize()
}

/// Floating: the view turned by the mouse, the thrusters pushing along it, or flying back to the
/// ship by themselves; stopped by what is solid.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn float(
    time: Res<Time>,
    session: Res<Session>,
    (keys, buttons, motion, mouse, thumbs, graphics): (
        Res<ButtonInput<KeyCode>>,
        Res<ButtonInput<MouseButton>>,
        Res<AccumulatedMouseMotion>,
        Res<Mouse>,
        Res<crate::touch::Thumbs>,
        Res<Graphics>,
    ),
    (ghost, compas, activator, lift): (
        Res<crate::ghost::Ghost>,
        Option<Res<crate::compas::Compas>>,
        Res<crate::logic::Aimed>,
        Res<crate::station::lift::Lift>,
    ),
    connection: Option<Res<Connection>>,
    matter: Matter,
    mut helm: ResMut<Helm>,
    mut suit: ResMut<Suit>,
    mut rig: ResMut<CameraRig>,
    mut autopilot: ResMut<Autopilot>,
    mut players: Query<(&mut Player, &mut Transform, &Footing)>,
) {
    let suit = &mut *suit;
    if ghost.on {
        return;
    }
    let dt = time.delta_secs().min(0.05);
    if helm.ship.is_some() {
        if suit.on {
            suit.end();
        }
        suit.offer = Offer::Nothing;
        suit.goal = None;
        if rig.tilt != Quat::IDENTITY {
            rig.tilt = Quat::IDENTITY;
        }
        return;
    }
    let Ok((mut player, mut at, footing)) = players.single_mut() else {
        return;
    };
    let now = time.elapsed_secs_f64();
    let universe = session.universe_time(&time);
    let name = session.name.as_str();
    let frame = footing.frame;
    let ship = mine(
        matter.ships.iter().map(|(e, s, there, _)| (s, (e, there))),
        suit.ship,
        frame,
        name,
        |(_, there)| there.translation,
    );
    // (A switch or a lift at hand has E first.)
    let wants = keys.just_pressed(KeyCode::KeyE) && !activator.0 && lift.near.is_none();

    if !suit.on {
        // On one's feet again, the horizon comes level.
        if rig.tilt != Quat::IDENTITY {
            let tilt = rig.tilt.slerp(Quat::IDENTITY, 1.0 - (-4.0 * dt).exp());
            rig.tilt = if tilt.angle_between(Quat::IDENTITY) < 0.002 {
                Quat::IDENTITY
            } else {
                tilt.normalize()
            };
        }
        let busy = compas.as_ref().is_some_and(|c| c.active)
            || activator.0
            || lift.near.is_some()
            || helm.asked.is_some()
            || !frame.has_deck()
            || (autopilot.engaged() && !autopilot.on_foot());
        let feet = at.translation;
        let away = ship.filter(|_| !busy).and_then(|(s, (_, there))| {
            let out = out_of_reach(frame, feet, there.translation);
            (out && feet.distance(there.translation) > rules::BOARD_REACH)
                .then(|| from_hull(s, there, feet))
        });
        suit.offer = away.map_or(Offer::Nothing, Offer::Return);
        suit.goal = ship.filter(|_| away.is_some()).map(|(_, (e, _))| e);
        if away.is_some() && (wants || autopilot.on_foot()) {
            at.translation += Vec3::Y * MIDDLE;
            suit.float(
                rig.tilt * Quat::from_rotation_y(rig.yaw) * Quat::from_rotation_x(rig.pitch),
                now,
            );
            suit.body = Quat::from_rotation_y(player.heading);
            suit.back = Some(Back::begun(now));
            player.grounded = false;
        }
        return;
    }

    // (One builds: the suit comes to rest, and the view is the Compas's.)
    if compas.is_some_and(|c| c.active) {
        suit.velocity = Vec3::ZERO;
        suit.push = Vec3::ZERO;
        suit.thrust = 0.0;
        suit.back = None;
        suit.offer = Offer::Nothing;
        player.velocity = Vec3::ZERO;
        return;
    }

    // ---- What is asked ----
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
    let wish = wish.clamp_length_max(1.0);
    let hurry = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    let stop = std::mem::take(&mut helm.stop) || keys.just_pressed(KeyCode::KeyX);
    if suit.back.is_some() && (stop || wish != Vec3::ZERO) {
        suit.back = None;
        autopilot.cancel();
        let off = t("You fly the suit again", "Vous reprenez la main");
        helm.said = Some((off.into(), now + 2.0));
    }
    let hull = ship.map(|(s, (_, there))| from_hull(s, there, at.translation));
    // A trip asked for from out here begins at the ship's controls.
    if autopilot.on_foot() && suit.back.is_none() {
        if ship.is_some() {
            suit.back = Some(Back::begun(now));
        } else {
            autopilot.cancel();
            helm.said = Some((gone(), now + 4.0));
        }
    }
    // The ship whose hull is at hand, to take its controls.
    let beside = matter
        .ships
        .iter()
        .filter(|(_, s, there, _)| {
            free_to(s, frame, name)
                && there.translation.distance(at.translation)
                    < s.extent + rules::SUIT_BOARD + MIDDLE
        })
        .map(|(_, s, there, _)| (from_hull(s, there, at.translation), s.id))
        .filter(|(far, _)| *far < rules::SUIT_BOARD)
        .min_by(|a, b| a.0.total_cmp(&b.0));
    let ask = |helm: &mut Helm, id: u64| {
        if let Some(connection) = &connection {
            // Where one is first, for the server to know the hull is near.
            connection.send(ClientMessage::Moved {
                place: mmo_protocol::Place {
                    position: at.translation.to_array(),
                    heading: 0.0,
                    frame,
                    drift: Some(suit.body.normalize().to_array()),
                },
            });
            helm.ask(connection, id);
        }
    };
    let wants = wants || (keys.just_pressed(KeyCode::KeyF) && now > suit.begun);
    if wants && helm.asked.is_none() {
        if suit.back.take().is_some() {
            autopilot.cancel();
        } else if let Some((_, id)) = beside {
            ask(&mut helm, id);
        } else if ship.is_some() {
            suit.back = Some(Back::begun(now));
        } else {
            helm.said = Some((gone(), now + 4.0));
        }
    }

    // ---- Where to ----
    let speed = if hurry {
        rules::SUIT_FAST
    } else {
        rules::SUIT_SPEED
    };
    let mut wanted = suit.look * wish * speed;
    let mut through = false;
    let mut goal = None;
    if let (Some(mut back), Some((s, (entity, there))), Some(hull)) = (suit.back, ship, hull) {
        if hull < rules::SUIT_BOARD * 0.8 {
            wanted = Vec3::ZERO;
            if now - back.asked > 1.5 {
                back.asked = now;
                back.tries += 1;
                if autopilot.on_foot() {
                    autopilot.phase = Phase::Boarding;
                }
                ask(&mut helm, s.id);
            }
        } else {
            let to = there.translation - at.translation;
            let dir = to.normalize_or(Vec3::NEG_Z);
            let left = (hull - 1.5).max(0.0);
            let fast = (2.0 * HARD * 0.4 * left).sqrt().min(rules::SUIT_FAST) + 0.8;
            if hull < back.nearest - 0.5 {
                back.nearest = hull;
                back.since = now;
            }
            through = now - back.since > STUCK;
            let reach = left.clamp(1.0, 45.0);
            let near = matter.around(frame, at.translation, reach, Some(entity), universe);
            let way = if through {
                None
            } else {
                way::dodge(dir, suit.look * Vec3::NEG_Z, reach, &|way, reach| {
                    near.free(at.translation, way, reach)
                })
            };
            let way = way.unwrap_or(dir);
            wanted = way * fast;
            goal = Some(way);
        }
        suit.back = Some(back);
        if back.tries > 4 {
            suit.back = None;
            autopilot.cancel();
            let refused = t("The controls are refused", "Commandes refusées");
            helm.said = Some((refused.into(), now + 4.0));
        }
    } else if suit.back.is_some() {
        suit.back = None;
        autopilot.cancel();
        helm.said = Some((gone(), now + 4.0));
    }
    // No farther from the ship than it goes back from.
    if let Some((_, (_, there))) = ship {
        let off = at.translation - there.translation;
        let out = off.normalize_or_zero();
        if off.length() > rules::SUIT_RANGE && wanted.dot(out) > 0.0 {
            wanted -= out * wanted.dot(out);
            helm.said = Some((
                t(
                    "The suit goes no farther from the ship",
                    "La combinaison ne va pas plus loin du vaisseau",
                )
                .into(),
                now + 1.5,
            ));
        }
    }

    // ---- The view ----
    let held = mouse.held || buttons.pressed(MouseButton::Right);
    let turned = if held && dt > 0.0 {
        -motion.delta * graphics.mouse() * crate::ship::MOUSE / dt
    } else {
        Vec2::ZERO
    };
    suit.spin = suit.spin.lerp(turned, 1.0 - (-SPIN_LAG * dt).exp());
    suit.look = (suit.look
        * Quat::from_rotation_y(suit.spin.x * dt)
        * Quat::from_rotation_x(suit.spin.y * dt))
    .normalize();
    let up = match ship {
        Some((_, (_, there))) if !frame.has_deck() => there.rotation * Vec3::Y,
        _ => Vec3::Y,
    };
    if let Some(way) = goal
        && suit.spin.length() < 0.05
    {
        // Led back, one looks where one goes.
        let top = suit.look * Vec3::Y;
        let ahead = Transform::default().looking_to(way, top).rotation;
        suit.look = suit.look.slerp(ahead, 1.0 - (-1.8 * dt).exp()).normalize();
    }
    suit.look = levelled(suit.look, up, 1.0 - (-LEVEL_LAG * dt).exp());
    suit.body = suit
        .body
        .slerp(suit.look, 1.0 - (-BODY_LAG * dt).exp())
        .normalize();

    // ---- The thrusters ----
    let most = if hurry || goal.is_some() { HARD } else { PUSH };
    let push = ((wanted - suit.velocity) * 1.8).clamp_length_max(most);
    suit.push = suit.push.lerp(push, 1.0 - (-PUSH_LAG * dt).exp());
    suit.velocity += suit.push * dt;
    suit.thrust = (suit.push.length() / PUSH).min(1.0);
    let step = suit.velocity * dt;

    // ---- What stops it ----
    let around = matter.around(frame, at.translation, step.length() + 3.0, None, universe);
    let mut here = at.translation;
    let mut landed = false;
    if through || around.hits(here, suit.body) {
        here += step;
    } else {
        // (In small steps: nothing is flown through.)
        let steps = (step.length() / 0.2).ceil().max(1.0);
        for _ in 0..steps as u32 {
            for axis in 0..3 {
                let mut moved = here;
                moved[axis] += suit.velocity[axis] * dt / steps;
                if around.hits(moved, suit.body) {
                    landed |= axis == 1 && suit.velocity.y < 0.0;
                    suit.velocity[axis] = 0.0;
                } else {
                    here = moved;
                }
            }
        }
    }
    if !through {
        here = keep_out(&around.balls, 0.6, here, &mut suit.velocity);
    }
    let limit = MAX_SHIP_DISTANCE * 0.99;
    if here.length() > limit {
        here = here.normalize() * limit;
        suit.velocity = Vec3::ZERO;
    }

    // ---- On one's feet again, where something holds one down ----
    let held_down = suit.back.is_none()
        && match frame {
            Frame::Station => rules::in_hangar(here.to_array()),
            _ => frame == Frame::platform() && landed && platform::is_over(here.to_array()),
        };
    if held_down
        && let Some(rise) = (0..=8)
            .map(|k| k as f32 * 0.15)
            .find(|rise| !around.hits(here + Vec3::Y * *rise, Quat::IDENTITY))
    {
        at.translation = here + Vec3::Y * (rise - MIDDLE);
        player.velocity = suit.velocity.clamp_length_max(rules::MAX_WALK_SPEED * 0.5);
        player.grounded = false;
        (rig.yaw, rig.pitch, rig.tilt) = level(suit.look);
        player.heading = rig.yaw;
        suit.end();
        return;
    }
    at.translation = here;
    player.velocity = suit.velocity;
    player.grounded = false;
    (rig.yaw, rig.pitch, rig.tilt) = (0.0, 0.0, suit.look);
    suit.away = hull;
    suit.goal = ship.map(|(_, (e, _))| e);
    suit.offer = match (suit.back, beside, hull) {
        (Some(_), _, Some(far)) => Offer::Returning(far),
        (_, Some(_), _) => Offer::Board,
        (_, _, Some(far)) => Offer::Return(far),
        _ => Offer::Nothing,
    };
}

fn gone() -> String {
    t(
        "Your ship is not here: R has one made here",
        "Votre vaisseau n'est pas ici : R en fait venir un",
    )
    .into()
}

/// Whether one's ship, left outside, cannot be walked to from there.
fn out_of_reach(frame: Frame, feet: Vec3, ship: Vec3) -> bool {
    if frame == Frame::Station {
        let inside = mmo_protocol::deck::deck().on_grid(feet.x, feet.z);
        rules::in_hangar(feet.to_array()) || !(inside || crate::station::halls::within(feet))
    } else {
        (ship.y - feet.y).abs() > 6.0
    }
}

// ---- What the suit shows ----

#[derive(Component)]
struct Panel;

#[derive(Component, Clone, Copy)]
enum Reads {
    Speed,
    Unit,
    Away,
}

fn spawn_panel(mut commands: Commands, icons: Res<Icons>) {
    commands
        .spawn((
            InGame,
            Panel,
            Visibility::Hidden,
            Pickable::IGNORE,
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(0.0),
                right: Val::Px(0.0),
                bottom: Val::Px(16.0),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                row_gap: Val::Px(8.0),
                ..default()
            },
        ))
        .with_children(|bottom| {
            bottom
                .spawn((
                    Node {
                        align_items: AlignItems::Center,
                        column_gap: Val::Px(16.0),
                        ..ui::panel(UiRect::axes(Val::Px(18.0), Val::Px(8.0)))
                    },
                    ui::paper(ACCENT),
                    crate::tips::Tip::new(
                        t("In the suit", "En combinaison"),
                        t(
                            "Your speed, and how far your ship's hull is. The suit flies back to \
                             it by itself when asked: one is never lost.",
                            "Votre vitesse, et la distance de la coque du vaisseau. La combinaison \
                             y revient toute seule si on le demande : on n'est jamais perdu.",
                        ),
                    )
                    .key("E"),
                ))
                .with_children(|desk| {
                    desk.spawn(icon(&icons, Icon::Person, 20.0, ACCENT));
                    desk.spawn((
                        Node {
                            width: Val::Px(64.0),
                            flex_direction: FlexDirection::Column,
                            align_items: AlignItems::Center,
                            ..default()
                        },
                        children![
                            (
                                Reads::Speed,
                                label("", 26.0, 700, BRIGHT),
                                TextLayout::no_wrap(),
                                bevy::text::LineHeight::RelativeToFont(1.0),
                            ),
                            (Reads::Unit, kicker("", SOFT)),
                        ],
                    ));
                    desk.spawn(icon(&icons, Icon::Ship, 20.0, GO));
                    desk.spawn((
                        Node {
                            width: Val::Px(74.0),
                            ..default()
                        },
                        children![(
                            Reads::Away,
                            label("", 18.0, 700, BRIGHT),
                            TextLayout::no_wrap(),
                        )],
                    ));
                });
        });
}

fn read(
    suit: Res<Suit>,
    ghost: Res<crate::ghost::Ghost>,
    mut panels: Query<&mut Visibility, With<Panel>>,
    mut texts: Query<(&Reads, &mut Text)>,
) {
    let on = suit.on && !ghost.on;
    for mut seen in &mut panels {
        seen.set_if_neq(ui::shown(on));
    }
    if !on {
        return;
    }
    let (speed, unit) = speed_parts(f64::from(suit.velocity.length()));
    for (reads, mut text) in &mut texts {
        let said = match reads {
            Reads::Speed => speed.clone(),
            Reads::Unit => unit.to_string(),
            Reads::Away => suit
                .away
                .map_or_else(|| "–".into(), |far| distance_text(f64::from(far))),
        };
        ui::set_text(&mut text, said);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::voxel::Finish;

    /// A hull of 3 by 2 by 5 metres about its core.
    fn hull() -> Grid {
        let mut grid = Grid::new(0.25);
        let steel = grid.paint([0.5, 0.5, 0.5], Finish::Matte);
        for z in -10..10 {
            for y in -4..4 {
                for x in -6..6 {
                    grid.set(IVec3::new(x, y, z), steel);
                }
            }
        }
        grid
    }

    fn around<'a>(grid: &'a Grid, at: &Transform) -> Around<'a> {
        Around {
            walls: vec![Wall {
                grid,
                into: at.compute_affine().inverse(),
                bounds: None,
            }],
            balls: Obstacles::default(),
        }
    }

    #[test]
    fn one_steps_out_beside_the_hull_and_sees_the_ship() {
        let grid = hull();
        let at = Transform::from_xyz(40.0, -3.0, 7.0).with_rotation(Quat::from_euler(
            EulerRot::YXZ,
            0.7,
            0.4,
            2.0,
        ));
        let around = around(&grid, &at);
        let (spot, look) = beside(&around, &at, 10.0);
        assert!(!around.hits(spot, at.rotation));
        let far = spot.distance(at.translation);
        assert!((2.5..5.5).contains(&far), "{far}");
        // The ship is ahead, to one side.
        let toward = (at.translation - spot).normalize();
        let ahead = (look * Vec3::NEG_Z).dot(toward);
        assert!((0.4..0.95).contains(&ahead), "{ahead}");
    }

    #[test]
    fn a_wall_is_seen_ahead_and_a_body_does_not_fit_in_it() {
        let grid = hull();
        let at = Transform::from_xyz(0.0, 0.0, -20.0);
        let around = around(&grid, &at);
        let clear = around.free(Vec3::ZERO, Vec3::NEG_Z, 40.0);
        assert!((16.0..19.0).contains(&clear), "{clear}");
        assert_eq!(around.free(Vec3::ZERO, Vec3::X, 40.0), 40.0);
        assert!(around.hits(Vec3::new(0.0, 0.0, -18.0), Quat::IDENTITY));
        // Lying along the hull one fits nearer than standing out from it.
        let near = Vec3::new(0.0, 1.5, -20.0);
        assert!(around.hits(near, Quat::IDENTITY));
        assert!(!around.hits(near, Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)));
    }

    #[test]
    fn the_horizon_comes_back_without_turning_the_look_away() {
        let up = Vec3::new(0.2, 0.9, -0.3).normalize();
        let mut look = Quat::from_euler(EulerRot::YXZ, 1.0, 0.5, 2.6);
        let ahead = look * Vec3::NEG_Z;
        for _ in 0..600 {
            look = levelled(look, up, 0.05);
        }
        assert!((look * Vec3::NEG_Z).distance(ahead) < 1e-2);
        let seen = look.inverse() * up;
        assert!(seen.x.abs() < 1e-2 && seen.y > 0.0, "{seen}");
    }
}
