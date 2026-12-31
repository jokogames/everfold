//! What a pilot reads in a fight: their shield, their hull, the energy of their weapons, the line of
//! the front; round the target, a frame, how it is, and where to shoot ahead of it; the others who
//! fight, a mark each; from where a blow came; and, once destroyed, when they are back.

use bevy::prelude::*;
use mmo_protocol::arms::{ARMS, Arm, Vitals};
use mmo_protocol::fronts;
use mmo_protocol::logic::Kind;

use super::{FOE, War, color_of, is_foe};
use crate::lang::{french, t};
use crate::ship::{Helm, Helmed, Ship};
use crate::sky::MainCamera;
use crate::space::{Cosmos, distance_text};
use crate::tips::Tip;
use crate::ui::{
    self, ACCENT, BRIGHT, GO, Gauge, Icon, Icons, SOFT, WARM, floating, icon, kicker, label, panel,
    paper, set_text, shown,
};
use crate::voxel::VoxelBody;
use crate::{InGame, Screen};

pub struct HudPlugin;

impl Plugin for HudPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(OnEnter(Screen::Playing), spawn)
            .add_systems(
                Update,
                (own, ended)
                    .after(super::aim)
                    .run_if(in_state(Screen::Playing)),
            )
            .add_systems(
                PostUpdate,
                (frame, marks, blows)
                    .after(bevy::transform::TransformSystems::Propagate)
                    .run_if(in_state(Screen::Playing)),
            );
    }
}

/// How many of those who fight are marked, at most, and from how far.
const MARKS: usize = 14;
const MARKED: f32 = 7_000.0;
/// Blows whose way is shown at once.
const BLOWS: usize = 3;

#[derive(Component)]
struct Panel;
/// The part about the front, there only on one; the name of who holds it and who wants it; how
/// much of its line they have.
#[derive(Component)]
struct FrontPart;
#[derive(Component)]
struct FrontBar(usize);

#[derive(Component, Clone, Copy, PartialEq)]
enum Bar {
    Shield,
    Hull,
    Energy,
    TheirShield,
    TheirHull,
}

#[derive(Component, Clone, Copy, PartialEq)]
enum Says {
    Weapons,
    Hint,
    Front,
    Target,
    Far,
    Ended,
    Back,
}

/// Round the target; the ring where to shoot; the ring where the nose looks.
#[derive(Component)]
struct TargetFrame;
#[derive(Component)]
struct TargetPlate;
#[derive(Component)]
struct LeadRing;
#[derive(Component)]
struct NoseRing;
#[derive(Component)]
struct Mark(usize);
#[derive(Component)]
struct Blow(usize);
#[derive(Component)]
struct EndedPanel;

fn free(width: f32, height: f32) -> Node {
    Node {
        position_type: PositionType::Absolute,
        left: Val::Px(0.0),
        top: Val::Px(0.0),
        width: Val::Px(width),
        height: Val::Px(height),
        ..default()
    }
}

const NOSE: f32 = 26.0;
const LEAD: f32 = 16.0;
const BLOW: f32 = 34.0;

