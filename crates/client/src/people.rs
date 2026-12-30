//! The other players, as one looks for them: who is there and where, one's friends (there or not),
//! who the server knows by a name, and their portraits. The navigation's "Players" page lists them
//! ([`crate::places`]), the plates over their heads show them ([`crate::others`]), and
//! [`crate::join`] takes one to them.

use std::collections::{HashMap, HashSet};

use bevy::prelude::*;
use mmo_protocol::nav::{Frame, Nav};
use mmo_protocol::{ClientMessage, Known, MAX_FRIENDS, ServerMessage, rules};

use crate::hud::{Toast, Toasts};
use crate::lang::{french, t};
use crate::net::Connection;
use crate::others::{Other, OthersNews};
use crate::player::Footing;
use crate::ship::Ship;
use crate::sky::MainCamera;
use crate::space::Cosmos;
use crate::tips::Tip;
use crate::typing::matches;
use crate::ui::{self, ACCENT, BRIGHT, GO, Icon, Icons, SOFT, WARM};
use crate::{Screen, Session};

pub struct PeoplePlugin;

impl Plugin for PeoplePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<People>()
            .init_resource::<Portraits>()
            .add_systems(OnEnter(Screen::Playing), begin)
            .add_systems(
                Update,
                (
                    // (What is said while the world loads waits: its notices would not be seen.)
                    hear.run_if(crate::loading::loaded),
                    look,
                    find,
                    star,
                    face,
                    tell,
                )
                    .chain()
                    .run_if(in_state(Screen::Playing)),
            );
    }
}

/// Someone there now, and where.
#[derive(Clone, Debug)]
pub struct There {
    pub name: String,
    pub bot: bool,
    pub frame: Frame,
    /// Where in that frame: them, or the ship they fly.
    pub at: Vec3,
    pub body: Entity,
    /// The ship they are at the controls of.
    pub ship: Option<Entity>,
    /// Where that ship is on its way to, in ultra-boost or down to the ground.
    pub bound: Option<u32>,
    /// Out in space in their suit.
    pub afloat: bool,
    /// How far from the view, when they are in the system one is in.
    pub far: Option<f32>,
}

impl There {
    /// What to go after: their ship when they fly one.
    pub fn thing(&self) -> Entity {
        self.ship.unwrap_or(self.body)
    }

    #[cfg(test)]
    pub fn nobody() -> Self {
        There {
            name: String::new(),
            bot: false,
            frame: Frame::Station,
            at: Vec3::ZERO,
            body: Entity::PLACEHOLDER,
            ship: None,
            bound: None,
            afloat: false,
            far: None,
        }
    }
}

#[derive(Resource, Default)]
pub struct People {
    /// What the server said, waiting to be read.
    pub news: Vec<ServerMessage>,
    /// Those there now, by name.
    there: Vec<There>,
    friends: Vec<String>,
    /// Whether the server lets the autopilot take one to someone.
    pub joins: bool,
    /// What is searched for now, what was last asked of the server, when, and its answer.
    pub search: String,
    asked: String,
    asked_at: f64,
    found: (String, Vec<Known>),
    /// The friends who were there when last looked: none yet while one is arriving.
    seen: Option<HashSet<String>>,
    looked: f64,
}

/// In which part of the list someone is.
#[derive(Clone, Copy, PartialEq, Eq, Debug, PartialOrd, Ord)]
pub enum Group {
    Friends,
    Players,
    Away,
    Bots,
}

/// Someone in the list.
#[derive(Clone, PartialEq, Debug)]
pub struct Listed {
    pub group: Group,
    pub name: String,
    pub bot: bool,
    pub here: bool,
}

impl People {
    pub fn there(&self, name: &str) -> Option<&There> {
        self.there.iter().find(|p| p.name == name)
    }

    pub fn is_friend(&self, name: &str) -> bool {
        self.friends.iter().any(|f| f == name)
    }

    /// How many real players are there, besides oneself.
    pub fn players(&self) -> usize {
        self.there.iter().filter(|p| !p.bot).count()
    }

    /// Kept among one's friends, or no longer. Whether it could be done.
    pub fn befriend(&mut self, name: &str, connection: Option<&Connection>) -> bool {
        let kept = !self.is_friend(name);
        if !kept {
            self.friends.retain(|f| f != name);
        } else if self.friends.len() < MAX_FRIENDS {
            self.friends.push(name.to_string());
        } else {
            return false;
        }
        if let (true, Some(seen)) = (self.there(name).is_some(), &mut self.seen) {
            // (Not told as someone who arrives.)
            seen.insert(name.to_string());
        }
        if let Some(connection) = connection {
            connection.send(ClientMessage::Friend {
                name: name.to_string(),
                kept,
            });
        }
        true
    }

