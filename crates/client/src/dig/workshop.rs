//! Where one betters what one digs with (L): the pick, the hand laser, the suit, the scanner, each
//! for minerals one has. Two buttons under the tool in hand lead to it and to the scanner, for
//! thumbs and to tell the keys.

use bevy::prelude::*;
use mmo_protocol::gear::{self, Ask, Gear, MOST, PIECES, Piece};
use mmo_protocol::market::{Good, Purse};
use mmo_protocol::{ClientMessage, Mode, ServerMessage};

use super::scanner::Scanner;
use super::tool::{Kit, Panel};
use crate::lang::{french, t};
use crate::market::Wallet;
use crate::net::Connection;
use crate::player::Mouse;
use crate::tips::Tip;
use crate::ui::{self, ACCENT, BRIGHT, GO, SOFT, WARM};
use crate::{InGame, Screen, Session};

pub const KEY: KeyCode = KeyCode::KeyL;

pub struct WorkshopPlugin;

impl Plugin for WorkshopPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Tools>()
            .add_systems(
                OnEnter(Screen::Playing),
                start
                    .after(super::tool::start)
                    .before(super::descent::start),
            )
            .add_systems(
                Update,
                (open, press, build)
                    .chain()
                    .run_if(in_state(Screen::Playing)),
            );
    }
}

#[derive(Resource, Default)]
pub struct Tools {
    pub open: bool,
    pub gear: Gear,
    /// Pieces bettered, for the sound of it.
    pub bettered: u32,
    /// What the panel was last made for.
    built: Option<(Gear, Purse, bool)>,
}

impl Tools {
    pub fn said(&mut self, message: ServerMessage) {
        if let ServerMessage::Gear { gear } = message {
            let sum = |g: Gear| PIECES.iter().map(|p| u32::from(g.of(*p))).sum::<u32>();
            if sum(gear) > sum(self.gear) {
                self.bettered += 1;
            }
            self.gear = gear;
        }
    }
}

#[derive(Component)]
struct Root;

#[derive(Component, Clone, Copy)]
enum Does {
    Scan,
    Open,
    Shut,
    Better(Piece),
}

fn start(
    mut commands: Commands,
    session: Res<Session>,
    mut tools: ResMut<Tools>,
    panels: Query<Entity, With<Panel>>,
) {
    *tools = Tools {
        gear: session.welcome.gear,
        ..default()
    };
    for panel in &panels {
        commands.entity(panel).with_children(|panel| {
            panel
                .spawn((
                    super::tool::Digging,
                    Pickable::IGNORE,
                    Node {
                        column_gap: Val::Px(6.0),
                        ..default()
                    },
                ))
                .with_children(|row| {
                    row.spawn(button(
                        Does::Scan,
                        format!("{}{}", ui::press("C"), t("Scan", "Sonder")),
                        BRIGHT,
                        true,
                        Tip::new(
                            t("Scanner", "Sonde"),
                            t(
                                "Hears through the rock: seams, geodes, and pockets of gas nearby.",
                                "Écoute à travers la roche : les filons, les géodes, et les poches \
                                 de gaz toutes proches.",
                            ),
                        )
                        .key("C"),
                    ));
                    row.spawn(button(
                        Does::Open,
                        format!("{}{}", ui::press("L"), t("Workshop", "Atelier")),
                        BRIGHT,
                        true,
                        Tip::new(
                            t("Workshop", "Atelier"),
                            t(
                                "Better tools, a tougher suit, a sharper scanner, for the minerals \
                                 you dug.",
                                "De meilleurs outils, une combinaison plus solide, une sonde plus \
                                 fine, contre les minerais que vous avez creusés.",
                            ),
                        )
                        .key("L"),
                    ));
                });
        });
    }
}

