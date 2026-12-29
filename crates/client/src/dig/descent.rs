//! Under the ground of a world, as one lives it ([`mmo_protocol::perils`]): what is left of the suit,
//! gas bursting out of a pocket, the rock that cracks overhead before it falls, being brought back
//! up when the suit gives out, and what was left at the bottom, with a light on it.
//! The server decides all of it; this game tells it, twice a second, that one is down there.

use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use mmo_protocol::dig::Plot;
use mmo_protocol::nav::Frame;
use mmo_protocol::perils::{self, Cache, Peril};
use mmo_protocol::{ClientMessage, Mode, ServerMessage};

use super::Digs;
use super::tool::{Bit, Bits, Panel};
use crate::hud::{Toast, Toasts};
use crate::lang::{french, t};
use crate::net::Connection;
use crate::player::{CameraRig, Footing, Player};
use crate::space::Step;
use crate::ui::{self, BRIGHT, GO, Gauge, WARM};
use crate::{InGame, Screen, Session};

pub struct DescentPlugin;

impl Plugin for DescentPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Descent>()
            .init_resource::<PerilNews>()
            .add_systems(OnEnter(Screen::Playing), start.after(super::tool::start))
            .add_systems(
                Update,
                (
                    // (After the ground: what falls is told where the ground is.)
                    (hear, breathe, crumble, clouds, lights)
                        .chain()
                        .after(super::shape)
                        .in_set(Step::Late),
                    show,
                )
                    .run_if(in_state(Screen::Playing)),
            );
    }
}

/// What the server says of it, waiting to be applied.
#[derive(Resource, Default)]
pub struct PerilNews(pub Vec<ServerMessage>);

#[derive(Resource)]
pub struct Descent {
    /// What is left of the suit, 0 to 1, as the server last said it and as it is shown.
    pub left: f32,
    shown: f32,
    by: Option<Peril>,
    /// What hit it last, and when.
    hit: Option<(Peril, f64)>,
    /// When one was last brought back up.
    fainted: Option<f64>,
    /// How deep one is, metres.
    pub depth: f32,
    pub caches: Vec<Cache>,
    /// Rock that falls soon: where it cracks (in the site's frame), and when it falls.
    cracks: Vec<(Vec3, f64)>,
    next: f64,
    /// How many of each there were, for their sounds: bursts, cracks, falls, hits.
    pub heard: [u32; 4],
}

impl Default for Descent {
    fn default() -> Self {
        Descent {
            left: 1.0,
            shown: 1.0,
            by: None,
            hit: None,
            fainted: None,
            depth: 0.0,
            caches: Vec::new(),
            cracks: Vec::new(),
            next: 0.0,
            heard: [0; 4],
        }
    }
}

impl Descent {
    pub fn worn(&self) -> bool {
        self.left < 0.995
    }

    /// Whether the suit is about to give out.
    pub fn failing(&self) -> bool {
        self.left < 0.3
    }
}

/// Where a point of a plot is in the site's frame.
fn here(digs: &Digs, plot: Plot, at: [f32; 3]) -> Option<Vec3> {
    let (at, _) = digs.site()?.point_of(plot.frame(), at)?;
    let at = Vec3::from_array(at);
    // (Too far to be seen.)
    (at.length() < 5_000.0).then_some(at)
}

/// The colour of a peril.
fn color(peril: Peril) -> Color {
    match peril {
        Peril::Heat => Color::srgb(1.0, 0.5, 0.25),
        Peril::Cold => Color::srgb(0.55, 0.8, 1.0),
        Peril::Rays => Color::srgb(0.75, 1.0, 0.35),
        Peril::Gas => Color::srgb(0.8, 0.9, 0.4),
        Peril::Rocks => Color::srgb(0.9, 0.75, 0.6),
    }
}

#[derive(Component)]
struct Row;
#[derive(Component)]
struct Left;
#[derive(Component)]
struct Words;
/// The colour at the edges of the view.
#[derive(Component)]
struct Edges;
#[derive(Component)]
struct Dark;
/// A puff of gas: which way it goes, since when, how big it gets.
#[derive(Component)]
struct Puff {
    way: Vec3,
    age: f32,
    big: f32,
}
/// What one left at the bottom, seen there.
#[derive(Component)]
struct Case;

