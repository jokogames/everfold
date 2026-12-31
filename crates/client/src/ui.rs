//! What the interface is made of, the same everywhere: its colours, its texts, panels of night
//! sky, key caps, gauges, and icons drawn by code (no image files).
//!
//! Its look: a dream of the night sky. Panels are pieces of dusk, midnight blue going to a violet
//! mist, their edge lit by a moon out of view and lost in the dark on the other side, a faint halo
//! round them. Words are the colour of the stars; one pale lilac for what can be acted on, the
//! green of an aurora for the way to follow, the gold of a low star for what is to be minded.

use std::collections::HashMap;

use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::text::LetterSpacing;
use mmo_protocol::logic::Kind;

/// Lilac: what can be acted on. Aurora: the way to follow, what is done. Gold: to be minded.
pub const ACCENT: Color = Color::srgb(0.76, 0.78, 1.0);
pub const GO: Color = Color::srgb(0.6, 0.92, 0.83);
pub const WARM: Color = Color::srgb(0.98, 0.87, 0.67);
/// Starlight, and starlight through the mist.
pub const BRIGHT: Color = Color::srgb(0.94, 0.95, 1.0);
pub const SOFT: Color = Color::srgb(0.66, 0.69, 0.83);
/// The night a panel is made of, where it is darkest.
pub const PAPER: Color = Color::srgba(0.035, 0.045, 0.1, 0.99);
/// The mist it goes to.
const MIST: Color = Color::srgba(0.125, 0.105, 0.235, 0.99);
/// A piece laid on it that can be pressed: at rest, lit, chosen.
pub const REST: Color = Color::srgba(0.42, 0.47, 0.85, 0.15);
pub const LIT: Color = Color::srgba(0.56, 0.6, 1.0, 0.36);
pub const ON: Color = Color::srgba(0.56, 0.58, 1.0, 0.46);
/// Hardly there: a row under the mouse, a slot.
pub const FAINT: Color = Color::srgba(0.78, 0.82, 1.0, 0.08);
/// Deeper night: where one writes, what is listed.
pub const WELL: Color = Color::srgba(0.012, 0.016, 0.045, 0.6);
/// A button over the view.
pub const QUIET: Color = Color::srgba(0.045, 0.055, 0.13, 0.72);
/// What is written on lilac, gold, aurora.
pub const INK: Color = Color::srgb(0.05, 0.06, 0.16);

pub struct UiPlugin;

impl Plugin for UiPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Icons>()
            .add_systems(Update, (gauges, hover));
    }
}

/// The smallest a text to be read is written, before the interface's own scale; larger on a phone,
/// where that scale is under one.
fn least() -> f32 {
    if crate::touch::on() { 13.0 } else { 12.5 }
}

/// A text of the interface, on a panel; never too small to be read, whatever the size asked.
pub fn label(value: impl Into<String>, size: f32, weight: u16, color: Color) -> impl Bundle {
    fine(value, size.max(least()), weight, color)
}

/// The same at exactly this size, where a word must hold in a small place and something else says
/// it too (a tile's sign, a round button's place).
pub fn fine(value: impl Into<String>, size: f32, weight: u16, color: Color) -> impl Bundle {
    (
        Text::new(value),
        TextFont::from_font_size(size).with_font_weight(FontWeight(weight)),
        TextColor(color),
    )
}

/// The same over the view itself, where it needs a shadow to be read.
pub fn floating(value: impl Into<String>, size: f32, weight: u16, color: Color) -> impl Bundle {
    (
        label(value, size, weight, color),
        TextShadow {
            offset: Vec2::splat(1.0),
            color: Color::srgba(0.0, 0.0, 0.0, 0.85),
        },
    )
}

/// A small title in spaced capitals.
pub fn kicker(value: impl Into<String>, color: Color) -> impl Bundle {
    (label(value, 12.0, 700, color), LetterSpacing::Px(0.6))
}

/// The way the light falls on every panel, degrees: from its upper left.
const FALL: f32 = 155.0;

/// Night going to mist, so opaque.
fn dusk(share: f32) -> BackgroundGradient {
    let seen = |c: Color| c.with_alpha(c.alpha() * share);
    BackgroundGradient::from(LinearGradient::degrees(
        FALL,
        vec![
            ColorStop::percent(seen(PAPER), 0.0),
            ColorStop::percent(seen(PAPER), 35.0),
            ColorStop::percent(seen(MIST), 100.0),
        ],
    ))
}

