//! The war as a pilot lives it ([`mmo_protocol::arms`], [`mmo_protocol::fronts`]): weapons drawn
//! (R), the target nearest the nose, bolts, beams and missiles, what they do to ships, what wrecks
//! leave.
//!
//! The bolts and beams of the ship one flies fly here: this game says what they met, and the server
//! believes it or not. Everything else is only drawn from what the server tells: the others' shots,
//! the missiles, the voxels torn off, the ends of ships.
//!
//! `hud.rs` is what is written over it: how the ship is, whom one aims at, the front's line. `front.rs` is
//! the page of the war in the navigation.

pub mod front;
mod hud;

use std::collections::HashMap;

use bevy::prelude::*;
use mmo_protocol::arms::{self, Arm, Loadout, SIDES, Side, Vitals, Zone};
use mmo_protocol::fronts::{self, Line};
use mmo_protocol::logic::{Kind, way_of};
use mmo_protocol::nav::Frame;
use mmo_protocol::procgen::Rng;
use mmo_protocol::rules;
use mmo_protocol::{ClientMessage, ServerMessage, Service, Wreck};

use crate::device::{ScreenMaterial, beam_color};
use crate::hud::{Toast, Toasts};
use crate::lang::{french, t};
use crate::net::Connection;
use crate::player::Mouse;
use crate::ship::{Helm, Helmed, Obstacles, Ship};
use crate::space::{Cosmos, Focus, Step};
use crate::travel::Autopilot;
use crate::ui::{GO, Icon, SOFT, WARM};
use crate::voxel::{AIR, Faces, VoxelBody};
use crate::{InGame, Screen, Session, way};

/// Draws the weapons, and puts them away.
pub const KEY: KeyCode = KeyCode::KeyR;
/// What means harm.
pub const FOE: Color = Color::srgb(0.98, 0.47, 0.42);

/// How far off a target is looked for, metres, and how far from the nose (the cosine).
const SIGHT: f32 = 5_000.0;
const CONE: f32 = 0.86;
/// The guns turn this much toward the target by themselves (the cosines): with a mouse, and with a
/// thumb, that is not as precise.
const HELP: f32 = 0.9965;
const HELP_THUMB: f32 = 0.985;
/// Seconds the nose is kept on a target before a missile goes after it.
const LOCKING: f32 = 0.8;
/// Bolts and bits drawn at once, at most: more are not missed.
const MOST_BOLTS: usize = 160;
const MOST_BITS: usize = 220;
/// Steps a flash fades by, each with a material of its own.
const FADES: usize = 6;

pub struct WarPlugin;

impl Plugin for WarPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<War>()
            .add_plugins((hud::HudPlugin, front::FrontPlugin))
            .add_systems(Startup, look)
            .add_systems(OnEnter(Screen::Playing), begin)
            .add_systems(
                Update,
                (hear, stand, aim, shoot, bolts, rockets, fade, salvage)
                    .chain()
                    .after(Step::Physics)
                    .run_if(in_state(Screen::Playing)),
            );
    }
}

/// What is known of a ship that fights.
#[derive(Clone)]
pub struct Known {
    pub of: Loadout,
    pub now: Vitals,
    /// Where its weapons are, in its frame, for each kind.
    muzzles: [Vec<Vec3>; 4],
    /// The shape of its body then.
    shape: u32,
}

/// What was heard, each counted (`sound/mod.rs` listens).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Heard {
    Cannon,
    Lance,
    Missile,
    Shield,
    Hull,
    Blast,
    Locked,
    Far,
}

#[derive(Resource)]
pub struct War {
    pub news: Vec<ServerMessage>,
    pub known: HashMap<u64, Known>,
    pub lines: Vec<Line>,
    pub service: Service,
    wrecks: HashMap<u64, (Wreck, Option<Entity>)>,
    /// Whom the weapons are for, where to shoot for it to be hit, how sure a missile is (1: it
    /// goes).
    pub target: Option<Entity>,
    pub lead: Option<Vec3>,
    pub lock: f32,
    /// How each ship moves, from where it was.
    moves: HashMap<Entity, (Vec3, Vec3)>,
    ready: [f64; 4],
    pub heard: [u32; 8],
    /// From where one was hit lately, in one's frame, and when.
    pub hurt: Vec<(Vec3, f64)>,
    /// When one last hit someone.
    pub landed: f64,
    /// Who destroyed the ship one flew.
    pub killer: Option<String>,
    rng: Rng,
}

impl Default for War {
    fn default() -> Self {
        War {
            news: Vec::new(),
            known: HashMap::new(),
            lines: Vec::new(),
            service: Service::default(),
            wrecks: HashMap::new(),
            target: None,
            lead: None,
            lock: 0.0,
            moves: HashMap::new(),
            ready: [0.0; 4],
            heard: [0; 8],
            hurt: Vec::new(),
            landed: f64::NEG_INFINITY,
            killer: None,
            rng: Rng::new(9),
        }
    }
}

impl War {
    fn sounds(&mut self, what: Heard) {
        self.heard[what as usize] += 1;
    }

    /// What a ship fights with, counted again when its shape changed.
    fn know(&mut self, ship: &Ship, body: &VoxelBody) -> &mut Known {
        let shape = body.shape();
        let old = self.known.get(&ship.id);
        if old.is_none_or(|k| k.shape != shape) {
            let (of, muzzles) = counted(ship, body);
            let now = old.map_or(Vitals::full(&of), |k| k.now);
            self.known.insert(
                ship.id,
                Known {
                    of,
                    now,
                    muzzles,
                    shape,
                },
            );
        }
        self.known.get_mut(&ship.id).expect("just put there")
    }

    fn any(&mut self) -> Vec3 {
        let mut one = || self.rng.range(-1.0, 1.0);
        Vec3::new(one(), one(), one())
    }
}

/// A ship's weapons and where they are, as the server counts them.
fn counted(ship: &Ship, body: &VoxelBody) -> (Loadout, [Vec<Vec3>; 4]) {
    let mut muzzles: [Vec<Vec3>; 4] = Default::default();
    if ship.starter {
        // (There is no block for them on its hull: under its wings.)
        let of = Loadout::given(ship.design, ship.count.saturating_sub(1));
        for (k, at) in muzzles.iter_mut().enumerate() {
            for n in 0..of.arms[k] {
                let side = if n % 2 == 0 { 1.0 } else { -1.0 };
                let out = 0.3 - 0.1 * (n / 2) as f32;
                at.push(Vec3::new(side * out, -0.05, -0.35) * ship.extent);
            }
        }
        return (of, muzzles);
    }
    let of = Loadout::of(body.grid.voxels().map(|(at, v)| (at.to_array(), v)));
    for (at, voxel) in body.grid.voxels() {
        if let Some(arm) = Kind::of(voxel).and_then(Arm::of)
            && way_of(voxel).is_none_or(|way| way == arms::AHEAD)
            && muzzles[arm.index()].len() < of.has(arm) as usize
        {
            muzzles[arm.index()].push(body.grid.center(at));
        }
    }
    (of, muzzles)
}