#[derive(Resource)]
struct Gas(Handle<Mesh>, Handle<StandardMaterial>);

pub(super) fn start(
    mut commands: Commands,
    session: Res<Session>,
    mut descent: ResMut<Descent>,
    mut news: ResMut<PerilNews>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    panels: Query<Entity, With<Panel>>,
) {
    *descent = Descent {
        caches: session.welcome.caches.clone(),
        ..default()
    };
    news.0.clear();
    commands.insert_resource(Gas(
        meshes.add(Sphere::new(1.0).mesh().ico(2).expect("a small sphere")),
        materials.add(StandardMaterial {
            base_color: Color::srgba(0.72, 0.8, 0.32, 0.13),
            emissive: LinearRgba::rgb(0.05, 0.07, 0.015),
            perceptual_roughness: 1.0,
            alpha_mode: AlphaMode::Blend,
            cull_mode: None,
            ..default()
        }),
    ));
    for panel in &panels {
        commands.entity(panel).with_children(|panel| {
            panel
                .spawn((
                    Row,
                    crate::tips::Tip::new(
                        t("Suit", "Combinaison"),
                        t(
                            "Deep down, heat, cold and rays wear it, and gas or falling rock \
                             hits it. It mends in the open. If it gives out, you are brought back \
                             up, and what you dug on the way down waits for you where you fell.",
                            "Au fond, la chaleur, le froid et les radiations l'usent ; le gaz et les \
                             éboulements l'abîment. Elle se répare à l'air libre. Si elle lâche, \
                             on vous remonte, et ce que vous avez creusé pendant la descente vous \
                             attend là où vous êtes tombé.",
                        ),
                    ),
                    Node {
                        display: Display::None,
                        flex_direction: FlexDirection::Column,
                        row_gap: Val::Px(4.0),
                        width: Val::Px(210.0),
                        ..ui::panel(UiRect::axes(Val::Px(12.0), Val::Px(6.0)))
                    },
                    ui::veil(BRIGHT),
                ))
                .with_children(|row| {
                    row.spawn((Words, ui::kicker("", BRIGHT)));
                    ui::gauge(row, Left, GO, 16);
                });
        });
    }
    let whole = || Node {
        position_type: PositionType::Absolute,
        width: Val::Percent(100.0),
        height: Val::Percent(100.0),
        ..default()
    };
    commands.spawn((
        InGame,
        Edges,
        Pickable::IGNORE,
        GlobalZIndex(-1),
        Visibility::Hidden,
        whole(),
        BackgroundGradient::default(),
    ));
    commands.spawn((
        InGame,
        Dark,
        Pickable::IGNORE,
        GlobalZIndex(5),
        BackgroundColor(Color::NONE),
        whole(),
    ));
}