fn button(does: Does, words: String, color: Color, can: bool, tip: Tip) -> impl Bundle {
    let rest = if can { ui::QUIET } else { Color::NONE };
    let ink = if can { color } else { SOFT.with_alpha(0.45) };
    (
        does,
        Interaction::default(),
        Node {
            height: Val::Px(if crate::touch::on() { 36.0 } else { 27.0 }),
            padding: UiRect::horizontal(Val::Px(10.0)),
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            border: UiRect::all(Val::Px(1.0)),
            border_radius: ui::corners(10.0),
            flex_shrink: 0.0,
            ..default()
        },
        ui::Lights(rest, if can { ui::LIT } else { Color::NONE }),
        BackgroundColor(rest),
        BorderColor::all(ink.with_alpha(0.3)),
        tip,
        children![(Pickable::IGNORE, ui::label(words, 12.5, 600, ink))],
    )
}

fn open(
    keys: Res<ButtonInput<KeyCode>>,
    typing: Res<crate::typing::Typing>,
    mouse: Res<Mouse>,
    kit: Res<Kit>,
    mut tools: ResMut<Tools>,
) {
    if tools.open && !kit.can {
        tools.open = false;
    }
    if keys.just_pressed(KEY) && typing.0.is_none() && (tools.open || (kit.can && !mouse.open)) {
        tools.open = !tools.open;
    }
}

fn press(
    pressed: Query<(&Interaction, &Does), Changed<Interaction>>,
    connection: Option<Res<Connection>>,
    mut tools: ResMut<Tools>,
    mut scanner: ResMut<Scanner>,
) {
    for (_, does) in (pressed.iter()).filter(|(i, _)| **i == Interaction::Pressed) {
        match *does {
            Does::Scan => scanner.asked = true,
            Does::Open => tools.open = true,
            Does::Shut => tools.open = false,
            Does::Better(piece) => {
                if let Some(connection) = &connection {
                    connection.send(ClientMessage::Better { piece });
                }
            }
        }
    }
}

fn name(piece: Piece) -> &'static str {
    match piece {
        Piece::Pick => t("Pick", "Pioche"),
        Piece::Laser => t("Hand laser", "Laser à main"),
        Piece::Suit => t("Suit", "Combinaison"),
        Piece::Scanner => t("Scanner", "Sonde"),
    }
}

/// What a piece does now, and what it would once bettered.
fn effect(piece: Piece, gear: Gear) -> String {
    let says = |gear: Gear| {
        use mmo_protocol::dig::Tool;
        match piece {
            Piece::Pick => 1.0 / gear.pace(Tool::Pick),
            Piece::Laser => 1.0 / gear.pace(Tool::Laser),
            Piece::Suit => gear.deeper(),
            Piece::Scanner => gear.hears(),
        }
    };
    let mut next = gear;
    next.better(piece);
    let (now, then) = (says(gear), says(next));
    let to = |unit: &str, digits: usize| {
        if gear.of(piece) == MOST {
            format!("{now:.digits$} {unit}")
        } else {
            format!("{now:.digits$} → {then:.digits$} {unit}")
        }
    };
    match piece {
        Piece::Pick | Piece::Laser => to(t("strokes a second", "coups par seconde"), 1),
        Piece::Suit => format!(
            "{} {}",
            t("Bears", "Tient"),
            to(t("m deeper", "m plus bas"), 0)
        ),
        Piece::Scanner => to(t("m around", "m à la ronde"), 0),
    }
}

fn asked(ask: &Ask, goods: &[(Good, u64)]) -> (String, bool) {
    let names: Vec<&str> = ask.any.iter().map(|g| g.name(french())).collect();
    let held = ask.held(goods);
    let words = format!("{} / {}  {}", held, ask.count, names.join(", "));
    (words, held >= ask.count)
}

