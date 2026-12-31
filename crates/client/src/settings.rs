//! The panel of the graphics settings, over the game (O, or its button) and over the menu: pages,
//! the presets (with the display's), and a row for each setting, changed at once. What they do is in `graphics.rs`.

use bevy::input::mouse::{AccumulatedMouseScroll, MouseScrollUnit};
use bevy::prelude::*;

use crate::Screen;
use crate::graphics::{Graphics, PRESETS, Param, SPECS, TABS, Tab};
use crate::lang::t;
use crate::sound::{Choice, Heard};
use crate::ui::{self, ACCENT, BRIGHT, Icon, Icons, Lights, SOFT, WARM};

pub struct SettingsPlugin;

impl Plugin for SettingsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Settings>()
            .add_systems(OnExit(Screen::Menu), close)
            .add_systems(OnExit(Screen::Playing), close)
            .add_systems(
                Update,
                (open_or_close, click, build, fill, show, scroll).chain(),
            );
    }
}

/// Whether the panel is open, and on which page.
#[derive(Resource)]
pub struct Settings {
    pub open: bool,
    pub tab: Tab,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            open: false,
            tab: Tab::Play,
        }
    }
}

fn close(mut settings: ResMut<Settings>) {
    settings.open = false;
}

/// A button that opens the panel (the menu's; the game's is with the others, in `hud.rs`).
#[derive(Component)]
pub struct OpensSettings;

#[derive(Component)]
struct Root;
#[derive(Component)]
struct Rows;
/// What a button of the panel does.
#[derive(Component, Clone, Copy, PartialEq)]
enum Does {
    Close,
    Page(Tab),
    Preset(usize),
    Step(Param, i8),
    /// What is heard: the same choice as M.
    Hear(Choice),
    Reset,
}
/// The row of a setting, or a button of it: the hint is about the one under the mouse.
#[derive(Component)]
struct About(Param);
#[derive(Component)]
struct Value(Param);
#[derive(Component)]
struct Dot(Param, usize);
#[derive(Component)]
struct Hint;
/// What is heard at the moment, in words.
#[derive(Component)]
struct HeardSays;

const REST: Color = ui::REST;
const LIT: Color = ui::LIT;
const ON: Color = ui::ON;

fn open_or_close(
    keys: Res<ButtonInput<KeyCode>>,
    screen: Res<State<Screen>>,
    asked: Query<&Interaction, (Changed<Interaction>, With<OpensSettings>)>,
    mut settings: ResMut<Settings>,
) {
    let key = *screen.get() == Screen::Playing && keys.just_pressed(KeyCode::KeyO);
    if key || asked.iter().any(|i| *i == Interaction::Pressed) {
        settings.open = !settings.open;
    }
    if settings.open && keys.just_pressed(KeyCode::Escape) {
        settings.open = false;
    }
}

fn click(
    pressed: Query<(&Interaction, &Does), Changed<Interaction>>,
    mut settings: ResMut<Settings>,
    mut graphics: ResMut<Graphics>,
    mut heard: ResMut<Heard>,
) {
    for (interaction, does) in &pressed {
        if *interaction != Interaction::Pressed {
            continue;
        }
        match *does {
            Does::Close => settings.open = false,
            Does::Page(tab) => settings.tab = tab,
            Does::Preset(preset) => graphics.give(preset),
            Does::Step(param, by) => {
                let most = SPECS[param as usize].choices.len() as i32;
                let next = (graphics.get(param) as i32 + i32::from(by)).rem_euclid(most);
                graphics.set(param, next as usize);
                // Who changes a volume wants to hear it.
                if music_or_not(param).is_some_and(|music| heard.off(music)) {
                    heard.choose(Choice::All);
                }
            }
            Does::Hear(choice) => heard.choose(choice),
            Does::Reset => {
                *graphics = Graphics::default();
                heard.choose(Choice::All);
            }
        }
    }
}

/// For a volume, whether it is the music's.
fn music_or_not(param: Param) -> Option<bool> {
    match param {
        Param::MusicVolume => Some(true),
        Param::SoundVolume => Some(false),
        _ => None,
    }
}