#[allow(clippy::too_many_arguments)]
fn hear(
    mut commands: Commands,
    time: Res<Time>,
    mut news: ResMut<PerilNews>,
    descent: ResMut<Descent>,
    digs: Res<Digs>,
    gas: Option<Res<Gas>>,
    mut toasts: ResMut<Toasts>,
    rig: Option<ResMut<CameraRig>>,
    mut players: Query<(&mut Player, &mut Transform)>,
) {
    if news.0.is_empty() {
        return;
    }
    let descent = descent.into_inner();
    let now = time.elapsed_secs_f64();
    let mut rig = rig;
    let root = digs.world.as_ref().map(|w| w.root);
    for message in std::mem::take(&mut news.0) {
        match message {
            ServerMessage::Suit { left, by, hit } => {
                descent.left = left;
                if let Some(hit) = hit {
                    descent.hit = Some((hit, now));
                    descent.heard[3] += 1;
                } else {
                    descent.by = by;
                }
            }
            ServerMessage::Caches { caches } => {
                if caches.len() < descent.caches.len() {
                    toasts.say(Toast {
                        icon: ui::Icon::Cargo,
                        kicker: t("FETCHED", "RÉCUPÉRÉ"),
                        title: t("Your haul is back", "Votre butin est à vous de nouveau").into(),
                        color: GO,
                    });
                }
                descent.caches = caches;
            }
            ServerMessage::Fainted { place } => {
                let Ok((mut player, mut at)) = players.single_mut() else {
                    continue;
                };
                at.translation = Vec3::from_array(place.position);
                player.velocity = Vec3::ZERO;
                player.heading = place.heading;
                if let Some(rig) = &mut rig {
                    rig.yaw = place.heading;
                    rig.pitch = 0.0;
                }
                descent.fainted = Some(now);
                descent.by = None;
                descent.cracks.clear();
                toasts.say(Toast {
                    icon: ui::Icon::Person,
                    kicker: t("YOUR SUIT GAVE OUT", "VOTRE COMBINAISON A LÂCHÉ"),
                    title: if descent.caches.is_empty() {
                        t("Brought back up", "Remonté à la surface").into()
                    } else {
                        t(
                            "Your haul waits for you at the bottom",
                            "Votre butin vous attend au fond",
                        )
                        .into()
                    },
                    color: WARM,
                });
            }
            ServerMessage::Cracks { plot, at } => {
                if let Some(at) = here(&digs, plot, at) {
                    descent.cracks.push((at, now + perils::CRACKS));
                    descent.heard[1] += 1;
                }
            }
            ServerMessage::Burst { plot, at, wide } => {
                let (Some(at), Some(root), Some(gas)) = (here(&digs, plot, at), root, &gas) else {
                    continue;
                };
                descent.heard[0] += 1;
                // Thrown back by the breath of it.
                if let Ok((mut player, body)) = players.single_mut() {
                    let off = body.translation + Vec3::Y - at;
                    let near = 1.0 - off.length() / (perils::GAS_REACH + wide);
                    if near > 0.0 {
                        let way = off.with_y(0.0).normalize_or(Vec3::X);
                        player.velocity += way * (4.0 + 7.0 * near) + Vec3::Y * 2.5;
                    }
                }
                for k in 0..22 {
                    // (Spread evenly over a ball.)
                    let up = 1.0 - (k as f32 + 0.5) / 11.0;
                    let turn = k as f32 * 2.399_963;
                    let flat = (1.0 - up * up).sqrt();
                    let way = Vec3::new(turn.cos() * flat, up, turn.sin() * flat);
                    commands.spawn((
                        ChildOf(root),
                        Puff {
                            way: way * (1.2 + (k % 5) as f32 * 0.55),
                            age: -0.01 * (k % 4) as f32,
                            big: 0.5 + (k % 3) as f32 * 0.25,
                        },
                        Mesh3d(gas.0.clone()),
                        MeshMaterial3d(gas.1.clone()),
                        Transform::from_translation(at + way * wide * 0.5)
                            .with_scale(Vec3::splat(0.1)),
                        NotShadowCaster,
                    ));
                }
            }
            _ => {}
        }
    }
}

/// Tells the server one is under the ground, or that the suit mends; seldom in the open, for it to know
/// where one went down.
#[allow(clippy::too_many_arguments)]
fn breathe(
    time: Res<Time>,
    digs: Res<Digs>,
    playing: Res<crate::ghost::Playing>,
    connection: Option<Res<Connection>>,
    mut descent: ResMut<Descent>,
    players: Query<(&Transform, &Footing), With<Player>>,
    kit: Res<super::tool::Kit>,
) {
    let now = time.elapsed_secs_f64();
    let depth = match (digs.site(), players.single()) {
        (Some(site), Ok((at, footing))) if kit.down && footing.frame == site.frame => {
            let at = at.translation;
            site.height(at.x, at.z) - at.y
        }
        _ => 0.0,
    };
    descent.depth = depth;
    if playing.0 != Mode::Survival {
        descent.left = 1.0;
        return;
    }
    let near = kit.down && !descent.caches.is_empty();
    let often = depth > perils::UNDER as f32 - 0.6 || descent.worn() || near;
    if now < descent.next || (!often && !kit.down) {
        return;
    }
    descent.next = now + if often { perils::BREATH } else { 3.0 };
    if let Some(connection) = &connection {
        connection.send(ClientMessage::Breathe);
    }
}

