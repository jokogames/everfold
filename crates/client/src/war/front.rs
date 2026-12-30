//! The navigation's page of the war: for whom one fights, one's rank and pay, and the fronts, how
//! each stands and why; a click on one picks it, and the autopilot goes there as to any place.

use bevy::prelude::*;
use mmo_protocol::arms::Side;
use mmo_protocol::fronts::{self, FRONTS, Line, RANKS};
use mmo_protocol::nav::Nav;
use mmo_protocol::{ClientMessage, Service};

use super::{War, color_of};
use crate::lang::{french, t};
use crate::net::Connection;
use crate::places::Row;
use crate::tips::Tip;
use crate::ui::{self, BRIGHT, GO, Icon, Icons, SOFT, WARM};
use crate::{Screen, travel::Autopilot};

pub struct FrontPlugin;

impl Plugin for FrontPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, enlist.run_if(in_state(Screen::Playing)));
    }
}

/// How the war stands, as the page shows it: made again when it changes.
#[derive(Clone, PartialEq, Debug)]
pub struct Standing {
    lines: Vec<(bool, u8)>,
    service: Service,
}

impl Standing {
    pub fn of(war: &War) -> Self {
        let share = |l: &Line| (l.taken, (l.held * 100.0).round() as u8);
        Standing {
            lines: war.lines.iter().map(share).collect(),
            service: war.service,
        }
    }
}

/// Takes the player into a side, or out of all.
#[derive(Component)]
struct Enlist(Option<Side>);

/// The sides that take people in.
const POWERS: [Side; 3] = [Side::Sol, Side::Proxima, Side::Merry];

fn words(side: Side) -> (&'static str, &'static str) {
    match side {
        Side::Sol => (
            "The solar system, a democracy that keeps its roads open.",
            "Le système solaire, une démocratie qui garde ses routes ouvertes.",
        ),
        Side::Proxima => (
            "Proxima's Command: discipline, and the vote for those who served.",
            "Le Commandement de Proxima : la discipline, et le vote pour qui a servi.",
        ),
        Side::Merry => (
            "TRAPPIST-1: beer, shows, and a fleet that shoots straight all the same.",
            "TRAPPIST-1 : la bière, les spectacles, et une flotte qui tire droit quand même.",
        ),
        Side::Torn => (
            "They take no one in, and shoot at everyone.",
            "Ils ne prennent personne, et tirent sur tout le monde.",
        ),
    }
}

fn line_of(gap: f32) -> Node {
    Node {
        align_items: AlignItems::Center,
        column_gap: Val::Px(gap),
        flex_shrink: 0.0,
        ..default()
    }
}

