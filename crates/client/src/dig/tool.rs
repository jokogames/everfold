//! What one digs with: a pick, struck, or a hand laser, held. U takes one out, then the other, then
//! puts it away, and so does the bar (`bar.rs`); the left button digs where one looks. The server gives what was in the rock, and
//! tells everyone of the stroke: only then is the rock gone.

use bevy::input::mouse::AccumulatedMouseScroll;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use mmo_protocol::ClientMessage;
use mmo_protocol::dig::{Stroke, Tool};
use mmo_protocol::market::Good;
use mmo_protocol::minerals::Mineral;

use super::Digs;
use crate::avatar::Grip;
use crate::lang::{french, t};
use crate::net::Connection;
use crate::player::{CameraRig, Footing, Mouse, Player};
use crate::ship::Helm;
use crate::sky::MainCamera;
use crate::ui::{self, BRIGHT};
use crate::{InGame, Screen};

pub const KEY: KeyCode = KeyCode::KeyU;

pub struct ToolPlugin;

impl Plugin for ToolPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Kit>()
            .add_systems(OnEnter(Screen::Playing), start)
            .add_systems(
                Update,
                (choose, aim, strike, dust, fly, say)
                    .chain()
                    .run_if(in_state(Screen::Playing)),
            )
            .add_systems(
                PostUpdate,
                hold.after(crate::player::follow_camera)
                    .before(TransformSystems::Propagate)
                    .run_if(in_state(Screen::Playing)),
            );
    }
}

/// What the player digs with, and at what.
#[derive(Resource, Default)]
pub struct Kit {
    pub tool: Option<Tool>,
    /// On one's feet, hands free to hold something: the bar is there (`bar.rs`).
    pub hands: bool,
    /// The ground here may be dug, and one is on foot.
    pub can: bool,
    /// The same, or one builds: the depths wear a suit all the same.
    pub down: bool,
    aim: Option<Aim>,
    /// Digging now.
    pub at_it: bool,
    /// Strokes given, for their sound.
    pub given: u32,
    next: f64,
    /// Seconds since the last blow.
    since: f32,
    /// What was got lately: how many, and until when it is said.
    got: Vec<(Good, u64, f64)>,
    fresh: Vec<(Good, u64)>,
    /// Digs by itself (for the captures).
    pub alone: bool,
}

#[derive(Clone, Copy)]
struct Aim {
    /// Where the rock is met, in the site's frame, and which way one looks.
    at: Vec3,
    look: Vec3,
    eyes: Vec3,
    mineral: Option<Mineral>,
}

impl Kit {
    /// Where the tool in hand is, from the eyes.
    fn in_hand(&self, now: f32) -> Option<(Tool, Transform)> {
        let tool = self.tool?;
        let at = match tool {
            Tool::Pick => swung(self.since),
            _ => {
                let shakes = if self.at_it { 0.0025 } else { 0.0 };
                let s = now * 61.0;
                Transform::from_translation(
                    LASER_AT + Vec3::new(s.sin(), (s * 1.3).cos(), 0.0) * shakes,
                )
            }
        };
        Some((tool, at))
    }

    /// Where the left hand and the right one hold it.
    pub fn grips(&self, now: f32) -> Option<[Grip; 2]> {
        let (tool, held) = self.in_hand(now)?;
        let grip = |at: Vec3, thumb: Vec3, elbow: Vec3| Grip {
            at: held.transform_point(at),
            thumb: held.rotation * thumb,
            elbow,
        };
        Some(match tool {
            Tool::Pick => [
                grip(Vec3::Y * 0.25, Vec3::Y, Vec3::new(-0.16, -0.62, -0.28)),
                grip(Vec3::Y * 0.02, Vec3::Y, Vec3::new(0.44, -0.78, -0.26)),
            ],
            _ => [
                grip(
                    Vec3::new(-0.02, -0.055, -0.13),
                    Vec3::NEG_Z,
                    Vec3::new(-0.2, -0.56, -0.24),
                ),
                grip(
                    Vec3::new(0.0, -0.1, 0.09),
                    Vec3::Y,
                    Vec3::new(0.36, -0.46, -0.04),
                ),
            ],
        })
    }