/// Dust from the rock that cracks, then the rock itself.
fn crumble(
    mut commands: Commands,
    time: Res<Time>,
    bits: Res<Bits>,
    digs: Res<Digs>,
    mut descent: ResMut<Descent>,
    mut count: Local<u32>,
) {
    if descent.cracks.is_empty() {
        return;
    }
    let Some(root) = digs.world.as_ref().map(|w| w.root) else {
        descent.cracks.clear();
        return;
    };
    let now = time.elapsed_secs_f64();
    let mut chance = || {
        *count = count.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (*count >> 8) as f32 / (1 << 24) as f32 - 0.5
    };
    let mut fell = 0;
    descent.cracks.retain(|(at, due)| {
        let falls = now >= *due;
        // (A trickle of grit first; then as much rock as there was.)
        let pieces = if falls {
            fell += 1;
            14
        } else {
            u32::from(chance() > 0.1)
        };
        for _ in 0..pieces {
            let off = Vec3::new(chance(), chance() * 0.6, chance()) * 0.9;
            let big = if falls { 0.24 + chance() * 0.26 } else { 0.03 };
            commands.spawn((
                ChildOf(root),
                Bit {
                    speed: off * 0.6,
                    left: if falls { 1.1 } else { 0.7 },
                    big,
                },
                Mesh3d(bits.cube.clone()),
                MeshMaterial3d(bits.dust[0].clone()),
                Transform::from_translation(*at + off)
                    .with_rotation(Quat::from_rotation_y(chance() * 6.0))
                    .with_scale(Vec3::splat(big)),
                NotShadowCaster,
            ));
        }
        !falls
    });
    descent.heard[2] += fell;
}

/// The gas spreads, and thins out.
fn clouds(
    mut commands: Commands,
    time: Res<Time>,
    mut puffs: Query<(Entity, &mut Puff, &mut Transform)>,
) {
    let dt = time.delta_secs().min(0.05);
    for (entity, mut puff, mut at) in &mut puffs {
        puff.age += dt;
        let life = puff.age / 2.6;
        if life >= 1.0 {
            commands.entity(entity).try_despawn();
            continue;
        }
        let slows = (-3.0 * puff.age.max(0.0)).exp();
        at.translation += (puff.way * 2.4 * slows + Vec3::Y * 0.25) * dt;
        let grows = 1.0 - (-6.0 * puff.age.max(0.0)).exp();
        at.scale = Vec3::splat((puff.big * grows * (1.0 - life * life)).max(0.01));
    }
}

/// What one left down there: a case with a light on it.
fn lights(
    mut commands: Commands,
    digs: Res<Digs>,
    descent: Res<Descent>,
    bits: Res<Bits>,
    mut drawn: Local<(Option<Frame>, usize)>,
    cases: Query<Entity, With<Case>>,
) {
    let site = digs.site();
    let is = (site.map(|s| s.frame), descent.caches.len());
    // (They only come and go: as many as there are, where they are.)
    if *drawn == is {
        return;
    }
    *drawn = is;
    for case in &cases {
        commands.entity(case).try_despawn();
    }
    let (Some(site), Some(world)) = (site, digs.world.as_ref()) else {
        return;
    };
    for cache in &descent.caches {
        let Some((at, _)) = site.point_of(cache.frame, cache.position) else {
            continue;
        };
        commands
            .spawn((
                ChildOf(world.root),
                Case,
                Transform::from_translation(Vec3::from_array(at) + Vec3::Y * 0.25)
                    .with_rotation(Quat::from_rotation_y(0.6)),
                Visibility::default(),
            ))
            .with_children(|case| {
                let mut part = |paint: &Handle<StandardMaterial>, at: Vec3, size: Vec3| {
                    case.spawn((
                        Mesh3d(bits.cube.clone()),
                        MeshMaterial3d(paint.clone()),
                        Transform::from_translation(at).with_scale(size),
                    ));
                };
                part(&bits.case, Vec3::ZERO, Vec3::new(0.7, 0.42, 0.46));
                for x in [-0.22, 0.22] {
                    part(&bits.band, Vec3::X * x, Vec3::new(0.06, 0.45, 0.49));
                }
                part(&bits.lamp, Vec3::Y * 0.25, Vec3::new(0.12, 0.08, 0.12));
                case.spawn((
                    PointLight {
                        color: Color::srgb(1.0, 0.8, 0.45),
                        intensity: 60_000.0,
                        range: 12.0,
                        shadow_maps_enabled: false,
                        ..default()
                    },
                    Transform::from_xyz(0.0, 0.9, 0.0),
                ));
            });
    }
}