fn spawn(mut commands: Commands, icons: Res<Icons>) {
    let touch = crate::touch::on();
    commands
        .spawn((
            InGame,
            Panel,
            Visibility::Hidden,
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(16.0),
                // (Over the round buttons on a computer; over the thumb's circle on a phone.)
                bottom: if touch { Val::Auto } else { Val::Px(122.0) },
                top: if touch { Val::Px(60.0) } else { Val::Auto },
                width: Val::Px(if touch { 206.0 } else { 250.0 }),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(6.0),
                ..panel(UiRect::axes(Val::Px(14.0), Val::Px(10.0)))
            },
            paper(FOE),
        ))
        .with_children(|card| {
            card.spawn((
                FrontPart,
                Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(4.0),
                    ..default()
                },
                Tip::new(
                    t("The front", "Le front"),
                    t(
                        "Who holds the place, and who wants it. Each ship shot down moves the line; \
                         at its end, the place changes hands.",
                        "Qui tient le lieu, et qui le veut. Chaque vaisseau abattu déplace la \
                         ligne ; au bout, le lieu change de mains.",
                    ),
                ),
            ))
            .with_children(|part| {
                part.spawn((Says::Front, label("", 12.0, 600, BRIGHT)));
                part.spawn(Node {
                    width: Val::Percent(100.0),
                    height: Val::Px(7.0),
                    column_gap: Val::Px(2.0),
                    ..default()
                })
                .with_children(|bar| {
                    for k in 0..2 {
                        bar.spawn((
                            FrontBar(k),
                            Node {
                                height: Val::Percent(100.0),
                                border_radius: BorderRadius::MAX,
                                ..default()
                            },
                            BackgroundColor(SOFT),
                        ));
                    }
                });
            });
            let rows = [
                (
                    Bar::Shield,
                    Icon::Gate(Kind::Shield),
                    ACCENT,
                    Tip::new(
                        t("Shield", "Bouclier"),
                        t(
                            "Takes every hit while it lasts. It comes back after six seconds \
                             without one.",
                            "Il encaisse tout tant qu'il tient. Il revient après six secondes sans \
                             être touché.",
                        ),
                    ),
                ),
                (
                    Bar::Hull,
                    Icon::Ship,
                    GO,
                    Tip::new(
                        t("Hull", "Coque"),
                        t(
                            "Once the shield is down, hits tear blocks off, weapons too. It mends \
                             itself after twenty seconds of peace.",
                            "Sans bouclier, les coups arrachent des blocs, armes comprises. Elle \
                             se répare toute seule après vingt secondes de calme.",
                        ),
                    ),
                ),
                (
                    Bar::Energy,
                    Icon::Bolt,
                    WARM,
                    Tip::new(
                        t("Energy", "Énergie"),
                        t(
                            "Each shot takes some. It comes back by itself, faster with reactors.",
                            "Chaque tir en prend. Elle revient toute seule, plus vite avec des \
                             réacteurs.",
                        ),
                    ),
                ),
            ];
            for (bar, sign, color, tip) in rows {
                card.spawn((
                    Node {
                        align_items: AlignItems::Center,
                        column_gap: Val::Px(9.0),
                        ..default()
                    },
                    tip,
                ))
                .with_children(|row| {
                    row.spawn(icon(&icons, sign, 17.0, color));
                    ui::gauge(row, bar, color, 16);
                });
            }
            card.spawn((Says::Weapons, label("", 12.0, 600, BRIGHT)));
            card.spawn(Node {
                align_items: AlignItems::Center,
                column_gap: Val::Px(7.0),
                ..default()
            })
            .with_children(|row| {
                row.spawn(ui::small_key("R"));
                row.spawn((Says::Hint, label("", 12.0, 500, SOFT)));
            });
        });

    // Over the view: the marks of the others, the target, the rings.
    for k in 0..MARKS {
        commands.spawn((
            InGame,
            Mark(k),
            Pickable::IGNORE,
            Visibility::Hidden,
            Node {
                border_radius: BorderRadius::all(Val::Px(2.0)),
                ..free(9.0, 9.0)
            },
            UiTransform::from_rotation(Rot2::degrees(45.0)),
            BackgroundColor(SOFT),
        ));
    }
    let ring = |wide: f32, color: Color| {
        (
            InGame,
            Pickable::IGNORE,
            Visibility::Hidden,
            Node {
                border: UiRect::all(Val::Px(2.0)),
                border_radius: BorderRadius::MAX,
                ..free(wide, wide)
            },
            BorderColor::all(color),
        )
    };
    commands.spawn((NoseRing, ring(NOSE, BRIGHT.with_alpha(0.65))));
    commands.spawn((LeadRing, ring(LEAD, WARM)));
    commands.spawn((
        InGame,
        TargetFrame,
        Pickable::IGNORE,
        Visibility::Hidden,
        Node {
            border: UiRect::all(Val::Px(2.0)),
            border_radius: ui::corners(14.0),
            ..free(40.0, 40.0)
        },
        BorderColor::all(FOE),
    ));
    commands
        .spawn((
            InGame,
            TargetPlate,
            Pickable::IGNORE,
            Visibility::Hidden,
            Node {
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                row_gap: Val::Px(3.0),
                height: Val::Auto,
                ..free(150.0, 0.0)
            },
        ))
        .with_children(|plate| {
            plate.spawn((
                Says::Target,
                floating("", 13.0, 700, BRIGHT),
                TextLayout::no_wrap(),
            ));
            ui::gauge(plate, Bar::TheirShield, ACCENT, 14);
            ui::gauge(plate, Bar::TheirHull, FOE, 14);
            plate.spawn((Says::Far, floating("", 12.0, 600, SOFT)));
        });
    for k in 0..BLOWS {
        commands.spawn((
            InGame,
            Blow(k),
            Pickable::IGNORE,
            Visibility::Hidden,
            ImageNode::new(icons.get(Icon::Arrow)).with_color(FOE),
            UiTransform::default(),
            free(BLOW, BLOW),
        ));
    }
    commands.spawn((
        InGame,
        EndedPanel,
        Pickable::IGNORE,
        Visibility::Hidden,
        GlobalZIndex(2),
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(0.0),
            right: Val::Px(0.0),
            top: Val::Percent(36.0),
            justify_content: JustifyContent::Center,
            ..default()
        },
        children![(
            Node {
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                row_gap: Val::Px(5.0),
                ..panel(UiRect::axes(Val::Px(30.0), Val::Px(16.0)))
            },
            paper(FOE),
            children![
                kicker(t("SHIP DESTROYED", "VAISSEAU DÉTRUIT"), FOE),
                (Says::Ended, label("", 21.0, 700, BRIGHT)),
                (Says::Back, label("", 14.0, 500, SOFT)),
            ],
        )],
    ));
}

