//! What one hears through the rock: a pulse goes out from the player (C), and what it meets
//! ([`mmo_protocol::dig::echoes`]: seams, geodes, pockets of gas) shows for a while, on the screen, where
//! it is. All of it follows from the world's seed: nothing is asked of the server.

use bevy::prelude::*;
use bevy::tasks::{AsyncComputeTaskPool, Task, block_on, futures_lite::future};
use mmo_protocol::dig::{self, Echo};
use mmo_protocol::nav::{conjugate, rotate};
use mmo_protocol::orbit;

use super::workshop::Tools;
use super::{Digs, tool::Kit};
use crate::lang::{french, t};
use crate::player::{Mouse, Player};
use crate::sky::MainCamera;
use crate::ui::{self, ACCENT, BRIGHT};
use crate::{InGame, Screen};

pub const KEY: KeyCode = KeyCode::KeyC;

pub struct ScannerPlugin;

impl Plugin for ScannerPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Scanner>()
            .add_systems(OnEnter(Screen::Playing), start)
            .add_systems(Update, listen.run_if(in_state(Screen::Playing)))
            .add_systems(
                PostUpdate,
                show.after(TransformSystems::Propagate)
                    .run_if(in_state(Screen::Playing)),
            );
    }
}

/// How long the pulse takes to go as far as it does, and how long what it met is seen, seconds.
const GOES: f64 = 0.9;
const LASTS: f64 = 14.0;
/// Between two pulses.
const RESTS: f64 = 3.0;
/// So many things are shown at most.
const MOST: usize = 12;

#[derive(Resource, Default)]
pub struct Scanner {
    /// Asked for by a button.
    pub asked: bool,
    /// Pulses sent, for their sound.
    pub sent: u32,
    since: Option<f64>,
    hears: f64,
    task: Option<Task<Vec<(Echo, Vec3)>>>,
    /// What was met, where in the site's frame, and how far when it was.
    met: Vec<(Echo, Vec3, f64)>,
}

#[derive(Component)]
struct Pulse;
#[derive(Component)]
struct Spot(usize);
#[derive(Component)]
struct Dot(usize);
#[derive(Component)]
struct Says(usize);

fn start(mut commands: Commands, mut scanner: ResMut<Scanner>) {
    *scanner = Scanner::default();
    commands.spawn((
        InGame,
        Pulse,
        Pickable::IGNORE,
        GlobalZIndex(-1),
        Visibility::Hidden,
        Node {
            position_type: PositionType::Absolute,
            left: Val::Percent(50.0),
            top: Val::Percent(50.0),
            border: UiRect::all(Val::Px(3.0)),
            border_radius: BorderRadius::MAX,
            ..default()
        },
        BorderColor::all(ACCENT),
    ));
    for k in 0..MOST {
        commands.spawn((
            InGame,
            Spot(k),
            Pickable::IGNORE,
            GlobalZIndex(-1),
            Visibility::Hidden,
            Node {
                position_type: PositionType::Absolute,
                width: Val::Px(180.0),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                row_gap: Val::Px(3.0),
                ..default()
            },
            children![
                (
                    Dot(k),
                    Pickable::IGNORE,
                    Node {
                        border: UiRect::all(Val::Px(2.0)),
                        ..default()
                    },
                    BackgroundColor(Color::NONE),
                    BorderColor::all(BRIGHT),
                ),
                (
                    Says(k),
                    Pickable::IGNORE,
                    ui::floating("", 12.0, 600, BRIGHT)
                ),
            ],
        ));
    }
}

#[allow(clippy::too_many_arguments)]
fn listen(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    typing: Res<crate::typing::Typing>,
    mouse: Res<Mouse>,
    kit: Res<Kit>,
    tools: Res<Tools>,
    digs: Res<Digs>,
    mut scanner: ResMut<Scanner>,
    players: Query<&Transform, With<Player>>,
) {
    let now = time.elapsed_secs_f64();
    let asked = std::mem::take(&mut scanner.asked)
        || (keys.just_pressed(KEY) && typing.0.is_none() && !mouse.open);
    if !kit.can {
        if scanner.since.is_some() {
            scanner.since = None;
            scanner.met.clear();
            scanner.task = None;
        }
        return;
    }
    if let Some(task) = &mut scanner.task
        && let Some(met) = block_on(future::poll_once(task))
    {
        let from = players.single().map_or(Vec3::ZERO, |at| at.translation);
        scanner.task = None;
        // (Not the cave one stands in.)
        let inside =
            |echo: Echo, at: Vec3| matches!(echo, Echo::Cave(_)) && at.distance(from) < 4.8;
        scanner.met = (met.into_iter())
            .filter(|(echo, at)| !inside(*echo, *at))
            .take(MOST)
            .map(|(echo, at)| (echo, at, f64::from(at.distance(from))))
            .collect();
    }
    let rested = scanner.since.is_none_or(|since| now - since > RESTS);
    let (true, true, Some(world), Ok(at)) = (asked, rested, digs.world.as_ref(), players.single())
    else {
        return;
    };
    let hears = tools.gear.hears();
    scanner.since = Some(now);
    scanner.sent += 1;
    scanner.hears = hears;
    scanner.met.clear();
    let from = world.out_of((at.translation + Vec3::Y).to_array().map(f64::from));
    let (terrain, makeup, body) = (world.terrain, world.makeup, world.body);
    let (foot, back) = (world.foot, conjugate(world.turn));
    scanner.task = Some(AsyncComputeTaskPool::get().spawn(async move {
        dig::echoes(&terrain, &makeup, body, from, hears)
            .into_iter()
            .map(|(echo, at)| {
                let at = rotate(back, orbit::sub(at, foot));
                (echo, Vec3::from_array(at.map(|v| v as f32)))
            })
            .collect()
    }));
}