/// Where the nearest thing one left on this world is, in the world's scene: for the marker.
pub fn nearest(digs: &Digs, descent: &Descent, from: &GlobalTransform, eye: Vec3) -> Option<Vec3> {
    let site = digs.site()?;
    descent
        .caches
        .iter()
        .filter_map(|c| {
            let (at, _) = site.point_of(c.frame, c.position)?;
            Some(from.transform_point(Vec3::from_array(at)))
        })
        .min_by(|a, b| a.distance(eye).total_cmp(&b.distance(eye)))
        .filter(|at| at.distance(eye) < 3_000.0)
}

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn show(
    time: Res<Time>,
    mut descent: ResMut<Descent>,
    kit: Res<super::tool::Kit>,
    mut rows: Query<&mut Node, With<Row>>,
    mut words: Query<(&mut Text, &mut TextColor), With<Words>>,
    mut gauges: Query<&mut Gauge, With<Left>>,
    mut edges: Query<(&mut BackgroundGradient, &mut Visibility), With<Edges>>,
    mut darks: Query<&mut BackgroundColor, With<Dark>>,
) {
    let now = time.elapsed_secs_f64();
    let pace = (time.delta_secs() * 4.0).min(1.0);
    let shown = descent.shown + (descent.left - descent.shown) * pace;
    descent.shown = shown;
    let below = kit.down && descent.depth > perils::UNDER as f32;
    let hit = descent.hit.filter(|(_, at)| now - at < 1.6);
    let cracks = !descent.cracks.is_empty() && below;
    let by = hit.map(|(p, _)| p).or(descent.by.filter(|_| below));
    let on = below || (kit.down && descent.worn());
    let display = if on { Display::Flex } else { Display::None };
    for mut row in &mut rows {
        if row.display != display {
            row.display = display;
        }
    }
    let tint = match by {
        _ if cracks => color(Peril::Rocks),
        Some(peril) => color(peril),
        None => BRIGHT,
    };
    if on {
        for (mut text, mut paint) in &mut words {
            let what = match by {
                _ if cracks => t("The rock cracks: step back!", "La roche craque : reculez !"),
                Some(peril) => peril.name(french()),
                None => t("Suit", "Combinaison"),
            };
            let deep = descent.depth.max(0.0);
            let line = if below && !cracks {
                format!("{what}  ·  -{deep:.0} m")
            } else {
                what.to_string()
            };
            ui::set_text(&mut text, line);
            if paint.0 != tint {
                paint.0 = tint;
            }
        }
        let left = match shown {
            s if s < 0.3 => Color::srgb(1.0, 0.42, 0.36),
            s if s < 0.6 => WARM,
            _ => GO,
        };
        for mut gauge in &mut gauges {
            Gauge::show(&mut gauge, shown, left);
        }
    }
    // The edges of the view: a blow, then the suit about to give out, beating.
    let blow = hit.map_or(0.0, |(_, at)| (1.0 - (now - at) / 1.6) as f32 * 0.6);
    let beat = 0.75 + 0.25 * (now * 4.0).sin() as f32;
    let fails = if on {
        ((0.45 - shown) / 0.45).max(0.0) * 0.45 * beat
    } else {
        0.0
    };
    let deep = blow.max(fails);
    for (mut gradient, mut seen) in &mut edges {
        seen.set_if_neq(ui::shown(deep > 0.01));
        if deep > 0.01 {
            let clear = tint.with_alpha(0.0);
            *gradient = BackgroundGradient::from(RadialGradient::new(
                UiPosition::CENTER,
                RadialGradientShape::FarthestCorner,
                vec![
                    ColorStop::percent(clear, 0.0),
                    ColorStop::percent(clear, 58.0),
                    ColorStop::percent(tint.with_alpha(deep), 100.0),
                ],
            ));
        }
    }
    // Brought back up: dark at first.
    let dark = descent.fainted.map_or(0.0, |at| {
        (1.0 - (now - at - 0.6) / 1.4).clamp(0.0, 1.0) as f32
    });
    let veil = Color::srgba(0.0, 0.004, 0.01, dark);
    for mut color in &mut darks {
        if color.0 != veil {
            color.0 = veil;
        }
    }
}
