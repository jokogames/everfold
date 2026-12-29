//! Those who give the quests ([`mmo_protocol::givers`]): a sign floats over who has something to
//! ask, gold and larger for the thread. One speaks to them with E: they say what they would like,
//! and one takes it or not. Nothing of it has to be done.

use bevy::prelude::*;
use mmo_protocol::ClientMessage;
use mmo_protocol::givers::{GIVERS, TALK, THREAD_GIVER};
use mmo_protocol::nav::Frame;
use mmo_protocol::quests::{self, GIVEN_MARK, Kind, Quest};

use crate::journal::Journal;
use crate::lang::{french, t};
use crate::net::Connection;
use crate::player::{Footing, Player};
use crate::station::Deck;
use crate::ui::{self, BRIGHT, Icon, Icons, Lights, SOFT, WARM};
use crate::{InGame, Screen};

pub struct GiversPlugin;

impl Plugin for GiversPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Talk>()
            .add_systems(OnEnter(Screen::Playing), (start, spawn))
            .add_systems(
                Update,
                ((reach, show).chain(), signs).run_if(in_state(Screen::Playing)),
            );
    }
}

/// Who one stands before, and whether one speaks with them.
#[derive(Resource, Default)]
pub struct Talk {
    pub open: bool,
    pub near: Option<usize>,
}