    pub fn hauled(&mut self, got: &[(Good, u64)]) {
        self.fresh.extend_from_slice(got);
    }
}

pub(super) fn start(
    mut commands: Commands,
    mut kit: ResMut<Kit>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    *kit = Kit::default();
    let mut paint = |c: [f32; 3], metal: f32, rough: f32, glow: f32| {
        materials.add(StandardMaterial {
            base_color: Color::linear_rgb(c[0], c[1], c[2]),
            metallic: metal,
            perceptual_roughness: rough,
            emissive: LinearRgba::rgb(c[0], c[1], c[2]) * glow,
            ..default()
        })
    };
    let steel = paint([0.2, 0.215, 0.24], 0.8, 0.42, 0.0);
    let edge = paint([0.36, 0.375, 0.4], 0.9, 0.3, 0.0);
    let grip = paint([0.1, 0.055, 0.03], 0.0, 0.8, 0.0);
    let white = paint([0.2, 0.215, 0.24], 0.1, 0.5, 0.0);
    let dark = paint([0.04, 0.045, 0.06], 0.3, 0.5, 0.0);
    let hot = paint([1.0, 0.42, 0.12], 0.0, 0.5, 6.0);
    let case = paint([0.62, 0.3, 0.07], 0.1, 0.6, 0.0);
    let lamp = paint([1.0, 0.72, 0.3], 0.0, 0.5, 8.0);
    let band = dark.clone();
    let mut cube = |x: f32, y: f32, z: f32| meshes.add(Cuboid::new(x, y, z));
    let at = Transform::from_xyz;
    let mut parts = Vec::new();
    let mut part = |tool, mesh: Handle<Mesh>, paint: &Handle<StandardMaterial>, at: Transform| {
        parts.push((tool, mesh, paint.clone(), at));
    };
    // The pick: its handle, its foot in the hand; the head across its top.
    let pick = Tool::Pick;
    part(pick, cube(0.034, 0.62, 0.042), &grip, at(0.0, 0.25, 0.0));
    part(pick, cube(0.056, 0.075, 0.1), &steel, at(0.0, 0.55, 0.0));
    for (side, long) in [(-1.0f32, 0.2f32), (1.0, 0.17)] {
        let turned = |turn: f32| Quat::from_rotation_x(side * turn);
        let head = at(0.0, 0.545, side * 0.13).with_rotation(turned(0.2));
        part(pick, cube(0.036, 0.046, long), &steel, head);
        let point = at(0.0, 0.5, side * 0.265).with_rotation(turned(0.42));
        part(pick, cube(0.024, 0.028, 0.13), &edge, point);
    }
    let laser = Tool::Laser;
    part(laser, cube(0.085, 0.095, 0.3), &white, at(0.0, 0.0, 0.0));
    part(laser, cube(0.05, 0.14, 0.055), &dark, at(0.0, -0.1, 0.09));
    part(
        laser,
        cube(0.056, 0.056, 0.16),
        &dark,
        at(0.0, 0.005, -0.21),
    );
    part(laser, cube(0.07, 0.07, 0.03), &steel, at(0.0, 0.005, -0.28));
    part(laser, cube(0.03, 0.03, 0.012), &hot, at(0.0, 0.005, -0.297));
    part(laser, cube(0.09, 0.018, 0.16), &hot, at(0.0, 0.03, 0.01));
    commands
        .spawn((InGame, Held, Transform::default(), Visibility::Hidden))
        .with_children(|held| {
            held.spawn((
                Lamp,
                SpotLight {
                    color: Color::srgb(1.0, 0.95, 0.86),
                    intensity: LAMP,
                    range: 32.0,
                    outer_angle: 0.72,
                    inner_angle: 0.25,
                    shadow_maps_enabled: false,
                    ..default()
                },
                // (Aside, for the tool in hand to be out of its light.)
                at(-0.34, 0.16, -0.18),
            ));
            for tool in [Tool::Pick, Tool::Laser] {
                held.spawn((Of(tool), Transform::default(), Visibility::Hidden))
                    .with_children(|hand| {
                        for (_, mesh, paint, at) in parts.iter().filter(|p| p.0 == tool) {
                            hand.spawn((
                                Mesh3d(mesh.clone()),
                                MeshMaterial3d(paint.clone()),
                                *at,
                                NotShadowCaster,
                            ));
                        }
                    });
            }
        });
    commands.insert_resource(Bits {
        case,
        band,
        lamp,
        parts,
        cube: meshes.add(Cuboid::new(1.0, 1.0, 1.0)),
        beam: meshes.add(Cylinder::new(1.0, 1.0).mesh().resolution(10)),
        dust: MINERALS_AND_ROCK.map(|m| {
            let look = m.map(Mineral::look);
            let [r, g, b] = look.map_or([0.16, 0.13, 0.11], |l| l.color);
            materials.add(StandardMaterial {
                base_color: Color::linear_rgb(r, g, b),
                metallic: look.map_or(0.0, |l| l.metal),
                perceptual_roughness: look.map_or(0.95, |l| l.rough),
                emissive: LinearRgba::rgb(r, g, b) * look.map_or(0.0, |l| l.glow * 3.0),
                ..default()
            })
        }),
        light: materials.add(StandardMaterial {
            base_color: Color::linear_rgba(1.0, 0.4, 0.12, 1.0),
            emissive: LinearRgba::rgb(30.0, 9.0, 2.0),
            unlit: true,
            alpha_mode: AlphaMode::Add,
            ..default()
        }),
    });
    commands
        .spawn((
            InGame,
            Up,
            Visibility::Hidden,
            Pickable::IGNORE,
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                top: Val::Percent(57.0),
                justify_content: JustifyContent::Center,
                ..default()
            },
        ))
        .with_child(ui::floating(
            if crate::touch::on() {
                t("Hold Jump to climb out", "Maintenez Sauter pour remonter")
            } else {
                t("Hold Space to climb out", "Maintenez Espace pour remonter")
            },
            15.0,
            600,
            BRIGHT,
        ));
    commands.spawn((
        InGame,
        Panel,
        Visibility::Hidden,
        Pickable::IGNORE,
        Node {
            position_type: PositionType::Absolute,
            width: Val::Percent(100.0),
            top: Val::Percent(64.0),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            row_gap: Val::Px(5.0),
            ..default()
        },
        children![
            (
                Digging,
                Pickable::IGNORE,
                Node {
                    ..ui::panel(UiRect::axes(Val::Px(12.0), Val::Px(5.0)))
                },
                ui::veil(BRIGHT),
                children![(Says, ui::label("", 13.0, 600, BRIGHT))],
            ),
            (Got, ui::floating("", 15.0, 700, ui::WARM)),
        ],
    ));
}