    /// Friends first (those there before the others), then the players there, those a search found
    /// who are away, and the bots.
    pub fn listed(&self, search: &str) -> Vec<Listed> {
        let wanted = |name: &str| search.is_empty() || matches(name, search);
        let mut all: Vec<Listed> = Vec::new();
        for name in self.friends.iter().filter(|f| wanted(f)) {
            let there = self.there(name);
            all.push(Listed {
                group: Group::Friends,
                name: name.clone(),
                bot: there.is_some_and(|p| p.bot),
                here: there.is_some(),
            });
        }
        for one in self.there.iter().filter(|p| wanted(&p.name)) {
            if !self.is_friend(&one.name) {
                all.push(Listed {
                    group: if one.bot { Group::Bots } else { Group::Players },
                    name: one.name.clone(),
                    bot: one.bot,
                    here: true,
                });
            }
        }
        if !search.is_empty() && self.found.0 == search {
            for known in &self.found.1 {
                if !all.iter().any(|l| l.name == known.name) {
                    all.push(Listed {
                        group: if known.bot { Group::Bots } else { Group::Away },
                        name: known.name.clone(),
                        bot: known.bot,
                        here: false,
                    });
                }
            }
        }
        all.sort_by(|a, b| {
            let key = |l: &Listed| (l.group, !l.here, l.name.to_lowercase());
            key(a).cmp(&key(b))
        });
        all
    }
}

fn begin(mut people: ResMut<People>, mut portraits: ResMut<Portraits>, session: Res<Session>) {
    // (What came with the welcome is kept.)
    *people = People {
        news: std::mem::take(&mut people.news),
        friends: session.welcome.friends.clone(),
        joins: session.welcome.joins,
        ..default()
    };
    portraits.0.clear();
}

fn hear(mut people: ResMut<People>, mut toasts: ResMut<Toasts>) {
    if people.news.is_empty() {
        return;
    }
    for message in std::mem::take(&mut people.news) {
        match message {
            ServerMessage::Known { text, found } => people.found = (text, found),
            ServerMessage::Befriended { by } => toasts.say(Toast {
                icon: Icon::Person,
                kicker: t("ADDED YOU AS A FRIEND", "VOUS A AJOUTÉ À SES AMIS"),
                title: by,
                color: WARM,
            }),
            _ => {}
        }
    }
}

/// How often where everyone is is looked at, seconds.
const LOOK: f64 = 0.25;

/// Who is there, and where.
fn look(
    time: Res<Time>,
    cosmos: Res<Cosmos>,
    mut people: ResMut<People>,
    others: Query<(Entity, &Other, &Transform, &GlobalTransform, &Footing)>,
    ships: Query<(Entity, &Ship, &Transform, &GlobalTransform)>,
    camera: Query<&GlobalTransform, With<MainCamera>>,
) {
    let now = time.elapsed_secs_f64();
    if now - people.looked < LOOK {
        return;
    }
    people.looked = now;
    let eye = camera.single().map_or(Vec3::ZERO, |c| c.translation());
    let flown: HashMap<&str, _> = ships
        .iter()
        .filter_map(|s| Some((s.1.pilot.as_deref()?, s)))
        .collect();
    let mut there: Vec<There> = others
        .iter()
        .map(|(body, other, at, global, footing)| {
            let ship = flown.get(other.name.as_str());
            let (frame, at, global) = match ship {
                Some((_, ship, at, global)) => (ship.frame, *at, *global),
                None => (footing.frame, at, global),
            };
            let bound = ship.and_then(|(_, s, ..)| s.warp).map(|w| w.to);
            There {
                name: other.name.clone(),
                bot: other.bot,
                frame,
                at: at.translation,
                body,
                ship: ship.map(|(e, ..)| *e),
                bound,
                afloat: other.afloat(),
                far: (cosmos.nav.system_of(frame) == cosmos.shown)
                    .then(|| eye.distance(global.translation())),
            }
        })
        .collect();
    there.sort_by(|a, b| a.name.cmp(&b.name));
    people.there = there;
}

/// The server is asked for the names one searches for, once the typing pauses.
fn find(
    time: Res<Time>,
    connection: Option<Res<Connection>>,
    mut people: ResMut<People>,
    mut last: Local<(String, f64)>,
) {
    let now = time.elapsed_secs_f64();
    if last.0 != people.search {
        *last = (people.search.clone(), now);
    }
    if people.search.is_empty()
        || people.search == people.asked
        || now - last.1 < 0.25
        || now - people.asked_at < 0.4
    {
        return;
    }
    people.asked.clone_from(&last.0);
    people.asked_at = now;
    if let Some(connection) = connection {
        let text = people.asked.clone();
        connection.send(ClientMessage::Find { text });
    }
}