/// An edge lit on one side, lost in the dark on the other.
fn rim(light: Color, share: f32) -> BorderGradient {
    BorderGradient::from(LinearGradient::degrees(
        FALL,
        vec![
            ColorStop::percent(light.with_alpha(0.75 * share), 0.0),
            ColorStop::percent(light.with_alpha(0.16 * share), 38.0),
            ColorStop::percent(light.with_alpha(0.05 * share), 70.0),
            ColorStop::percent(light.with_alpha(0.3 * share), 100.0),
        ],
    ))
}

/// What stays on screen while one plays: thinner, no halo, so the view is not hidden behind it.
pub fn veil(edge: Color) -> impl Bundle {
    (dusk(0.84), rim(edge, 0.5))
}

/// The night every panel is made of, its edge and its halo of a colour. (Its `Node` is the
/// caller's: see [`panel`].)
pub fn paper(light: Color) -> impl Bundle {
    (
        dusk(1.0),
        rim(light, 1.0),
        BoxShadow::new(
            Color::srgb(0.42, 0.42, 0.95)
                .mix(&light, 0.25)
                .with_alpha(0.12),
            Val::Px(0.0),
            Val::Px(0.0),
            Val::Px(0.0),
            Val::Px(22.0),
        ),
    )
}

/// Soft corners.
pub fn corners(round: f32) -> BorderRadius {
    BorderRadius::all(Val::Px(round * 0.75))
}

/// A measure of the interface: compact on a computer, wide enough for a thumb on a phone.
pub fn by(computer: f32, phone: f32) -> Val {
    Val::Px(if crate::touch::on() { phone } else { computer })
}

/// The shape of a panel; its margins are drawn in, by less on a phone, where a finger lands.
pub fn panel(padding: UiRect) -> Node {
    let k = if crate::touch::on() { 0.9 } else { 0.7 };
    Node {
        padding: UiRect {
            left: padding.left * k,
            right: padding.right * k,
            top: padding.top * k,
            bottom: padding.bottom * k,
        },
        border: UiRect::all(Val::Px(1.0)),
        border_radius: corners(18.0),
        ..default()
    }
}

/// A key drawn: out of sight where there is no keyboard (`touch.rs`). True: blank, never shown.
#[derive(Component)]
pub struct Cap(pub bool);

/// While it is seen, this key does something here: on a phone, the round button for it shows.
#[derive(Component)]
pub struct Asks(pub KeyCode);

/// What a key is made of.
const CAP: Color = Color::srgba(0.4, 0.44, 0.8, 0.22);

/// A key, as on a keyboard, with what is written on it.
pub fn key(name: impl Into<String>) -> impl Bundle {
    (
        Cap(false),
        Node {
            min_width: Val::Px(24.0),
            height: Val::Px(23.0),
            padding: UiRect::axes(Val::Px(7.0), Val::Px(0.0)),
            border: UiRect::all(Val::Px(1.0)),
            border_radius: BorderRadius::all(Val::Px(6.0)),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            flex_shrink: 0.0,
            ..default()
        },
        BackgroundColor(CAP),
        BorderColor::all(ACCENT.with_alpha(0.45)),
        children![label(name, 12.0, 700, BRIGHT)],
    )
}

/// A smaller key, for what stays on screen; none at all when nothing is written on it.
pub fn small_key(name: &str) -> impl Bundle {
    (
        Cap(name.is_empty()),
        Node {
            display: if name.is_empty() {
                Display::None
            } else {
                Display::Flex
            },
            min_width: Val::Px(20.0),
            height: Val::Px(20.0),
            padding: UiRect::axes(Val::Px(5.0), Val::Px(0.0)),
            border: UiRect::all(Val::Px(1.0)),
            border_radius: BorderRadius::all(Val::Px(5.0)),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            flex_shrink: 0.0,
            ..default()
        },
        BackgroundColor(CAP),
        BorderColor::all(ACCENT.with_alpha(0.35)),
        children![label(name.to_string(), 10.5, 700, BRIGHT)],
    )
}