/// Plain rock, then every mineral.
const MINERALS_AND_ROCK: [Option<Mineral>; 21] = {
    let mut all = [None; 21];
    let mut k = 0;
    while k < 20 {
        all[k + 1] = Some(mmo_protocol::minerals::MINERALS[k]);
        k += 1;
    }
    all
};

/// What is thrown about when one digs.
#[derive(Resource)]
pub(super) struct Bits {
    pub cube: Handle<Mesh>,
    pub beam: Handle<Mesh>,
    pub dust: [Handle<StandardMaterial>; 21],
    /// Of the case with what one left at the bottom.
    pub case: Handle<StandardMaterial>,
    pub band: Handle<StandardMaterial>,
    pub lamp: Handle<StandardMaterial>,
    pub light: Handle<StandardMaterial>,
    /// What the tools in hand are made of.
    pub parts: Vec<(Tool, Handle<Mesh>, Handle<StandardMaterial>, Transform)>,
}

/// The tools before the view.
#[derive(Component)]
struct Held;
#[derive(Component)]
struct Lamp;
/// How strong the headlamp is, on rock some way off.
const LAMP: f32 = 260_000.0;
#[derive(Component)]
struct Of(Tool);
#[derive(Component)]
pub(super) struct Panel;
/// What of the panel is not for one who builds.
#[derive(Component)]
pub(super) struct Digging;
#[derive(Component)]
struct Says;
/// How one gets out of the hole one is in.
#[derive(Component)]
struct Up;
#[derive(Component)]
struct Got;
#[derive(Component)]
pub(super) struct Beam;