/// A friend who arrives is told, but not those who were there before one was.
fn tell(
    loading: Option<Res<crate::loading::Loading>>,
    coming: Res<OthersNews>,
    mut people: ResMut<People>,
    mut toasts: ResMut<Toasts>,
) {
    if loading.is_some() || people.seen.is_none() && !coming.0.is_empty() {
        return;
    }
    let now: HashSet<String> = (people.friends.iter())
        .filter(|f| people.there(f).is_some())
        .cloned()
        .collect();
    if people.seen.as_ref() == Some(&now) {
        return;
    }
    if let Some(seen) = &people.seen {
        for name in now.difference(seen) {
            toasts.say(Toast {
                icon: Icon::Person,
                kicker: t("A FRIEND IS HERE", "UN AMI EST LÀ"),
                title: name.clone(),
                color: WARM,
            });
        }
    }
    people.seen = Some(now);
}

// ---- Their portraits ----

/// The portraits made so far, by name.
#[derive(Resource, Default)]
struct Portraits(HashMap<String, Handle<Image>>);

/// Where someone's portrait goes: an empty frame until it is made.
#[derive(Component)]
pub struct Face(pub String);

/// One portrait made in a frame at most, those already made put in their place at once.
fn face(
    mut commands: Commands,
    mut portraits: ResMut<Portraits>,
    mut images: ResMut<Assets<Image>>,
    empty: Query<(Entity, &Face, &InheritedVisibility), Without<ImageNode>>,
) {
    let mut made = false;
    for (entity, face, seen) in &empty {
        let known = portraits.0.get(&face.0).cloned();
        let picture = match known {
            Some(picture) => picture,
            None if made || !seen.get() => continue,
            None => {
                made = true;
                let picture = images.add(crate::portrait::picture(&face.0));
                portraits.0.insert(face.0.clone(), picture.clone());
                picture
            }
        };
        commands.entity(entity).insert(ImageNode::new(picture));
    }
}

/// Someone's portrait in its round frame.
pub fn portrait(name: &str, size: f32, edge: Color) -> impl Bundle {
    (
        Face(name.to_string()),
        Pickable::IGNORE,
        Node {
            width: Val::Px(size),
            height: Val::Px(size),
            flex_shrink: 0.0,
            border: UiRect::all(Val::Px(1.5)),
            border_radius: BorderRadius::MAX,
            ..default()
        },
        BackgroundColor(ui::WELL),
        BorderColor::all(edge),
    )
}

// ---- Their cards in the list ----

/// Someone's card.
#[derive(Component)]
pub struct Card(pub String);
/// The star of it: a friend or not.
#[derive(Component)]
pub struct FriendStar(String);
/// Where they are, on their card.
#[derive(Component)]
pub struct Whereabouts(pub String);

/// Where cards go, two by two.
pub fn cards() -> Node {
    Node {
        flex_wrap: FlexWrap::Wrap,
        column_gap: Val::Px(6.0),
        row_gap: Val::Px(6.0),
        padding: UiRect::axes(Val::Px(4.0), Val::Px(2.0)),
        flex_shrink: 0.0,
        ..default()
    }
}

pub fn card(one: &Listed, icons: &Icons) -> impl Bundle {
    let edge = match one.group {
        Group::Friends => WARM.with_alpha(0.7),
        Group::Players => GO.with_alpha(0.6),
        _ => ACCENT.with_alpha(0.3),
    };
    let color = if one.here { BRIGHT } else { SOFT };
    (
        Card(one.name.clone()),
        Button,
        Node {
            width: Val::Percent(48.8),
            align_items: AlignItems::Center,
            column_gap: Val::Px(9.0),
            padding: UiRect::all(Val::Px(6.0)),
            border: UiRect::all(Val::Px(1.0)),
            border_radius: ui::corners(9.0),
            ..default()
        },
        BackgroundColor(ui::FAINT),
        BorderColor::all(Color::NONE),
        children![
            portrait(&one.name, 44.0, edge),
            (
                Pickable::IGNORE,
                Node {
                    flex_direction: FlexDirection::Column,
                    flex_grow: 1.0,
                    flex_basis: Val::Px(0.0),
                    min_width: Val::Px(0.0),
                    overflow: Overflow::clip(),
                    ..default()
                },
                children![
                    (
                        Pickable::IGNORE,
                        ui::label(one.name.clone(), 14.0, 700, color),
                        TextLayout::no_wrap(),
                    ),
                    (
                        Whereabouts(one.name.clone()),
                        Pickable::IGNORE,
                        ui::label("", 11.5, 500, SOFT),
                        TextLayout::no_wrap(),
                    ),
                ],
            ),
            (
                FriendStar(one.name.clone()),
                Tip::new(
                    t("Friend", "Ami"),
                    t(
                        "Friends come first in this list, there or not, and you are told when they \
                         arrive.",
                        "Les amis sont en tête de cette liste, présents ou non, et vous êtes \
                         prévenu quand ils arrivent.",
                    ),
                ),
                Button,
                Node {
                    width: Val::Px(if crate::touch::on() { 26.0 } else { 18.0 }),
                    height: Val::Px(if crate::touch::on() { 26.0 } else { 18.0 }),
                    flex_shrink: 0.0,
                    ..default()
                },
                ImageNode::new(icons.get(Icon::Star)).with_color(SOFT.with_alpha(0.3)),
            ),
        ],
    )
}

