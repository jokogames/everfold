//! The realms ([`mmo_protocol::realm`]), as a player sees them: the panel (N) where one founds one,
//! takes the body one is at, says who builds and digs where, asks others in and votes; a word when
//! one comes to somebody's world, or when something of one's own waits for a vote. The server
//! decides all of it: the panel only asks.

use std::collections::{BTreeMap, HashMap};
use std::sync::RwLock;

use bevy::input::mouse::{AccumulatedMouseScroll, MouseScrollUnit};
use bevy::prelude::*;
use mmo_protocol::nav::{Frame, Nav};
use mmo_protocol::realm::{
    self, Act, Ask, Id, Motion, REGIMES, RULES, Realm, Refusal, Regime, Rights, Rule, Scope, WHAT,
    What,
};
use mmo_protocol::{ClientMessage, ServerMessage};

use crate::hud::{Toast, Toasts};
use crate::lang::{french, t};
use crate::net::Connection;
use crate::player::{Footing, Player};
use crate::ship::{Helmed, Ship};
use crate::space::Cosmos;
use crate::tips::Tip;
use crate::typing::{Field, Typing, field};
use crate::ui::{self, ACCENT, BRIGHT, GO, Icon, SOFT, WARM};
use crate::{InGame, Screen, Session};

pub const KEY: KeyCode = KeyCode::KeyN;

pub struct RealmsPlugin;

impl Plugin for RealmsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Realms>()
            .add_systems(OnEnter(Screen::Playing), begin)
            .add_systems(
                Update,
                (
                    // (What is said while the world loads waits: its notices would not be seen.)
                    hear.run_if(crate::loading::loaded),
                    around,
                    open,
                    written,
                    press,
                    build,
                    scroll,
                )
                    .chain()
                    .run_if(in_state(Screen::Playing)),
            );
    }
}

/// Who holds each body, for what is said of a place wherever it is said ([`holder`]).
static HELD: RwLock<BTreeMap<u32, String>> = RwLock::new(BTreeMap::new());

/// The realm a body is held by, if one holds it.
pub fn holder(body: u32) -> Option<String> {
    HELD.read().ok()?.get(&body).cloned()
}

#[derive(Resource, Default)]
pub struct Realms {
    pub open: bool,
    pub news: Vec<ServerMessage>,
    all: BTreeMap<Id, Realm>,
    /// Goes up with all that changes, for the panel to be made again.
    changes: u32,
    /// The body one is at that may be held, if one is at any.
    here: Option<u32>,
    page: Page,
    draft: Draft,
    /// What is written in each field, kept as the panel is made again.
    words: HashMap<Writes, String>,
    scrolled: f32,
    built: Option<Wanted>,
}

/// What the panel is made for.
type Wanted = (u32, Option<u32>, Page, Draft);

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
enum Page {
    #[default]
    Realm,
    Lands,
    People,
}

/// What is chosen in the panel and not yet asked.
#[derive(Clone, PartialEq, Debug, Default)]
struct Draft {
    /// One of [`REGIMES`], or past them one's own words.
    regime: usize,
    rule: Rule,
    /// Rights being changed, and whose.
    law: Option<(Option<Scope>, Rights)>,
    /// What was pressed once, of what takes twice.
    sure: Option<Does>,
}

/// What a field is for.
#[derive(Component, Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Writes {
    Name,
    Regime,
    Charter,
    Guest,
}

#[derive(Component, Clone, PartialEq, Debug)]
enum Does {
    Shut,
    Page(Page),
    Regime(usize),
    Rule(Rule),
    Found,
    Take,
    Join(Id),
    Vote(u32, bool),
    Call,
    Govern,
    Charter,
    /// The next one a right is open to.
    Right(Option<Scope>, What),
    /// The rights changed, asked.
    Law,
    /// The same rights as the rest again.
    Same(Scope),
    Invite,
    Dismiss(String),
    Seat(String, bool),
    Head(String),
    Leave(u32),
    Quit,
}

impl Does {
    /// What is not undone by pressing again.
    fn takes_twice(&self) -> bool {
        matches!(
            self,
            Does::Dismiss(_) | Does::Head(_) | Does::Leave(_) | Does::Quit
        )
    }
}

impl Realms {
    /// Opened on a page, for a capture.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub fn show(&mut self, page: usize) {
        self.page = [Page::Realm, Page::Lands, Page::People][page.min(2)];
        self.open = true;
    }

    fn of(&self, name: &str) -> Option<&Realm> {
        self.all.values().find(|r| r.has(name))
    }

    fn on(&self, body: u32) -> Option<&Realm> {
        self.all.values().find(|r| r.holds(body))
    }

    fn changed(&mut self) {
        self.changes = self.changes.wrapping_add(1);
        if let Ok(mut held) = HELD.write() {
            *held = (self.all.values())
                .flat_map(|r| {
                    let name = if r.is_fallen() {
                        format!("{} ({})", r.name, t("in ruins", "en ruine"))
                    } else {
                        r.name.clone()
                    };
                    r.lands.iter().map(move |l| (l.body, name.clone()))
                })
                .collect();
        }
    }

    /// The regime chosen in the panel.
    fn regime(&self) -> Regime {
        let words = || Regime::Own(realm::tidy(self.word(Writes::Regime)));
        (REGIMES.get(self.draft.regime).cloned()).unwrap_or_else(words)
    }

    fn word(&self, field: Writes) -> &str {
        self.words.get(&field).map_or("", |w| w)
    }
}