/// What it is drawn with.
#[derive(Resource)]
struct Look {
    bolt: Handle<Mesh>,
    ball: Handle<Mesh>,
    cube: Handle<Mesh>,
    beam: Handle<Mesh>,
    ours: Handle<StandardMaterial>,
    theirs: Handle<StandardMaterial>,
    light: Handle<ScreenMaterial>,
    /// Fire, and a shield struck, from bright to nothing.
    fire: [Handle<StandardMaterial>; FADES],
    shield: [Handle<StandardMaterial>; FADES],
    metal: Handle<StandardMaterial>,
    ember: Handle<StandardMaterial>,
    smoke: Handle<StandardMaterial>,
    crate_: Handle<StandardMaterial>,
}

/// A bolt under way.
#[derive(Component)]
struct Bolt {
    way: Vec3,
    speed: f32,
    left: f32,
    /// One's own: of which weapon.
    mine: Option<Arm>,
    of: Entity,
}

/// A missile, drawn as the server flies it.
#[derive(Component)]
struct Rocket {
    target: u64,
    way: Vec3,
    left: f32,
    puff: f32,
}

/// Light that grows and goes.
#[derive(Component)]
struct Flash {
    age: f32,
    lasts: f32,
    size: (f32, f32),
    shield: bool,
}

/// A bit of a ship, or a puff: it drifts, turns and shrinks away.
#[derive(Component)]
struct Bit {
    speed: Vec3,
    spin: Vec3,
    age: f32,
    lasts: f32,
    size: f32,
}

/// A beam, there a moment.
#[derive(Component)]
struct Ray(f32);

/// What floats where a ship ended.
#[derive(Component)]
struct Crate(Vec3);

fn look(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut screens: ResMut<Assets<ScreenMaterial>>,
) {
    let mut glow = |color: LinearRgba| {
        materials.add(StandardMaterial {
            base_color: color.into(),
            alpha_mode: AlphaMode::Add,
            unlit: true,
            ..default()
        })
    };
    let faded = |k: usize, [r, g, b]: [f32; 3]| {
        let left = (1.0 - k as f32 / FADES as f32).powf(1.5);
        LinearRgba::new(r * left, g * left, b * left, 1.0)
    };
    let fire = std::array::from_fn(|k| glow(faded(k, [5.0, 1.9, 0.5])));
    let shield = std::array::from_fn(|k| glow(faded(k, [0.12, 0.24, 0.6])));
    let ours = glow(LinearRgba::rgb(5.0, 2.6, 0.7));
    let theirs = glow(LinearRgba::rgb(5.0, 0.7, 1.1));
    let ember = glow(LinearRgba::rgb(4.0, 1.4, 0.3));
    let mut matter = |color: Color, light: LinearRgba| {
        materials.add(StandardMaterial {
            base_color: color,
            emissive: light,
            perceptual_roughness: 0.8,
            ..default()
        })
    };
    let metal = matter(Color::srgb(0.5, 0.52, 0.58), LinearRgba::BLACK);
    let smoke = matter(
        Color::srgb(0.75, 0.74, 0.8),
        LinearRgba::rgb(0.05, 0.05, 0.06),
    );
    let crate_ = matter(
        Color::srgb(0.95, 0.75, 0.4),
        LinearRgba::rgb(0.5, 0.3, 0.08),
    );
    commands.insert_resource(Look {
        // (All a metre long, or wide.)
        bolt: meshes.add(Cuboid::new(1.0, 1.0, 1.0)),
        ball: meshes.add(Sphere::new(1.0).mesh().ico(3).expect("not too fine")),
        cube: meshes.add(Cuboid::new(1.0, 1.0, 1.0)),
        beam: meshes.add(tube()),
        light: screens.add(ScreenMaterial {
            added: true,
            ..default()
        }),
        ours,
        theirs,
        fire,
        shield,
        metal,
        ember,
        smoke,
        crate_,
    });
}

/// A lance's beam: a metre long along z, a metre round its middle.
fn tube() -> Mesh {
    let color = beam_color([1.9, 0.25, 0.3, 1.0], Kind::Push);
    let mut faces = Faces::default();
    let round = |k: usize| {
        let (s, c) = (k as f32 / 12.0 * std::f32::consts::TAU).sin_cos();
        Vec3::new(c, s, 0.0)
    };
    for k in 0..12 {
        let (a, b) = (round(k), round(k + 1));
        faces.smooth(
            [a, b, b + Vec3::Z, a + Vec3::Z],
            [a, b, b, a],
            color,
            [Vec2::ZERO, Vec2::X, Vec2::ONE, Vec2::Y],
        );
    }
    faces.build()
}

fn begin(session: Res<Session>, mut war: ResMut<War>) {
    // (What was told since the welcome is kept.)
    let news = std::mem::take(&mut war.news);
    *war = War {
        news,
        lines: session.welcome.fronts.clone(),
        service: session.welcome.service,
        wrecks: (session.welcome.wrecks.iter())
            .map(|w| (w.id, (*w, None)))
            .collect(),
        ..default()
    };
}

/// What a side, or a player, is called: the server's names for the sides are its own.
fn called(name: &str) -> String {
    (SIDES.iter().find(|s| s.owner() == name))
        .map_or(name.to_string(), |s| s.power().name(french()).to_string())
}

/// The colour of a side.
pub fn color_of(side: Side) -> Color {
    let [r, g, b] = side.power().color;
    Color::srgb(r, g, b)
}

/// What draws the effects, in the frame the view is in.
struct Painter<'a, 'w, 's> {
    commands: &'a mut Commands<'w, 's>,
    look: &'a Look,
    frame: Entity,
    bits: usize,
}

