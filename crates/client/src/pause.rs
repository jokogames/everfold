//! The menu Escape opens over the game: back to it, the navigation, the journal, the settings, the
//! keys, the way out. The game is everyone's: it goes on behind. Escape first closes what is open.

use bevy::input::InputSystems;
use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::prelude::*;

use mmo_protocol::modes::MODES;
use mmo_protocol::{ClientMessage, Mode};

use crate::lang::{french, t};
use crate::net::Connection;
use crate::ui::{self, ACCENT, BRIGHT, Icon, Icons, Lights, SOFT, WARM};
use crate::{InGame, Screen, Session};

pub struct PausePlugin;

impl Plugin for PausePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Pause>()
            .add_systems(OnExit(Screen::Playing), |mut pause: ResMut<Pause>| {
                pause.open = false;
            })
            .add_systems(
                PreUpdate,
                escape
                    .after(InputSystems)
                    .run_if(in_state(Screen::Playing).and_then(crate::loading::loaded)),
            )
            .add_systems(
                Update,
                (click, build).chain().run_if(in_state(Screen::Playing)),
            );
    }
}

#[derive(Resource, Default)]
pub struct Pause {
    pub open: bool,
}

#[derive(Component)]
struct Root;

#[derive(Component, Clone, Copy, PartialEq)]
enum Does {
    Resume,
    Navigation,
    Journal,
    Settings,
    Keys,
    Menu,
    Quit,
    /// Another way of playing.
    Play(Mode),
}