/// The name of what was met: which mineral, only with a better scanner.
fn words(echo: Echo, level: u8) -> String {
    let of = |what: &str, m: mmo_protocol::minerals::Mineral| match level {
        0 => what.to_string(),
        _ => format!("{what} · {}", m.name(french())),
    };
    match echo {
        Echo::Vein(m) => of(t("Vein", "Filon"), m),
        Echo::Geode(m) => of(t("Geode", "Géode"), m),
        Echo::Cave(m) => of(t("Crystal cave", "Grotte de cristal"), m),
        Echo::Gas => t("Gas", "Gaz").to_string(),
    }
}

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn show(
    time: Res<Time>,
    scanner: Res<Scanner>,
    tools: Res<Tools>,
    digs: Res<Digs>,
    roots: Query<&GlobalTransform>,
    windows: Query<&Window>,
    camera: Query<(&Camera, &GlobalTransform), With<MainCamera>>,
    mut pulses: Query<(&mut Node, &mut Visibility, &mut BorderColor), With<Pulse>>,
    mut spots: Query<(&Spot, &mut Node, &mut Visibility), Without<Pulse>>,
    mut dots: Query<
        (&Dot, &mut Node, &mut BackgroundColor, &mut BorderColor),
        (Without<Pulse>, Without<Spot>),
    >,
    mut says: Query<(&Says, &mut Text, &mut TextColor)>,
) {
    let since = scanner.since.map(|at| time.elapsed_secs_f64() - at);
    let (Ok((camera, eye)), Ok(window)) = (camera.single(), windows.single()) else {
        return;
    };
    for (mut node, mut seen, mut color) in &mut pulses {
        let k = since.map_or(1.0, |s| s / GOES).min(1.0) as f32;
        seen.set_if_neq(ui::shown(k < 1.0));
        if k < 1.0 {
            let wide = window.width().max(window.height()) * 1.3 * k;
            node.width = Val::Px(wide);
            node.height = Val::Px(wide);
            node.margin = UiRect::new(
                Val::Px(-wide / 2.0),
                Val::ZERO,
                Val::Px(-wide / 2.0),
                Val::ZERO,
            );
            *color = BorderColor::all(ACCENT.with_alpha((1.0 - k) * 0.7));
        }
    }
    let root = digs.root().and_then(|root| roots.get(root).ok());
    let place = |k: usize| {
        let (echo, at, far) = *scanner.met.get(k)?;
        let since = since.filter(|s| *s < LASTS && *s > GOES * far / scanner.hears)?;
        let world = root?.transform_point(at);
        let on = camera.world_to_viewport(eye, world).ok()?;
        let inside =
            on.cmpge(Vec2::splat(12.0)).all() && on.cmple(window.size() - Vec2::splat(12.0)).all();
        let fades = ((LASTS - since) / 2.5).min(1.0) as f32;
        inside.then_some((echo, on, eye.translation().distance(world), fades))
    };
    for (spot, mut node, mut seen) in &mut spots {
        let there = place(spot.0);
        seen.set_if_neq(ui::shown(there.is_some()));
        if let Some((_, on, far, _)) = there {
            node.left = Val::Px(on.x - 90.0);
            node.top = Val::Px(on.y - size(far) / 2.0);
        }
    }
    for (dot, mut node, mut fill, mut edge) in &mut dots {
        let Some((echo, _, far, fades)) = place(dot.0) else {
            continue;
        };
        let wide = Val::Px(size(far));
        node.width = wide;
        node.height = wide;
        // (Geodes are round, seams are square, and gas is a drop.)
        node.border_radius = match echo {
            Echo::Vein(_) => BorderRadius::all(Val::Px(3.0)),
            Echo::Gas => BorderRadius::new(
                Val::ZERO,
                Val::Percent(50.0),
                Val::Percent(50.0),
                Val::Percent(50.0),
            ),
            _ => BorderRadius::MAX,
        };
        let color = color(echo);
        fill.set_if_neq(BackgroundColor(color.with_alpha(0.45 * fades)));
        *edge = BorderColor::all(color.with_alpha(fades));
    }
    for (says, mut text, mut paint) in &mut says {
        let Some((echo, _, far, fades)) = place(says.0) else {
            continue;
        };
        let words = words(echo, tools.gear.scanner);
        ui::set_text(&mut text, format!("{words}  {far:.0} m"));
        paint.set_if_neq(TextColor(BRIGHT.with_alpha(fades)));
    }
}

/// How big something this far is drawn, pixels.
fn size(far: f32) -> f32 {
    (220.0 / far.max(1.0)).clamp(9.0, 26.0)
}

fn color(echo: Echo) -> Color {
    match echo {
        Echo::Vein(m) | Echo::Geode(m) | Echo::Cave(m) => {
            let [r, g, b] = m.look().color;
            let most = r.max(g).max(b).max(0.05);
            Color::linear_rgb(r / most, g / most, b / most)
        }
        Echo::Gas => Color::srgb(0.85, 0.95, 0.3),
    }
}