fn begin(mut realms: ResMut<Realms>, session: Res<Session>) {
    // (What came with the welcome is kept.)
    *realms = Realms {
        news: std::mem::take(&mut realms.news),
        all: (session.welcome.realms.iter())
            .map(|r| (r.id, r.clone()))
            .collect(),
        ..default()
    };
    realms.changed();
}

// ---- What is heard ----

fn hear(mut realms: ResMut<Realms>, mut toasts: ResMut<Toasts>, session: Res<Session>) {
    if realms.news.is_empty() {
        return;
    }
    let me = &session.name;
    for message in std::mem::take(&mut realms.news) {
        match message {
            ServerMessage::Realm { realm } => {
                let old = realms.all.insert(realm.id, *realm.clone());
                if let Some((kicker, title, color)) = notice(old.as_ref(), &realm, me) {
                    toasts.say(Toast {
                        icon: Icon::Crown,
                        kicker,
                        title,
                        color,
                    });
                }
            }
            ServerMessage::RealmGone { realm } => {
                realms.all.remove(&realm);
            }
            ServerMessage::RealmRefused { why } => {
                let kicker = match why {
                    Refusal::Forbidden { .. } => t("HELD GROUND", "TERRE TENUE"),
                    _ => t("NOT DONE", "PAS FAIT"),
                };
                toasts.say(Toast {
                    icon: Icon::Crown,
                    kicker,
                    title: why.says(french()),
                    color: WARM,
                });
            }
            _ => {}
        }
    }
    realms.changed();
}

/// What someone is told of a realm that changed, if it matters to them.
fn notice(old: Option<&Realm>, new: &Realm, me: &str) -> Option<(&'static str, String, Color)> {
    let was = old.is_some_and(|r| r.has(me));
    let asked = |r: &Realm| r.invited.iter().any(|n| n == me);
    if asked(new) && !old.is_some_and(asked) {
        let kicker = t("ASKS YOU TO JOIN (N)", "VOUS INVITE À LE REJOINDRE (N)");
        return Some((kicker, new.name.clone(), GO));
    }
    if was && !new.has(me) {
        let kicker = t("NO LONGER YOUR REALM", "CE N'EST PLUS VOTRE ROYAUME");
        return Some((kicker, new.name.clone(), WARM));
    }
    if !new.has(me) {
        return None;
    }
    if !was {
        let kicker = if new.people.len() == 1 {
            t("REALM FOUNDED", "ROYAUME FONDÉ")
        } else {
            t("YOUR REALM NOW", "VOTRE ROYAUME À PRÉSENT")
        };
        return Some((kicker, new.name.clone(), GO));
    }
    let old = old?;
    if new.lands.len() > old.lands.len() {
        let kicker = t("ONE WORLD MORE", "UN ASTRE DE PLUS");
        return Some((kicker, new.name.clone(), GO));
    }
    let knew = |id: u32| old.motions.iter().any(|m| m.id == id);
    let waits = (new.motions.iter()).any(|m| !knew(m.id) && m.by != me && new.decides(me, &m.act));
    waits.then(|| {
        let kicker = t("YOUR VOTE IS ASKED (N)", "ON ATTEND VOTRE VOIX (N)");
        (kicker, new.name.clone(), ACCENT)
    })
}

/// The body one is at; whose it is, said as one comes.
fn around(
    mut realms: ResMut<Realms>,
    mut toasts: ResMut<Toasts>,
    cosmos: Res<Cosmos>,
    session: Res<Session>,
    flown: Query<&Ship, With<Helmed>>,
    feet: Query<&Footing, With<Player>>,
) {
    let frame = match (flown.single(), feet.single()) {
        (Ok(ship), _) => ship.frame,
        (_, Ok(feet)) => feet.frame,
        _ => return,
    };
    let here = realm::body_at(&cosmos.nav, frame);
    if realms.here == here {
        return;
    }
    let realm = here.and_then(|body| realms.on(body));
    if let Some(realm) = realm.filter(|r| !r.has(&session.name)) {
        toasts.say(Toast {
            icon: Icon::Crown,
            kicker: if realm.is_fallen() {
                t("A REALM IN RUINS", "UN ROYAUME EN RUINE")
            } else {
                t("YOU ARE IN THE REALM OF", "VOUS ÊTES CHEZ")
            },
            title: format!("{} · {}", realm.name, realm.regime.name(french())),
            color: ACCENT,
        });
    }
    realms.here = here;
}

// ---- The panel ----

fn open(
    keys: Res<ButtonInput<KeyCode>>,
    typing: Res<Typing>,
    compas: Option<Res<crate::compas::Compas>>,
    mouse: Res<crate::player::Mouse>,
    mut realms: ResMut<Realms>,
) {
    // (In build mode that key starts a ship.)
    let building = compas.is_some_and(|c| c.active);
    if keys.just_pressed(KEY) && typing.0.is_none() && !building && (realms.open || !mouse.open) {
        realms.open = !realms.open;
    }
}

