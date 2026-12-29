//! The journal: the quests ([`mmo_protocol::quests`]), none of which has to be done. It is empty
//! at first: people of the station give them (`givers.rs`). The thread, once given, comes one
//! quest after the other. The server remembers what is given and done, and pays for it.
//!
//! One thing at a time is followed, a quest or simply the player's own ship: while it is, its card
//! is on the screen, and the way to one's ship is drawn on the ground (`trail.rs`). A click on it
//! in the journal follows it, another stops. Who would rather do without leaves them all aside:
//! nothing more is said of them, until they are taken up again in the journal.

use std::collections::{BTreeSet, VecDeque};

use bevy::prelude::*;
use mmo_protocol::nav::{self, Frame, Nav};
use mmo_protocol::quests::{self, Kind, Quest};
use mmo_protocol::sights::{self, SIGHTS};
use mmo_protocol::{ClientMessage, ServerMessage, market, rules};

use crate::lang::{french, t};
use crate::net::Connection;
use crate::player::{Footing, Player};
use crate::ship::{Helm, Helmed, Ship};
use crate::space::Cosmos;
use crate::travel::{Autopilot, Goal, Passage, Phase, set_off};
use crate::{Screen, Session};

/// Not a quest, followed the same way: the way back to one's ship.
pub const OWN_SHIP: &str = "own-ship";

/// Within this many metres of one's ship's side, it is reached.
const REACH: f32 = 3.0;

pub struct JournalPlugin;

impl Plugin for JournalPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Onward>()
            .init_resource::<QuestNews>()
            .add_systems(OnEnter(Screen::Playing), open_journal)
            .add_systems(
                Update,
                (check_quests, hear, onward)
                    .chain()
                    .run_if(in_state(Screen::Playing)),
            );
    }
}

/// The button of the quest's card pressed: on with it, or a stop.
#[derive(Resource, Default)]
pub struct Onward(pub bool);

/// What the server said is done, waiting to be written down.
#[derive(Resource, Default)]
pub struct QuestNews(pub Vec<ServerMessage>);

/// What there is to say of the quests.
#[derive(Clone, Copy)]
pub enum Said {
    Done(&'static Quest, u64),
    /// The thread goes on.
    New(&'static Quest),
    /// Someone just gave it.
    Given(&'static Quest),
}

#[derive(Resource, Default)]
pub struct Journal {
    /// The quests done, and what counts toward those of several parts.
    done: BTreeSet<String>,
    pub said: VecDeque<Said>,
    /// When (game clock) a quest was last done.
    pub done_at: Option<f64>,
    pub open: bool,
    /// What is followed: a quest's id, or [`OWN_SHIP`].
    pub followed: Option<&'static str>,
    /// The quests left aside.
    pub ignored: bool,
}

impl Journal {
    pub fn done(&self, id: &str) -> bool {
        self.done.contains(id)
    }

    /// Whether someone gave it (done or not).
    pub fn given(&self, quest: &Quest) -> bool {
        quests::given(quest, |id| self.done(id))
    }

    /// A mark, as the server would tell it.
    #[cfg(test)]
    pub fn hear(&mut self, mark: &str) {
        self.write(mark.into(), 0, 0.0);
    }

    /// A click on it: followed, or no longer. (What is done is not followed.)
    pub fn toggle(&mut self, id: &'static str) {
        if self.done(id) {
            return;
        }
        self.followed = if self.followed == Some(id) {
            None
        } else {
            Some(id)
        };
    }

    /// The name of where the autopilot would take one for what is followed, from this frame, the
    /// hold full or not.
    pub fn heads_for(&self, nav: &Nav, frame: Frame, full: bool) -> Option<String> {
        let quest = self.followed.filter(|q| leads(q))?;
        Some(match toward(quest, nav, self, frame, full)? {
            Toward::Place(to) => nav.beacon(to)?.name(french()).into(),
            Toward::Point(goal) => goal.name,
        })
    }

    /// The quests left aside, or taken up again.
    pub fn ignore(&mut self, ignored: bool) {
        self.ignored = ignored;
        self.followed = if ignored { None } else { self.next() };
    }

    /// What is followed until something else is asked: the thread if it was given; once it is over,
    /// one's ship; else nothing.
    fn next(&self) -> Option<&'static str> {
        match self.active() {
            Some(quest) => Some(quest.id),
            None => self.done(quests::REACH_SHIP).then_some(OWN_SHIP),
        }
    }

    /// Where the thread is, once given: its first quest not done.
    pub fn active(&self) -> Option<&'static Quest> {
        quests::all().find(|q| q.kind == Kind::Main && self.given(q) && !self.done(q.id))
    }

    /// The quests of a kind the journal shows: those given; of the thread, those done and the one
    /// to do. Those nobody gives, only once done.
    pub fn shown(&self, kind: Kind) -> Vec<&'static Quest> {
        let active = self.active().map(|q| q.id);
        quests::all()
            .filter(|q| q.kind == kind)
            .filter(|q| match kind {
                Kind::Main => self.given(q) && (self.done(q.id) || Some(q.id) == active),
                Kind::Side => self.given(q) || self.done(q.id),
                Kind::Interest => self.done(q.id),
            })
            .collect()
    }