/// Escape closes what is open, else opens the menu. While it is open, the game hears no key.
#[allow(clippy::too_many_arguments)]
fn escape(
    mut typed: MessageReader<KeyboardInput>,
    mut pause: ResMut<Pause>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut named: ResMut<ButtonInput<Key>>,
    typing: Res<crate::typing::Typing>,
    journal: Option<Res<crate::journal::Journal>>,
    places: Res<crate::travel::NavPanel>,
    settings: Res<crate::settings::Settings>,
    context: Res<crate::context::Context>,
    belt: Res<crate::inventory::Belt>,
    lift: Res<crate::station::lift::Lift>,
    (counter, talk, tools, realms): (
        Res<crate::market::Counter>,
        Res<crate::givers::Talk>,
        Res<crate::dig::workshop::Tools>,
        Res<crate::realms::Realms>,
    ),
) {
    // (Not while it is held: the keys forgotten below would seem pressed anew.)
    let pressed = typed
        .read()
        .any(|k| k.key_code == KeyCode::Escape && k.state.is_pressed() && !k.repeat);
    let other = journal.is_some_and(|j| j.open)
        || places.open
        || settings.open
        || context.open.is_some()
        || belt.open
        || lift.open
        || counter.open
        || talk.open
        || tools.open
        || realms.open
        || typing.0.is_some();
    let was = pause.open;
    if pressed && !other {
        pause.open = !was;
    }
    if was || pause.open {
        keys.reset_all();
        named.reset_all();
        if pressed && other {
            // For the settings, open over it.
            keys.press(KeyCode::Escape);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn click(
    pressed: Query<(&Interaction, &Does), Changed<Interaction>>,
    mut pause: ResMut<Pause>,
    journal: Option<ResMut<crate::journal::Journal>>,
    mut places: ResMut<crate::travel::NavPanel>,
    mut settings: ResMut<crate::settings::Settings>,
    mut help: ResMut<crate::hud::Help>,
    connection: Option<Res<Connection>>,
    mut quit: crate::menu::Quit,
) {
    let Some((_, does)) = pressed.iter().find(|(i, _)| **i == Interaction::Pressed) else {
        return;
    };
    // (The settings come over the menu, which is there again after.)
    pause.open = *does == Does::Settings;
    match does {
        Does::Resume => {}
        Does::Navigation => places.open = true,
        Does::Journal => {
            if let Some(mut journal) = journal {
                journal.open = true;
            }
        }
        Does::Settings => settings.open = true,
        Does::Keys => help.show(),
        Does::Menu => quit.back_to_menu(),
        Does::Quit => quit.now(),
        Does::Play(mode) => {
            if let Some(connection) = connection {
                connection.send(ClientMessage::Mode { mode: *mode });
            }
        }
    }
}

/// The three ways of playing, the one now lit.
fn modes(panel: &mut ChildSpawnerCommands, icons: &Icons, now: Mode) {
    panel
        .spawn(Node {
            column_gap: Val::Px(6.0),
            margin: UiRect::bottom(Val::Px(4.0)),
            ..default()
        })
        .with_children(|line| {
            for mode in MODES {
                let on = mode == now;
                let rest = if on { ui::ON } else { ui::REST };
                let face = match mode {
                    Mode::Survival => Icon::Rock,
                    Mode::Creative => Icon::Build,
                    Mode::Spectator => Icon::Eye,
                };
                let color = if on { ACCENT } else { SOFT };
                let says = match mode {
                    Mode::Survival => t(
                        "One mines and trades, and building takes ore. The quests pay in photons.",
                        "On mine, on commerce, et construire demande du minerai. Les quêtes \
                         rapportent des photons.",
                    ),
                    Mode::Creative => t(
                        "Building takes nothing, but nothing is sold or bought.",
                        "Construire ne coûte rien, mais rien ne se vend ni ne s'achète.",
                    ),
                    Mode::Spectator => t(
                        "Unseen, through walls, and as fast as one likes: one looks and changes \
                         nothing.",
                        "Invisible, à travers les murs et aussi vite qu'on veut : on regarde, sans \
                         rien changer.",
                    ),
                };
                line.spawn((
                    Does::Play(mode),
                    crate::tips::Tip::new(mode.name(french()), says),
                    Button,
                    Lights(rest, ui::LIT),
                    BackgroundColor(rest),
                    BorderColor::all(color.with_alpha(if on { 0.8 } else { 0.15 })),
                    Node {
                        flex_grow: 1.0,
                        flex_basis: Val::Px(0.0),
                        flex_direction: FlexDirection::Column,
                        align_items: AlignItems::Center,
                        row_gap: Val::Px(2.0),
                        padding: UiRect::axes(Val::Px(4.0), Val::Px(6.0)),
                        border: UiRect::all(Val::Px(1.0)),
                        border_radius: ui::corners(10.0),
                        ..default()
                    },
                    children![
                        ui::icon(icons, face, 18.0, color),
                        ui::label(
                            mode.name(french()),
                            13.0,
                            600,
                            if on { BRIGHT } else { SOFT }
                        ),
                    ],
                ));
            }
        });
}

fn build(
    mut commands: Commands,
    pause: Res<Pause>,
    icons: Res<Icons>,
    session: Option<Res<Session>>,
    playing: Res<crate::ghost::Playing>,
    roots: Query<Entity, With<Root>>,
) {
    if pause.open != roots.is_empty() {
        return;
    }
    if !pause.open {
        for root in &roots {
            commands.entity(root).despawn();
        }
        return;
    }
    let name = session.map_or(String::new(), |s| s.name.clone());
    let small = crate::touch::on();
    commands
        .spawn((
            Root,
            InGame,
            GlobalZIndex(30),
            BackgroundColor(Color::srgba(0.0, 0.01, 0.02, 0.55)),
            Interaction::default(),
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
                ui::paper(ACCENT),
                Node {
                    width: Val::Px(340.0),
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(if small { 4.0 } else { 8.0 }),
                    ..ui::panel(UiRect::all(Val::Px(if small { 10.0 } else { 20.0 })))
                },
            ))
            .with_children(|panel| {
                let who = mmo_protocol::tester(&name);
                panel.spawn(ui::label(name, 22.0, 700, BRIGHT));
                panel.spawn((
                    ui::label(
                        t(
                            "The universe goes on meanwhile.",
                            "L'univers continue pendant ce temps.",
                        ),
                        13.0,
                        400,
                        SOFT,
                    ),
                    Node {
                        margin: UiRect::bottom(Val::Px(if small { 2.0 } else { 6.0 })),
                        ..default()
                    },
                ));
                // (Who comes only to look has nothing else to be.)
                if who != Some(mmo_protocol::Tester::Observer) {
                    modes(panel, &icons, playing.0);
                }
                let web = cfg!(target_arch = "wasm32");
                for (does, face, words) in [
                    (Does::Resume, Icon::Arrow, t("Resume", "Reprendre")),
                    (Does::Navigation, Icon::Compass, "Navigation"),
                    (Does::Journal, Icon::Journal, "Journal"),
                    (Does::Settings, Icon::Sliders, t("Settings", "Paramètres")),
                    (Does::Keys, Icon::Keys, t("Controls", "Commandes")),
                    (Does::Menu, Icon::Person, t("Main menu", "Menu principal")),
                    (
                        Does::Quit,
                        Icon::Power,
                        t("Quit the game", "Quitter le jeu"),
                    ),
                ] {
                    // (A browser tab is closed by the browser.)
                    if web && does == Does::Quit {
                        continue;
                    }
                    let leaves = matches!(does, Does::Menu | Does::Quit);
                    let tint = if leaves { WARM } else { ACCENT };
                    let rest = ui::REST;
                    panel.spawn((
                        does,
                        Button,
                        Lights(rest, ui::LIT),
                        BackgroundColor(rest),
                        BorderColor::all(Color::NONE),
                        Node {
                            height: Val::Px(if small { 34.0 } else { 42.0 }),
                            align_items: AlignItems::Center,
                            column_gap: Val::Px(12.0),
                            padding: UiRect::horizontal(Val::Px(14.0)),
                            border: UiRect::all(Val::Px(1.0)),
                            border_radius: ui::corners(10.0),
                            ..default()
                        },
                        children![
                            ui::icon(&icons, face, 20.0, tint),
                            ui::label(words, 16.0, 600, BRIGHT),
                        ],
                    ));
                }
            });
        });
}