fn small_button(does: Does, words: &str, width: Val) -> impl Bundle {
    (
        does,
        Button,
        Lights(REST, LIT),
        BackgroundColor(REST),
        BorderColor::all(Color::NONE),
        Node {
            width,
            height: ui::by(25.0, 30.0),
            padding: UiRect::axes(Val::Px(13.0), Val::Px(0.0)),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            border: UiRect::all(Val::Px(1.0)),
            border_radius: ui::corners(8.0),
            flex_shrink: 0.0,
            ..default()
        },
        children![(ui::label(words, 14.0, 600, BRIGHT), TextLayout::no_wrap())],
    )
}

fn build(
    mut commands: Commands,
    settings: Res<Settings>,
    icons: Res<Icons>,
    roots: Query<Entity, With<Root>>,
) {
    if settings.open != roots.is_empty() {
        return;
    }
    if !settings.open {
        for root in &roots {
            commands.entity(root).despawn();
        }
        return;
    }
    let line = || Node {
        align_items: AlignItems::Center,
        column_gap: Val::Px(8.0),
        flex_shrink: 0.0,
        ..default()
    };
    commands
        .spawn((
            Root,
            GlobalZIndex(40),
            BackgroundColor(Color::srgba(0.0, 0.01, 0.02, 0.5)),
            // (So that a click beside the panel does nothing to the game.)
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
                    width: ui::by(660.0, 760.0),
                    max_width: Val::Percent(96.0),
                    max_height: Val::Percent(96.0),
                    flex_direction: FlexDirection::Column,
                    row_gap: ui::by(7.0, 10.0),
                    ..ui::panel(UiRect::all(Val::Px(18.0)))
                },
            ))
            .with_children(|panel| {
                panel.spawn(line()).with_children(|head| {
                    head.spawn(ui::icon(&icons, Icon::Sliders, 26.0, ACCENT));
                    head.spawn((
                        ui::label(t("Settings", "Paramètres"), 18.0, 700, BRIGHT),
                        Node {
                            flex_grow: 1.0,
                            ..default()
                        },
                    ));
                    head.spawn(small_button(
                        Does::Reset,
                        t("Reset everything", "Tout réinitialiser"),
                        Val::Auto,
                    ));
                    head.spawn(small_button(Does::Close, t("Close", "Fermer"), Val::Auto));
                });
                panel.spawn(line()).with_children(|pages| {
                    for (tab, en, fr) in TABS {
                        pages
                            .spawn(small_button(Does::Page(tab), t(en, fr), Val::Auto))
                            .entry::<Node>()
                            .and_modify(|mut node| node.flex_grow = 1.0);
                    }
                });
                panel.spawn((
                    Rows,
                    Node {
                        flex_direction: FlexDirection::Column,
                        row_gap: Val::Px(2.0),
                        min_height: Val::Px(0.0),
                        overflow: Overflow::scroll_y(),
                        ..default()
                    },
                ));
                panel.spawn((
                    Hint,
                    ui::label("", 13.0, 400, SOFT),
                    Node {
                        min_height: Val::Px(18.0),
                        flex_shrink: 0.0,
                        ..default()
                    },
                ));
            });
        });
}