fn say(texts: &mut Query<(&Says, &mut Text)>, what: Says, said: &str) {
    for (says, mut text) in texts.iter_mut() {
        if *says == what {
            set_text(&mut text, said);
        }
    }
}

/// How one's own ship is.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn own(
    cosmos: Res<Cosmos>,
    (helm, help): (Res<Helm>, Res<crate::hud::Help>),
    mut war: ResMut<War>,
    flown: Query<(&Ship, &VoxelBody), With<Helmed>>,
    mut panels: Query<&mut Visibility, With<Panel>>,
    mut parts: Query<&mut Node, (With<FrontPart>, Without<FrontBar>)>,
    mut halves: Query<(&FrontBar, &mut Node, &mut BackgroundColor)>,
    mut bars: Query<(&Bar, &mut Gauge)>,
    mut texts: Query<(&Says, &mut Text)>,
) {
    let Ok(mut seen) = panels.single_mut() else {
        return;
    };
    let ship = flown.single().ok().filter(|(s, _)| s.warp.is_none());
    let Some((ship, body)) = ship.filter(|_| helm.wrecked.is_none()) else {
        seen.set_if_neq(Visibility::Hidden);
        return;
    };
    let front = fronts::at(&cosmos.nav, ship.frame);
    let known = war.know(ship, body).clone();
    let hurt = known.now.shield + 1.0 < known.of.shield || known.now.hull + 1.0 < known.of.hull;
    // (In peace, whole and with the weapons away, there is nothing to say.)
    // (And the card of the keys, open, lies where it is.)
    let wanted = (helm.armed || hurt || front.is_some()) && !help.is_open();
    seen.set_if_neq(shown(wanted));
    if !wanted {
        return;
    }
    let Vitals {
        shield,
        hull,
        energy,
    } = known.now;
    for (bar, mut gauge) in &mut bars {
        let (share, color) = match bar {
            Bar::Shield => (shield / known.of.shield, ACCENT),
            Bar::Hull => (hull / known.of.hull, GO),
            Bar::Energy => (energy / known.of.energy, WARM),
            _ => continue,
        };
        let low = share < 0.3 && *bar != Bar::Energy;
        Gauge::show(&mut gauge, share, if low { FOE } else { color });
    }
    let weapons: Vec<String> = ARMS
        .iter()
        .filter(|arm| known.of.has(**arm) > 0)
        .map(|arm| format!("{} ×{}", arm.name(french()), known.of.has(*arm)))
        .collect();
    let weapons = if weapons.is_empty() {
        t("No weapon", "Aucune arme").to_string()
    } else {
        weapons.join("  ·  ")
    };
    say(&mut texts, Says::Weapons, &weapons);
    let hint = match (helm.armed, crate::touch::on()) {
        (true, _) => t("Put the weapons away", "Ranger les armes"),
        (false, false) => t("Draw the weapons", "Sortir les armes"),
        (false, true) => t(
            "Weapons: the button on the right",
            "Armes : le bouton à droite",
        ),
    };
    say(&mut texts, Says::Hint, hint);
    let line = front.and_then(|f| Some((f, war.lines.get(f)?)));
    for mut node in &mut parts {
        let display = if line.is_some() {
            Display::Flex
        } else {
            Display::None
        };
        if node.display != display {
            node.display = display;
        }
    }
    let Some((front, line)) = line else {
        return;
    };
    let (holder, attacker) = (line.holder(front), line.attacker(front));
    let name = |side: mmo_protocol::arms::Side| side.power().name(french());
    let said = format!(
        "{} {:.0} %  ·  {}",
        name(holder),
        line.held * 100.0,
        name(attacker)
    );
    say(&mut texts, Says::Front, &said);
    for (half, mut node, mut color) in &mut halves {
        let (share, side) = if half.0 == 0 {
            (line.held, holder)
        } else {
            (1.0 - line.held, attacker)
        };
        let width = Val::Percent((share * 100.0).round());
        if node.width != width {
            node.width = width;
        }
        color.set_if_neq(BackgroundColor(color_of(side)));
    }
}