/// Where one is with someone.
#[derive(Clone, Copy)]
enum Turn {
    /// They have this to ask, the so manieth of theirs.
    Asks(usize, &'static Quest),
    /// It is being done.
    Waits(&'static Quest),
    Over,
}

/// Where one is with a giver.
fn turn(journal: &Journal, giver: usize) -> Turn {
    for (i, (id, _)) in GIVERS[giver].asks.iter().enumerate() {
        let quest = quests::quest(id).expect("a quest there is");
        if !journal.given(quest) && (quest.kind == Kind::Main || !journal.done(id)) {
            return Turn::Asks(i, quest);
        }
        if quest.kind == Kind::Main {
            return journal.active().map_or(Turn::Over, Turn::Waits);
        }
        if !journal.done(id) {
            return Turn::Waits(quest);
        }
    }
    Turn::Over
}

/// Whether the thread is still to be asked for, where the station's people are.
pub fn thread_waits(journal: &Journal) -> bool {
    !journal.ignored && matches!(turn(journal, THREAD_GIVER), Turn::Asks(..))
}

// ---- The signs ----

/// The sign over a giver's head.
#[derive(Component)]
pub struct Sign(usize);

/// Over the head, metres off the deck.
const OVER: f32 = 2.32;

/// The signs, in the station.
pub fn spawn_signs(
    aboard: &mut ChildSpawnerCommands,
    givers: &[mmo_protocol::deck::Npc],
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
) {
    let bar = meshes.add(Cuboid::new(0.1, 0.3, 0.1));
    let dot = meshes.add(Cuboid::new(0.1, 0.1, 0.1));
    let mut lit = |color: LinearRgba| {
        materials.add(StandardMaterial {
            base_color: Color::BLACK,
            emissive: color,
            ..default()
        })
    };
    let gold = lit(LinearRgba::rgb(1.9, 0.85, 0.04));
    let pale = lit(LinearRgba::rgb(0.42, 0.46, 1.9));
    for (i, giver) in givers.iter().enumerate() {
        let (paint, size) = if i == THREAD_GIVER {
            (&gold, 1.35)
        } else {
            (&pale, 1.0)
        };
        aboard
            .spawn((
                Sign(i),
                Transform::from_xyz(giver.at[0], OVER, giver.at[1]).with_scale(Vec3::splat(size)),
                Visibility::Hidden,
            ))
            .with_children(|sign| {
                for (mesh, high) in [(&bar, 0.3), (&dot, 0.05)] {
                    sign.spawn((
                        Mesh3d(mesh.clone()),
                        MeshMaterial3d(paint.clone()),
                        Transform::from_xyz(0.0, high, 0.0),
                        bevy::light::NotShadowCaster,
                    ));
                }
            });
    }
}

/// Seen over who has something to ask, unless the quests are left aside; they float and turn.
fn signs(
    time: Res<Time>,
    journal: Option<Res<Journal>>,
    mut signs: Query<(&Sign, &mut Transform, &mut Visibility)>,
) {
    let Some(journal) = journal else {
        return;
    };
    let now = time.elapsed_secs();
    for (sign, mut at, mut seen) in &mut signs {
        let asks = !journal.ignored && matches!(turn(&journal, sign.0), Turn::Asks(..));
        seen.set_if_neq(ui::shown(asks));
        if asks {
            let phase = now + sign.0 as f32;
            at.translation.y = OVER + 0.06 * (phase * 2.0).sin();
            at.rotation = Quat::from_rotation_y(phase * 0.9);
        }
    }
}

// ---- The talk ----

#[derive(Component)]
struct Card;

#[derive(Component)]
struct Hint;

#[derive(Component)]
struct HintWords;

#[derive(Component, Clone, Copy, PartialEq)]
enum Line {
    Name,
    Words,
    Quest,
    Now,
    Pay,
    Yes,
    No,
}

#[derive(Component)]
struct QuestBox;

#[derive(Component)]
struct PayBox;

/// The two buttons.
#[derive(Component, Clone, Copy, PartialEq)]
enum Answer {
    Yes,
    No,
}

fn start(mut talk: ResMut<Talk>) {
    *talk = Talk::default();
}

fn spawn(mut commands: Commands, icons: Res<Icons>) {
    commands.spawn((
        InGame,
        Hint,
        ui::Asks(KeyCode::KeyE),
        Visibility::Hidden,
        Pickable::IGNORE,
        Node {
            position_type: PositionType::Absolute,
            width: Val::Percent(100.0),
            top: Val::Percent(58.0),
            justify_content: JustifyContent::Center,
            ..default()
        },
        children![(
            Node {
                align_items: AlignItems::Center,
                column_gap: Val::Px(8.0),
                ..ui::panel(UiRect::axes(Val::Px(12.0), Val::Px(6.0)))
            },
            ui::paper(WARM),
            children![
                ui::small_key("E"),
                (HintWords, ui::label("", 14.0, 600, BRIGHT))
            ],
        )],
    ));
    commands
        .spawn((
            InGame,
            Card,
            Visibility::Hidden,
            Interaction::default(),
            Node {
                position_type: PositionType::Absolute,
                right: Val::Px(16.0),
                top: Val::Px(if crate::touch::on() { 64.0 } else { 120.0 }),
                width: Val::Px(430.0),
                max_width: Val::Percent(56.0),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(10.0),
                ..ui::panel(UiRect::all(Val::Px(16.0)))
            },
            ui::paper(WARM),
        ))
        .with_children(|card| {
            card.spawn((Line::Name, ui::kicker("", WARM)));
            card.spawn((Line::Words, ui::label("", 15.0, 400, BRIGHT)));
            card.spawn((
                QuestBox,
                BackgroundColor(ui::FAINT),
                Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(3.0),
                    padding: UiRect::axes(Val::Px(12.0), Val::Px(9.0)),
                    border_radius: ui::corners(9.0),
                    ..default()
                },
            ))
            .with_children(|asked| {
                asked
                    .spawn(Node {
                        align_items: AlignItems::Center,
                        justify_content: JustifyContent::SpaceBetween,
                        column_gap: Val::Px(10.0),
                        ..default()
                    })
                    .with_children(|row| {
                        row.spawn((Line::Quest, ui::label("", 15.0, 700, BRIGHT)));
                        row.spawn((
                            PayBox,
                            Node {
                                align_items: AlignItems::Center,
                                column_gap: Val::Px(5.0),
                                flex_shrink: 0.0,
                                ..default()
                            },
                            children![
                                ui::icon(&icons, Icon::Coin, 15.0, WARM),
                                (Line::Pay, ui::label("", 14.0, 700, WARM)),
                            ],
                        ));
                    });
                asked.spawn((Line::Now, ui::label("", 13.0, 400, SOFT)));
            });
            card.spawn(Node {
                column_gap: Val::Px(8.0),
                ..default()
            })
            .with_children(|row| {
                for (answer, line, cap, rest) in [
                    (Answer::Yes, Line::Yes, "E", ui::ON),
                    (Answer::No, Line::No, t("Esc", "Échap"), ui::REST),
                ] {
                    row.spawn((
                        answer,
                        Button,
                        Lights(rest, ui::LIT),
                        BackgroundColor(rest),
                        Node {
                            height: Val::Px(if crate::touch::on() { 42.0 } else { 36.0 }),
                            flex_grow: 1.0,
                            align_items: AlignItems::Center,
                            justify_content: JustifyContent::Center,
                            column_gap: Val::Px(8.0),
                            padding: UiRect::horizontal(Val::Px(12.0)),
                            border_radius: ui::corners(9.0),
                            ..default()
                        },
                        children![(line, ui::label("", 14.0, 600, BRIGHT)), ui::small_key(cap),],
                    ));
                }
            });
        });
}

/// Who is within reach; E speaks to them, then takes what they ask.
#[allow(clippy::too_many_arguments)]
fn reach(
    keys: Res<ButtonInput<KeyCode>>,
    deck: Res<Deck>,
    (ghost, typing): (Res<crate::ghost::Ghost>, Res<crate::typing::Typing>),
    helm: Res<crate::ship::Helm>,
    compas: Option<Res<crate::compas::Compas>>,
    mouse: Res<crate::player::Mouse>,
    journal: Option<ResMut<Journal>>,
    connection: Option<Res<Connection>>,
    mut talk: ResMut<Talk>,
    players: Query<(&Footing, &Transform), With<Player>>,
    pressed: Query<(&Interaction, &Answer), Changed<Interaction>>,
) {
    let free = !ghost.on && helm.ship.is_none() && !compas.is_some_and(|c| c.active);
    let here = (players.single().ok())
        .filter(|(footing, _)| free && footing.frame == Frame::Station)
        .map(|(_, at)| at.translation)
        .filter(|at| at.y.abs() < 2.0);
    // (A little farther than where it opens: a step aside does not close it.)
    let within = if talk.open { TALK + 1.0 } else { TALK };
    let near = here.and_then(|at| {
        (deck.givers.iter())
            .position(|g| Vec2::new(g.at[0] - at.x, g.at[1] - at.z).length() < within)
    });
    if talk.near != near {
        talk.near = near;
        talk.open = false;
    }
    let (Some(giver), Some(mut journal)) = (near, journal) else {
        return;
    };
    let key = keys.just_pressed(KeyCode::KeyE) && typing.0.is_none();
    if !talk.open {
        if key && !mouse.open {
            talk.open = true;
        }
        return;
    }
    let clicked = pressed
        .iter()
        .find(|(i, _)| **i == Interaction::Pressed)
        .map(|(_, a)| *a);
    let answer = clicked.or(key.then_some(Answer::Yes));
    let Some(answer) = answer else {
        return;
    };
    talk.open = false;
    if answer == Answer::No {
        return;
    }
    let turn = turn(&journal, giver);
    // Whoever takes a quest does not leave them aside any more.
    if journal.ignored && !matches!(turn, Turn::Over) {
        journal.ignore(false);
        if let Some(connection) = &connection {
            connection.send(ClientMessage::IgnoreQuests { ignored: false });
        }
    }
    match turn {
        Turn::Asks(_, quest) => {
            if let Some(connection) = &connection {
                let quest = format!("{GIVEN_MARK}{}", quest.id);
                connection.send(ClientMessage::QuestDone { quest });
            }
        }
        Turn::Waits(quest) if journal.followed != Some(quest.id) => journal.toggle(quest.id),
        _ => {}
    }
}

#[allow(clippy::type_complexity)]
fn show(
    talk: Res<Talk>,
    journal: Option<Res<Journal>>,
    mouse: Res<crate::player::Mouse>,
    mut seen: ParamSet<(
        Query<&mut Visibility, With<Card>>,
        Query<&mut Visibility, With<Hint>>,
    )>,
    mut words: Query<&mut Text, (With<HintWords>, Without<Line>)>,
    mut lines: Query<(&Line, &mut Text)>,
    mut nodes: ParamSet<(
        Query<&mut Node, With<QuestBox>>,
        Query<&mut Node, With<PayBox>>,
        Query<(&Answer, &mut Node)>,
    )>,
) {
    let there = talk.near.zip(journal.as_deref());
    for mut card in &mut seen.p0() {
        card.set_if_neq(ui::shown(talk.open && there.is_some()));
    }
    for mut hint in &mut seen.p1() {
        hint.set_if_neq(ui::shown(!talk.open && !mouse.open && there.is_some()));
    }
    let Some((giver, journal)) = there else {
        return;
    };
    let of = &GIVERS[giver];
    if let Ok(mut words) = words.single_mut() {
        let speak = t("Speak to", "Parler à");
        ui::set_text(&mut words, format!("{speak} {}", of.name));
    }
    if !talk.open {
        return;
    }
    let turn = turn(journal, giver);
    let quest = match turn {
        Turn::Asks(_, quest) | Turn::Waits(quest) => Some(quest),
        Turn::Over => None,
    };
    let said = match turn {
        Turn::Asks(i, _) => of.asks[i].1,
        Turn::Waits(_) => of.meanwhile,
        Turn::Over => of.thanks,
    };
    let yes = match turn {
        Turn::Asks(..) => t("I'll take it", "Accepter"),
        Turn::Waits(quest) if journal.followed != Some(quest.id) => {
            t("Follow this quest", "Suivre cette quête")
        }
        _ => "",
    };
    let no = if matches!(turn, Turn::Asks(..)) {
        t("Later", "Plus tard")
    } else {
        t("Goodbye", "Au revoir")
    };
    for (line, mut text) in &mut lines {
        match line {
            Line::Name => {
                let trade = t(of.trade.0, of.trade.1);
                ui::set_text(&mut text, format!("{} · {trade}", of.name).to_uppercase());
            }
            Line::Words => {
                let (open, close) = if french() {
                    ("« ", " »")
                } else {
                    ("“", "”")
                };
                ui::set_text(&mut text, format!("{open}{}{close}", t(said.0, said.1)));
            }
            Line::Quest => {
                ui::set_text(&mut text, quest.map_or("", |q| t(q.title.0, q.title.1)));
            }
            Line::Now => ui::set_text(&mut text, quest.map_or("", |q| t(q.now.0, q.now.1))),
            Line::Pay => {
                let pays = quest.map_or(String::new(), |q| q.pays.to_string());
                ui::set_text(&mut text, pays);
            }
            Line::Yes => ui::set_text(&mut text, yes),
            Line::No => ui::set_text(&mut text, no),
        }
    }
    let display = |there: bool| if there { Display::Flex } else { Display::None };
    let set = |node: &mut Mut<Node>, there: bool| {
        if node.display != display(there) {
            node.display = display(there);
        }
    };
    for mut node in &mut nodes.p0() {
        set(&mut node, quest.is_some());
    }
    for mut node in &mut nodes.p1() {
        set(&mut node, quest.is_some_and(|q| q.pays > 0));
    }
    for (answer, mut node) in &mut nodes.p2() {
        set(&mut node, *answer == Answer::No || !yes.is_empty());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_asks_one_thing_after_the_other() {
        let has = |marks: &[&str]| {
            let mut journal = Journal::default();
            for mark in marks {
                journal.hear(mark);
            }
            journal
        };
        let trader = quests::quest(quests::FIRST_SALE).and_then(|q| {
            let of = |g: &mmo_protocol::givers::Giver| g.asks.iter().any(|(id, _)| *id == q.id);
            GIVERS.iter().position(of)
        });
        let trader = trader.unwrap();
        let step = |marks: &[&str]| match turn(&has(marks), trader) {
            Turn::Asks(i, _) => format!("asks {i}"),
            Turn::Waits(quest) => format!("waits {}", quest.id),
            Turn::Over => "over".into(),
        };
        assert_eq!(step(&[]), "asks 0");
        assert_eq!(step(&["given-first-sale"]), "waits first-sale");
        assert_eq!(step(&["given-first-sale", "first-sale"]), "asks 1");
        // (Done before anyone was there to ask: not asked again.)
        assert_eq!(step(&["first-sale"]), "asks 1");
        assert_eq!(step(&["first-sale", "first-lot"]), "over");
        // The thread: asked once, then under way.
        assert!(thread_waits(&has(&[])));
        let begun = has(&["given-reach-ship"]);
        assert!(!thread_waits(&begun));
        assert!(matches!(turn(&begun, THREAD_GIVER), Turn::Waits(_)));
        assert!(!thread_waits(&has(&["reach-ship"])));
    }
}