impl Painter<'_, '_, '_> {
    fn flash(&mut self, at: Vec3, size: (f32, f32), lasts: f32) {
        self.commands.spawn((
            InGame,
            Flash {
                age: 0.0,
                lasts,
                size,
                shield: false,
            },
            Mesh3d(self.look.ball.clone()),
            MeshMaterial3d(self.look.fire[0].clone()),
            Transform::from_translation(at).with_scale(Vec3::splat(size.0)),
            bevy::light::NotShadowCaster,
            ChildOf(self.frame),
        ));
    }

    fn bit(&mut self, material: &Handle<StandardMaterial>, at: Vec3, bit: Bit) {
        if self.bits >= MOST_BITS {
            return;
        }
        self.bits += 1;
        self.commands.spawn((
            InGame,
            Mesh3d(self.look.cube.clone()),
            MeshMaterial3d(material.clone()),
            Transform::from_translation(at).with_scale(Vec3::splat(bit.size)),
            bit,
            bevy::light::NotShadowCaster,
            ChildOf(self.frame),
        ));
    }

    /// Bits thrown all round.
    fn burst(&mut self, war: &mut War, at: Vec3, drift: Vec3, count: usize, speed: f32) {
        let look = self.look;
        for k in 0..count {
            let material = if k % 3 == 0 { &look.metal } else { &look.ember };
            let bit = Bit {
                speed: drift + war.any() * speed,
                spin: war.any() * 5.0,
                age: 0.0,
                lasts: 0.7 + 1.1 * war.rng.unit(),
                size: 0.25 + 0.3 * war.rng.unit(),
            };
            self.bit(material, at, bit);
        }
    }

    fn bolt(&mut self, from: Vec3, bolt: Bolt) {
        let ours = bolt.mine.is_some();
        self.commands.spawn((
            InGame,
            Mesh3d(self.look.bolt.clone()),
            MeshMaterial3d(if ours {
                self.look.ours.clone()
            } else {
                self.look.theirs.clone()
            }),
            Transform::from_translation(from)
                .with_rotation(Quat::from_rotation_arc(Vec3::Z, bolt.way))
                .with_scale(Vec3::new(0.24, 0.24, 9.0)),
            bolt,
            bevy::light::NotShadowCaster,
            ChildOf(self.frame),
        ));
    }

    fn ray(&mut self, from: Vec3, to: Vec3) {
        let way = to - from;
        self.commands.spawn((
            InGame,
            Ray(0.2),
            Mesh3d(self.look.beam.clone()),
            MeshMaterial3d(self.look.light.clone()),
            Transform::from_translation(from)
                .with_rotation(Quat::from_rotation_arc(Vec3::Z, way.normalize_or(Vec3::Z)))
                .with_scale(Vec3::new(0.3, 0.3, way.length().max(0.1))),
            bevy::light::NotShadowCaster,
            ChildOf(self.frame),
        ));
    }

    fn rocket(&mut self, from: Vec3, way: Vec3, target: u64) {
        self.commands.spawn((
            InGame,
            Rocket {
                target,
                way,
                left: Arm::Missile.shot().reach / arms::MISSILE_SPEED,
                puff: 0.0,
            },
            Mesh3d(self.look.cube.clone()),
            MeshMaterial3d(self.look.metal.clone()),
            Transform::from_translation(from)
                .with_rotation(Quat::from_rotation_arc(Vec3::Z, way))
                .with_scale(Vec3::new(0.35, 0.35, 2.2)),
            bevy::light::NotShadowCaster,
            ChildOf(self.frame),
        ));
    }
}

/// From where so many weapons of a kind shoot, in the ship's place's frame.
fn from_muzzles(known: &Known, arm: Arm, at: &Transform, shots: u32) -> Vec<Vec3> {
    let of = &known.muzzles[arm.index()];
    (0..shots as usize)
        .map(|k| match of.get(k % of.len().max(1)) {
            Some(muzzle) => at.transform_point(*muzzle),
            None => at.translation,
        })
        .collect()
}