    /// How far a quest of several parts is.
    pub fn progress(&self, quest: &Quest) -> Option<(usize, usize)> {
        let (done, wanted) = quests::progress(quest, self.done.iter().map(String::as_str))?;
        Some((if self.done(quest.id) { wanted } else { done }, wanted))
    }

    /// Something done, for so many photons.
    fn write(&mut self, id: String, paid: u64, now: f64) {
        let quest = quests::quest(&id);
        let given = id.strip_prefix(quests::GIVEN_MARK).and_then(quests::quest);
        if !self.done.insert(id) {
            return;
        }
        // Just given: it is followed. (Of the thread, some may have been done before.)
        if let Some(quest) = given {
            let first = match quest.kind {
                Kind::Main => self.active(),
                _ => Some(quest),
            };
            if let Some(quest) = first {
                self.said.push_back(Said::Given(quest));
                if !self.ignored {
                    self.followed = Some(quest.id);
                }
            }
            return;
        }
        // (A sight found before anyone spoke of it is only a sight.)
        let Some(quest) = quest.filter(|q| q.kind == Kind::Interest || self.given(q)) else {
            return;
        };
        self.done_at = Some(now);
        self.said.push_back(Said::Done(quest, paid));
        if self.followed == Some(quest.id) {
            self.followed = self.next();
        }
        if quest.kind == Kind::Main
            && let Some(next) = self.active()
        {
            self.said.push_back(Said::New(next));
        }
    }
}

/// Where a quest leads now.
#[derive(Debug, Clone)]
enum Toward {
    Place(u32),
    Point(Goal),
}

/// Whether the autopilot can take one there, wherever one is.
pub fn leads(id: &str) -> bool {
    !matches!(
        id,
        quests::REACH_SHIP | OWN_SHIP | quests::SEED | quests::COLORS | quests::FIRST_BASE
    )
}

/// A system's trading post, from the frame one is in: to it, or to its star first.
fn to_post(nav: &Nav, system: usize, frame: Frame) -> Option<Toward> {
    let (there, at) = market::post(nav, system)?;
    Some(match there {
        _ if there == frame => Toward::Point(Goal {
            frame,
            at: Vec3::from_array(at),
            stop: 420.0,
            name: t("Trading post", "Comptoir").into(),
        }),
        Frame::Beacon(star) => Toward::Place(star),
        _ => Toward::Place(0),
    })
}