/// What is written in the fields is kept; a field made again has what was written in it.
fn written(mut realms: ResMut<Realms>, mut fields: Query<(&Writes, &mut Field, Ref<Writes>)>) {
    for (writes, mut field, made) in &mut fields {
        if made.is_added() {
            let kept = realms.word(*writes);
            if !kept.is_empty() {
                field.text = kept.to_string();
            }
        } else if realms.word(*writes) != field.text {
            realms.words.insert(*writes, field.text.clone());
        }
    }
}

fn press(
    pressed: Query<(&Interaction, &Does), Changed<Interaction>>,
    connection: Option<Res<Connection>>,
    session: Res<Session>,
    cosmos: Res<Cosmos>,
    mut realms: ResMut<Realms>,
    mut fields: Query<(&Writes, &mut Field)>,
) {
    let Some((_, does)) = pressed.iter().find(|(i, _)| **i == Interaction::Pressed) else {
        return;
    };
    let does = does.clone();
    if does.takes_twice() && realms.draft.sure.as_ref() != Some(&does) {
        realms.draft.sure = Some(does);
        return;
    }
    realms.draft.sure = None;
    let mine = realms.of(&session.name).cloned();
    let act = |act: Act| Some(Ask::Act(act));
    let ask = match does {
        Does::Shut => {
            realms.open = false;
            None
        }
        Does::Page(page) => {
            realms.page = page;
            realms.scrolled = 0.0;
            None
        }
        Does::Regime(which) => {
            realms.draft.regime = which;
            // (How it usually decides, to begin with.)
            if let Some(regime) = REGIMES.get(which) {
                realms.draft.rule = regime.rule();
            }
            None
        }
        Does::Rule(rule) => {
            realms.draft.rule = rule;
            None
        }
        Does::Found => realms.here.map(|body| Ask::Found {
            name: realm::tidy(realms.word(Writes::Name)),
            regime: realms.regime(),
            rule: realms.draft.rule,
            body,
        }),
        Does::Take => realms.here.map(Ask::Take),
        Does::Join(id) => Some(Ask::Join(id)),
        Does::Vote(motion, yes) => Some(Ask::Vote { motion, yes }),
        Does::Call => act(Act::Call(realm::tidy(realms.word(Writes::Name)))),
        Does::Govern => act(Act::Govern {
            regime: realms.regime(),
            rule: realms.draft.rule,
        }),
        Does::Charter => act(Act::Charter(realm::tidy(realms.word(Writes::Charter)))),
        Does::Right(of, what) => {
            if let Some(realm) = &mine {
                let now = match realms.draft.law {
                    Some((drafted, rights)) if drafted == of => rights,
                    _ => rights_now(realm, of, &cosmos.nav),
                };
                let mut rights = now;
                rights.set(what, now.of(what).next());
                realms.draft.law = Some((of, rights));
            }
            None
        }
        Does::Law => (realms.draft.law.take()).and_then(|(of, rights)| {
            act(Act::Law {
                of,
                rights: Some(rights),
            })
        }),
        Does::Same(scope) => {
            realms.draft.law = None;
            act(Act::Law {
                of: Some(scope),
                rights: None,
            })
        }
        Does::Invite => {
            let guest = realms.words.remove(&Writes::Guest).unwrap_or_default();
            for (_, mut field) in fields.iter_mut().filter(|(w, _)| **w == Writes::Guest) {
                field.text.clear();
            }
            act(Act::Invite(guest.trim().to_string()))
        }
        Does::Dismiss(name) => act(Act::Dismiss(name)),
        Does::Seat(name, sits) => act(Act::Seat { name, sits }),
        Does::Head(name) => act(Act::Head(name)),
        Does::Leave(body) => act(Act::Leave(body)),
        Does::Quit => Some(Ask::Quit),
    };
    if let (Some(ask), Some(connection)) = (ask, &connection) {
        connection.send(ClientMessage::Realm { ask });
    }
}

/// The rights a part of a realm has of its own; the realm's for the whole.
fn own_rights(realm: &Realm, of: Option<Scope>) -> Option<Rights> {
    match of {
        None => Some(realm.rights),
        Some(of) => realm.laws.iter().find(|(s, _)| *s == of).map(|(_, r)| *r),
    }
}

/// The rights that hold there now, its own or those of what is round it.
fn rights_now(realm: &Realm, of: Option<Scope>, nav: &Nav) -> Rights {
    own_rights(realm, of).unwrap_or_else(|| match of {
        Some(Scope::Body(body)) => realm.rights_on(body, system_of(nav, body)),
        _ => realm.rights,
    })
}

#[derive(Component)]
struct Root;

#[derive(Component)]
struct List;

/// The wheel (or a finger) goes through what does not fit.
fn scroll(
    wheel: Res<AccumulatedMouseScroll>,
    mut realms: ResMut<Realms>,
    mut lists: Query<(&mut ScrollPosition, &ComputedNode), With<List>>,
) {
    if !realms.open || wheel.delta.y == 0.0 {
        return;
    }
    for (mut at, node) in &mut lists {
        let lines = match wheel.unit {
            MouseScrollUnit::Line => wheel.delta.y * 38.0,
            MouseScrollUnit::Pixel => wheel.delta.y,
        };
        let most = (node.content_size().y - node.size().y).max(0.0) * node.inverse_scale_factor();
        at.y = (at.y - lines).clamp(0.0, most);
        realms.scrolled = at.y;
    }
}