/// What the server told of the war.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn hear(
    mut commands: Commands,
    time: Res<Time>,
    session: Res<Session>,
    look: Res<Look>,
    focus: Res<Focus>,
    cosmos: Res<Cosmos>,
    mut war: ResMut<War>,
    mut helm: ResMut<Helm>,
    mut autopilot: ResMut<Autopilot>,
    mut toasts: ResMut<Toasts>,
    mut ships: Query<(
        Entity,
        &mut Ship,
        &mut VoxelBody,
        &Transform,
        Option<&ChildOf>,
    )>,
    flying: Query<(Entity, &Rocket, &Transform), Without<Ship>>,
    (shooting, bits): (Query<(), With<Bolt>>, Query<(), With<Bit>>),
) {
    if war.news.is_empty() {
        return;
    }
    let war = &mut *war;
    let now = time.elapsed_secs_f64();
    let mut painter = Painter {
        commands: &mut commands,
        look: &look,
        frame: focus.0.unwrap_or(Entity::PLACEHOLDER),
        bits: bits.iter().len(),
    };
    let mut bolts = shooting.iter().len();
    let mut gone: Vec<Entity> = Vec::new();
    for message in std::mem::take(&mut war.news) {
        // Those one could see: in the frame the view is in.
        let find = |id: u64| {
            (ships.iter())
                .find(|(_, s, ..)| s.id == id)
                .map(|(e, s, _, at, parent)| {
                    let here = focus.0.is_some() && parent.map(|p| p.parent()) == focus.0;
                    (e, *at, s.extent, here && s.warp.is_none())
                })
        };
        // The missile after a ship nearest to it.
        let after = |id: u64, at: Vec3, gone: &[Entity]| {
            (flying.iter())
                .filter(|(e, r, _)| r.target == id && !gone.contains(e))
                .map(|(e, _, there)| (e, there.translation))
                .min_by(|a, b| a.1.distance(at).total_cmp(&b.1.distance(at)))
        };
        match message {
            ServerMessage::Shot {
                ship,
                arm,
                shots,
                way,
                target,
            } => {
                let Some((entity, at, _, true)) = find(ship) else {
                    continue;
                };
                let mine = helm.ship == Some(entity);
                let to = Vec3::from_array(way).normalize_or(Vec3::NEG_Z);
                if arm == Arm::Turret && target.is_none() {
                    // It brought a missile down.
                    if let Some((rocket, there)) = after(ship, at.translation, &gone) {
                        gone.push(rocket);
                        painter.flash(there, (0.5, 4.0), 0.35);
                    }
                }
                // (One's own are there already.)
                if mine && matches!(arm, Arm::Cannon | Arm::Lance) {
                    continue;
                }
                let Ok((_, s, body, ..)) = ships.get(entity) else {
                    continue;
                };
                let from = from_muzzles(war.know(s, body), arm, &at, shots.min(6));
                match arm {
                    Arm::Missile => {
                        let Some(target) = target else {
                            continue;
                        };
                        let aside = at.rotation * Vec3::new(1.0, 0.3, 0.0);
                        for (k, from) in from.into_iter().enumerate() {
                            let apart = 0.12 * (k as f32 - (shots - 1) as f32 / 2.0);
                            painter.rocket(from, (to + aside * apart).normalize(), target);
                        }
                        war.sounds(if mine { Heard::Missile } else { Heard::Far });
                    }
                    Arm::Lance => {
                        let there = target.and_then(find).map(|(_, at, ..)| at.translation);
                        let reach = arm.shot().reach;
                        for from in from.into_iter().take(3) {
                            let end = there.unwrap_or(from + to * reach);
                            painter.ray(from, end);
                        }
                        war.sounds(Heard::Far);
                    }
                    Arm::Cannon | Arm::Turret => {
                        let shot = arm.shot();
                        for from in from {
                            if bolts >= MOST_BOLTS {
                                break;
                            }
                            bolts += 1;
                            painter.bolt(
                                from,
                                Bolt {
                                    way: to,
                                    speed: shot.speed.unwrap_or(1_000.0),
                                    left: shot.reach,
                                    mine: None,
                                    of: entity,
                                },
                            );
                        }
                        war.sounds(Heard::Far);
                    }
                }
            }
            ServerMessage::Struck {
                ship,
                by,
                arm,
                at,
                vitals,
                torn,
            } => {
                let Some((entity, place, extent, here)) = find(ship) else {
                    continue;
                };
                let from = by.and_then(find).map(|(_, at, ..)| at.translation);
                let ours = by.and_then(find).is_some_and(|b| helm.ship == Some(b.0));
                let mine = helm.ship == Some(entity);
                let there = place.transform_point(Vec3::from_array(at));
                if let Ok((_, s, mut body, ..)) = ships.get_mut(entity) {
                    for cell in &torn {
                        body.set(IVec3::from_array(*cell), AIR);
                    }
                    war.know(&s, &body).now = vitals;
                }
                if arm == Arm::Missile
                    && let Some((rocket, _)) = after(ship, there, &gone)
                {
                    gone.push(rocket);
                    if here {
                        painter.flash(there, (1.0, 11.0), 0.5);
                    }
                }
                if ours {
                    war.landed = now;
                }
                if mine {
                    let much = if arm == Arm::Missile { 1.0 } else { 0.35 };
                    helm.shake = (helm.shake + much).min(1.0);
                    if let Some(from) = from {
                        war.hurt.push((from, now));
                    }
                }
                if !here {
                    continue;
                }
                if vitals.shield > 0.0 {
                    painter.commands.spawn((
                        InGame,
                        Flash {
                            age: 0.0,
                            lasts: 0.35,
                            size: (extent * 1.12, extent * 1.18),
                            shield: true,
                        },
                        Mesh3d(look.ball.clone()),
                        MeshMaterial3d(look.shield[0].clone()),
                        Transform::from_scale(Vec3::splat(extent * 1.12)),
                        bevy::light::NotShadowCaster,
                        ChildOf(entity),
                    ));
                } else {
                    let count = 3 + torn.len().min(9);
                    painter.burst(war, there, Vec3::ZERO, count, 16.0);
                    painter.flash(there, (0.3, 2.2), 0.22);
                }
                if mine || ours {
                    war.sounds(if vitals.shield > 0.0 {
                        Heard::Shield
                    } else {
                        Heard::Hull
                    });
                }
            }
            ServerMessage::Vitals { ship, vitals } => {
                if let Some((entity, ..)) = find(ship)
                    && let Ok((_, s, body, ..)) = ships.get(entity)
                {
                    war.know(s, body).now = vitals;
                }
            }
            ServerMessage::Wrecked {
                ship,
                by,
                place,
                back,
            } => {
                war.known.remove(&ship);
                let found = find(ship);
                let there = Vec3::from_array(place.position);
                // (A ship of the war is gone already: where it was is where the others are.)
                let here = match found {
                    Some((.., here)) => here,
                    None => ships.iter().any(|(_, s, _, _, parent)| {
                        s.frame == place.frame
                            && focus.0.is_some()
                            && parent.map(|p| p.parent()) == focus.0
                    }),
                };
                if here {
                    let wide = found.map_or(8.0, |f| f.2).clamp(5.0, 40.0);
                    painter.flash(there, (wide * 0.4, wide * 2.6), 0.9);
                    painter.flash(there, (wide * 0.2, wide * 1.3), 0.45);
                    painter.burst(war, there, Vec3::ZERO, 34, 42.0);
                    war.sounds(Heard::Blast);
                }
                let Some((entity, ..)) = found else {
                    continue;
                };
                if let Ok((_, mut s, ..)) = ships.get_mut(entity) {
                    s.wrecked = back.is_some();
                }
                if helm.ship == Some(entity)
                    && let Some(back) = back
                {
                    helm.wrecked = Some(now + back);
                    helm.shake = 1.0;
                    helm.armed = false;
                    autopilot.cancel();
                    war.killer = by.as_deref().map(called);
                }
            }
            ServerMessage::Wreck { wreck } => {
                war.wrecks.insert(wreck.id, (wreck, None));
            }
            ServerMessage::WreckGone { wreck, by } => {
                let Some((was, entity)) = war.wrecks.remove(&wreck) else {
                    continue;
                };
                if let Some(entity) = entity {
                    painter.commands.entity(entity).try_despawn();
                }
                if by.and_then(find).is_some_and(|b| helm.ship == Some(b.0)) {
                    helm.said = Some((
                        format!("+{} {}", was.ore, t("ore salvaged", "minerai récupéré")),
                        now + 4.0,
                    ));
                }
            }
            ServerMessage::Fronts { lines, taken } => {
                war.lines = lines;
                if let Some(front) = taken.map(usize::from)
                    && let (Some(line), Some(beacon)) = (
                        war.lines.get(front),
                        (fronts::beacons(&cosmos.nav).get(front).copied().flatten())
                            .and_then(|id| cosmos.nav.beacon(id)),
                    )
                {
                    let holder = line.holder(front);
                    toasts.say(Toast {
                        icon: Icon::Star,
                        kicker: t("A FRONT HAS FALLEN", "UN FRONT EST TOMBÉ"),
                        title: format!(
                            "{}  ·  {}",
                            beacon.name(french()),
                            holder.power().name(french())
                        ),
                        color: color_of(holder),
                    });
                }
            }
            ServerMessage::Service { service, paid } => {
                let was = std::mem::replace(&mut war.service, service);
                if let Some(paid) = paid {
                    toasts.say(Toast {
                        icon: Icon::Target,
                        kicker: t("SHIP DESTROYED", "VAISSEAU DÉTRUIT"),
                        title: if paid > 0 {
                            format!("+{paid} photons")
                        } else {
                            t("Nobody pays for that one", "Personne ne paie pour celui-là")
                                .to_string()
                        },
                        color: GO,
                    });
                }
                let new = fronts::rank(service.merit);
                if was.side == service.side && new > fronts::rank(was.merit) {
                    toasts.say(Toast {
                        icon: Icon::Star,
                        kicker: t("PROMOTED", "PROMOTION"),
                        title: fronts::rank_name(service.merit, french()).to_string(),
                        color: WARM,
                    });
                }
            }
            _ => {}
        }
    }
    for entity in gone {
        commands.entity(entity).try_despawn();
    }
    let known = session.welcome.fronts.len();
    war.lines
        .resize(known.max(fronts::FRONTS.len()), Line::default());
}