type OnView<'w, 's, T> =
    Query<'w, 's, (&'static mut Node, &'static mut Visibility), (With<T>, Without<Ship>)>;

/// Round the target, and the rings.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn frame(
    time: Res<Time>,
    scale: Res<UiScale>,
    cosmos: Res<Cosmos>,
    helm: Res<Helm>,
    mut war: ResMut<War>,
    camera: Query<(&Camera, &GlobalTransform), With<MainCamera>>,
    ships: Query<(&Ship, &VoxelBody, &GlobalTransform, &Transform)>,
    parents: Query<&GlobalTransform, Without<Ship>>,
    hangs: Query<&ChildOf, With<Helmed>>,
    mut nodes: ParamSet<(
        OnView<TargetFrame>,
        OnView<TargetPlate>,
        OnView<LeadRing>,
        OnView<NoseRing>,
    )>,
    mut edges: Query<&mut BorderColor, With<TargetFrame>>,
    mut rings: Query<&mut BorderColor, (With<NoseRing>, Without<TargetFrame>)>,
    mut bars: Query<(&Bar, &mut Gauge)>,
    mut texts: Query<(&Says, &mut Text)>,
) {
    let own = helm.ship.and_then(|e| ships.get(e).ok());
    let (Some((_, _, own_seen, own_at)), Ok((camera, eye)), true) =
        (own, camera.single(), helm.armed)
    else {
        for (_, mut seen) in &mut nodes.p0() {
            seen.set_if_neq(Visibility::Hidden);
        }
        for (_, mut seen) in &mut nodes.p1() {
            seen.set_if_neq(Visibility::Hidden);
        }
        for (_, mut seen) in &mut nodes.p2() {
            seen.set_if_neq(Visibility::Hidden);
        }
        for (_, mut seen) in &mut nodes.p3() {
            seen.set_if_neq(Visibility::Hidden);
        }
        return;
    };
    let on_view = |at: Vec3| {
        let ahead = eye.forward().dot(at - eye.translation()) > 0.0;
        (camera.world_to_viewport(eye, at).ok())
            .filter(|_| ahead)
            .map(|p| p / scale.0)
    };
    let put = |node: &mut Mut<Node>, seen: &mut Mut<Visibility>, at: Option<Vec2>| {
        seen.set_if_neq(shown(at.is_some()));
        if let Some(at) = at {
            node.left = Val::Px(at.x);
            node.top = Val::Px(at.y);
        }
    };
    // Where the nose looks: as far as the target is, else as far as the guns are good.
    let target = war.target.and_then(|e| ships.get(e).ok());
    let far = target.map_or(700.0, |(.., at)| {
        at.translation.distance(own_at.translation)
    });
    let nose = own_seen.translation() + own_seen.rotation() * Vec3::NEG_Z * far;
    for (mut node, mut seen) in &mut nodes.p3() {
        let at = on_view(nose).map(|p| p - NOSE / 2.0);
        put(&mut node, &mut seen, at);
    }
    // (It blinks when one's shots land.)
    let lands = time.elapsed_secs_f64() - war.landed < 0.12;
    for mut color in &mut rings {
        let wanted = if lands { FOE } else { BRIGHT.with_alpha(0.65) };
        color.set_if_neq(BorderColor::all(wanted));
    }
    // Where to shoot, given in the frame the ships are in.
    let into = hangs
        .single()
        .ok()
        .and_then(|p| parents.get(p.parent()).ok());
    let lead = (war.lead.zip(into))
        .filter(|_| far < Arm::Cannon.shot().reach * 1.2)
        .and_then(|(lead, into)| on_view(into.transform_point(lead)))
        .map(|p| p - LEAD / 2.0);
    for (mut node, mut seen) in &mut nodes.p2() {
        put(&mut node, &mut seen, lead);
    }
    let framed = target.and_then(|(ship, _, at, _)| {
        let middle = on_view(at.translation())?;
        let edge = on_view(at.translation() + eye.up() * ship.extent)?;
        Some((middle, (middle.distance(edge) + 6.0).clamp(16.0, 260.0)))
    });
    for (mut node, mut seen) in &mut nodes.p0() {
        put(&mut node, &mut seen, framed.map(|(at, half)| at - half));
        if let Some((_, half)) = framed {
            node.width = Val::Px(half * 2.0);
            node.height = Val::Px(half * 2.0);
        }
    }
    for (mut node, mut seen) in &mut nodes.p1() {
        let at = framed.map(|(at, half)| at + Vec2::new(-75.0, half + 6.0));
        put(&mut node, &mut seen, at);
    }
    let Some((ship, body, ..)) = target else {
        return;
    };
    // Locked, the frame says it.
    let foe = is_foe(ship, &war.service, &cosmos);
    let color = match (war.lock >= 1.0, foe) {
        (true, _) => WARM,
        (_, true) => FOE,
        _ => SOFT,
    };
    for mut edge in &mut edges {
        edge.set_if_neq(BorderColor::all(color));
    }
    let known = war.know(ship, body).clone();
    for (bar, mut gauge) in &mut bars {
        match bar {
            Bar::TheirShield => {
                Gauge::show(&mut gauge, known.now.shield / known.of.shield, ACCENT);
            }
            Bar::TheirHull => Gauge::show(&mut gauge, known.now.hull / known.of.hull, FOE),
            _ => {}
        }
    }
    let name = ship.pilot.as_deref().unwrap_or(&ship.name);
    say(&mut texts, Says::Target, name);
    let state = if war.lock >= 1.0 {
        t("  ·  LOCKED", "  ·  VERROUILLÉ")
    } else {
        ""
    };
    let said = format!("{}{state}", distance_text(f64::from(far)));
    say(&mut texts, Says::Far, &said);
}