fn button(does: Does, words: String, color: Color, on: bool, tip: Tip) -> impl Bundle {
    let rest = if on { ui::ON } else { ui::QUIET };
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
        ui::Lights(rest, ui::LIT),
        BackgroundColor(rest),
        BorderColor::all(color.with_alpha(0.3)),
        tip,
        children![(Pickable::IGNORE, ui::label(words, 12.5, 600, color))],
    )
}

fn row() -> Node {
    Node {
        align_items: AlignItems::Center,
        column_gap: Val::Px(6.0),
        row_gap: Val::Px(6.0),
        flex_wrap: FlexWrap::Wrap,
        flex_shrink: 0.0,
        ..default()
    }
}

fn card() -> impl Bundle {
    (
        Node {
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(6.0),
            padding: UiRect::axes(Val::Px(12.0), Val::Px(8.0)),
            border_radius: ui::corners(12.0),
            flex_shrink: 0.0,
            ..default()
        },
        BackgroundColor(ui::WELL),
    )
}

fn heading(card: &mut ChildSpawnerCommands, words: &str) {
    card.spawn(ui::label(words, 13.0, 700, ACCENT));
}

fn said(card: &mut ChildSpawnerCommands, words: impl Into<String>) {
    card.spawn(ui::label(words, 12.5, 500, SOFT));
}

fn body_name(nav: &Nav, body: u32) -> String {
    (nav.beacon(body)).map_or(String::new(), |b| b.name(french()).to_string())
}

fn system_name(nav: &Nav, system: u32) -> String {
    let star = nav.star_beacon(system as usize);
    star.map_or(String::new(), |star| body_name(nav, star))
}

fn system_of(nav: &Nav, body: u32) -> u32 {
    nav.system_of(Frame::Beacon(body)) as u32
}

/// What an act would do, in a line.
fn act_says(act: &Act, nav: &Nav) -> String {
    let fr = french();
    let with = |en: &str, fr_: &str, what: &str| format!("{} {what}", if fr { fr_ } else { en });
    match act {
        Act::Call(name) => with("Be called", "S'appeler", name),
        Act::Govern { regime, rule } => {
            let words = format!("{} · {}", regime.name(fr), rule.name(fr));
            with("Regime:", "Régime :", &words)
        }
        Act::Charter(words) => with("Motto:", "Devise :", words),
        Act::Law { of, rights } => {
            let place = match of {
                None => t("the whole realm", "tout le royaume").to_string(),
                Some(Scope::Body(body)) => body_name(nav, *body),
                Some(Scope::System(system)) => {
                    format!("{} {}", t("system", "système"), system_name(nav, *system))
                }
            };
            let rights = rights.map_or(t("same as the rest", "comme le reste").into(), |r| {
                let each = WHAT.map(|w| format!("{} : {}", w.name(fr), r.of(w).name(fr)));
                each.join(", ")
            });
            format!("{} {place} ({rights})", t("Rights on", "Droits sur"))
        }
        Act::Invite(name) => with("Ask in", "Inviter", name),
        Act::Dismiss(name) => with("Send away", "Renvoyer", name),
        Act::Seat { name, sits: true } => with("Into the council:", "Au conseil :", name),
        Act::Seat { name, .. } => with("Out of the council:", "Hors du conseil :", name),
        Act::Head(name) => with("At the head:", "À la tête :", name),
        Act::Leave(body) => with("Give up", "Abandonner", &body_name(nav, *body)),
    }
}

struct Making<'a> {
    realms: &'a Realms,
    nav: &'a Nav,
    me: &'a str,
    width: Val,
}