/// Whether a ship is a foe of the player's, for sure: one of the war against theirs.
pub fn is_foe(ship: &Ship, service: &Service, cosmos: &Cosmos) -> bool {
    let front = fronts::at(&cosmos.nav, ship.frame);
    (ship.side).is_some_and(|side| fronts::foes(side, service.side, front))
}

/// The weapons drawn or put away, the law where one comes, the ship back after its end.
#[allow(clippy::too_many_arguments)]
fn stand(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    compas: Option<Res<crate::compas::Compas>>,
    cosmos: Res<Cosmos>,
    mut helm: ResMut<Helm>,
    mut war: ResMut<War>,
    mut toasts: ResMut<Toasts>,
    mut ships: Query<(&mut Ship, &VoxelBody), With<Helmed>>,
    mut last: Local<Option<Frame>>,
) {
    let now = time.elapsed_secs_f64();
    let dt = time.delta_secs().min(0.1);
    helm.shake = (helm.shake - 1.6 * dt).max(0.0);
    war.hurt.retain(|(_, at)| now - at < 1.2);
    let Ok((mut ship, body)) = ships.single_mut() else {
        helm.armed = false;
        helm.wrecked = helm.wrecked.filter(|until| now < until + 4.0);
        *last = None;
        return;
    };
    if let Some(until) = helm.wrecked {
        // (Late by that much, the news was lost: one is not left waiting.)
        if ship.wrecked && now > until + 4.0 {
            ship.wrecked = false;
        }
        if !ship.wrecked {
            helm.wrecked = None;
            war.killer = None;
            helm.said = Some((
                t(
                    "Your ship is whole again: nothing can hurt it for a few seconds",
                    "Votre vaisseau est remis à neuf : rien ne l'atteint pendant quelques secondes",
                )
                .into(),
                now + 5.0,
            ));
        }
        return;
    }
    let known = war.know(&ship, body);
    let of = known.of;
    let boosting = helm.velocity.length() > rules::CRUISE_SPEED * rules::BOOSTING_ABOVE;
    known.now.rest(&of, 0.0, boosting, dt);
    // (Empty, the reserve gathers a little before the boost comes back.)
    helm.dry = known.now.energy < if helm.dry { of.energy * 0.2 } else { 1.0 };
    let armed = of.is_armed();
    if ship.warp.is_some() || matches!(ship.frame, Frame::Ground { .. }) || helm.launching() > 0 {
        helm.armed = false;
        return;
    }
    if keys.just_pressed(KEY) && !compas.is_some_and(|c| c.active) {
        if armed {
            helm.armed = !helm.armed;
        } else {
            helm.said = Some((
                t(
                    "This ship has no weapon: the Compass has some, in War",
                    "Ce vaisseau n'a aucune arme : le Compas en propose, onglet Guerre",
                )
                .into(),
                now + 4.0,
            ));
        }
    }
    // Somewhere else: what the law is there.
    let before = last.replace(ship.frame);
    if before == Some(ship.frame) {
        return;
    }
    let was = before.map(|frame| arms::zone(&cosmos.nav, frame));
    let zone = arms::zone(&cosmos.nav, ship.frame);
    match (was, zone) {
        (_, Zone::War) => {
            helm.armed = armed;
            if let Some(front) = fronts::at(&cosmos.nav, ship.frame) {
                let [a, b] = fronts::FRONTS[front]
                    .sides
                    .map(|s| s.power().name(french()));
                toasts.say(Toast {
                    icon: Icon::Target,
                    kicker: t("FRONT LINE", "LIGNE DE FRONT"),
                    title: format!("{a}  ·  {b}"),
                    color: FOE,
                });
            }
        }
        (Some(Zone::Peace), Zone::Free) => toasts.say(Toast {
            icon: Icon::Target,
            kicker: t("LAWLESS SPACE", "ESPACE SANS LOI"),
            title: t(
                "Other players may attack you here",
                "D'autres joueurs peuvent vous attaquer ici",
            )
            .to_string(),
            color: WARM,
        }),
        (Some(Zone::War | Zone::Free), Zone::Peace) => {
            helm.armed = false;
            toasts.say(Toast {
                icon: Icon::Check,
                kicker: t("BACK IN SAFETY", "DE RETOUR EN LIEU SÛR"),
                title: Zone::Peace.name(french()).to_string(),
                color: SOFT,
            });
        }
        _ => {}
    }
}

/// Where to shoot for a bolt to meet what moves so.
fn lead(from: Vec3, at: Vec3, moves: Vec3, speed: f32) -> Vec3 {
    let mut there = at;
    for _ in 0..3 {
        there = at + moves * (there.distance(from) / speed);
    }
    there
}