/// The rows of the page shown.
fn fill(
    mut commands: Commands,
    settings: Res<Settings>,
    mut rows: Query<(Entity, &mut ScrollPosition), With<Rows>>,
    mut filled: Local<Option<(Entity, Tab)>>,
) {
    let Ok((list, mut scrolled)) = rows.single_mut() else {
        *filled = None;
        return;
    };
    if *filled == Some((list, settings.tab)) {
        return;
    }
    *filled = Some((list, settings.tab));
    *scrolled = ScrollPosition::default();
    commands
        .entity(list)
        .despawn_related::<Children>()
        .with_children(|list| {
            // The quality of it all, with what is shown on the screen.
            if settings.tab == Tab::Screen {
                list.spawn(Node {
                    min_height: Val::Px(40.0),
                    flex_shrink: 0.0,
                    flex_wrap: FlexWrap::Wrap,
                    align_items: AlignItems::Center,
                    column_gap: Val::Px(6.0),
                    row_gap: Val::Px(4.0),
                    padding: UiRect::horizontal(Val::Px(10.0)),
                    margin: UiRect::bottom(Val::Px(6.0)),
                    ..default()
                })
                .with_children(|row| {
                    row.spawn((
                        ui::label(
                            t("Graphics quality", "Niveau de graphismes"),
                            15.0,
                            600,
                            BRIGHT,
                        ),
                        Node {
                            flex_grow: 1.0,
                            ..default()
                        },
                    ));
                    for (k, (en, fr)) in PRESETS.into_iter().enumerate() {
                        row.spawn(small_button(Does::Preset(k), t(en, fr), Val::Auto));
                    }
                });
            }
            // Whether anything is heard comes first, with the volumes under it.
            if settings.tab == Tab::Play {
                list.spawn(Node {
                    min_height: Val::Px(40.0),
                    flex_shrink: 0.0,
                    flex_wrap: FlexWrap::Wrap,
                    align_items: AlignItems::Center,
                    column_gap: Val::Px(6.0),
                    row_gap: Val::Px(4.0),
                    padding: UiRect::horizontal(Val::Px(10.0)),
                    ..default()
                })
                .with_children(|row| {
                    row.spawn(ui::label(t("Sound", "Son"), 15.0, 600, BRIGHT));
                    row.spawn(ui::key("M"));
                    row.spawn((
                        HeardSays,
                        ui::label("", 14.0, 600, ACCENT),
                        Node {
                            flex_grow: 1.0,
                            ..default()
                        },
                    ));
                    for (choice, en, fr) in [
                        (Choice::All, "All on", "Tout"),
                        (Choice::NoMusic, "No music", "Sans musique"),
                        (Choice::Nothing, "All off", "Tout couper"),
                    ] {
                        row.spawn(small_button(Does::Hear(choice), t(en, fr), Val::Auto));
                    }
                });
            }
            let mut specs: Vec<_> = SPECS
                .iter()
                .filter(|s| s.tab == settings.tab && s.offered())
                .collect();
            specs.sort_by_key(|s| music_or_not(s.param).is_none());
            for spec in specs {
                list.spawn((
                    About(spec.param),
                    Interaction::default(),
                    Lights(Color::NONE, REST),
                    BackgroundColor(Color::NONE),
                    Node {
                        height: ui::by(28.0, 34.0),
                        flex_shrink: 0.0,
                        align_items: AlignItems::Center,
                        column_gap: Val::Px(6.0),
                        padding: UiRect::horizontal(Val::Px(10.0)),
                        border_radius: ui::corners(8.0),
                        ..default()
                    },
                ))
                .with_children(|row| {
                    row.spawn((
                        ui::label(t(spec.name.0, spec.name.1), 15.0, 500, BRIGHT),
                        Node {
                            flex_grow: 1.0,
                            ..default()
                        },
                    ));
                    row.spawn(small_button(Does::Step(spec.param, -1), "‹", Val::Px(34.0)))
                        .insert(About(spec.param));
                    row.spawn(Node {
                        width: Val::Px(196.0),
                        flex_direction: FlexDirection::Column,
                        align_items: AlignItems::Center,
                        row_gap: Val::Px(3.0),
                        ..default()
                    })
                    .with_children(|middle| {
                        middle.spawn((
                            Value(spec.param),
                            ui::label("", 14.0, 600, ACCENT),
                            TextLayout::no_wrap(),
                        ));
                        middle
                            .spawn(Node {
                                width: Val::Px(150.0),
                                height: Val::Px(3.0),
                                column_gap: Val::Px(2.0),
                                ..default()
                            })
                            .with_children(|dots| {
                                for k in 0..spec.choices.len() {
                                    dots.spawn((
                                        Dot(spec.param, k),
                                        BackgroundColor(ACCENT.with_alpha(0.15)),
                                        Node {
                                            flex_grow: 1.0,
                                            height: Val::Percent(100.0),
                                            ..default()
                                        },
                                    ));
                                }
                            });
                    });
                    row.spawn(small_button(Does::Step(spec.param, 1), "›", Val::Px(34.0)))
                        .insert(About(spec.param));
                });
            }
        });
}

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn show(
    settings: Res<Settings>,
    graphics: Res<Graphics>,
    heard: Res<Heard>,
    mut values: Query<(&Value, &mut Text, &mut TextColor), (Without<Hint>, Without<HeardSays>)>,
    mut says: Query<(&mut Text, &mut TextColor), (With<HeardSays>, Without<Hint>)>,
    mut dots: Query<(&Dot, &mut BackgroundColor)>,
    mut buttons: Query<(&Does, &mut Lights)>,
    about: Query<(&Interaction, &About)>,
    mut hints: Query<&mut Text, With<Hint>>,
) {
    if !settings.open {
        return;
    }
    for (value, mut text, mut color) in &mut values {
        // A volume turned off says so, not how loud it would be.
        let off = music_or_not(value.0).is_some_and(|music| heard.off(music));
        let (en, fr) = if off {
            ("Off", "Coupé")
        } else {
            SPECS[value.0 as usize].choices[graphics.get(value.0)]
        };
        ui::set_text(&mut text, t(en, fr));
        color.set_if_neq(TextColor(if off { WARM } else { ACCENT }));
    }
    for (mut text, mut color) in &mut says {
        let (words, light) = match heard.choice() {
            Choice::All => (
                t("Sound and music are on", "Son et musique activés"),
                ACCENT,
            ),
            Choice::NoMusic => (t("The music is off", "La musique est coupée"), WARM),
            Choice::Nothing => (t("All sound is off", "Tout le son est coupé"), WARM),
        };
        ui::set_text(&mut text, words);
        color.set_if_neq(TextColor(light));
    }
    for (dot, mut color) in &mut dots {
        let here = graphics.get(dot.0) == dot.1;
        color.set_if_neq(BackgroundColor(ACCENT.with_alpha(if here {
            1.0
        } else {
            0.16
        })));
    }
    let preset = graphics.preset();
    for (does, mut lights) in &mut buttons {
        let on = match does {
            Does::Page(tab) => *tab == settings.tab,
            Does::Preset(k) => preset == Some(*k),
            Does::Hear(choice) => *choice == heard.choice(),
            _ => continue,
        };
        lights.set_if_neq(if on {
            Lights(ON, ON)
        } else {
            Lights(REST, LIT)
        });
    }
    let under = about.iter().find(|(i, _)| **i != Interaction::None);
    if let Ok(mut hint) = hints.single_mut() {
        let words = match under {
            Some((_, about)) => {
                let (en, fr) = SPECS[about.0 as usize].hint;
                t(en, fr)
            }
            None => t(
                "Everything is applied at once, and kept.",
                "Tout s'applique aussitôt, et se garde.",
            ),
        };
        ui::set_text(&mut hint, words);
    }
}