/// The others of the war about, each a mark of its side's colour.
#[allow(clippy::type_complexity)]
fn marks(
    scale: Res<UiScale>,
    helm: Res<Helm>,
    war: Res<War>,
    camera: Query<(&Camera, &GlobalTransform), With<MainCamera>>,
    flown: Query<(&Ship, &GlobalTransform), With<Helmed>>,
    ships: Query<(Entity, &Ship, &GlobalTransform), Without<Helmed>>,
    mut marks: Query<(&Mark, &mut Node, &mut Visibility, &mut BackgroundColor), Without<Ship>>,
) {
    let mut found: Vec<(f32, Vec2, Color)> = Vec::new();
    if helm.armed
        && let (Ok((own, here)), Ok((camera, eye))) = (flown.single(), camera.single())
    {
        for (entity, ship, at) in &ships {
            let Some(side) = ship.side.filter(|_| ship.frame == own.frame) else {
                continue;
            };
            let there = at.translation();
            let far = there.distance(here.translation());
            let ahead = eye.forward().dot(there - eye.translation()) > 0.0;
            if far > MARKED || !ahead || war.target == Some(entity) {
                continue;
            }
            let over = there + eye.up() * (ship.extent + 4.0);
            if let Ok(p) = camera.world_to_viewport(eye, over) {
                found.push((far, p / scale.0, color_of(side)));
            }
        }
        found.sort_by(|a, b| a.0.total_cmp(&b.0));
    }
    for (mark, mut node, mut seen, mut color) in &mut marks {
        let Some((_, at, side)) = found.get(mark.0) else {
            seen.set_if_neq(Visibility::Hidden);
            continue;
        };
        seen.set_if_neq(Visibility::Inherited);
        node.left = Val::Px(at.x - 4.5);
        node.top = Val::Px(at.y - 4.5);
        color.set_if_neq(BackgroundColor(*side));
    }
}