/// An icon at a size, in a colour.
pub fn icon(icons: &Icons, which: Icon, size: f32, color: Color) -> impl Bundle {
    (
        ImageNode::new(icons.get(which)).with_color(color),
        Node {
            width: Val::Px(size),
            height: Val::Px(size),
            flex_shrink: 0.0,
            ..default()
        },
    )
}

/// A gauge in segments, filled from the left.
#[derive(Component)]
pub struct Gauge {
    pub share: f32,
    pub color: Color,
}

impl Gauge {
    /// Filled to a share, in a colour (marked changed only when it does).
    pub fn show(this: &mut Mut<Gauge>, share: f32, color: Color) {
        if (this.share - share).abs() > 0.002 || this.color != color {
            this.share = share;
            this.color = color;
        }
    }
}

#[derive(Component)]
struct Segment(f32);

pub fn gauge(parent: &mut ChildSpawnerCommands, marker: impl Bundle, color: Color, parts: usize) {
    parent
        .spawn((
            marker,
            Gauge { share: 0.0, color },
            Node {
                width: Val::Percent(100.0),
                height: Val::Px(9.0),
                column_gap: Val::Px(2.0),
                ..default()
            },
        ))
        .with_children(|bar| {
            for k in 0..parts {
                bar.spawn((
                    Segment((k as f32 + 0.5) / parts as f32),
                    Node {
                        flex_grow: 1.0,
                        height: Val::Percent(100.0),
                        border_radius: BorderRadius::MAX,
                        ..default()
                    },
                    BackgroundColor(Color::NONE),
                ));
            }
        });
}

fn gauges(
    bars: Query<(&Gauge, &Children), Changed<Gauge>>,
    mut segments: Query<(&Segment, &mut BackgroundColor)>,
) {
    for (gauge, parts) in &bars {
        for part in parts {
            if let Ok((segment, mut color)) = segments.get_mut(*part) {
                let lit = segment.0 <= gauge.share;
                color.set_if_neq(BackgroundColor(if lit {
                    gauge.color
                } else {
                    gauge.color.with_alpha(0.14)
                }));
            }
        }
    }
}

/// What lights up under the mouse: its background's colour, at rest and lit.
#[derive(Component, PartialEq)]
pub struct Lights(pub Color, pub Color);

#[allow(clippy::type_complexity)]
fn hover(
    mut lit: Query<
        (&Interaction, &Lights, &mut BackgroundColor),
        Or<(Changed<Interaction>, Changed<Lights>)>,
    >,
) {
    for (interaction, lights, mut background) in &mut lit {
        background.set_if_neq(BackgroundColor(match interaction {
            Interaction::None => lights.0,
            _ => lights.1,
        }));
    }
}

pub fn set_text(text: &mut Mut<Text>, wanted: impl AsRef<str>) {
    if text.0 != wanted.as_ref() {
        text.0 = wanted.as_ref().to_string();
    }
}