/// A bit of rock flying, and until when.
#[derive(Component)]
pub(super) struct Bit {
    pub speed: Vec3,
    pub left: f32,
    pub big: f32,
}

#[allow(clippy::too_many_arguments)]
pub(super) fn choose(
    keys: Res<ButtonInput<KeyCode>>,
    scroll: Res<AccumulatedMouseScroll>,
    pressed: Query<(&super::bar::Slot, &Interaction), Changed<Interaction>>,
    suit: Res<crate::suit::Suit>,
    typing: Res<crate::typing::Typing>,
    digs: Res<Digs>,
    helm: Res<Helm>,
    ghost: Res<crate::ghost::Ghost>,
    mouse: Res<Mouse>,
    compas: Option<Res<crate::compas::Compas>>,
    walkers: Query<&Footing, With<Player>>,
    mut kit: ResMut<Kit>,
) {
    let on_foot = helm.ship.is_none() && !ghost.on;
    let here = walkers.single().ok().map(|f| f.frame);
    let down = on_foot && digs.site().is_some_and(|s| Some(s.frame) == here);
    let building = compas.is_some_and(|c| c.active);
    let can = down && !building;
    if (kit.can, kit.down) != (can, down) {
        (kit.can, kit.down) = (can, down);
    }
    let hands = on_foot && !suit.on && !building;
    if kit.hands != hands {
        kit.hands = hands;
    }
    if !hands {
        if kit.tool.is_some() {
            kit.tool = None;
        }
        return;
    }
    if typing.0.is_some() || mouse.open {
        return;
    }
    if let Some(tool) = super::bar::asked(kit.tool, &keys, &scroll, &pressed) {
        kit.tool = tool;
        kit.since = 9.0;
    } else if keys.just_pressed(KEY) {
        kit.tool = match kit.tool {
            None => Some(Tool::Pick),
            Some(Tool::Pick) => Some(Tool::Laser),
            _ => None,
        };
        kit.since = 9.0;
    }
}

/// The rock one looks at, within the tool's reach.
fn aim(
    rig: Res<CameraRig>,
    digs: ResMut<Digs>,
    players: Query<&Transform, With<Player>>,
    mut kit: ResMut<Kit>,
) {
    let (Some(tool), true, Ok(player)) = (kit.tool, kit.can, players.single()) else {
        if kit.aim.is_some() {
            kit.aim = None;
        }
        return;
    };
    let digs = digs.into_inner();
    let Some(site) = digs.site() else {
        return;
    };
    let look = Quat::from_rotation_y(rig.yaw) * Quat::from_rotation_x(rig.pitch) * Vec3::NEG_Z;
    let eyes = player.translation + Vec3::Y * 1.5;
    let from = eyes - look * rig.distance;
    let reach = tool.reach() + rig.distance;
    const PACE: f32 = 0.08;
    let mut far = rig.distance;
    let mut met = None;
    while far < reach {
        if digs.solid(site, from + look * far) {
            let (mut a, mut b) = ((far - PACE).max(0.0), far);
            for _ in 0..5 {
                let middle = f32::midpoint(a, b);
                if digs.solid(site, from + look * middle) {
                    b = middle;
                } else {
                    a = middle;
                }
            }
            met = Some(from + look * b);
            break;
        }
        far += PACE;
    }
    let met = met.filter(|at| at.distance(eyes) < tool.reach());
    // (Just inside: what is taken, not what is before it.)
    let there = met.and_then(|at| digs.at(at + look * 0.04));
    kit.aim = met.map(|at| Aim {
        at,
        look,
        eyes,
        mineral: there.and_then(|(_, _, mineral)| mineral),
    });
    if let Some((plot, ..)) = there
        && !digs.aimed.contains(&plot)
    {
        digs.aimed.clear();
        digs.aimed.insert(plot);
    }
}

