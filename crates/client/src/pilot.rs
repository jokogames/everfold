//! The autopilot as the ordinary way to travel: always there at the top of the screen, saying where
//! it would go, and one key for it, P (on a phone, its round button, or a tap on it). P goes to the
//! place last picked or left half way, else where the quest one follows leads; with neither, it
//! opens the navigation. Pressed again, it stops. While a trip has its own panel (`cockpit.rs`),
//! that one stands in the same place, with the same key.

use bevy::prelude::*;
use mmo_protocol::nav::Frame;
use mmo_protocol::rules;

use crate::cockpit::VoyagePanel;
use crate::ghost::Ghost;
use crate::journal::{Journal, Onward};
use crate::lang::t;
use crate::pause::Pause;
use crate::player::{Footing, Player};
use crate::ship::{Helm, Helmed, Ship};
use crate::space::Cosmos;
use crate::travel::{Autopilot, NavPanel, Passage, resume};
use crate::ui::{self, ACCENT, BRIGHT, GO, Icon, Icons, SOFT, set_text, shown};
use crate::{InGame, Screen};

/// The key that turns it on and off.
pub const KEY: KeyCode = KeyCode::KeyP;
pub const CAP: &str = "P";

/// The key is heard here before the list of places, which hears it too while it is open.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct HearsKey;

/// The button is drawn, or left out when the trip's panel is there.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct Shows;

pub struct PilotPlugin;

impl Plugin for PilotPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(OnEnter(Screen::Playing), spawn)
            .add_systems(
                Update,
                (
                    toggle.in_set(HearsKey).run_if(crate::loading::loaded),
                    show.in_set(Shows),
                )
                    .run_if(in_state(Screen::Playing)),
            );
    }
}

/// The button at the top of the screen.
#[derive(Component)]
struct Chip;
#[derive(Component)]
struct ChipRoot;
#[derive(Component)]
struct ChipIcon;
#[derive(Component, Clone, Copy, PartialEq)]
enum Says {
    State,
    Where,
    Does,
}

fn spawn(mut commands: Commands, mut autopilot: ResMut<Autopilot>, icons: Res<Icons>) {
    autopilot.course = None;
    let touch = crate::touch::on();
    commands
        .spawn((
            InGame,
            ChipRoot,
            Visibility::Hidden,
            Pickable::IGNORE,
            Node {
                position_type: PositionType::Absolute,
                left: Val::ZERO,
                right: Val::ZERO,
                top: Val::Px(if touch { 10.0 } else { 12.0 }),
                justify_content: JustifyContent::Center,
                ..default()
            },
        ))
        .with_children(|root| {
            root.spawn((
                Chip,
                crate::tips::Tip::new(
                    t("Autopilot", "Pilote auto"),
                    t(
                        "Takes you to the place you chose, on foot then by ship. Again to stop it; \
                         with nowhere chosen, it opens the navigation.",
                        "Vous emmène au lieu choisi, à pied puis en vaisseau. Encore une fois pour \
                         le couper ; sans lieu choisi, il ouvre la navigation.",
                    ),
                )
                .key(CAP),
                Button,
                ui::Lights(ui::QUIET, ui::LIT),
                Node {
                    height: Val::Px(if touch { 46.0 } else { 40.0 }),
                    align_items: AlignItems::Center,
                    column_gap: Val::Px(9.0),
                    padding: UiRect::horizontal(Val::Px(12.0)),
                    border: UiRect::all(Val::Px(1.0)),
                    border_radius: ui::corners(12.0),
                    ..default()
                },
                BackgroundColor(ui::QUIET),
                BorderColor::all(ACCENT.with_alpha(0.4)),
                children![
                    (
                        ChipIcon,
                        Pickable::IGNORE,
                        ui::icon(&icons, Icon::Compass, 21.0, ACCENT)
                    ),
                    (
                        Pickable::IGNORE,
                        Node {
                            flex_direction: FlexDirection::Column,
                            ..default()
                        },
                        children![
                            (Says::State, ui::label("", 10.5, 700, ACCENT)),
                            (
                                Says::Where,
                                ui::label("", 14.0, 700, BRIGHT),
                                TextLayout::no_wrap(),
                            ),
                        ],
                    ),
                    (
                        Pickable::IGNORE,
                        Node {
                            margin: UiRect::left(Val::Px(5.0)),
                            ..default()
                        },
                        children![ui::key(CAP)],
                    ),
                    (
                        Says::Does,
                        Pickable::IGNORE,
                        ui::label("", 13.0, 500, SOFT),
                        TextLayout::no_wrap(),
                    ),
                ],
            ));
        });
}