/// A click on a card's star; and the stars' colours.
fn star(
    connection: Option<Res<Connection>>,
    mut people: ResMut<People>,
    mut stars: Query<(Ref<Interaction>, &FriendStar, &mut ImageNode)>,
) {
    for (interaction, star, _) in &stars {
        if interaction.is_changed() && *interaction == Interaction::Pressed {
            people.befriend(&star.0, connection.as_deref());
        }
    }
    for (interaction, star, mut face) in &mut stars {
        let color = match (people.is_friend(&star.0), *interaction) {
            (true, _) => WARM,
            (false, Interaction::None) => SOFT.with_alpha(0.28),
            (false, _) => WARM.with_alpha(0.6),
        };
        if face.color != color {
            face.color = color;
        }
    }
}

/// Where someone is, in a few words.
pub fn whereabouts(nav: &Nav, there: &There) -> String {
    let name = |id: u32| {
        nav.beacon(id)
            .map_or(String::new(), |b| b.name(french()).to_string())
    };
    if let Some(to) = there.bound {
        return format!("{} {}", t("On the way to", "En route vers"), name(to));
    }
    match there.frame {
        Frame::Station if rules::in_hangar(there.at.to_array()) => {
            t("The station's hangar", "Hangar de la station").to_string()
        }
        Frame::Station if there.ship.is_some() || there.afloat => t(
            "In space, by the station",
            "Dans l'espace, près de la station",
        )
        .to_string(),
        Frame::Station => {
            let deck = mmo_protocol::deck::deck();
            let room = deck
                .room_at(there.at.x, there.at.z)
                .filter(|r| there.at.y < r.ceiling);
            match room {
                Some(room) if french() => room.fr.clone(),
                Some(room) => room.en.clone(),
                None => t("The giant station", "La station géante").to_string(),
            }
        }
        Frame::Beacon(id) => name(id),
        Frame::Ground { body, .. } => {
            format!("{} {}", t("On the ground,", "Au sol,"), name(body))
        }
        Frame::Open { .. } => {
            let star = nav.star_beacon(nav.system_of(there.frame)).map(name);
            let star = star.unwrap_or_default();
            format!("{} {star}", t("Open space,", "Plein espace,"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn there(name: &str, bot: bool) -> There {
        There {
            name: name.into(),
            bot,
            ..There::nobody()
        }
    }

    #[test]
    fn friends_come_first_then_players_and_the_search_finds_those_away() {
        let mut people = People {
            there: vec![
                there("Zoe", true),
                there("Malik", false),
                there("Bea", false),
            ],
            ..default()
        };
        people.befriend("Zoe", None);
        people.befriend("Absent", None);
        let names = |people: &People, search: &str| -> Vec<(String, bool)> {
            let all = people.listed(search);
            all.into_iter().map(|l| (l.name, l.here)).collect()
        };
        let listed = |all: &[(&str, bool)]| -> Vec<(String, bool)> {
            all.iter().map(|(n, h)| (n.to_string(), *h)).collect()
        };
        let all = [
            ("Zoe", true),
            ("Absent", false),
            ("Bea", true),
            ("Malik", true),
        ];
        assert_eq!(names(&people, ""), listed(&all));
        let known = |name: &str| Known {
            name: name.into(),
            bot: false,
        };
        people.found = ("ali".into(), vec![known("Malik"), known("Alice")]);
        let found = [("Malik", true), ("Alice", false)];
        assert_eq!(names(&people, "ali"), listed(&found));
        // An answer to another search is not taken for this one's.
        assert_eq!(names(&people, "al"), listed(&[("Malik", true)]));
        people.befriend("Zoe", None);
        assert!(!people.is_friend("Zoe") && people.friends.len() == 1);
    }

    #[test]
    fn where_someone_is_is_said() {
        let nav = Nav::new();
        let mut one = there("Bea", false);
        assert!(!whereabouts(&nav, &one).is_empty());
        one.bound = Some(3);
        assert!(whereabouts(&nav, &one).contains(nav.beacons[3].name(french())));
    }
}