#[allow(clippy::too_many_arguments)]
fn strike(
    time: Res<Time>,
    buttons: Res<ButtonInput<MouseButton>>,
    mouse: Res<Mouse>,
    digs: Res<Digs>,
    connection: Option<Res<Connection>>,
    tools: Res<super::workshop::Tools>,
    mut kit: ResMut<Kit>,
    mut was_held: Local<bool>,
) {
    // (The click that takes the mouse is only that.)
    let ready = mouse.held && std::mem::replace(&mut *was_held, mouse.held);
    if kit.tool.is_none() {
        if kit.at_it {
            kit.at_it = false;
        }
        return;
    }
    let kit = &mut *kit;
    kit.since += time.delta_secs();
    let pressed = kit.can && (kit.alone || (ready && buttons.pressed(MouseButton::Left)));
    kit.at_it = pressed;
    let now = time.elapsed_secs_f64();
    let Some(tool) = kit.tool.filter(|_| pressed && now >= kit.next) else {
        return;
    };
    kit.next = now + tools.gear.pace(tool);
    kit.since = 0.0;
    let (Some(aim), Some(connection)) = (kit.aim, connection) else {
        return;
    };
    kit.given = kit.given.wrapping_add(1);
    // Its middle a little under the surface: a bite rather than a scratch.
    let deep = match tool {
        Tool::Pick => 0.12,
        _ => 0.1,
    };
    if let Some((plot, at, _)) = digs.at(aim.at + aim.look * deep)
        && let Some(stroke) = Stroke::new(at, tool)
    {
        connection.send(ClientMessage::Dig { plot, stroke });
    }
}

/// Bits of rock where someone's stroke fell, and the laser's beam.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(super) fn dust(
    mut commands: Commands,
    (bits, mut hands): (Res<Bits>, ResMut<super::hands::Given>),
    digs: ResMut<Digs>,
    kit: Res<Kit>,
    rig: Res<CameraRig>,
    time: Res<Time>,
    players: Query<&Transform, (With<Player>, Without<Beam>)>,
    flying: Query<(), With<Bit>>,
    mut beams: Query<(Entity, &mut Transform), With<Beam>>,
) {
    let digs = digs.into_inner();
    let fresh = std::mem::take(&mut digs.fresh);
    let Some(root) = digs.world.as_ref().map(|w| w.root) else {
        return;
    };
    let mut seed = time.elapsed_secs().to_bits();
    let mut chance = || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 8) as f32 / (1 << 24) as f32 - 0.5
    };
    let room = 160usize.saturating_sub(flying.iter().count());
    let each = |tool| match tool {
        Tool::Pick => 9,
        Tool::Laser => 2,
        Tool::Ship => 14,
        Tool::Fallen => 6,
    };
    hands.0.extend_from_slice(&fresh);
    for (at, stroke, _) in fresh.into_iter().take(room / 9) {
        let mineral = digs.at(at).and_then(|(_, _, m)| m);
        for k in 0..each(stroke.3) {
            // (Some of plain rock, whatever is there.)
            let of = mineral.filter(|_| k % 3 != 0).map_or(0, |m| m.index() + 1);
            // (A ship's: as big as fists, and far.)
            let scale = if stroke.3 == Tool::Ship { 4.5 } else { 1.0 };
            let way = Vec3::new(chance(), chance() + 0.35, chance()) * 2.0 * scale;
            let big = (0.035 + (chance() + 0.5) * 0.06) * scale;
            commands.spawn((
                ChildOf(root),
                Bit {
                    speed: way * 2.2,
                    left: 0.6 + chance() * 0.4,
                    big,
                },
                Mesh3d(bits.cube.clone()),
                MeshMaterial3d(bits.dust[of].clone()),
                Transform::from_translation(at + way * 0.12)
                    .with_rotation(Quat::from_euler(
                        EulerRot::XYZ,
                        chance() * 6.0,
                        chance() * 6.0,
                        0.0,
                    ))
                    .with_scale(Vec3::splat(big)),
                NotShadowCaster,
            ));
        }
    }

    let shot = match (kit.tool, kit.at_it, players.single()) {
        (Some(Tool::Laser), true, Ok(player)) => {
            let turn = Quat::from_rotation_y(rig.yaw) * Quat::from_rotation_x(rig.pitch);
            let eyes = player.translation + Vec3::Y * crate::player::EYE;
            let from = eyes + turn * (LASER_AT + Vec3::new(0.0, 0.005, -0.3));
            let to = kit
                .aim
                .map_or(eyes + turn * Vec3::NEG_Z * Tool::Laser.reach(), |a| a.at);
            let long = from.distance(to).max(0.01);
            let thick = 0.012 + 0.003 * (time.elapsed_secs() * 47.0).sin();
            Some(
                Transform::from_translation(from.midpoint(to))
                    .with_rotation(Quat::from_rotation_arc(Vec3::Y, (to - from) / long))
                    .with_scale(Vec3::new(thick, long, thick)),
            )
        }
        _ => None,
    };
    match (shot, beams.single_mut()) {
        (Some(place), Ok((_, mut beam))) => *beam = place,
        (Some(place), Err(_)) => {
            commands
                .spawn((
                    ChildOf(root),
                    Beam,
                    Mesh3d(bits.beam.clone()),
                    MeshMaterial3d(bits.light.clone()),
                    place,
                    NotShadowCaster,
                ))
                // Its end lights the rock.
                .with_child((
                    PointLight {
                        color: Color::srgb(1.0, 0.55, 0.25),
                        intensity: 30_000.0,
                        range: 6.0,
                        shadow_maps_enabled: false,
                        ..default()
                    },
                    Transform::from_xyz(0.0, 0.46, 0.0),
                ));
        }
        (None, Ok((beam, _))) => commands.entity(beam).try_despawn(),
        (None, Err(_)) => {}
    }
}

