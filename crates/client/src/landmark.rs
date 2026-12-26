//! The next body of a trip, marked on the view itself: a ring round it, and beside it a card with
//! what it is, how far, and what is known of it. At the edge of the view, with an arrow, when it is
//! out of it.

use bevy::prelude::*;

use crate::lang::t;
use crate::relativity::Rush;
use crate::ship::{Helmed, Ship};
use crate::sky::MainCamera;
use crate::space::{Cosmos, Origin, distance_text};
use crate::travel::{Autopilot, NavPanel, Passage};
use crate::ui::{self, ACCENT, BRIGHT, Icon, Icons, SOFT, set_text};
use crate::{InGame, Screen, Session};
use mmo_protocol::nav::{self, Anchor, LIGHT_YEAR, Way};

pub struct LandmarkPlugin;

impl Plugin for LandmarkPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Next>()
            .add_systems(OnEnter(Screen::Playing), spawn)
            .add_systems(
                PostUpdate,
                mark.after(crate::player::follow_camera)
                    .before(crate::names::name_bodies)
                    .before(bevy::ui::UiSystems::Prepare)
                    .run_if(in_state(Screen::Playing)),
            );
    }
}

/// The body whose card is on the view: its name is not written there a second time.
#[derive(Resource, Default)]
pub struct Next(pub Option<u32>);

#[derive(Component)]
struct Ring;
#[derive(Component)]
struct Card;
#[derive(Component)]
struct Away;
#[derive(Component, Clone, Copy, PartialEq)]
enum Line {
    Kind,
    Name,
    Far,
    /// What is known of it: the name of a line, and what it says.
    Fact(usize),
    Said(usize),
}

const FACTS: usize = 3;
const WIDTH: f32 = 226.0;
/// Room for the card, whatever it says.
const HEIGHT: f32 = 136.0;

fn spawn(mut commands: Commands, icons: Res<Icons>) {
    commands.spawn((
        InGame,
        Ring,
        Visibility::Hidden,
        Pickable::IGNORE,
        GlobalZIndex(-1),
        Node {
            position_type: PositionType::Absolute,
            border: UiRect::all(Val::Px(1.5)),
            border_radius: BorderRadius::MAX,
            ..default()
        },
        BorderColor::all(ACCENT.with_alpha(0.75)),
    ));
    commands
        .spawn((
            InGame,
            Card,
            Visibility::Hidden,
            Pickable::IGNORE,
            GlobalZIndex(-1),
            Node {
                position_type: PositionType::Absolute,
                width: Val::Px(WIDTH),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(3.0),
                ..ui::panel(UiRect::axes(Val::Px(13.0), Val::Px(9.0)))
            },
            // (Read over the brightest sky there is: all the stars ahead, near light's speed.)
            BackgroundColor(ui::PAPER.with_alpha(1.0)),
            BorderColor::all(Color::NONE),
        ))
        .with_children(|card| {
            let row = Node {
                justify_content: JustifyContent::SpaceBetween,
                align_items: AlignItems::Center,
                column_gap: Val::Px(8.0),
                ..default()
            };
            card.spawn(row.clone()).with_children(|row| {
                row.spawn((Line::Kind, ui::kicker("", ACCENT)));
                row.spawn((
                    Away,
                    Visibility::Hidden,
                    UiTransform::default(),
                    ui::icon(&icons, Icon::Arrow, 17.0, ACCENT),
                ));
            });
            card.spawn((
                Line::Name,
                ui::label("", 17.0, 700, BRIGHT),
                TextLayout::no_wrap(),
            ));
            card.spawn((
                Line::Far,
                ui::label("", 14.0, 600, ACCENT),
                TextLayout::no_wrap(),
            ));
            for i in 0..FACTS {
                card.spawn(row.clone()).with_children(|row| {
                    row.spawn((
                        Line::Fact(i),
                        ui::label("", 12.0, 400, SOFT),
                        TextLayout::no_wrap(),
                    ));
                    row.spawn((
                        Line::Said(i),
                        ui::label("", 12.0, 600, BRIGHT),
                        TextLayout::no_wrap(),
                    ));
                });
            }
        });
}

