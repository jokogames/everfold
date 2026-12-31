//! What one hears through the rock: a pulse goes out from the player (C), and what it meets
//! ([`mmo_protocol::dig::echoes`]: seams, geodes, pockets of gas) shows for a while, on the screen, where
//! it is, and its veins light up through the rock ([`super::veins`]). All of it follows from the world's seed: nothing is asked of the server.

use bevy::prelude::*;
use bevy::tasks::{AsyncComputeTaskPool, Task, block_on, futures_lite::future};
use mmo_protocol::dig::{self, Echo};
use mmo_protocol::nav::{conjugate, rotate};
use mmo_protocol::orbit;

use super::veins::Lit;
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
            .add_systems(
                Update,
                (listen, tell).chain().run_if(in_state(Screen::Playing)),
            )
            .add_systems(
                PostUpdate,
                show.after(TransformSystems::Propagate)
                    .run_if(in_state(Screen::Playing)),
            );
    }
}

/// How long the pulse takes to go as far as it does, and how long what it met is seen, seconds.
const GOES: f64 = 0.9;
const LASTS: f64 = 22.0;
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
    /// Nothing big was met: the nearest lode is shown, however far.
    beyond: bool,
}

/// What the last pulse met, in words, under the tool in hand.
#[derive(Component)]
pub(super) struct Heard;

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
pub(super) fn listen(
    mut commands: Commands,
    mut lit: ResMut<Lit>,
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
            lit.clear(&mut commands);
            scanner.met.clear();
            scanner.task = None;
        }
        return;
    }
    if let Some(since) = scanner.since {
        // (The pulse goes on a little past what it hears, for all of it to be lit.)
        let since = now - since;
        let left = ((LASTS - since) / 2.5).clamp(0.0, 1.0);
        let far = scanner.hears * since / GOES;
        lit.how = Vec4::new(far as f32, scanner.hears as f32, left as f32, since as f32);
        if left <= 0.0 {
            scanner.since = None;
        }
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
        scanner.beyond = scanner.met.iter().all(|(echo, ..)| *echo == Echo::Gas);
        if scanner.beyond
            && let Some(world) = &digs.world
        {
            // (Where to go, then: the nearest lode there is.)
            let nearest = (digs.lodes.iter())
                .filter_map(|lode| {
                    let (at, _) = world.site.seen_from_here(lode.frame)?;
                    Some((Echo::Vein(lode.minerals[0]), Vec3::from_array(at)))
                })
                .min_by(|a, b| a.1.distance(from).total_cmp(&b.1.distance(from)));
            // (Shown as soon as the pulse is over.)
            let hears = scanner.hears;
            scanner
                .met
                .extend(nearest.map(|(echo, at)| (echo, at, hears)));
        }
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
    scanner.beyond = false;
    lit.how = Vec4::new(0.0, hears as f32, 1.0, 0.0);
    lit.pulse(&mut commands, &digs, at.translation + Vec3::Y, hears);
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

/// The name of what was met.
fn words(echo: Echo) -> String {
    let of =
        |what: &str, m: mmo_protocol::minerals::Mineral| format!("{what} · {}", m.name(french()));
    match echo {
        Echo::Vein(m) => of(t("Lode", "Gisement"), m),
        Echo::Geode(m) => of(t("Geode", "Géode"), m),
        Echo::Cave(m) => of(t("Crystal cave", "Grotte de cristal"), m),
        Echo::Gas => t("Gas", "Gaz").to_string(),
    }
}

/// Which way something is from who looks along `yaw`, in words.
fn way(to: Vec3, yaw: f32) -> &'static str {
    let turned = Quat::from_rotation_y(-yaw) * to;
    let flat = turned.xz().length();
    if flat < 2.0 || turned.y < -flat * 1.6 {
        return t("under your feet", "sous vos pieds");
    }
    if turned.x.abs() > turned.z.abs() {
        if turned.x > 0.0 {
            t("to your right", "à votre droite")
        } else {
            t("to your left", "à votre gauche")
        }
    } else if turned.z < 0.0 {
        t("straight ahead", "droit devant")
    } else {
        t("behind you", "derrière vous")
    }
}

/// The last pulse, told in a line: what is nearest, how far, which way.
fn tell(
    time: Res<Time>,
    scanner: Res<Scanner>,
    rig: Option<Res<crate::player::CameraRig>>,
    players: Query<&Transform, With<Player>>,
    mut heard: Query<(&mut Text, &mut Node), With<Heard>>,
) {
    let since = scanner.since.map(|at| time.elapsed_secs_f64() - at);
    let told = since.filter(|s| *s > GOES && scanner.task.is_none());
    let line = (|| {
        told?;
        let (rig, at) = (rig?, players.single().ok()?.translation);
        let big = |e: &Echo| *e != Echo::Gas;
        let count = scanner.met.iter().filter(|(e, ..)| big(e)).count();
        let nearest = scanner.met.iter().find(|(e, ..)| big(e));
        let Some((echo, there, _)) = nearest else {
            return Some(
                t(
                    "Nothing big within 400 m: go and scan farther away",
                    "Rien de gros à moins de 400 m : allez sonder plus loin",
                )
                .to_string(),
            );
        };
        let to = *there - at;
        let (what, far, way) = (words(*echo), to.length(), way(to, rig.yaw));
        Some(if scanner.beyond {
            let head = t(
                "Nothing big here. Nearest",
                "Rien de gros ici. Le plus proche",
            );
            format!("{head} : {what}, {far:.0} m, {way}")
        } else if count > 1 {
            let more = t("found, nearest", "trouvés, le plus proche");
            format!("{count} {more} : {what}, {far:.0} m, {way}")
        } else {
            format!("{what}, {far:.0} m, {way}")
        })
    })();
    for (mut text, mut node) in &mut heard {
        let display = if line.is_some() {
            Display::Flex
        } else {
            Display::None
        };
        if node.display != display {
            node.display = display;
        }
        if let Some(line) = &line {
            ui::set_text(&mut text, line);
        }
    }
}

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn show(
    scale: Res<UiScale>,
    time: Res<Time>,
    scanner: Res<Scanner>,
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
            let wide = window.width().max(window.height()) * 1.3 * k / scale.0;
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
        inside.then_some((echo, on / scale.0, eye.translation().distance(world), fades))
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
        let words = words(echo);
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
            let [r, g, b] = super::veins::color(m);
            Color::linear_rgb(r, g, b)
        }
        Echo::Gas => Color::srgb(0.85, 0.95, 0.3),
    }
}