/// Whom the weapons are for: the nearest to the nose, foes first.
#[allow(clippy::type_complexity)]
fn aim(
    time: Res<Time>,
    cosmos: Res<Cosmos>,
    helm: Res<Helm>,
    mut war: ResMut<War>,
    flown: Query<(Entity, &Ship, &Transform), With<Helmed>>,
    ships: Query<(Entity, &Ship, &Transform), Without<Helmed>>,
) {
    let dt = time.delta_secs().max(1e-4);
    let war = &mut *war;
    let own = flown.single().ok().filter(|_| helm.armed);
    let Some((_, own, at)) = own else {
        war.target = None;
        war.lead = None;
        war.lock = 0.0;
        war.moves.clear();
        return;
    };
    let nose = at.rotation * Vec3::NEG_Z;
    let lawless = arms::zone(&cosmos.nav, own.frame) != Zone::Peace;
    let mut best: Option<(Entity, f32)> = None;
    let mut seen = HashMap::new();
    for (entity, ship, there) in &ships {
        let to = there.translation - at.translation;
        let far = to.length();
        if ship.frame != own.frame
            || ship.warp.is_some()
            || ship.base.is_some()
            || ship.wrecked
            || far > SIGHT
        {
            continue;
        }
        let (was, moves) =
            (war.moves.get(&entity).copied()).unwrap_or((there.translation, Vec3::ZERO));
        // (Smoothed: another's ship comes by fits and starts.)
        let felt = ((there.translation - was) / dt).clamp_length_max(600.0);
        let moves = moves.lerp(felt, 1.0 - (-5.0 * dt).exp());
        seen.insert(entity, (there.translation, moves));
        let foe = is_foe(ship, &war.service, &cosmos);
        let anyone = lawless && ship.side.is_none() && ship.pilot.is_some();
        let near = nose.dot(to / far.max(0.1));
        if !(foe || anyone) || near < CONE {
            continue;
        }
        let mut off = near.clamp(-1.0, 1.0).acos() + 0.03;
        off *= if foe { 1.0 } else { 3.0 } * (1.0 + far / SIGHT);
        // (Not from one to the other at each breath.)
        off *= if war.target == Some(entity) {
            0.55
        } else {
            1.0
        };
        if best.is_none_or(|(_, least)| off < least) {
            best = Some((entity, off));
        }
    }
    war.moves = seen;
    let target = best.map(|(entity, _)| entity);
    if war.target != target {
        war.target = target;
        war.lock = 0.0;
    }
    let speed = Arm::Cannon.shot().speed.unwrap_or(1_000.0);
    let there = target.and_then(|e| war.moves.get(&e)).copied();
    war.lead = there.map(|(p, moves)| lead(at.translation, p, moves, speed));
    // A missile's eye.
    let sees = there.is_some_and(|(p, _)| {
        let to = p - at.translation;
        to.length() < Arm::Missile.shot().reach && nose.dot(to.normalize_or_zero()) > arms::LOCK
    }) && (war.known.get(&own.id)).is_some_and(|k| k.of.has(Arm::Missile) > 0);
    let was = war.lock;
    war.lock = (was + if sees { dt / LOCKING } else { -2.0 * dt }).clamp(0.0, 1.0);
    if war.lock >= 1.0 && was < 1.0 {
        war.sounds(Heard::Locked);
    }
}

/// A ship as shots meet it.
struct Body<'a> {
    entity: Entity,
    id: u64,
    extent: f32,
    at: Transform,
    voxels: &'a VoxelBody,
}

/// How far along its way a shot meets a ship.
fn meets(body: &Body, from: Vec3, way: Vec3, reach: f32) -> Option<f32> {
    let to = body.at.translation - from;
    let foot = to.dot(way);
    let round = body.extent + 0.5;
    if (to - way * foot).length_squared() > round * round {
        return None;
    }
    let start = (foot - round).max(0.0);
    let end = (foot + round).min(reach);
    if end <= start {
        return None;
    }
    let back = body.at.rotation.inverse();
    let local = back * (from + way * start - body.at.translation);
    crate::laser::cast(&body.voxels.grid, local, back * way, end - start).map(|far| far + start)
}

type Seen<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static Ship,
        &'static Transform,
        &'static VoxelBody,
        Option<&'static ChildOf>,
    ),
    (Without<Bolt>, Without<Rocket>),
>;

/// The ships in the frame the view is in.
fn bodies<'a>(ships: &'a Seen, focus: Option<Entity>) -> Vec<Body<'a>> {
    (ships.iter())
        .filter(|(_, s, _, _, parent)| {
            focus.is_some() && parent.map(|p| p.parent()) == focus && s.warp.is_none() && !s.wrecked
        })
        .map(|(entity, s, at, voxels, _)| Body {
            entity,
            id: s.id,
            extent: s.extent,
            at: *at,
            voxels,
        })
        .collect()
}

/// How far the rocks, the worlds and the like leave a shot go.
fn clear(obstacles: &Obstacles, from: Vec3, to: Vec3, reach: f32) -> f32 {
    (obstacles.spheres.iter()).fold(reach, |far, (center, radius)| {
        far.min(way::to_ball(from, to, *center, *radius))
    })
}

