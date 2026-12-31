//! The bar at the bottom of the view, on foot: what one takes in hand, the wheel going along it, 1
//! to 3, or a finger. While one builds, the Compas's belt is in its place (`inventory.rs`).

use bevy::input::mouse::AccumulatedMouseScroll;
use bevy::prelude::*;
use mmo_protocol::dig::Tool;

use super::tool::{Kit, name};
use crate::lang::t;
use crate::tips::Tip;
use crate::ui::{self, ACCENT, BRIGHT, Icon, Icons, SOFT};
use crate::{InGame, Screen};

pub struct BarPlugin;

impl Plugin for BarPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(OnEnter(Screen::Playing), spawn)
            .add_systems(
                Update,
                show.after(super::tool::choose)
                    .run_if(in_state(Screen::Playing)),
            );
    }
}

/// What the slots hold, in their order.
const ITEMS: [(Option<Tool>, Icon); 3] = [
    (None, Icon::Person),
    (Some(Tool::Pick), Icon::Pick),
    (Some(Tool::Laser), Icon::Bolt),
];
const DIGITS: [KeyCode; ITEMS.len()] = [KeyCode::Digit1, KeyCode::Digit2, KeyCode::Digit3];

#[derive(Component)]
struct Bar;
#[derive(Component)]
pub(super) struct Slot(usize);
/// The name of what is in hand.
#[derive(Component)]
struct InHand;

fn words(tool: Option<Tool>) -> &'static str {
    tool.map_or(t("Empty hands", "Mains libres"), name)
}

/// What is asked for now, if anything: by its key, the wheel, or a click.
pub(super) fn asked(
    now: Option<Tool>,
    keys: &ButtonInput<KeyCode>,
    scroll: &AccumulatedMouseScroll,
    pressed: &Query<(&Slot, &Interaction), Changed<Interaction>>,
) -> Option<Option<Tool>> {
    let clicked = pressed
        .iter()
        .find(|(_, i)| **i == Interaction::Pressed)
        .map(|(slot, _)| slot.0);
    let typed = DIGITS.iter().position(|key| keys.just_pressed(*key));
    let at = ITEMS.iter().position(|(tool, _)| *tool == now).unwrap_or(0);
    // (On a phone, two fingers that part are no wheel.)
    let step = if crate::touch::on() {
        0
    } else {
        crate::player::step(scroll)
    };
    let rolled = (step != 0).then(|| along(at, step));
    clicked.or(typed).or(rolled).map(|i| ITEMS[i].0)
}

fn along(at: usize, step: i32) -> usize {
    (at as i32 + step).rem_euclid(ITEMS.len() as i32) as usize
}

fn spawn(mut commands: Commands, icons: Res<Icons>) {
    commands
        .spawn((
            InGame,
            Bar,
            Visibility::Hidden,
            Pickable::IGNORE,
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                bottom: Val::Px(14.0),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                row_gap: Val::Px(4.0),
                ..default()
            },
        ))
        .with_children(|root| {
            root.spawn((InHand, ui::floating("", 14.0, 700, BRIGHT)));
            root.spawn((
                Pickable::IGNORE,
                Node {
                    align_items: AlignItems::End,
                    column_gap: Val::Px(6.0),
                    padding: UiRect::all(Val::Px(6.0)),
                    border: UiRect::all(Val::Px(1.0)),
                    border_radius: ui::corners(12.0),
                    ..default()
                },
                ui::veil(ACCENT),
            ))
            .with_children(|bar| {
                for (i, (tool, icon)) in ITEMS.into_iter().enumerate() {
                    bar.spawn((
                        Slot(i),
                        Button,
                        Tip::new(
                            words(tool),
                            match tool {
                                None => t(
                                    "Nothing in hand.",
                                    "Rien en main.",
                                ),
                                Some(_) => t(
                                    "Digs the ground of the worlds: the left button, where one looks.",
                                    "Creuse le sol des mondes : clic gauche, là où l'on regarde.",
                                ),
                            },
                        ),
                        Node {
                            width: Val::Px(48.0),
                            height: Val::Px(48.0),
                            align_items: AlignItems::Center,
                            justify_content: JustifyContent::Center,
                            border: UiRect::all(Val::Px(2.0)),
                            border_radius: BorderRadius::all(Val::Px(9.0)),
                            ..default()
                        },
                        BackgroundColor(ui::WELL),
                        BorderColor::all(SOFT.with_alpha(0.25)),
                        children![
                            (Pickable::IGNORE, ui::icon(&icons, icon, 24.0, BRIGHT)),
                            (
                                Pickable::IGNORE,
                                Node {
                                    position_type: PositionType::Absolute,
                                    left: Val::Px(4.0),
                                    top: Val::Px(1.0),
                                    ..default()
                                },
                                ui::floating((i + 1).to_string(), 11.0, 700, BRIGHT),
                            ),
                        ],
                    ));
                }
                // (On a phone, a round button builds.)
                if crate::touch::on() {
                    return;
                }
                bar.spawn((
                    Pickable::IGNORE,
                    Node {
                        flex_direction: FlexDirection::Column,
                        align_items: AlignItems::Center,
                        justify_content: JustifyContent::Center,
                        row_gap: Val::Px(3.0),
                        margin: UiRect::horizontal(Val::Px(4.0)),
                        height: Val::Px(48.0),
                        ..default()
                    },
                    children![
                        ui::small_key("B"),
                        ui::label(t("build", "construire"), 10.5, 600, SOFT),
                    ],
                ));
            });
        });
}

fn show(
    kit: Res<Kit>,
    mut bars: Query<&mut Visibility, With<Bar>>,
    mut slots: Query<(&Slot, &Interaction, &mut BorderColor, &mut Node)>,
    mut names: Query<&mut Text, With<InHand>>,
) {
    for mut seen in &mut bars {
        seen.set_if_neq(ui::shown(kit.hands));
    }
    for (slot, interaction, mut border, mut node) in &mut slots {
        let here = ITEMS[slot.0].0 == kit.tool;
        border.set_if_neq(BorderColor::all(match (here, *interaction) {
            (true, _) => ACCENT,
            (false, Interaction::None) => SOFT.with_alpha(0.25),
            (false, _) => SOFT.with_alpha(0.7),
        }));
        let lift = Val::Px(if here { 6.0 } else { 0.0 });
        if node.margin.bottom != lift {
            node.margin.bottom = lift;
        }
    }
    for mut text in &mut names {
        ui::set_text(&mut text, kit.tool.map_or("", name));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wheel_goes_round_the_bar() {
        assert_eq!(along(0, 1), 1);
        assert_eq!(along(ITEMS.len() - 1, 1), 0);
        assert_eq!(along(0, -1), ITEMS.len() - 1);
    }
}