impl Making<'_> {
    /// A button of what takes two presses.
    fn twice(&self, line: &mut ChildSpawnerCommands, does: Does, words: &str, tip: Tip) {
        let sure = self.realms.draft.sure.as_ref() == Some(&does);
        let words = if sure { t("Sure?", "Sûr ?") } else { words };
        line.spawn(button(does, words.into(), WARM, sure, tip));
    }

    /// The regimes and the ways of deciding, to choose from.
    fn regimes(&self, card: &mut ChildSpawnerCommands) {
        let (fr, draft) = (french(), &self.realms.draft);
        heading(card, t("Regime", "Régime"));
        card.spawn(row()).with_children(|line| {
            for (i, regime) in REGIMES.iter().enumerate() {
                let tip = Tip::new(regime.name(fr), regime.rule().says(fr));
                let on = draft.regime == i;
                line.spawn(button(
                    Does::Regime(i),
                    regime.name(fr).into(),
                    BRIGHT,
                    on,
                    tip,
                ));
            }
            line.spawn(button(
                Does::Regime(REGIMES.len()),
                t("In your own words", "Avec vos mots").into(),
                GO,
                draft.regime >= REGIMES.len(),
                Tip::new(
                    t("Your own regime", "Votre régime"),
                    t(
                        "Name it as you like, and choose how it decides.",
                        "Nommez-le comme vous voulez, et choisissez comment il décide.",
                    ),
                ),
            ));
        });
        if draft.regime >= REGIMES.len() {
            let hint = t("What you call it", "Comment vous l'appelez");
            card.spawn((Writes::Regime, field(hint, self.width)));
        }
        heading(card, t("How it decides", "Comment on décide"));
        card.spawn(row()).with_children(|line| {
            for rule in RULES {
                let tip = Tip::new(rule.name(fr), rule.says(fr));
                let on = draft.rule == rule;
                line.spawn(button(
                    Does::Rule(rule),
                    rule.name(fr).into(),
                    BRIGHT,
                    on,
                    tip,
                ));
            }
        });
        said(card, draft.rule.says(fr));
    }

    /// Without a realm: the ones that ask for you, and how to found one.
    fn without(&self, list: &mut ChildSpawnerCommands) {
        let fr = french();
        let asked = (self.realms.all.values())
            .filter(|r| !r.is_fallen() && r.invited.iter().any(|n| n == self.me));
        for realm in asked {
            list.spawn(card()).with_children(|card| {
                card.spawn(row()).with_children(|line| {
                    line.spawn(ui::label(realm.name.clone(), 15.0, 700, BRIGHT));
                    said(
                        line,
                        format!(
                            "{} · {} {}",
                            realm.regime.name(fr),
                            realm.people.len(),
                            t("in it", "membres")
                        ),
                    );
                    line.spawn(button(
                        Does::Join(realm.id),
                        t("Join", "Rejoindre").into(),
                        GO,
                        false,
                        Tip::new(
                            t("Join this realm", "Rejoindre ce royaume"),
                            realm.rule.says(fr),
                        ),
                    ));
                });
            });
        }
        list.spawn(card()).with_children(|card| {
            heading(card, t("Found a realm", "Fonder un royaume"));
            let Some(body) = self.realms.here else {
                said(
                    card,
                    t(
                        "Go to a planet, a moon or a star that nobody holds, stand on it or stop \
                         beside it, and come back here.",
                        "Allez sur une planète, une lune ou une étoile que personne ne tient, \
                         posez-vous ou arrêtez-vous à côté, puis revenez ici.",
                    ),
                );
                return;
            };
            if let Some(why) = self.refused(body) {
                said(card, format!("{} : {why}", body_name(self.nav, body)));
                return;
            }
            let hint = t("Its name", "Son nom");
            card.spawn((Writes::Name, field(hint, self.width)));
            self.regimes(card);
            card.spawn(row()).with_children(|line| {
                line.spawn(button(
                    Does::Found,
                    format!(
                        "{} {}",
                        t("Found it on", "Fonder sur"),
                        body_name(self.nav, body)
                    ),
                    GO,
                    true,
                    Tip::new(
                        t("Found the realm", "Fonder le royaume"),
                        t(
                            "This world is yours, and nobody else founds a realm in its system. \
                             All of it can be changed later.",
                            "Cet astre est à vous, et personne d'autre ne fonde de royaume dans \
                             son système. Tout peut être changé plus tard.",
                        ),
                    ),
                ));
            });
        });
    }

    /// Why the body one is at is not to be taken, as far as one knows here.
    fn refused(&self, body: u32) -> Option<String> {
        let system = system_of(self.nav, body);
        if realm::is_kept(system as usize) {
            return Some(Refusal::Kept.says(french()));
        }
        let near = (self.realms.all.values()).find(|r| {
            let there = |l: &realm::Land| system_of(self.nav, l.body) == system;
            !r.is_fallen() && !r.has(self.me) && r.lands.iter().any(there)
        })?;
        Some(Refusal::Held(near.name.clone()).says(french()))
    }

    fn motion(&self, list: &mut ChildSpawnerCommands, realm: &Realm, motion: &Motion) {
        list.spawn(card()).with_children(|card| {
            card.spawn(ui::label(
                act_says(&motion.act, self.nav),
                13.5,
                600,
                BRIGHT,
            ));
            card.spawn(row()).with_children(|line| {
                let [yes, no, all] = realm.tally(motion);
                let by = t("asked by", "demandé par");
                said(
                    line,
                    format!(
                        "{by} {} · {yes} {}, {no} {}, {} {all}",
                        motion.by,
                        t("for", "pour"),
                        t("against", "contre"),
                        t("out of", "sur"),
                    ),
                );
                if !realm.decides(self.me, &motion.act) {
                    return;
                }
                let has = |names: &[String]| names.iter().any(|n| n == self.me);
                let tip = || {
                    Tip::new(
                        t("Your vote", "Votre voix"),
                        t(
                            "It can be changed until the vote is over, three days at most.",
                            "Elle peut changer jusqu'à la fin du vote, trois jours au plus.",
                        ),
                    )
                };
                let words = t("For", "Pour").into();
                let does = Does::Vote(motion.id, true);
                line.spawn(button(does, words, GO, has(&motion.yes), tip()));
                let words = t("Against", "Contre").into();
                let does = Does::Vote(motion.id, false);
                line.spawn(button(does, words, WARM, has(&motion.no), tip()));
            });
        });
    }

    fn realm(&self, list: &mut ChildSpawnerCommands, realm: &Realm) {
        let fr = french();
        if !realm.motions.is_empty() {
            heading(list, t("To be decided", "À décider"));
        }
        for motion in &realm.motions {
            self.motion(list, realm, motion);
        }
        list.spawn(card()).with_children(|card| {
            let words = format!("{} · {}", realm.regime.name(fr), realm.rule.name(fr));
            card.spawn(ui::label(words, 14.0, 700, BRIGHT));
            if !realm.charter.is_empty() {
                said(card, realm.charter.clone());
            }
            said(
                card,
                format!("{} {}", t("At the head:", "À la tête :"), realm.head),
            );
        });
        if !realm.decides(self.me, &Act::Charter(String::new())) {
            self.quit(list);
            return;
        }
        list.spawn(card()).with_children(|card| {
            for (writes, does, hint, words) in [
                (
                    Writes::Name,
                    Does::Call,
                    t("Another name", "Un autre nom"),
                    t("Rename", "Renommer"),
                ),
                (
                    Writes::Charter,
                    Does::Charter,
                    t("A motto", "Une devise"),
                    t("Adopt", "Adopter"),
                ),
            ] {
                card.spawn(row()).with_children(|line| {
                    line.spawn((writes, field(hint, Val::Px(260.0))));
                    line.spawn(button(does, words.into(), GO, false, Tip::new(words, hint)));
                });
            }
        });
        list.spawn(card()).with_children(|card| {
            self.regimes(card);
            card.spawn(row()).with_children(|line| {
                line.spawn(button(
                    Does::Govern,
                    t("Change the regime", "Changer de régime").into(),
                    GO,
                    false,
                    Tip::new(
                        t("Change the regime", "Changer de régime"),
                        t(
                            "Decided the way the realm decides now.",
                            "Se décide comme le royaume décide aujourd'hui.",
                        ),
                    ),
                ));
            });
        });
        self.quit(list);
    }

    fn quit(&self, list: &mut ChildSpawnerCommands) {
        list.spawn(row()).with_children(|line| {
            let tip = Tip::new(
                t("Leave the realm", "Quitter le royaume"),
                t(
                    "It goes on without you; with its last member it is no more. Your bases stay \
                     yours.",
                    "Il continue sans vous ; avec son dernier membre, il disparaît. Vos bases \
                     restent à vous.",
                ),
            );
            let words = t("Leave the realm", "Quitter le royaume");
            self.twice(line, Does::Quit, words, tip);
        });
    }

    /// The rights of the realm or of a part of it, each to be pressed for the next.
    fn rights(&self, card: &mut ChildSpawnerCommands, realm: &Realm, of: Option<Scope>) {
        let fr = french();
        let own = own_rights(realm, of);
        let drafted = (self.realms.draft.law)
            .filter(|(d, _)| *d == of)
            .map(|(_, r)| r);
        let rights = drafted.unwrap_or_else(|| rights_now(realm, of, self.nav));
        let act = Act::Law { of, rights: None };
        let decides = realm.decides(self.me, &act);
        card.spawn(row()).with_children(|line| {
            for what in WHAT {
                let words = format!("{} : {}", what.name(fr), rights.of(what).name(fr));
                let ink = if drafted.is_some() { GO } else { BRIGHT };
                if !decides {
                    line.spawn(ui::label(words, 12.5, 600, SOFT));
                    continue;
                }
                let tip = Tip::new(
                    what.name(fr),
                    t(
                        "Whom it is open to: nobody, the head, the council, the realm, anyone. \
                         Press for the next, then apply.",
                        "À qui c'est ouvert : personne, la tête, le conseil, le royaume, tout le \
                         monde. Appuyez pour le suivant, puis appliquez.",
                    ),
                );
                line.spawn(button(Does::Right(of, what), words, ink, false, tip));
            }
            if drafted.is_some() {
                let words = t("Apply", "Appliquer");
                let tip = Tip::new(
                    words,
                    t(
                        "Decided the way your realm decides.",
                        "Se décide comme votre royaume décide.",
                    ),
                );
                line.spawn(button(Does::Law, words.into(), GO, true, tip));
            }
            match of {
                Some(scope) if own.is_some() && decides => {
                    let words = t("Same as the rest", "Comme le reste");
                    let tip = Tip::new(
                        words,
                        t("No more rights of its own.", "Plus de droits à part."),
                    );
                    line.spawn(button(Does::Same(scope), words.into(), SOFT, false, tip));
                }
                Some(_) if own.is_none() && drafted.is_none() => {
                    said(line, t("(as the rest)", "(comme le reste)"));
                }
                _ => {}
            }
        });
    }

    fn lands(&self, list: &mut ChildSpawnerCommands, realm: &Realm) {
        list.spawn(card()).with_children(|card| {
            let (held, most) = (realm.lands.len(), realm.most());
            let words = t("worlds held", "astres tenus");
            card.spawn(ui::label(
                format!("{held} / {most} {words}"),
                14.0,
                700,
                BRIGHT,
            ));
            let here = self.realms.here.filter(|b| !realm.holds(*b));
            let Some(body) = here else {
                said(
                    card,
                    t(
                        "To take another, stand on it or stop beside it.",
                        "Pour en prendre un autre, posez-vous dessus ou arrêtez-vous à côté.",
                    ),
                );
                return;
            };
            let name = body_name(self.nav, body);
            if let Some(why) = self.refused(body) {
                said(card, format!("{name} : {why}"));
                return;
            }
            card.spawn(row()).with_children(|line| {
                line.spawn(button(
                    Does::Take,
                    format!("{} {name}", t("Take", "Prendre")),
                    GO,
                    true,
                    Tip::new(
                        t("One world more", "Un astre de plus"),
                        t(
                            "For the realm, with its rights.",
                            "Pour le royaume, avec ses droits.",
                        ),
                    ),
                ));
            });
        });
        list.spawn(card()).with_children(|card| {
            heading(
                card,
                t("Rights in the whole realm", "Droits dans tout le royaume"),
            );
            self.rights(card, realm, None);
        });
        let mut systems: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
        for land in &realm.lands {
            let system = system_of(self.nav, land.body);
            systems.entry(system).or_default().push(land.body);
        }
        for (system, bodies) in systems {
            list.spawn(card()).with_children(|card| {
                let of = t("System", "Système");
                heading(card, &format!("{of} {}", system_name(self.nav, system)));
                self.rights(card, realm, Some(Scope::System(system)));
                for body in bodies {
                    card.spawn(row()).with_children(|line| {
                        line.spawn(ui::label(body_name(self.nav, body), 13.5, 700, BRIGHT));
                        if realm.decides(self.me, &Act::Leave(body)) {
                            let words = t("Give up", "Abandonner");
                            let tip = Tip::new(
                                words,
                                t(
                                    "Anyone may take it then.",
                                    "N'importe qui pourra alors le prendre.",
                                ),
                            );
                            self.twice(line, Does::Leave(body), words, tip);
                        }
                    });
                    self.rights(card, realm, Some(Scope::Body(body)));
                }
            });
        }
    }

    fn people(&self, list: &mut ChildSpawnerCommands, realm: &Realm) {
        if realm.decides(self.me, &Act::Invite(String::new())) {
            list.spawn(card()).with_children(|card| {
                heading(card, t("Ask someone in", "Inviter quelqu'un"));
                card.spawn(row()).with_children(|line| {
                    let hint = t("Their exact name", "Son nom exact");
                    line.spawn((Writes::Guest, field(hint, Val::Px(260.0))));
                    let words = t("Invite", "Inviter");
                    let tip = Tip::new(
                        words,
                        t(
                            "They join when they wish. Each one lets the realm hold more worlds.",
                            "La personne rejoint quand elle veut. Chacune permet au royaume de \
                             tenir plus d'astres.",
                        ),
                    );
                    line.spawn(button(Does::Invite, words.into(), GO, false, tip));
                });
            });
        }
        for name in &realm.people {
            let (head, sits) = (realm.head == *name, realm.sits(name));
            list.spawn(card()).with_children(|card| {
                card.spawn(row()).with_children(|line| {
                    line.spawn(ui::label(name.clone(), 14.0, 700, BRIGHT));
                    if head {
                        line.spawn(ui::label(t("At the head", "À la tête"), 12.5, 600, GO));
                    } else if sits {
                        line.spawn(ui::label(t("Council", "Conseil"), 12.5, 600, ACCENT));
                    }
                    if head {
                        return;
                    }
                    let seat = Act::Seat {
                        name: name.clone(),
                        sits: !sits,
                    };
                    if realm.decides(self.me, &seat) {
                        let words = if sits {
                            t("Out of the council", "Retirer du conseil")
                        } else {
                            t("Into the council", "Mettre au conseil")
                        };
                        let tip = Tip::new(
                            words,
                            t(
                                "The council decides or not, as the regime has it, and rights may \
                                 be kept for it.",
                                "Le conseil décide ou non, selon le régime, et des droits peuvent \
                                 lui être réservés.",
                            ),
                        );
                        let does = Does::Seat(name.clone(), !sits);
                        line.spawn(button(does, words.into(), BRIGHT, false, tip));
                    }
                    if realm.decides(self.me, &Act::Head(name.clone())) {
                        let words = t("Put at the head", "Mettre à la tête");
                        let tip = Tip::new(
                            words,
                            t(
                                "Who is there now goes to the council.",
                                "Qui y est maintenant passe au conseil.",
                            ),
                        );
                        self.twice(line, Does::Head(name.clone()), words, tip);
                    }
                    if name != self.me && realm.decides(self.me, &Act::Dismiss(name.clone())) {
                        let words = t("Send away", "Renvoyer");
                        let tip = Tip::new(
                            words,
                            t(
                                "Out of the realm; their bases stay theirs.",
                                "Hors du royaume ; ses bases restent à cette personne.",
                            ),
                        );
                        self.twice(line, Does::Dismiss(name.clone()), words, tip);
                    }
                });
            });
        }
        for name in &realm.invited {
            list.spawn(row()).with_children(|line| {
                said(
                    line,
                    format!("{name} · {}", t("asked in", "invitation envoyée")),
                );
                if realm.decides(self.me, &Act::Dismiss(name.clone())) {
                    let words = t("Take back", "Annuler");
                    let tip = Tip::new(
                        words,
                        t("The invitation is off.", "L'invitation ne tient plus."),
                    );
                    self.twice(line, Does::Dismiss(name.clone()), words, tip);
                }
            });
        }
    }
}