/// The wheel goes through the rows that do not fit.
fn scroll(
    wheel: Res<AccumulatedMouseScroll>,
    mut rows: Query<(&mut ScrollPosition, &ComputedNode), With<Rows>>,
) {
    if wheel.delta.y == 0.0 {
        return;
    }
    for (mut at, node) in &mut rows {
        let lines = match wheel.unit {
            MouseScrollUnit::Line => wheel.delta.y * 36.0,
            MouseScrollUnit::Pixel => wheel.delta.y,
        };
        let most = (node.content_size().y - node.size().y).max(0.0) * node.inverse_scale_factor();
        at.y = (at.y - lines).clamp(0.0, most);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_settings_show_and_change_what_is_heard() {
        crate::memory::turn_off();
        let mut heard = Heard::default();
        heard.choose(Choice::Nothing);
        let mut app = App::new();
        app.insert_resource(Settings {
            open: true,
            tab: Tab::Play,
        })
        .init_resource::<Graphics>()
        .insert_resource(heard)
        .add_systems(Update, (click, show).chain());
        let world = app.world_mut();
        let value = world
            .spawn((Value(Param::SoundVolume), Text::default(), TextColor::WHITE))
            .id();
        let says = world
            .spawn((HeardSays, Text::default(), TextColor::WHITE))
            .id();
        world.spawn((Hint, Text::default()));
        let press = |app: &mut App, does| {
            app.world_mut().spawn((Interaction::Pressed, does));
            app.update();
        };
        app.update();
        let color = |app: &App, e| app.world().get::<TextColor>(e).unwrap().0;
        // Turned off, a volume at 100 % does not claim to be heard.
        assert_eq!(color(&app, value), WARM);
        assert_eq!(color(&app, says), WARM);
        press(&mut app, Does::Hear(Choice::NoMusic));
        assert_eq!(color(&app, value), ACCENT);
        assert!(app.world().resource::<Heard>().off(true));
        press(&mut app, Does::Hear(Choice::Nothing));
        assert_eq!(color(&app, value), WARM);
        press(&mut app, Does::Step(Param::SoundVolume, 1));
        assert!(app.world().resource::<Heard>().choice() == Choice::All);
        assert_eq!(color(&app, says), ACCENT);
    }
}