/// How wide a body is, metres; none for what is no ball.
fn radius(nav: &nav::Nav, beacon: &nav::Beacon) -> f64 {
    let system = nav.system(beacon.system);
    match beacon.anchor {
        Anchor::Star => system.star.radius,
        Anchor::Companion(i) => system.companions[i].star.radius,
        Anchor::Planet(i) => system.planets[i].radius,
        Anchor::Moon(i) => nav.moons(beacon.system)[i].radius,
        Anchor::Portal(_) => f64::from(nav::PORTAL_RADIUS),
        _ => 0.0,
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn mark(
    time: Res<Time>,
    session: Res<Session>,
    cosmos: Res<Cosmos>,
    origin: Res<Origin>,
    rush: Res<Rush>,
    autopilot: Res<Autopilot>,
    (passage, places): (Res<Passage>, Res<NavPanel>),
    mut next: ResMut<Next>,
    mut known: Local<Option<(u32, crate::context::Facts)>>,
    flown: Query<&Ship, With<Helmed>>,
    cameras: Query<(&Camera, &Transform, &Projection), With<MainCamera>>,
    scale: Res<UiScale>,
    mut rings: Query<(&mut Node, &mut Visibility), With<Ring>>,
    mut cards: Query<(&mut Node, &mut Visibility), (With<Card>, Without<Ring>)>,
    mut aways: Query<
        (&mut UiTransform, &mut Visibility),
        (With<Away>, Without<Ring>, Without<Card>),
    >,
    mut lines: Query<(&Line, &mut Text)>,
) {
    let (Ok((mut ring, mut ringed)), Ok((mut card, mut shown)), Ok((mut turn, mut away))) =
        (rings.single_mut(), cards.single_mut(), aways.single_mut())
    else {
        return;
    };
    let now = time.elapsed_secs_f64();
    // (Going down to a world, one looks at the ground.)
    let to = (flown.single().ok())
        .filter(|_| !passage.in_tunnel(now) && !places.open)
        .and_then(|ship| match ship.warp {
            Some(warp) if warp.way != Way::Boost => None,
            Some(warp) => Some(warp.to),
            None => autopilot.heading_to(),
        });
    let view = (to.and_then(|to| Some((to, cosmos.nav.beacon(to)?)))).zip(cameras.single().ok());
    let sized = view.and_then(|(to, (camera, eye, lens))| {
        Some((to, eye, lens, camera.logical_viewport_size()? / scale.0))
    });
    let Some(((to, beacon), eye, lens, size)) = sized else {
        ringed.set_if_neq(Visibility::Hidden);
        shown.set_if_neq(Visibility::Hidden);
        away.set_if_neq(Visibility::Hidden);
        next.0 = None;
        return;
    };
    next.0 = Some(to);
    let universe = session.universe_time(&time);
    let from = origin.0 + eye.translation.as_dvec3();
    let (far, radius) = if beacon.system == cosmos.shown {
        let middle = bevy::math::DVec3::from_array(cosmos.nav.middle(to, universe));
        (middle - from, radius(&cosmos.nav, beacon))
    } else {
        // Another star: where it is in the sky.
        let here = nav::catalog_position(cosmos.shown);
        let there = nav::catalog_position(beacon.system);
        let way: [f64; 3] = std::array::from_fn(|i| (there[i] - here[i]) * LIGHT_YEAR);
        (bevy::math::DVec3::from_array(way), 0.0)
    };
    let d = far.length().max(1.0);
    let (way, shift) = rush.seen((far / d).as_vec3());
    let local = eye.rotation.inverse() * way;
    let fov = match lens {
        Projection::Perspective(p) => p.fov,
        _ => 1.0,
    };
    let focal = size.y * 0.5 / (fov * 0.5).tan();
    let disc = (radius / (d * f64::from(shift))).min(0.95).asin().tan() as f32 * focal;
    let at = size * 0.5 + Vec2::new(local.x, -local.y) / (-local.z).max(1e-3) * focal;
    let inside = local.z < -0.05 && at.cmpgt(Vec2::ZERO).all() && at.cmplt(size).all();
    // The ring, while it is not wider than the view.
    let half = disc.max(11.0) + 6.0;
    if inside && half < size.y * 0.4 {
        ringed.set_if_neq(Visibility::Inherited);
        ring.left = Val::Px(at.x - half);
        ring.top = Val::Px(at.y - half);
        ring.width = Val::Px(half * 2.0);
        ring.height = Val::Px(half * 2.0);
    } else {
        ringed.set_if_neq(Visibility::Hidden);
    }
    // The card on its right; within the view, clear of what is written at its edges.
    let top = if crate::touch::on() { 96.0 } else { 134.0 };
    let low = Vec2::new(14.0, top);
    let high = (size - Vec2::new(WIDTH + 14.0, HEIGHT + 150.0)).max(low);
    let corner = if inside {
        at + Vec2::new(half.min(size.y * 0.3) + 16.0, -HEIGHT * 0.5)
    } else {
        let toward = Vec2::new(local.x, -local.y).normalize_or(Vec2::Y);
        turn.rotation = Rot2::radians(toward.x.atan2(-toward.y));
        size * 0.5 + toward * size - Vec2::new(WIDTH, HEIGHT) * 0.5
    }
    .clamp(low, high);
    shown.set_if_neq(Visibility::Inherited);
    away.set_if_neq(ui::shown(!inside));
    card.left = Val::Px(corner.x);
    card.top = Val::Px(corner.y);
    if known.as_ref().is_none_or(|(id, _)| *id != to) {
        *known = Some((to, crate::context::facts(&cosmos, universe, to)));
    }
    let Some((_, facts)) = known.as_ref() else {
        return;
    };
    for (line, mut text) in &mut lines {
        let said = match *line {
            Line::Kind => format!("{} · {}", t("NEXT", "PROCHAIN"), facts.kind.to_uppercase()),
            Line::Name => facts.title.clone(),
            Line::Far => distance_text((d - radius).max(0.0)),
            Line::Fact(i) => facts.lines.get(i).map_or("", |l| l.0).to_string(),
            Line::Said(i) => facts.lines.get(i).map_or(String::new(), |l| l.1.clone()),
        };
        set_text(&mut text, &said);
    }
}