/// The whole page.
pub fn page(rows: &mut ChildSpawnerCommands, nav: &Nav, icons: &Icons, war: &War) {
    let service = war.service;
    let color = service.side.map_or(SOFT, color_of);
    rows.spawn((
        Node {
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(7.0),
            padding: UiRect::all(Val::Px(11.0)),
            margin: UiRect::bottom(Val::Px(6.0)),
            border_radius: ui::corners(10.0),
            flex_shrink: 0.0,
            ..default()
        },
        BackgroundColor(ui::WELL),
    ))
    .with_children(|card| {
        card.spawn(line_of(10.0)).with_children(|line| {
            line.spawn(ui::icon(icons, Icon::Star, 22.0, color));
            let said = match service.side {
                Some(side) => format!(
                    "{}  ·  {}",
                    fronts::rank_name(service.merit, french()),
                    side.power().name(french())
                ),
                None => t("You fight for nobody", "Vous ne combattez pour personne").into(),
            };
            line.spawn(ui::label(said, 16.0, 700, BRIGHT));
        });
        let photons = fronts::pay(service.side.map(|_| service.merit));
        let next = RANKS.get(fronts::rank(service.merit) + 1);
        let said = match (service.side, next) {
            (None, _) => format!(
                "{photons} {}",
                t(
                    "photons for each Torn shot down. Enlist: better pay, ranks, and a side to \
                     push the lines for.",
                    "photons par Déchiré abattu. Engagez-vous : une meilleure solde, des grades, \
                     et un camp pour qui faire avancer les lignes.",
                )
            ),
            (Some(_), Some((merit, en, fr))) => format!(
                "{photons} {}  ·  {} {} {}",
                t("photons a ship", "photons par vaisseau"),
                merit.saturating_sub(service.merit),
                t("merit to", "de mérite avant"),
                if french() { fr } else { en }
            ),
            (Some(_), None) => format!("{photons} {}", t("photons a ship", "photons par vaisseau")),
        };
        card.spawn(ui::label(said, 12.5, 500, SOFT));
        card.spawn(Node {
            flex_wrap: FlexWrap::Wrap,
            row_gap: Val::Px(6.0),
            ..line_of(7.0)
        })
        .with_children(|buttons| {
            for side in POWERS.map(Some).into_iter().chain([None]) {
                let on = service.side == side;
                let (name, tip) = match side {
                    Some(side) => (side.power().name(french()), {
                        let (en, fr) = words(side);
                        Tip::new(side.power().name(french()), t(en, fr))
                    }),
                    None => (
                        t("Nobody", "Personne"),
                        Tip::new(
                            t("For nobody", "Pour personne"),
                            t(
                                "Only the Torn are then your foes, and nobody shoots at you but \
                                 them.",
                                "Seuls les Déchirés sont alors vos ennemis, et personne d'autre ne \
                                 vous tire dessus.",
                            ),
                        ),
                    ),
                };
                let edge = side.map_or(SOFT, color_of);
                let ground = if on { edge.with_alpha(0.3) } else { ui::QUIET };
                buttons.spawn((
                    Enlist(side),
                    Button,
                    tip,
                    Node {
                        padding: UiRect::axes(Val::Px(11.0), Val::Px(7.0)),
                        border: UiRect::left(Val::Px(4.0)),
                        border_radius: ui::corners(8.0),
                        ..default()
                    },
                    ui::Lights(ground, ui::REST),
                    BackgroundColor(ground),
                    BorderColor::all(edge),
                    children![(Pickable::IGNORE, ui::label(name, 13.0, 700, BRIGHT))],
                ));
            }
        });
    });
    for (k, (front, id)) in FRONTS.iter().zip(fronts::beacons(nav)).enumerate() {
        let (Some(id), Some(line)) = (*id, war.lines.get(k)) else {
            continue;
        };
        let Some(beacon) = nav.beacon(id) else {
            continue;
        };
        let (holder, attacker) = (line.holder(k), line.attacker(k));
        let ours = service.side.is_some_and(|s| front.sides.contains(&s));
        rows.spawn((
            Row(id),
            Button,
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(4.0),
                padding: UiRect::axes(Val::Px(11.0), Val::Px(8.0)),
                border: UiRect::left(Val::Px(3.0)),
                border_radius: BorderRadius::all(Val::Px(3.0)),
                flex_shrink: 0.0,
                ..default()
            },
            BackgroundColor(Color::NONE),
            BorderColor::all(Color::NONE),
        ))
        .with_children(|row| {
            row.spawn((Pickable::IGNORE, line_of(9.0)))
                .with_children(|top| {
                    let sign = if ours { WARM } else { SOFT };
                    top.spawn((Pickable::IGNORE, ui::icon(icons, Icon::Target, 16.0, sign)));
                    let name = beacon.name(french()).to_string();
                    top.spawn((Pickable::IGNORE, ui::label(name, 15.0, 700, BRIGHT)));
                    if ours {
                        let said = t("your side fights here", "votre camp s'y bat");
                        top.spawn((Pickable::IGNORE, ui::label(said, 11.5, 600, GO)));
                    }
                    top.spawn((
                        Pickable::IGNORE,
                        ui::label(
                            format!(
                                "{} {:.0} %  ·  {}",
                                holder.power().name(french()),
                                line.held * 100.0,
                                attacker.power().name(french())
                            ),
                            12.0,
                            600,
                            SOFT,
                        ),
                        Node {
                            margin: UiRect::left(Val::Auto),
                            ..default()
                        },
                    ));
                });
            row.spawn((
                Pickable::IGNORE,
                Node {
                    height: Val::Px(8.0),
                    column_gap: Val::Px(2.0),
                    ..default()
                },
            ))
            .with_children(|bar| {
                for (share, side) in [(line.held, holder), (1.0 - line.held, attacker)] {
                    bar.spawn((
                        Pickable::IGNORE,
                        Node {
                            width: Val::Percent(share * 100.0),
                            height: Val::Percent(100.0),
                            border_radius: BorderRadius::MAX,
                            ..default()
                        },
                        BackgroundColor(color_of(side)),
                    ));
                }
            });
            let (en, fr) = front.story;
            row.spawn((Pickable::IGNORE, ui::label(t(en, fr), 12.0, 500, SOFT)));
        });
    }
}

/// A click on a side: into it. Who has merit elsewhere is asked twice, for it is lost.
fn enlist(
    time: Res<Time>,
    war: Res<War>,
    connection: Option<Res<Connection>>,
    mut autopilot: ResMut<Autopilot>,
    clicked: Query<(&Interaction, &Enlist), Changed<Interaction>>,
    mut sure: Local<Option<(Option<Side>, f64)>>,
) {
    let now = time.elapsed_secs_f64();
    for (interaction, to) in &clicked {
        if *interaction != Interaction::Pressed || war.service.side == to.0 {
            continue;
        }
        let again = sure.is_some_and(|(side, until)| side == to.0 && now < until);
        if war.service.merit > 0 && !again {
            *sure = Some((to.0, now + 6.0));
            let lost = t(
                "Your rank would be lost: click again if you are sure",
                "Votre grade serait perdu : cliquez encore si vous êtes sûr",
            );
            autopilot.notice = Some((lost.into(), now + 6.0));
            continue;
        }
        *sure = None;
        if let Some(connection) = &connection {
            connection.send(ClientMessage::Enlist { side: to.0 });
        }
    }
}