fn fly(
    mut commands: Commands,
    time: Res<Time>,
    mut bits: Query<(Entity, &mut Bit, &mut Transform)>,
) {
    let dt = time.delta_secs().min(0.05);
    for (entity, mut bit, mut at) in &mut bits {
        bit.left -= dt;
        if bit.left <= 0.0 {
            commands.entity(entity).try_despawn();
            continue;
        }
        bit.speed.y -= 9.0 * dt;
        at.translation += bit.speed * dt;
        at.rotate_local_x(dt * 9.0);
        at.scale = Vec3::splat(bit.big * (bit.left * 4.0).min(1.0));
    }
}

/// The pick so long after a blow: down at once, and slowly up again. From the eyes.
pub(super) fn swung(since: f32) -> Transform {
    let back = (since / 0.4).min(1.0);
    let down = (1.0 - back) * (1.0 - back);
    Transform::from_xyz(0.36 - 0.12 * down, -0.56 + 0.12 * down, -0.62 - 0.1 * down).with_rotation(
        Quat::from_rotation_y(0.22 + 0.15 * down)
            * Quat::from_rotation_x(0.12 - 1.05 * down)
            * Quat::from_rotation_z(0.16),
    )
}

/// Where the laser is held, from the eyes.
pub(super) const LASER_AT: Vec3 = Vec3::new(0.24, -0.2, -0.42);