/// The buttons: the left one for the cannons and the lances, the right one for the missiles.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn shoot(
    mut commands: Commands,
    (time, session, cosmos): (Res<Time>, Res<Session>, Res<Cosmos>),
    buttons: Res<ButtonInput<MouseButton>>,
    mouse: Res<Mouse>,
    connection: Option<Res<Connection>>,
    (look, focus): (Res<Look>, Res<Focus>),
    mut helm: ResMut<Helm>,
    mut war: ResMut<War>,
    ships: Seen,
    (shooting, bits): (Query<(), With<Bolt>>, Query<(), With<Bit>>),
) {
    let (Some(entity), Some(frame), Some(connection)) = (helm.ship, focus.0, &connection) else {
        return;
    };
    if !helm.armed || !mouse.held {
        return;
    }
    let (left, right) = (
        buttons.pressed(MouseButton::Left),
        buttons.pressed(MouseButton::Right),
    );
    if !left && !right {
        return;
    }
    let Ok((_, ship, at, body, _)) = ships.get(entity) else {
        return;
    };
    let war = &mut *war;
    let now = time.elapsed_secs_f64();
    let nose = at.rotation * Vec3::NEG_Z;
    let known = war.know(ship, body).clone();
    let mut painter = Painter {
        commands: &mut commands,
        look: &look,
        frame,
        bits: bits.iter().len(),
    };
    if right && known.of.has(Arm::Missile) > 0 {
        let target = war.target.and_then(|e| ships.get(e).ok());
        let k = Arm::Missile.index();
        match target {
            Some((_, foe, there, ..)) if war.lock >= 1.0 => {
                if now >= war.ready[k] && known.now.energy >= Arm::Missile.shot().energy {
                    war.ready[k] = now + f64::from(Arm::Missile.shot().pause);
                    let to = (there.translation - at.translation).normalize_or(nose);
                    connection.send(ClientMessage::Fire {
                        ship: ship.id,
                        arm: Arm::Missile,
                        way: to.to_array(),
                        target: Some(foe.id),
                    });
                }
            }
            _ if buttons.just_pressed(MouseButton::Right) => {
                helm.said = Some((
                    t(
                        "No lock yet: keep the nose on a foe",
                        "Pas encore verrouillé : gardez le nez sur un ennemi",
                    )
                    .into(),
                    now + 2.0,
                ));
            }
            _ => {}
        }
    }
    if !left {
        return;
    }
    // The guns turn a little toward the target by themselves.
    let help = if crate::touch::on() { HELP_THUMB } else { HELP };
    let straight = (war.target.and_then(|e| war.moves.get(&e))).map(|m| m.0);
    let toward = |point: Option<Vec3>| {
        let to = point.map(|p| p - at.translation);
        to.filter(|to| nose.dot(to.normalize_or_zero()) > help)
            .unwrap_or(nose * 700.0)
    };
    for (arm, to) in [
        (Arm::Cannon, toward(war.lead)),
        (Arm::Lance, toward(straight)),
    ] {
        let shot = arm.shot();
        let k = arm.index();
        let energy = war.know(ship, body).now.energy;
        let shots = known.of.has(arm).min((energy / shot.energy) as u32);
        if shots == 0 || now < war.ready[k] {
            continue;
        }
        war.ready[k] = war.ready[k].max(now - 0.05) + f64::from(shot.pause);
        war.know(ship, body).now.energy -= shots as f32 * shot.energy;
        let way = to.normalize_or(nose);
        connection.send(ClientMessage::Fire {
            ship: ship.id,
            arm,
            way: way.to_array(),
            target: None,
        });
        let from = from_muzzles(&known, arm, at, shots);
        // They all go to where one aims.
        let goal = at.translation + to;
        if arm == Arm::Cannon {
            let under_way = shooting.iter().len();
            for from in from.into_iter().take(MOST_BOLTS.saturating_sub(under_way)) {
                painter.bolt(
                    from,
                    Bolt {
                        way: (goal - from).normalize_or(way),
                        speed: shot.speed.unwrap_or(1_000.0),
                        left: shot.reach,
                        mine: Some(arm),
                        of: entity,
                    },
                );
            }
            war.sounds(Heard::Cannon);
            continue;
        }
        // A beam is there at once.
        let universe = session.universe_time(&time);
        let around = crate::ship::obstacles(&cosmos, ship.frame, universe, at.translation);
        let mut far = clear(&around, at.translation, way, shot.reach);
        let mut met = None;
        for body in bodies(&ships, focus.0) {
            if body.entity != entity
                && let Some(there) = meets(&body, at.translation, way, far)
            {
                far = there;
                let on = at.translation + way * there - body.at.translation;
                met = Some((body.id, body.at.rotation.inverse() * on));
            }
        }
        let end = at.translation + way * far;
        for from in from {
            painter.ray(from, end);
        }
        if let Some((target, on)) = met {
            painter.flash(end, (0.4, 1.6), 0.15);
            connection.send(ClientMessage::Hit {
                ship: ship.id,
                arm,
                target,
                at: on.to_array(),
                shots,
            });
        }
        war.sounds(Heard::Lance);
    }
}

/// The bolts go on, and meet things; one's own are told to the server.
#[allow(clippy::too_many_arguments)]
fn bolts(
    mut commands: Commands,
    (time, session, cosmos): (Res<Time>, Res<Session>, Res<Cosmos>),
    (look, focus, helm): (Res<Look>, Res<Focus>, Res<Helm>),
    connection: Option<Res<Connection>>,
    ships: Seen,
    mut under_way: Query<(Entity, &mut Bolt, &mut Transform), Without<Ship>>,
    bits: Query<(), With<Bit>>,
    mut last: Local<Option<Entity>>,
) {
    // (Gone elsewhere, what flew in the frame one left flies no more.)
    let left = std::mem::replace(&mut *last, focus.0) != focus.0;
    let Some(frame) = focus.0.filter(|_| !left) else {
        for (entity, ..) in &under_way {
            commands.entity(entity).despawn();
        }
        return;
    };
    if under_way.is_empty() {
        return;
    }
    let dt = time.delta_secs().min(0.1);
    let own = helm.ship.and_then(|e| ships.get(e).ok());
    let around = own.map_or(Obstacles::default(), |(_, ship, at, ..)| {
        let universe = session.universe_time(&time);
        crate::ship::obstacles(&cosmos, ship.frame, universe, at.translation)
    });
    let there = bodies(&ships, focus.0);
    let mut landed: HashMap<(u64, usize), (Arm, u32, Vec3)> = HashMap::new();
    let mut painter = Painter {
        commands: &mut commands,
        look: &look,
        frame,
        bits: bits.iter().len(),
    };
    for (entity, mut bolt, mut at) in &mut under_way {
        let step = (bolt.speed * dt).min(bolt.left);
        let mut far = clear(&around, at.translation, bolt.way, step);
        let mut met = None;
        for body in there.iter().filter(|b| b.entity != bolt.of) {
            if let Some(hit) = meets(body, at.translation, bolt.way, far) {
                far = hit;
                met = Some(body);
            }
        }
        let end = at.translation + bolt.way * far;
        if let Some(body) = met
            && let Some(arm) = bolt.mine
        {
            let on = body.at.rotation.inverse() * (end - body.at.translation);
            let hits = landed.entry((body.id, arm.index())).or_insert((arm, 0, on));
            hits.1 += 1;
        }
        bolt.left -= step;
        if met.is_some() || far < step {
            painter.flash(end, (0.3, 1.5), 0.16);
            painter.commands.entity(entity).despawn();
        } else if bolt.left <= 0.0 {
            painter.commands.entity(entity).despawn();
        } else {
            at.translation = end;
        }
    }
    if let (Some((_, ship, ..)), Some(connection)) = (own, &connection) {
        for ((target, _), (arm, shots, at)) in landed {
            connection.send(ClientMessage::Hit {
                ship: ship.id,
                arm,
                target,
                at: at.to_array(),
                shots,
            });
        }
    }
}