/// P, or the button: off to where one wants to go, or a stop.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn toggle(
    keys: Res<ButtonInput<KeyCode>>,
    time: Res<Time>,
    pressed: Query<&Interaction, (Changed<Interaction>, With<Chip>)>,
    (pause, ghost, compas): (Res<Pause>, Res<Ghost>, Option<Res<crate::compas::Compas>>),
    (mut join, mut stroll): (
        ResMut<crate::join::Join>,
        ResMut<crate::context::Stroll>,
    ),
    cosmos: Res<Cosmos>,
    passage: Res<Passage>,
    journal: Option<ResMut<Journal>>,
    helm: Option<ResMut<Helm>>,
    mut panel: ResMut<NavPanel>,
    mut autopilot: ResMut<Autopilot>,
    mut onward: ResMut<Onward>,
    ships: Query<(&Ship, &Transform), With<Helmed>>,
    players: Query<&Footing, With<Player>>,
) {
    let key = keys.just_pressed(KEY);
    let button = pressed.iter().any(|i| *i == Interaction::Pressed);
    let (true, Some(mut helm)) = (key || button, helm) else {
        return;
    };
    // (With a place picked in the open navigation, the key goes there: see `places::pick`.)
    if pause.open
        || ghost.on
        || compas.is_some_and(|c| c.active)
        || key && crate::places::picks(&panel, &autopilot)
    {
        return;
    }
    let flown = ships.single().ok().filter(|_| helm.ship.is_some());
    if helm.ship.is_some() && flown.is_none() {
        return;
    }
    let now = time.elapsed_secs_f64();
    let away = passage.holds(now) || flown.is_some_and(|(ship, _)| ship.warp.is_some());
    let joining = join.to().is_some();
    if autopilot.engaged() || autopilot.then.is_some() || away || joining {
        if joining {
            join.stop();
            stroll.stop();
        }
        helm.stop = !joining || autopilot.engaged() || away;
        return;
    }
    let feet = players.single().map_or(Frame::Station, |f| f.frame);
    if resume(&mut autopilot, &cosmos, &passage, flown, feet, now) {
        panel.open = false;
        return;
    }
    let frame = flown.map_or(feet, |(ship, _)| ship.frame);
    let full = flown.is_some_and(|(ship, _)| ship.hold >= rules::HOLD);
    let quest = journal
        .as_ref()
        .and_then(|j| j.heads_for(&cosmos.nav, frame, full));
    if quest.is_some() {
        onward.0 = true;
        panel.open = false;
        return;
    }
    panel.open = true;
    if let Some(mut journal) = journal {
        journal.open = false;
    }
    let pick = t(
        "Pick a place, the autopilot does the rest",
        "Choisissez un lieu, le pilote auto fait le reste",
    );
    autopilot.notice = Some((pick.into(), now + 4.0));
}

/// Where it would go, or what it is doing when no panel says it.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn show(
    time: Res<Time>,
    cosmos: Res<Cosmos>,
    autopilot: Res<Autopilot>,
    (ghost, compas): (Res<Ghost>, Option<Res<crate::compas::Compas>>),
    join: Res<crate::join::Join>,
    journal: Option<Res<Journal>>,
    flown: Query<&Ship, With<Helmed>>,
    players: Query<&Footing, With<Player>>,
    voyages: Query<&Visibility, (With<VoyagePanel>, Without<ChipRoot>)>,
    mut roots: Query<&mut Visibility, With<ChipRoot>>,
    mut chips: Query<&mut BorderColor, With<Chip>>,
    mut icons: Query<&mut ImageNode, With<ChipIcon>>,
    mut texts: Query<(&Says, &mut Text, &mut TextColor)>,
    mut quest: Local<(f64, Option<String>)>,
) {
    let Ok(mut seen) = roots.single_mut() else {
        return;
    };
    let travelling = voyages.iter().any(|v| *v != Visibility::Hidden);
    let wanted = !travelling && !ghost.on && !compas.is_some_and(|c| c.active);
    seen.set_if_neq(shown(wanted));
    if !wanted {
        return;
    }
    let ship = flown.single().ok();
    let feet = players.single().map_or(Frame::Station, |f| f.frame);
    let frame = ship.map_or(feet, |s| s.frame);
    let on = autopilot.engaged() || autopilot.then.is_some() || join.to().is_some();
    let to = if let Some(name) = join.to() {
        name.to_string()
    } else if on {
        autopilot.bound_for(&cosmos).unwrap_or_default()
    } else if let Some(name) = autopilot.course_name(&cosmos, frame) {
        name
    } else {
        // (Looked for now and then: it goes through many places.)
        let now = time.elapsed_secs_f64();
        if (now - quest.0).abs() > 0.4 {
            let full = ship.is_some_and(|s| s.hold >= rules::HOLD);
            *quest = (
                now,
                journal.and_then(|j| j.heads_for(&cosmos.nav, frame, full)),
            );
        }
        quest.1.clone().unwrap_or_else(|| {
            let pick = t("Pick a destination", "Choisir une destination");
            pick.into()
        })
    };
    let color = if on { GO } else { ACCENT };
    for (says, mut text, mut tint) in &mut texts {
        match says {
            Says::State => {
                let state = if on {
                    t("AUTOPILOT ON", "PILOTE AUTO ACTIVÉ")
                } else {
                    t("AUTOPILOT", "PILOTE AUTO")
                };
                set_text(&mut text, state);
                tint.set_if_neq(TextColor(color));
            }
            Says::Where => set_text(&mut text, &to),
            Says::Does => {
                let does = if on {
                    t("Stop", "Couper")
                } else {
                    t("Go", "Partir")
                };
                set_text(&mut text, does);
            }
        }
    }
    for mut border in &mut chips {
        border.set_if_neq(BorderColor::all(color.with_alpha(if on {
            0.9
        } else {
            0.4
        })));
    }
    for mut face in &mut icons {
        if face.color != color {
            face.color = color;
        }
    }
}
