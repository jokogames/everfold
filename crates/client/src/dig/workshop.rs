//! Where one betters what one digs with (L): the pick, the hand laser, the suit, the scanner, each
//! for minerals one has. Two buttons under the tool in hand lead to it and to the scanner, for
//! thumbs and to tell the keys.

use bevy::prelude::*;
use mmo_protocol::gear::{self, Ask, Gear, Kind, MOST, PIECES, Piece};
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
                                "Lights up through the rock the veins, the geodes and the pockets of gas \
                                 nearby, and says where the nearest lode is.",
                                "Éclaire à travers la roche les filons, les géodes et les poches de \
                                 gaz proches, et dit où est le gisement le plus proche.",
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
            panel.spawn((
                super::scanner::Heard,
                ui::floating("", 14.0, 600, BRIGHT),
            ));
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

/// What a piece is for, and what bettering it changes: now, then.
fn effect(piece: Piece, gear: Gear) -> (&'static str, String) {
    use mmo_protocol::dig::Tool;
    let says = |gear: Gear| match piece {
        Piece::Pick => 1.0 / gear.pace(Tool::Pick),
        Piece::Laser => 1.0 / gear.pace(Tool::Laser),
        Piece::Suit => gear.deeper(),
        Piece::Scanner => gear.hears(),
    };
    let mut next = gear;
    next.better(piece);
    let (now, then) = (says(gear), says(next));
    let to = |unit: &str, digits: usize| {
        let number = |v: f64| {
            let text = format!("{v:.digits$}");
            if french() {
                text.replace('.', ",")
            } else {
                text
            }
        };
        if gear.of(piece) == MOST {
            format!("{} {unit}", number(now))
        } else {
            format!("{} → {} {unit}", number(now), number(then))
        }
    };
    match piece {
        Piece::Pick => (
            t("Wide bites, up close", "Creuse large, de tout près"),
            to(t("strokes a second", "coups par seconde"), 1),
        ),
        Piece::Laser => (
            t("Thin and precise, from afar", "Creuse fin, et de loin"),
            to(t("strokes a second", "coups par seconde"), 1),
        ),
        Piece::Suit => (
            t("Goes deeper unharmed", "Descend plus bas sans s'abîmer"),
            to(t("m deeper", "m de plus"), 0),
        ),
        Piece::Scanner => (
            t(
                "Lights up what the rock hides",
                "Éclaire ce que cache la roche",
            ),
            to(t("m around", "m à la ronde"), 0),
        ),
    }
}

fn kind(kind: Kind) -> &'static str {
    match kind {
        Kind::Metal => t("Metals", "Métaux"),
        Kind::Crystal => t("Crystals", "Cristaux"),
        Kind::Powder => t("Soft rocks", "Roches tendres"),
        Kind::Rare => t("Rare minerals", "Minerais rares"),
    }
}

/// The goods an ask may be paid with, and how many of each one has.
fn choice(ask: &Ask, goods: &[(Good, u64)]) -> String {
    let names: Vec<String> = (ask.any.iter())
        .map(|good| {
            let held = goods.iter().find(|(g, _)| g == good).map_or(0, |(_, n)| *n);
            match held {
                0 => good.name(french()).to_lowercase(),
                n => format!("{} {n}", good.name(french()).to_lowercase()),
            }
        })
        .collect();
    names.join(", ")
}

/// How much of an ask one has: its name, a bar, the count, and what will do.
fn asked(side: &mut ChildSpawnerCommands, ask: &Ask, goods: &[(Good, u64)], small: bool) {
    let held = ask.held(goods);
    let enough = held >= ask.count;
    let color = if enough { GO } else { WARM };
    side.spawn(Node {
        align_items: AlignItems::Center,
        column_gap: Val::Px(8.0),
        ..default()
    })
    .with_children(|line| {
        line.spawn(Node {
            width: Val::Px(104.0),
            flex_shrink: 0.0,
            ..default()
        })
        .with_child(ui::label(kind(ask.kind), 12.5, 600, BRIGHT));
        line.spawn((
            Node {
                width: Val::Px(90.0),
                height: Val::Px(7.0),
                flex_shrink: 0.0,
                border_radius: BorderRadius::MAX,
                ..default()
            },
            BackgroundColor(ui::REST),
        ))
        .with_child((
            Node {
                width: Val::Percent((held as f32 / ask.count as f32).min(1.0) * 100.0),
                height: Val::Percent(100.0),
                border_radius: BorderRadius::MAX,
                ..default()
            },
            BackgroundColor(color),
        ));
        line.spawn(Node {
            width: Val::Px(66.0),
            flex_shrink: 0.0,
            ..default()
        })
        .with_child(ui::label(
            format!("{held} / {}", ask.count),
            12.5,
            700,
            color,
        ));
        if !small {
            line.spawn(ui::label(choice(ask, goods), 11.5, 500, SOFT));
        }
    });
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
                    width: ui::by(630.0, 700.0),
                    max_width: Val::Percent(96.0),
                    max_height: Val::Percent(97.0),
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(if small { 6.0 } else { 12.0 }),
                    ..ui::panel(UiRect::all(Val::Px(if small { 10.0 } else { 16.0 })))
                },
            ))
            .with_children(|panel| {
                panel.spawn(row(10.0)).with_children(|line| {
                    line.spawn(ui::label(t("Workshop", "Atelier"), 18.0, 700, BRIGHT));
                    let words = if *pays {
                        t(
                            "Trade the minerals you dug for better tools",
                            "Échangez les minerais creusés contre de meilleurs outils",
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
                                    let of = t("level", "niveau");
                                    let level = format!("{of} {} / {MOST}", gear.of(piece));
                                    head.spawn(ui::label(level, 12.0, 500, SOFT));
                                });
                                let (does, change) = effect(piece, *gear);
                                side.spawn(row(8.0)).with_children(|line| {
                                    if !small {
                                        line.spawn(ui::label(does, 12.5, 500, SOFT));
                                    }
                                    line.spawn(ui::label(change, 12.5, 700, ACCENT));
                                });

                                for ask in price.iter().flatten().filter(|a| a.count > 0) {
                                    asked(side, ask, &purse.goods, small);
                                }
                            });
                            let Some(price) = price else {
                                line.spawn(ui::label(t("At its best", "Au mieux"), 12.5, 600, GO));
                                return;
                            };
                            let short: u64 = (price.iter())
                                .map(|a| a.count.saturating_sub(a.held(&purse.goods)))
                                .sum();
                            let can = short == 0;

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
                            let words = if can {
                                t("Better it", "Améliorer").to_string()
                            } else {
                                format!("{} {short}", t("Missing", "Il manque"))
                            };

                            line.spawn(button(Does::Better(piece), words, GO, can, tip));
                        });
                }
            });
        });
    tools.built = Some(wanted);
}