/// The nearest system with a trading post one did not stop at: the great ones first.
fn next_post(nav: &Nav, journal: &Journal, here: usize) -> Option<usize> {
    let far = |system: usize| {
        let (a, b) = (nav::catalog_position(here), nav::catalog_position(system));
        (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f64>()
    };
    (0..nav.systems.len())
        .filter(|s| market::has_market(*s))
        .filter(|s| !journal.done(&format!("{}{s}", quests::POST_MARK)))
        .min_by(|a, b| {
            let rank = |s: usize| (!market::is_great(s), far(s));
            rank(*a).partial_cmp(&rank(*b)).expect("no star is nowhere")
        })
}

/// The next world to land on: one of this system first, else of the Sun's, else of Proxima's.
fn next_ground(nav: &Nav, journal: &Journal, here: usize) -> Option<u32> {
    [here, nav::SOL, nav::PROXIMA]
        .into_iter()
        .flat_map(|s| nav.beacons_of(s))
        .map(|(id, _)| id)
        .find(|id| {
            nav.ground_of(*id) == *id
                && nav.landable(*id)
                && !journal.done(&format!("{}{id}", quests::GROUND_MARK))
        })
}

/// Where the quest leads a pilot from the frame they are in, wherever that is.
fn toward(quest: &str, nav: &Nav, journal: &Journal, frame: Frame, full: bool) -> Option<Toward> {
    use crate::sights::{beacon_of, sight_of};
    let here = nav.system_of(frame);
    // The next of these sights not seen yet, not the one one is at if there is another.
    let next = |of: std::ops::Range<usize>, seen: &dyn Fn(usize) -> bool| {
        let at = sight_of(frame);
        let left = || of.clone().filter(|i| !seen(*i));
        let sight = left().find(|i| Some(*i) != at).or_else(|| left().next())?;
        Some(Toward::Place(beacon_of(sight)))
    };
    let found = |i: usize| journal.done(SIGHTS[i].id);
    match quest {
        // The station first, from wherever one strayed.
        quests::FIRST_ORE if frame != Frame::Station => Some(Toward::Place(0)),
        quests::FIRST_ORE if full => Some(Toward::Point(Goal {
            frame,
            at: Vec3::new(0.0, rules::HANGAR_FLIGHT_HEIGHT, rules::OUTSIDE_Z),
            stop: 20.0,
            name: t("Hangar", "Hangar").into(),
        })),
        quests::FIRST_ORE => Some(Toward::Point(Goal {
            frame,
            at: Vec3::from_array(rules::ASTEROID_CENTER),
            stop: rules::ASTEROID_RADIUS + 110.0,
            name: t("The great asteroid", "Le grand astéroïde").into(),
        })),
        quests::DRONE => Some(Toward::Place(0)),
        quests::RACE => Some(Toward::Place(beacon_of(1))),
        quests::WONDERS_SEEN => next(0..sights::WONDERS, &found),
        quests::SEATS => next(sights::WONDERS..sights::CONTACTS, &found),
        quests::CONTACT => next(sights::CONTACTS..SIGHTS.len(), &|i| {
            crate::contact::met(i - sights::CONTACTS).is_none_or(|mark| journal.done(mark))
        }),
        quests::NIGHT => (0u32..)
            .zip(nav::beacons())
            .find(|(_, b)| b.anchor == nav::Anchor::Town)
            .map(|(id, _)| Toward::Place(id)),
        quests::PLATFORM => Some(Toward::Place(nav::platform_beacon())),
        quests::FIRST_SALE | quests::LOT => {
            let system = if market::has_market(here) {
                here
            } else {
                nav::SOL
            };
            to_post(nav, system, frame)
        }
        quests::POSTS => to_post(nav, next_post(nav, journal, here)?, frame),
        quests::GROUNDS => next_ground(nav, journal, here).map(Toward::Place),
        id => SIGHTS
            .iter()
            .position(|s| s.id == id)
            .map(|i| Toward::Place(beacon_of(i))),
    }
}

/// G, or the button of the quest's card: on with what is followed, from wherever one is, by the
/// autopilot. At a wonder, G goes on to the next one, followed or not.
#[allow(clippy::too_many_arguments)]
fn onward(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    cosmos: Res<Cosmos>,
    passage: Res<Passage>,
    journal: Option<Res<Journal>>,
    helm: Option<ResMut<Helm>>,
    mut asked: ResMut<Onward>,
    mut autopilot: ResMut<Autopilot>,
    flown: Query<(&Ship, &Transform), With<Helmed>>,
    walkers: Query<&Footing, With<Player>>,
) {
    let button = std::mem::take(&mut asked.0);
    let (Ok(footing), Some(mut helm), Some(journal)) = (walkers.single(), helm, journal) else {
        return;
    };
    let flown = flown.single().ok().filter(|_| helm.ship.is_some());
    // (On foot, G is for other things.)
    if !button && !(flown.is_some() && keys.just_pressed(KeyCode::KeyG)) {
        return;
    }
    if button && under_way(&autopilot) {
        if flown.is_some() {
            helm.stop = true;
        } else {
            autopilot.cancel();
        }
        return;
    }
    let frame = flown.map_or(footing.frame, |(ship, _)| ship.frame);
    let at_wonder = crate::sights::sight_of(frame).filter(|i| *i < sights::WONDERS);
    let full = flown.is_some_and(|(ship, _)| ship.hold >= rules::HOLD);
    let way = match (journal.followed, at_wonder) {
        (Some(quest), None) => toward(quest, &cosmos.nav, &journal, frame, full),
        (Some(quest), _) if button => toward(quest, &cosmos.nav, &journal, frame, full),
        // (All seen already: round again.)
        (_, Some(at)) => toward(quests::WONDERS_SEEN, &cosmos.nav, &journal, frame, full).or(Some(
            Toward::Place(crate::sights::beacon_of((at + 1) % sights::WONDERS)),
        )),
        _ => None,
    };
    let now = time.elapsed_secs_f64();
    match way {
        Some(Toward::Place(to)) => {
            autopilot.beside(None);
            set_off(&mut autopilot, &cosmos, &passage, to, flown, frame, now);
        }
        Some(Toward::Point(goal)) => match flown {
            Some((ship, at)) if ship.warp.is_none() => autopilot.fly_to(goal, at.translation, now),
            Some(_) => helm.stop = true,
            None => autopilot.fly_to_on_foot(goal, now),
        },
        None => {}
    }
}

/// Whether the autopilot is going somewhere (not going round what it came to see).
pub fn under_way(autopilot: &Autopilot) -> bool {
    autopilot.then.is_some()
        || autopilot.engaged() && !matches!(autopilot.phase, Phase::Contemplate | Phase::Escort)
}

/// Where the player's own ship waits: beside it, on its pad's lane.
pub fn own_boarding_spot(session: &Session) -> Vec3 {
    session
        .welcome
        .ships
        .iter()
        .find(|s| s.starter && s.owner == session.name)
        .and_then(|s| s.home)
        .map_or(Vec3::from_array(rules::ENTRANCE), |pad| {
            Vec3::from_array(rules::boarding_spot(pad))
        })
}

fn open_journal(mut commands: Commands, session: Res<Session>, mut news: ResMut<QuestNews>) {
    news.0.clear();
    let mut journal = Journal {
        done: session.welcome.quests_done.iter().cloned().collect(),
        ..default()
    };
    journal.ignore(session.welcome.quests_ignored);
    commands.insert_resource(journal);
}

/// What is done where the player stands, told to the server: their ship reached, once they were
/// asked to.
fn check_quests(
    session: Res<Session>,
    journal: Option<Res<Journal>>,
    connection: Option<Res<Connection>>,
    helm: Option<Res<Helm>>,
    players: Query<(&Transform, &Footing), With<Player>>,
    ghost: Res<crate::ghost::Ghost>,
    mut told: Local<BTreeSet<&'static str>>,
) {
    let (Some(journal), Ok((at, footing)), Some(connection)) =
        (journal, players.single(), connection)
    else {
        return;
    };
    if session.is_added() {
        told.clear();
    }
    if ghost.on {
        return;
    }
    let by_ship = helm.is_some_and(|h| h.ship.is_some())
        || footing.frame == Frame::Station
            && at
                .translation
                .with_y(0.0)
                .distance(own_boarding_spot(&session))
                < REACH;
    let id = quests::REACH_SHIP;
    let asked = journal.active().is_some_and(|q| q.id == id);
    if by_ship && asked && told.insert(id) {
        connection.send(ClientMessage::QuestDone { quest: id.into() });
    }
}

/// What the server wrote down.
fn hear(time: Res<Time>, mut news: ResMut<QuestNews>, journal: Option<ResMut<Journal>>) {
    let Some(mut journal) = journal.filter(|_| !news.0.is_empty()) else {
        return;
    };
    for message in news.0.drain(..) {
        if let ServerMessage::Done { quest, paid } = message {
            journal.write(quest, paid, time.elapsed_secs_f64());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quest_leads_on_from_anywhere() {
        let nav = Nav::default();
        let journal = Journal::default();
        // Strayed by another star: every quest has its way back.
        let far = Frame::Beacon(nav.star_beacon(5).expect("a star"));
        for quest in quests::all().filter(|q| leads(q.id)) {
            match toward(quest.id, &nav, &journal, far, false) {
                Some(Toward::Place(to)) => {
                    assert!(!nav.route_down(far, to).is_empty(), "{}", quest.id);
                }
                Some(Toward::Point(goal)) => assert_eq!(goal.frame, far, "{}", quest.id),
                None => panic!("{} leads nowhere", quest.id),
            }
        }
        for quest in [quests::FIRST_ORE, quests::FIRST_SALE] {
            assert!(matches!(
                toward(quest, &nav, &journal, Frame::Station, false),
                Some(Toward::Point(_))
            ));
        }
    }

    #[test]
    fn what_was_seen_is_not_gone_to_again() {
        let nav = Nav::default();
        let mut journal = Journal::default();
        let mut been = BTreeSet::new();
        for _ in 0..sights::WONDERS {
            let Some(Toward::Place(to)) =
                toward(quests::WONDERS_SEEN, &nav, &journal, Frame::Station, false)
            else {
                panic!("nowhere");
            };
            assert!(been.insert(to));
            let sight = crate::sights::sight_of(Frame::Beacon(to)).unwrap();
            journal.write(SIGHTS[sight].id.into(), 10, 0.0);
        }
        assert!(toward(quests::WONDERS_SEEN, &nav, &journal, Frame::Station, false).is_none());
    }

    /// The journal of who was given the thread.
    fn set_out() -> Journal {
        let mut journal = Journal::default();
        journal.ignore(false);
        journal.write("given-reach-ship".into(), 0, 0.0);
        journal
    }

    #[test]
    fn one_starts_with_no_quest_and_is_given_them() {
        let mut journal = Journal::default();
        journal.ignore(false);
        assert_eq!(journal.followed, None);
        for kind in [Kind::Main, Kind::Side, Kind::Interest] {
            assert!(journal.shown(kind).is_empty());
        }
        // Seen before anyone spoke of it: nothing is said, and the thread will not ask for it.
        journal.write("sight-clock".into(), 60, 0.0);
        assert!(journal.said.is_empty() && journal.shown(Kind::Main).is_empty());
        journal.write("given-first-ore".into(), 0, 1.0);
        assert_eq!(journal.followed, Some(quests::FIRST_ORE));
        assert!(matches!(journal.said[0], Said::Given(q) if q.id == quests::FIRST_ORE));
        assert_eq!(journal.shown(Kind::Side).len(), 1);
        journal.write(quests::FIRST_ORE.into(), 60, 2.0);
        assert_eq!(journal.followed, None);
        journal.write("given-reach-ship".into(), 0, 3.0);
        assert_eq!(journal.followed, Some(quests::REACH_SHIP));
        assert_eq!(journal.shown(Kind::Main).len(), 2);
        journal.write(quests::REACH_SHIP.into(), 50, 4.0);
        assert_eq!(journal.followed, Some("sight-light"));
    }

    #[test]
    fn a_click_follows_and_another_stops() {
        let mut journal = set_out();
        assert_eq!(journal.followed, Some(quests::REACH_SHIP));
        journal.toggle(quests::FIRST_ORE);
        assert_eq!(journal.followed, Some(quests::FIRST_ORE));
        journal.toggle(OWN_SHIP);
        assert_eq!(journal.followed, Some(OWN_SHIP));
        // What is done is not followed again.
        journal.write(quests::REACH_SHIP.into(), 50, 1.0);
        journal.toggle(quests::REACH_SHIP);
        assert_eq!(journal.followed, Some(OWN_SHIP));
        journal.toggle(OWN_SHIP);
        assert_eq!(journal.followed, None);
    }

    #[test]
    fn the_thread_goes_on_and_can_be_left_aside() {
        let mut journal = set_out();
        assert_eq!(journal.shown(Kind::Main).len(), 1);
        journal.said.clear();
        journal.write(quests::REACH_SHIP.into(), 50, 1.0);
        assert_eq!(journal.shown(Kind::Main).len(), 2);
        assert_eq!(journal.followed, journal.active().map(|q| q.id));
        assert!(matches!(journal.said[0], Said::Done(q, 50) if q.id == quests::REACH_SHIP));
        assert!(matches!(journal.said[1], Said::New(_)));
        journal.ignore(true);
        assert_eq!(journal.followed, None);
        journal.write("sight-light".into(), 60, 2.0);
        assert_eq!(journal.followed, None);
    }
}