/// An arrow round the middle of the screen, toward whoever struck.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn blows(
    time: Res<Time>,
    scale: Res<UiScale>,
    war: Res<War>,
    windows: Query<&Window>,
    camera: Query<&GlobalTransform, With<MainCamera>>,
    hangs: Query<&ChildOf, With<Helmed>>,
    parents: Query<&GlobalTransform, Without<Ship>>,
    mut arrows: Query<(
        &Blow,
        &mut Node,
        &mut Visibility,
        &mut UiTransform,
        &mut ImageNode,
    )>,
) {
    let now = time.elapsed_secs_f64();
    let into = hangs
        .single()
        .ok()
        .and_then(|p| parents.get(p.parent()).ok());
    let (Ok(window), Ok(eye)) = (windows.single(), camera.single()) else {
        return;
    };
    let middle = window.size() / scale.0 / 2.0;
    let back = eye.affine().inverse();
    for (blow, mut node, mut seen, mut turn, mut image) in &mut arrows {
        let Some(((from, at), into)) = war.hurt.iter().rev().nth(blow.0).zip(into) else {
            seen.set_if_neq(Visibility::Hidden);
            continue;
        };
        let local = back.transform_point3(into.transform_point(*from));
        let way = Vec2::new(local.x, -local.y).normalize_or(Vec2::NEG_Y);
        let there = middle + way * middle.min_element() * 0.42;
        seen.set_if_neq(Visibility::Inherited);
        node.left = Val::Px(there.x - BLOW / 2.0);
        node.top = Val::Px(there.y - BLOW / 2.0);
        turn.rotation = Rot2::radians(way.x.atan2(-way.y));
        let left = (1.0 - (now - at) / 1.2).clamp(0.0, 1.0) as f32;
        image.color = FOE.with_alpha(left);
    }
}

/// Once destroyed: by whom, and when one is back.
fn ended(
    time: Res<Time>,
    helm: Res<Helm>,
    war: Res<War>,
    mut panels: Query<&mut Visibility, With<EndedPanel>>,
    mut texts: Query<(&Says, &mut Text)>,
) {
    let Ok(mut seen) = panels.single_mut() else {
        return;
    };
    seen.set_if_neq(shown(helm.wrecked.is_some()));
    let Some(until) = helm.wrecked else {
        return;
    };
    let by = match &war.killer {
        Some(name) => format!("{} {name}", t("Shot down by", "Abattu par")),
        None => t("Shot down", "Abattu").to_string(),
    };
    say(&mut texts, Says::Ended, &by);
    let left = (until - time.elapsed_secs_f64()).max(0.0).ceil();
    let said = format!(
        "{} {left:.0} s",
        t(
            "The same ship, whole again, in",
            "Le même vaisseau, remis à neuf, dans"
        )
    );
    say(&mut texts, Says::Back, &said);
}