pub fn shown(visible: bool) -> Visibility {
    if visible {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Icon {
    Journal,
    Compass,
    Ship,
    Check,
    Rock,
    Person,
    Bolt,
    Pick,
    Cargo,
    Target,
    Arrow,
    Keys,
    Build,
    Star,
    Sun,
    Sliders,
    Info,
    Power,
    /// Photons, the money.
    Coin,
    Eye,
    Leaf,
    /// An active block's sign, as on its screens; the lower part is left for a word.
    Gate(Kind),
}

const ICONS: [Icon; 52] = [
    Icon::Journal,
    Icon::Compass,
    Icon::Ship,
    Icon::Check,
    Icon::Rock,
    Icon::Person,
    Icon::Bolt,
    Icon::Pick,
    Icon::Cargo,
    Icon::Target,
    Icon::Arrow,
    Icon::Keys,
    Icon::Build,
    Icon::Star,
    Icon::Sun,
    Icon::Sliders,
    Icon::Info,
    Icon::Power,
    Icon::Coin,
    Icon::Eye,
    Icon::Leaf,
    Icon::Gate(Kind::And),
    Icon::Gate(Kind::Or),
    Icon::Gate(Kind::Not),
    Icon::Gate(Kind::Xor),
    Icon::Gate(Kind::Pulse),
    Icon::Gate(Kind::Activator),
    Icon::Gate(Kind::Pull),
    Icon::Gate(Kind::Push),
    Icon::Gate(Kind::Delay),
    Icon::Gate(Kind::Beacon),
    Icon::Gate(Kind::Full),
    Icon::Gate(Kind::Dock),
    Icon::Gate(Kind::Unload),
    Icon::Gate(Kind::Thruster),
    Icon::Gate(Kind::Gyro),
    Icon::Gate(Kind::Drill),
    Icon::Gate(Kind::SeekRock),
    Icon::Gate(Kind::SeekHome),
    Icon::Gate(Kind::SeekBeacon),
    Icon::Gate(Kind::Range),
    Icon::Gate(Kind::Shutter),
    Icon::Gate(Kind::World),
    Icon::Gate(Kind::Cannon),
    Icon::Gate(Kind::Lance),
    Icon::Gate(Kind::Launcher),
    Icon::Gate(Kind::SeekFoe),
    Icon::Gate(Kind::Turret),
    Icon::Gate(Kind::Shield),
    Icon::Gate(Kind::Reactor),
    Icon::Gate(Kind::Armour),
    Icon::Gate(Kind::Crate),
];

/// The icons, white on nothing, tinted where they are used.
#[derive(Resource)]
pub struct Icons(HashMap<Icon, Handle<Image>>);

impl Icons {
    pub fn get(&self, icon: Icon) -> Handle<Image> {
        self.0.get(&icon).cloned().unwrap_or_default()
    }
}

impl FromWorld for Icons {
    fn from_world(world: &mut World) -> Self {
        let mut images = world.resource_mut::<Assets<Image>>();
        Icons(
            ICONS
                .iter()
                .map(|icon| (*icon, images.add(draw(*icon))))
                .collect(),
        )
    }
}

const ICON_SIZE: u32 = 56;
/// Points tested across a pixel, for smooth edges.
const FINE: u32 = 4;

fn draw(icon: Icon) -> Image {
    let mut data = Vec::with_capacity((ICON_SIZE * ICON_SIZE * 4) as usize);
    let across = (ICON_SIZE * FINE) as f32 / 2.0;
    for y in 0..ICON_SIZE {
        for x in 0..ICON_SIZE {
            let covered = (0..FINE * FINE)
                .filter(|k| {
                    let px = (x * FINE + k % FINE) as f32 + 0.5;
                    let py = (y * FINE + k / FINE) as f32 + 0.5;
                    inside(icon, Vec2::new(px / across - 1.0, 1.0 - py / across))
                })
                .count() as u32;
            data.extend([255, 255, 255, (covered * 255 / (FINE * FINE)) as u8]);
        }
    }
    Image::new(
        Extent3d {
            width: ICON_SIZE,
            height: ICON_SIZE,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    )
}

/// Whether a point is of an active block's sign: the drawings of `device.wgsl`.
fn gate(kind: Kind, p: Vec2) -> bool {
    const W: f32 = 0.06;
    // (The tall ones a little smaller, to stay in the tile.)
    let tall = kind == Kind::Beacon || kind.is_sensor() || kind.is_drive() || kind.is_weapon();
    let p = if tall { p / 0.9 } else { p };
    let line = |a: [f32; 2], b: [f32; 2]| {
        let (a, b) = (Vec2::from(a), Vec2::from(b));
        let t = ((p - a).dot(b - a) / (b - a).length_squared()).clamp(0.0, 1.0);
        p.distance(a + (b - a) * t) < W
    };
    let shield = |p: Vec2| {
        let bow = Vec2::new(p.x + 0.36, p.y.abs() + 0.725).length() - 1.065;
        bow.max(0.605 - p.distance(Vec2::new(-0.86, 0.0)))
    };
    let two = |to: f32| line([-0.72, 0.16], [to, 0.16]) || line([-0.72, -0.16], [to, -0.16]);
    // The same on both sides.
    let q = Vec2::new(p.x.abs(), p.y);
    let both = |a: [f32; 2], b: [f32; 2]| {
        let (a, b) = (Vec2::from(a), Vec2::from(b));
        let t = ((q - a).dot(b - a) / (b - a).length_squared()).clamp(0.0, 1.0);
        q.distance(a + (b - a) * t) < W
    };
    let path = |points: &[[f32; 2]]| points.windows(2).any(|s| both(s[0], s[1]));
    let waves = |p: Vec2, size: f32| {
        let r = p.length() / size;
        r < 0.17 || (p.x.abs() > p.y.abs() && [0.45, 0.8].iter().any(|k| (r - k).abs() * size < W))
    };
    let heading = || both([0.0, 0.74], [0.34, 0.42]);
    let low = p + Vec2::new(0.0, 0.22);
    match kind {
        Kind::And => {
            let round = if p.x > 0.04 {
                p.distance(Vec2::new(0.04, 0.0)) - 0.34
            } else {
                p.y.abs() - 0.34
            };
            round.max(-0.34 - p.x).abs() < W || two(-0.34) || line([0.38, 0.0], [0.72, 0.0])
        }
        Kind::Or => shield(p).abs() < W || two(-0.3) || line([0.42, 0.0], [0.72, 0.0]),
        Kind::Xor => {
            let q = p - Vec2::new(0.08, 0.0);
            let back = q - Vec2::new(-1.05, 0.0);
            shield(q).abs() < W
                || (back.x > 0.0 && (back.length() - 0.605).abs() < W && q.y.abs() < 0.38)
                || two(-0.42)
                || line([0.5, 0.0], [0.72, 0.0])
        }
        Kind::Not => {
            let (a, b, c) = ([-0.36, 0.36], [-0.36, -0.36], [0.24, 0.0]);
            line(a, b)
                || line(b, c)
                || line(c, a)
                || (p.distance(Vec2::new(0.37, 0.0)) - 0.11).abs() < W
                || line([-0.72, 0.0], [-0.36, 0.0])
                || line([0.48, 0.0], [0.72, 0.0])
        }
        Kind::Pulse => [
            ([-0.76, 0.0], [-0.32, 0.0]),
            ([-0.32, 0.0], [-0.14, 0.5]),
            ([-0.14, 0.5], [0.1, -0.46]),
            ([0.1, -0.46], [0.26, 0.0]),
            ([0.26, 0.0], [0.76, 0.0]),
        ]
        .iter()
        .any(|(a, b)| line(*a, *b)),
        Kind::Activator => {
            let r = p.length();
            ((r - 0.42).abs() < W && !(p.y > 0.0 && p.x.abs() < 0.18))
                || line([0.0, 0.6], [0.0, 0.1])
        }
        Kind::Delay => {
            (p.length() - 0.62).abs() < W
                || line([0.0, 0.0], [0.0, 0.42])
                || line([0.0, 0.0], [0.26, 0.0])
        }
        Kind::Beacon => waves(p, 0.9),
        Kind::Full => {
            path(&[[0.56, 0.6], [0.56, -0.6], [0.0, -0.6]])
                || [0.36, 0.04, -0.28]
                    .iter()
                    .any(|y| both([0.0, *y], [0.3, *y]))
        }
        Kind::Dock => {
            path(&[[0.0, 0.66], [0.64, 0.28], [0.64, -0.58], [0.0, -0.58]])
                || p.distance(Vec2::new(0.0, -0.18)) < 0.18
        }
        Kind::Unload => {
            path(&[[0.6, -0.2], [0.6, -0.62], [0.0, -0.62]])
                || path(&[[0.0, 0.66], [0.0, -0.3], [0.26, -0.02]])
        }
        Kind::Thruster => {
            path(&[[0.0, -0.62], [0.2, -0.62], [0.44, -0.06], [0.0, -0.06]])
                || both([0.0, 0.16], [0.0, 0.7])
                || both([0.26, 0.16], [0.26, 0.44])
        }
        Kind::Gyro => {
            (Vec2::new(p.x, (p.y + 0.16) * 2.2).length() - 0.62).abs() < W * 1.5
                || path(&[[0.0, -0.7], [0.0, 0.72], [0.24, 0.46]])
        }
        Kind::Drill => {
            path(&[[0.0, 0.72], [0.4, 0.34], [0.0, -0.04], [0.0, -0.72]])
                || both([0.2, -0.2], [0.34, -0.36])
        }
        Kind::SeekRock => {
            let a = low.y.atan2(low.x);
            let rock = 0.36 + 0.05 * (a * 3.0 + 0.6).sin() + 0.03 * (a * 5.0).cos();
            heading() || (low.length() - rock).abs() < W
        }
        Kind::SeekHome => {
            heading() || path(&[[0.0, 0.16], [0.42, -0.14], [0.42, -0.64], [0.0, -0.64]])
        }
        Kind::SeekBeacon => heading() || waves(low, 0.72),
        Kind::Range => {
            both([0.6, 0.62], [0.0, 0.62])
                || path(&[[0.24, -0.66], [0.0, -0.66], [0.0, 0.36], [0.24, 0.1]])
        }
        // Slats in a frame, half drawn up.
        Kind::Shutter => {
            path(&[[-0.56, -0.68], [-0.56, 0.68], [0.56, 0.68], [0.56, -0.68]])
                || [0.4, 0.12, -0.16]
                    .into_iter()
                    .any(|y| line([-0.5, y], [0.5, y]))
        }
        // A block in a block.
        Kind::World => {
            path(&[
                [-0.62, -0.62],
                [-0.62, 0.62],
                [0.62, 0.62],
                [0.62, -0.62],
                [-0.62, -0.62],
            ]) || (p.x.abs() < 0.22 && p.y.abs() < 0.22)
        }
        Kind::Cannon => {
            path(&[[0.0, -0.66], [0.24, -0.66], [0.24, 0.16], [0.0, 0.16]])
                || line([0.0, 0.32], [0.0, 0.7])
        }
        Kind::Lance => {
            let ring = p.distance(Vec2::new(0.0, -0.4)) - 0.26;
            ring.abs() < W || line([0.0, -0.4], [0.0, 0.72])
        }
        Kind::Launcher => path(&[
            [0.0, 0.72],
            [0.2, 0.4],
            [0.2, -0.3],
            [0.42, -0.62],
            [0.0, -0.42],
        ]),
        Kind::SeekFoe => {
            let r = low.length();
            heading() || (r - 0.32).abs() < W || r < 0.12 || both([0.2, -0.22], [0.46, -0.22])
        }
        Kind::Turret => {
            path(&[[0.0, -0.6], [0.52, -0.6], [0.34, -0.1], [0.0, -0.1]])
                || both([0.15, -0.1], [0.15, 0.64])
        }
        Kind::Shield => path(&[[0.0, 0.7], [0.54, 0.46], [0.54, -0.1], [0.0, -0.72]]),
        Kind::Reactor => {
            (p.length() - 0.64).abs() < W
                || line([0.12, 0.42], [-0.16, -0.02])
                || line([-0.16, -0.02], [0.16, 0.02])
                || line([0.16, 0.02], [-0.12, -0.42])
        }
        Kind::Armour => {
            path(&[[0.0, 0.62], [0.62, 0.62], [0.62, -0.62], [0.0, -0.62]])
                || line([-0.6, 0.0], [0.6, 0.0])
                || line([0.0, 0.0], [0.0, 0.6])
                || both([0.3, -0.6], [0.3, 0.0])
        }
        // A box, its lid and its tape.
        Kind::Crate => {
            path(&[[0.0, 0.5], [0.62, 0.5], [0.62, -0.6], [0.0, -0.6]])
                || line([-0.6, 0.18], [0.6, 0.18])
                || line([0.0, 0.5], [0.0, -0.1])
        }
        // A lens, and arrows to it or from it.
        Kind::Pull | Kind::Push => {
            let turn = if kind == Kind::Pull { -1.0 } else { 1.0 };
            let arrow = |x: f32| {
                let tip = [x + 0.1 * turn, 0.0];
                let back = x - 0.1 * turn;
                line(tip, [back, 0.24]) || line(tip, [back, -0.24])
            };
            (p.x + 0.62).abs() < 0.1 && p.y.abs() < 0.42
                || [-0.2, 0.16, 0.52].into_iter().any(arrow)
        }
    }
}

/// Whether a point of the icon's square (-1 to 1, y up) is of its drawing.
fn inside(icon: Icon, p: Vec2) -> bool {
    let line_at = |p: Vec2, a: [f32; 2], b: [f32; 2], w: f32| {
        let (a, b) = (Vec2::from(a), Vec2::from(b));
        let t = ((p - a).dot(b - a) / (b - a).length_squared()).clamp(0.0, 1.0);
        p.distance(a + (b - a) * t) < w
    };
    let line = |a, b, w| line_at(p, a, b, w);
    let path = |points: &[[f32; 2]], w: f32| points.windows(2).any(|s| line(s[0], s[1], w));
    let shape = |points: &[[f32; 2]]| {
        let mut odd = false;
        for (i, a) in points.iter().enumerate() {
            let b = points[(i + 1) % points.len()];
            if (a[1] > p.y) != (b[1] > p.y)
                && p.x < (b[0] - a[0]) * (p.y - a[1]) / (b[1] - a[1]) + a[0]
            {
                odd = !odd;
            }
        }
        odd
    };
    let disc = |c: [f32; 2], r: f32| p.distance(Vec2::from(c)) < r;
    let ring = |c: [f32; 2], r: f32, w: f32| (p.distance(Vec2::from(c)) - r).abs() < w;
    match icon {
        Icon::Gate(kind) => gate(kind, Vec2::new(p.x, p.y - 0.24) / 0.98),
        // An open book, the same on both sides.
        Icon::Journal => {
            let m = Vec2::new(p.x.abs(), p.y);
            [
                ([0.0, 0.5], [0.0, -0.62]),
                ([0.0, 0.5], [0.8, 0.66]),
                ([0.8, 0.66], [0.8, -0.46]),
                ([0.8, -0.46], [0.0, -0.62]),
                ([0.26, 0.26], [0.55, 0.32]),
                ([0.26, -0.04], [0.55, 0.02]),
            ]
            .iter()
            .any(|(a, b)| line_at(m, *a, *b, 0.075))
        }
        // A star of four points in a ring.
        Icon::Compass => {
            p.x.abs().powf(0.62) + p.y.abs().powf(0.62) < 0.76 || ring([0.0, 0.0], 0.82, 0.07)
        }
        Icon::Star => shape(&[
            [0.00, 0.89],
            [-0.25, 0.28],
            [-0.90, 0.23],
            [-0.40, -0.19],
            [-0.56, -0.83],
            [-0.00, -0.48],
            [0.56, -0.83],
            [0.40, -0.19],
            [0.90, 0.23],
            [0.25, 0.28],
        ]),
        // Its disc and eight rays.
        Icon::Sun => {
            let r = p.length();
            let a = p.y.atan2(p.x) / std::f32::consts::FRAC_PI_4;
            let aside = (a - a.round()).abs() * std::f32::consts::FRAC_PI_4 * r;
            r < 0.42 || ((0.58..0.9).contains(&r) && aside < 0.085)
        }
        // An i in a circle.
        Icon::Info => {
            let r = p.length();
            (0.74..0.92).contains(&r)
                || disc([0.0, 0.4], 0.13)
                || line([0.0, 0.08], [0.0, -0.42], 0.1)
        }
        // The power sign: a ring open at the top, a bar through the gap.
        Icon::Power => {
            let r = p.length();
            ((0.52..0.76).contains(&r) && !(p.y > 0.0 && p.x.abs() < 0.34))
                || line([0.0, 0.84], [0.0, 0.1], 0.1)
        }
        // A wave in a ring.
        Icon::Coin => {
            ring([0.0, 0.0], 0.8, 0.075)
                || p.x.abs() < 0.56 && (p.y - 0.26 * (p.x * 5.6).sin()).abs() < 0.12
        }
        Icon::Eye => {
            let off = p
                .distance(Vec2::new(0.0, 0.62))
                .max(p.distance(Vec2::new(0.0, -0.62)));
            (off - 1.03).abs() < 0.08 || disc([0.0, 0.0], 0.2)
        }
        // Its vein left out, its stalk under it.
        Icon::Leaf => {
            let q = Vec2::new(p.x + p.y, p.y - p.x) * std::f32::consts::FRAC_1_SQRT_2;
            let off = q
                .distance(Vec2::new(0.0, 0.5))
                .max(q.distance(Vec2::new(0.0, -0.5)));
            off < 0.92 && !line([-0.3, -0.3], [0.32, 0.32], 0.06)
                || line([-0.78, -0.78], [-0.5, -0.5], 0.08)
        }
        // Three lines, a knob on each.
        Icon::Sliders => [(0.56, -0.36), (0.0, 0.34), (-0.56, -0.1)]
            .iter()
            .any(|(y, x)| line([-0.8, *y], [0.8, *y], 0.075) || disc([*x, *y], 0.2)),
        // A shuttle from above, nose up.
        Icon::Ship => shape(&[
            [0.0, 0.88],
            [0.2, 0.3],
            [0.26, -0.02],
            [0.86, -0.5],
            [0.86, -0.7],
            [0.26, -0.5],
            [0.2, -0.78],
            [-0.2, -0.78],
            [-0.26, -0.5],
            [-0.86, -0.7],
            [-0.86, -0.5],
            [-0.26, -0.02],
            [-0.2, 0.3],
        ]),
        Icon::Check => path(&[[-0.62, 0.0], [-0.16, -0.46], [0.66, 0.48]], 0.14),
        // A rock, two craters in it.
        Icon::Rock => {
            shape(&[
                [-0.2, 0.8],
                [0.42, 0.68],
                [0.82, 0.18],
                [0.66, -0.48],
                [0.12, -0.82],
                [-0.52, -0.66],
                [-0.84, -0.08],
                [-0.66, 0.5],
            ]) && !ring([0.24, 0.16], 0.24, 0.06)
                && !ring([-0.34, -0.22], 0.15, 0.06)
        }
        Icon::Person => {
            disc([0.0, 0.42], 0.34)
                || (p.y < -0.06 && p.y > -0.8 && disc([0.0, -0.78], 0.7) && p.x.abs() < 0.7)
        }
        Icon::Bolt => shape(&[
            [0.2, 0.9],
            [-0.56, -0.12],
            [-0.06, -0.12],
            [-0.2, -0.9],
            [0.56, 0.16],
            [0.06, 0.16],
        ]),
        // Its handle, and its head bent across the top.
        Icon::Pick => {
            line([-0.62, -0.72], [0.36, 0.4], 0.09)
                || path(
                    &[
                        [-0.34, 0.76],
                        [0.16, 0.72],
                        [0.5, 0.5],
                        [0.72, 0.16],
                        [0.76, -0.34],
                    ],
                    0.11,
                )
        }
        // A crate.
        Icon::Cargo => {
            let outline = [
                [0.0, 0.82],
                [0.72, 0.42],
                [0.72, -0.42],
                [0.0, -0.82],
                [-0.72, -0.42],
                [-0.72, 0.42],
                [0.0, 0.82],
            ];
            path(&outline, 0.08)
                || path(&[[-0.72, 0.42], [0.0, 0.02], [0.72, 0.42]], 0.08)
                || line([0.0, 0.02], [0.0, -0.82], 0.08)
        }
        // A diamond within a diamond.
        Icon::Target => {
            let d = p.x.abs() + p.y.abs();
            d < 0.36 || (0.68..0.9).contains(&d)
        }
        Icon::Arrow => shape(&[[0.0, 0.8], [0.66, -0.6], [0.0, -0.26], [-0.66, -0.6]]),
        // A keyboard.
        Icon::Keys => {
            let frame = [
                [-0.84, 0.5],
                [0.84, 0.5],
                [0.84, -0.5],
                [-0.84, -0.5],
                [-0.84, 0.5],
            ];
            path(&frame, 0.08)
                || [-0.48, -0.16, 0.16, 0.48]
                    .iter()
                    .any(|x| disc([*x, 0.16], 0.1))
                || line([-0.42, -0.2], [0.42, -0.2], 0.09)
        }
        // The crate, one side of it full.
        Icon::Build => {
            inside(Icon::Cargo, p)
                || shape(&[[0.0, 0.02], [0.72, 0.42], [0.72, -0.42], [0.0, -0.82]])
        }
    }
}

/// The key to press, at the head of what it does; nothing where there is no keyboard.
pub fn press(key: &str) -> String {
    if crate::touch::on() {
        String::new()
    } else {
        format!("{key}  ·  ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_is_drawn_within_its_square() {
        for icon in ICONS {
            let mut drawn = 0;
            for y in -20..=20 {
                for x in -20..=20 {
                    let p = Vec2::new(x as f32 / 20.0, y as f32 / 20.0);
                    if inside(icon, p) {
                        drawn += 1;
                        assert!(p.abs().max_element() < 0.99, "{icon:?} {p}");
                    }
                }
            }
            assert!((100..1_300).contains(&drawn), "{icon:?} {drawn}");
        }
    }
}