/// The missiles go after their target as the server's do, until it says where they ended.
#[allow(clippy::too_many_arguments)]
fn rockets(
    mut commands: Commands,
    time: Res<Time>,
    (look, focus): (Res<Look>, Res<Focus>),
    mut war: ResMut<War>,
    ships: Query<(&Ship, &Transform), Without<Rocket>>,
    mut under_way: Query<(Entity, &mut Rocket, &mut Transform), Without<Ship>>,
    bits: Query<(), With<Bit>>,
    mut last: Local<Option<Entity>>,
) {
    let left = std::mem::replace(&mut *last, focus.0) != focus.0;
    let Some(frame) = focus.0.filter(|_| !left) else {
        for (entity, ..) in &under_way {
            commands.entity(entity).despawn();
        }
        return;
    };
    if under_way.is_empty() {
        return;
    }
    let dt = time.delta_secs().min(0.1);
    let mut painter = Painter {
        commands: &mut commands,
        look: &look,
        frame,
        bits: bits.iter().len(),
    };
    for (entity, mut rocket, mut at) in &mut under_way {
        rocket.left -= dt;
        let target = ships.iter().find(|(s, _)| s.id == rocket.target);
        if rocket.left <= 0.0 || target.is_none_or(|(s, _)| s.wrecked) {
            painter.commands.entity(entity).despawn();
            continue;
        }
        if let Some((_, there)) = target {
            let to = (there.translation - at.translation).normalize_or(rocket.way);
            let off = rocket.way.angle_between(to);
            if off > 1e-3 {
                let share = (arms::MISSILE_TURN * dt / off).min(1.0);
                let turn = Quat::from_rotation_arc(rocket.way, to);
                rocket.way = (Quat::IDENTITY.slerp(turn, share) * rocket.way).normalize();
            }
        }
        at.translation += rocket.way * arms::MISSILE_SPEED * dt;
        at.rotation = Quat::from_rotation_arc(Vec3::Z, rocket.way);
        rocket.puff += dt;
        if rocket.puff > 0.045 {
            rocket.puff = 0.0;
            let bit = Bit {
                speed: war.any() * 1.5,
                spin: war.any() * 2.0,
                age: 0.0,
                lasts: 0.9,
                size: 0.9,
            };
            let behind = at.translation - rocket.way * 2.0;
            painter.bit(&look.smoke, behind, bit);
        }
    }
}

/// Flashes, bits and beams come and go.
#[allow(clippy::type_complexity)]
fn fade(
    mut commands: Commands,
    time: Res<Time>,
    look: Res<Look>,
    mut flashes: Query<
        (
            Entity,
            &mut Flash,
            &mut Transform,
            &mut MeshMaterial3d<StandardMaterial>,
        ),
        (Without<Bit>, Without<Ray>),
    >,
    mut bits: Query<(Entity, &mut Bit, &mut Transform), Without<Ray>>,
    mut rays: Query<(Entity, &mut Ray, &mut Transform)>,
) {
    let dt = time.delta_secs().min(0.1);
    for (entity, mut flash, mut at, mut material) in &mut flashes {
        flash.age += dt;
        let share = flash.age / flash.lasts;
        if share >= 1.0 {
            commands.entity(entity).despawn();
            continue;
        }
        let (from, to) = flash.size;
        at.scale = Vec3::splat(from + (to - from) * share.sqrt());
        let of = if flash.shield {
            &look.shield
        } else {
            &look.fire
        };
        let wanted = &of[((share * FADES as f32) as usize).min(FADES - 1)];
        if material.0 != *wanted {
            material.0 = wanted.clone();
        }
    }
    for (entity, mut bit, mut at) in &mut bits {
        bit.age += dt;
        let left = 1.0 - bit.age / bit.lasts;
        if left <= 0.0 {
            commands.entity(entity).despawn();
            continue;
        }
        at.translation += bit.speed * dt;
        at.rotation = (Quat::from_scaled_axis(bit.spin * dt) * at.rotation).normalize();
        at.scale = Vec3::splat(bit.size * left);
    }
    for (entity, mut ray, mut at) in &mut rays {
        ray.0 -= dt;
        if ray.0 <= 0.0 {
            commands.entity(entity).despawn();
            continue;
        }
        let wide = 0.3 * (ray.0 / 0.2).clamp(0.2, 1.0);
        at.scale.x = wide;
        at.scale.y = wide;
    }
}

/// What floats by the wrecks, drawn where one is.
fn salvage(
    mut commands: Commands,
    time: Res<Time>,
    (look, focus): (Res<Look>, Res<Focus>),
    mut war: ResMut<War>,
    flown: Query<&Ship, With<Helmed>>,
    mut crates: Query<(&Crate, &mut Transform)>,
) {
    let dt = time.delta_secs().min(0.1);
    for (turning, mut at) in &mut crates {
        at.rotation = (Quat::from_scaled_axis(turning.0 * dt) * at.rotation).normalize();
    }
    let (Ok(ship), Some(frame)) = (flown.single(), focus.0) else {
        return;
    };
    if ship.warp.is_some() || war.wrecks.is_empty() {
        return;
    }
    let spin = war.any() * 0.6;
    for (wreck, drawn) in war.wrecks.values_mut() {
        if wreck.frame != ship.frame || drawn.is_some_and(|e| crates.contains(e)) {
            continue;
        }
        let entity = commands
            .spawn((
                InGame,
                Crate(spin),
                Transform::from_translation(Vec3::from_array(wreck.at)),
                Visibility::default(),
                ChildOf(frame),
            ))
            .with_children(|pile| {
                for (k, size) in [2.2, 1.4, 1.0, 1.6].into_iter().enumerate() {
                    let (s, c) = (k as f32 * 2.1).sin_cos();
                    let off = Vec3::new(c, s * 0.7, s * c) * if k == 0 { 0.0 } else { 3.4 };
                    let material = if k % 2 == 0 {
                        &look.crate_
                    } else {
                        &look.metal
                    };
                    pile.spawn((
                        Mesh3d(look.cube.clone()),
                        MeshMaterial3d(material.clone()),
                        Transform::from_translation(off).with_scale(Vec3::splat(size)),
                    ));
                }
            })
            .id();
        *drawn = Some(entity);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bolt_shot_ahead_of_what_moves_meets_it() {
        let (at, moves) = (Vec3::new(0.0, 0.0, -800.0), Vec3::new(120.0, 0.0, 30.0));
        let there = lead(Vec3::ZERO, at, moves, 1_000.0);
        let after = there.length() / 1_000.0;
        assert!((at + moves * after).distance(there) < 2.0);
        assert!(there.x > 80.0);
    }

    #[test]
    fn the_sides_are_called_by_their_names() {
        for side in SIDES {
            assert!(!called(side.owner()).starts_with('@'));
        }
        assert_eq!(called("Ada"), "Ada");
    }
}