fn build(
    mut commands: Commands,
    session: Res<Session>,
    cosmos: Res<Cosmos>,
    typing: Res<Typing>,
    mut realms: ResMut<Realms>,
    fields: Query<(), With<Writes>>,
    roots: Query<Entity, With<Root>>,
) {
    if !realms.open {
        if realms.built.take().is_some() {
            realms.draft.sure = None;
            realms.draft.law = None;
            for root in &roots {
                commands.entity(root).despawn();
            }
        }
        return;
    }
    let mine = realms.of(&session.name).cloned();
    if realms.built.is_none() {
        // (As it is ruled now, to begin with.)
        if let Some(mine) = &mine {
            let at = REGIMES.iter().position(|r| *r == mine.regime);
            realms.draft.regime = at.unwrap_or(REGIMES.len());
            realms.draft.rule = mine.rule;
            if let Regime::Own(words) = &mine.regime {
                realms.words.insert(Writes::Regime, words.clone());
            }
        }
    }
    let wanted: Wanted = (
        realms.changes,
        realms.here,
        realms.page,
        realms.draft.clone(),
    );
    // (Not under the hands of someone writing.)
    let writes = typing.0.is_some_and(|field| fields.contains(field));
    if realms.built.as_ref() == Some(&wanted) || realms.built.is_some() && writes {
        return;
    }
    for root in &roots {
        commands.entity(root).despawn();
    }
    let small = crate::touch::on();
    let making = Making {
        realms: &realms,
        nav: &cosmos.nav,
        me: &session.name,
        width: Val::Px(320.0),
    };
    let title = match &mine {
        Some(mine) => mine.name.as_str(),
        None => t("Realms", "Royaumes"),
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
                ui::paper(ACCENT),
                Node {
                    width: Val::Px(720.0),
                    max_width: Val::Percent(96.0),
                    max_height: Val::Percent(if small { 97.0 } else { 86.0 }),
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(if small { 6.0 } else { 10.0 }),
                    ..ui::panel(UiRect::all(Val::Px(if small { 10.0 } else { 16.0 })))
                },
            ))
            .with_children(|panel| {
                panel.spawn(row()).with_children(|line| {
                    line.spawn(ui::label(title, 20.0, 700, BRIGHT));
                    if mine.is_some() {
                        for (page, words, says) in [
                            (
                                Page::Realm,
                                t("Realm", "Royaume"),
                                t(
                                    "What waits for a vote, the name, the regime.",
                                    "Ce qui attend un vote, le nom, le régime.",
                                ),
                            ),
                            (
                                Page::Lands,
                                t("Worlds and rights", "Astres et droits"),
                                t(
                                    "What you hold, and who may change it.",
                                    "Ce que vous tenez, et qui peut le modifier.",
                                ),
                            ),
                            (
                                Page::People,
                                t("Members", "Membres"),
                                t("Who is in it, whom to ask in.", "Qui en est, qui inviter."),
                            ),
                        ] {
                            let on = realms.page == page;
                            let tip = Tip::new(words, says);
                            line.spawn(button(Does::Page(page), words.into(), BRIGHT, on, tip));
                        }
                    }
                    line.spawn(Node {
                        margin: UiRect::left(Val::Auto),
                        ..default()
                    })
                    .with_child(button(
                        Does::Shut,
                        "×".into(),
                        BRIGHT,
                        false,
                        Tip::new(t("Close", "Fermer"), "").key(t("Esc", "Échap")),
                    ));
                });
                panel
                    .spawn((
                        List,
                        Node {
                            flex_direction: FlexDirection::Column,
                            row_gap: Val::Px(6.0),
                            min_height: Val::Px(0.0),
                            overflow: Overflow::scroll_y(),
                            ..default()
                        },
                        ScrollPosition(Vec2::new(0.0, realms.scrolled)),
                    ))
                    .with_children(|list| match (&mine, realms.page) {
                        (None, _) => making.without(list),
                        (Some(mine), Page::Realm) => making.realm(list, mine),
                        (Some(mine), Page::Lands) => making.lands(list, mine),
                        (Some(mine), Page::People) => making.people(list, mine),
                    });
            });
        });
    realms.built = Some(wanted);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_is_told_of_what_concerns_them_only() {
        let kind = (Regime::Democracy, Rule::Vote);
        let mut ys = Realm::new(1, "Ys".into(), kind, "Ada", 0.0);
        let before = ys.clone();
        assert!(notice(None, &ys, "Lin").is_none());
        assert!(notice(None, &ys, "Ada").is_some_and(|n| n.2 == GO));
        ys.invited.push("Lin".into());
        assert!(notice(Some(&before), &ys, "Lin").is_some());
        assert!(notice(Some(&ys), &ys, "Lin").is_none(), "said once");
        ys.join("Lin");
        let before = ys.clone();
        ys.propose("Ada", Act::Call("Is".into()), 0.0).unwrap();
        assert!(notice(Some(&before), &ys, "Lin").is_some());
        assert!(notice(Some(&before), &ys, "Ada").is_none(), "their own");
        let before = ys.clone();
        ys.leave("Lin");
        assert!(notice(Some(&before), &ys, "Lin").is_some_and(|n| n.2 == WARM));
    }
}