fn build(
    mut commands: Commands,
    playing: Res<crate::ghost::Playing>,
    wallet: Res<Wallet>,
    mut tools: ResMut<Tools>,
    roots: Query<Entity, With<Root>>,
) {
    if !tools.open {
        if tools.built.is_some() {
            tools.built = None;
            for root in &roots {
                commands.entity(root).despawn();
            }
        }
        return;
    }
    let wanted = (tools.gear, wallet.0.clone(), playing.0 == Mode::Survival);
    if tools.built.as_ref() == Some(&wanted) {
        return;
    }
    for root in &roots {
        commands.entity(root).despawn();
    }
    let small = crate::touch::on();
    let (gear, purse, pays) = &wanted;
    let row = |gap: f32| Node {
        align_items: AlignItems::Center,
        column_gap: Val::Px(gap),
        ..default()
    };
    commands
        .spawn((
            Root,
            InGame,
            Pickable::IGNORE,
            GlobalZIndex(6),
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
        ))
        .with_children(|root| {
            root.spawn((
                Interaction::default(),
                ui::paper(WARM),
                Node {
                    width: Val::Px(600.0),
                    max_width: Val::Percent(96.0),
                    max_height: Val::Percent(97.0),
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(if small { 6.0 } else { 12.0 }),
                    ..ui::panel(UiRect::all(Val::Px(if small { 10.0 } else { 16.0 })))
                },
            ))
            .with_children(|panel| {
                panel.spawn(row(10.0)).with_children(|line| {
                    line.spawn(ui::label(t("Workshop", "Atelier"), 20.0, 700, BRIGHT));
                    let words = if *pays {
                        t(
                            "Any of the minerals named will do",
                            "Au choix parmi les minerais cités",
                        )
                    } else {
                        t(
                            "Outside survival, all is at its best",
                            "Hors survie, tout est au mieux",
                        )
                    };
                    line.spawn(ui::label(words, 12.5, 500, SOFT));
                    line.spawn(Node {
                        margin: UiRect::left(Val::Auto),
                        ..default()
                    })
                    .with_child(button(
                        Does::Shut,
                        "×".into(),
                        BRIGHT,
                        true,
                        Tip::new(t("Close", "Fermer"), "").key(t("Esc", "Échap")),
                    ));
                });
                for piece in PIECES {
                    let price = gear::price(piece, gear.of(piece)).filter(|_| *pays);
                    panel
                        .spawn((
                            Node {
                                column_gap: Val::Px(12.0),
                                align_items: AlignItems::Center,
                                padding: UiRect::axes(Val::Px(12.0), Val::Px(8.0)),
                                border_radius: ui::corners(12.0),
                                ..default()
                            },
                            BackgroundColor(ui::WELL),
                        ))
                        .with_children(|line| {
                            line.spawn(Node {
                                flex_direction: FlexDirection::Column,
                                flex_grow: 1.0,
                                flex_basis: Val::Px(0.0),
                                row_gap: Val::Px(3.0),
                                ..default()
                            })
                            .with_children(|side| {
                                side.spawn(row(8.0)).with_children(|head| {
                                    head.spawn(ui::label(name(piece), 15.0, 700, BRIGHT));
                                    for k in 0..MOST {
                                        let lit = k < gear.of(piece);
                                        head.spawn((
                                            Node {
                                                width: Val::Px(9.0),
                                                height: Val::Px(9.0),
                                                border_radius: BorderRadius::MAX,
                                                ..default()
                                            },
                                            BackgroundColor(if lit { GO } else { ui::REST }),
                                        ));
                                    }
                                    head.spawn(ui::label(effect(piece, *gear), 12.5, 500, ACCENT));
                                });
                                for ask in price.iter().flatten().filter(|a| a.count > 0) {
                                    let (words, enough) = asked(ask, &purse.goods);
                                    let color = if enough { GO } else { SOFT };
                                    side.spawn(ui::label(words, 12.0, 500, color));
                                }
                            });
                            let Some(price) = price else {
                                line.spawn(ui::label(t("At its best", "Au mieux"), 12.5, 600, GO));
                                return;
                            };
                            let can = price.iter().all(|a| asked(a, &purse.goods).1);
                            let tip = Tip::new(
                                t("Better it", "Améliorer"),
                                if can {
                                    t(
                                        "Takes the minerals asked for.",
                                        "Prend les minerais demandés.",
                                    )
                                } else {
                                    t(
                                        "Some of the minerals asked for are missing.",
                                        "Il manque des minerais demandés.",
                                    )
                                },
                            );
                            let words = t("Better it", "Améliorer").to_string();
                            line.spawn(button(Does::Better(piece), words, GO, can, tip));
                        });
                }
            });
        });
    tools.built = Some(wanted);
}