/// The tool in hand, before the view.
#[allow(clippy::type_complexity)]
fn hold(
    kit: Res<Kit>,
    rig: Res<CameraRig>,
    time: Res<Time>,
    cameras: Query<&Transform, (With<MainCamera>, Without<Held>, Without<Of>)>,
    mut held: Query<(&mut Transform, &mut Visibility), (With<Held>, Without<Of>)>,
    mut tools: Query<(&Of, &mut Transform, &mut Visibility), Without<Held>>,
    mut lamps: Query<&mut SpotLight, With<Lamp>>,
) {
    let (Ok((mut at, mut seen)), Ok(camera)) = (held.single_mut(), cameras.single()) else {
        return;
    };
    seen.set_if_neq(ui::shown(kit.tool.is_some()));
    if kit.tool.is_none() {
        return;
    }
    *at = *camera;
    // Dimmed on rock right before it, as eyes would get used to it.
    let far = kit
        .aim
        .map_or(9.0, |aim| aim.at.distance(aim.eyes))
        .max(0.4);
    let wanted = LAMP * (far / 4.0).powi(2).min(1.0);
    let pace = (time.delta_secs() * 7.0).min(1.0);
    for mut lamp in &mut lamps {
        lamp.intensity += (wanted - lamp.intensity) * pace;
    }
    for (of, mut place, mut seen) in &mut tools {
        // (From behind, one's own hands are not before the view.)
        let shown = kit.tool == Some(of.0) && rig.first_person();
        seen.set_if_neq(ui::shown(shown));
        if !shown {
            continue;
        }
        if let Some((_, at)) = kit.in_hand(time.elapsed_secs()) {
            *place = at;
        }
    }
}

pub fn name(tool: Tool) -> &'static str {
    match tool {
        Tool::Pick => t("Pick", "Pioche"),
        Tool::Laser => t("Hand laser", "Laser à main"),
        Tool::Ship => t("Ship's laser", "Laser du vaisseau"),
        Tool::Fallen => "",
    }
}

/// What is in hand, what is before it, and what one got.
#[allow(clippy::too_many_arguments)]
fn say(
    time: Res<Time>,
    mouse: Res<Mouse>,
    kit: ResMut<Kit>,
    mut panels: Query<&mut Visibility, (With<Panel>, Without<Up>)>,
    mut parts: Query<&mut Node, With<Digging>>,
    (players, mut ups, mut told): (Query<&Player>, Query<&mut Visibility, With<Up>>, Local<f64>),
    mut says: Query<&mut Text, (With<Says>, Without<Got>)>,
    mut gots: Query<&mut Text, (With<Got>, Without<Says>)>,
) {
    for mut panel in &mut panels {
        // (At a ship's controls, only what its laser got.)
        let shown = kit.down || !kit.got.is_empty() || !kit.fresh.is_empty();
        panel.set_if_neq(ui::shown(shown && !mouse.open));
    }
    let builds = kit.down && !kit.can;
    let display = if builds { Display::None } else { Display::Flex };
    for mut part in &mut parts {
        if part.display != display {
            part.display = display;
        }
    }
    // (A moment longer than needed, not to blink.)
    let now = time.elapsed_secs_f64();
    if kit.down && players.iter().any(|p| p.sunk && !p.lifted) {
        *told = now + 1.2;
    }
    for mut up in &mut ups {
        up.set_if_neq(ui::shown(kit.down && now < *told && !mouse.open));
    }
    if !kit.can && kit.got.is_empty() && kit.fresh.is_empty() {
        return;
    }
    let kit = kit.into_inner();
    for (good, n) in std::mem::take(&mut kit.fresh) {
        match kit.got.iter_mut().find(|(g, ..)| *g == good) {
            Some(line) => {
                line.1 += n;
                line.2 = now + 3.0;
            }
            None => kit.got.push((good, n, now + 3.0)),
        }
    }
    kit.got.retain(|(.., until)| *until > now);
    for mut text in &mut says {
        let words = match kit.tool {
            None if !kit.can => {
                ui::set_text(&mut text, name(Tool::Ship));
                continue;
            }
            None => t("dig", "creuser").to_string(),
            Some(tool) => {
                let of = match kit.aim {
                    None => "—",
                    Some(Aim { mineral, .. }) => {
                        mineral.map_or(t("Rock", "Roche"), |m| m.name(french()))
                    }
                };
                format!("{}  ·  {of}", name(tool))
            }
        };
        ui::set_text(&mut text, format!("{}{words}", ui::press("U")));
    }
    for mut text in &mut gots {
        let lines: Vec<String> = kit
            .got
            .iter()
            .map(|(good, n, _)| format!("+{n} {}", good.name(french())))
            .collect();
        ui::set_text(&mut text, lines.join("   "));
    }
}
