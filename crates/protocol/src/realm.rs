//! Realms: what players found, alone or together, on the worlds they reach. Nobody has to: one plays
//! as well without. A realm holds bodies (planets, moons, stars), is ruled the way its people chose,
//! from a list or in their own words, and says who may do what on its ground.
//!
//! - A body is taken by hand, by going there: on its ground, or stopped beside it. One system, one
//!   realm: whoever holds something in a system keeps the others light years away. A realm holds so
//!   many bodies by hand ([`BY_HAND`] for each of its people); beyond, drones are to do it.
//! - What a regime is called and how it decides ([`Rule`]) are two things: a kingdom may vote. Every
//!   decision is an [`Act`]; it is a [`Motion`] until those who decide have said enough.
//! - Rights ([`Rights`]) are the realm's, but for the systems and the bodies that have their own.
//!   Whoever built a base may always change it, whoever holds the ground.
//! - None of its people come for [`RUIN`], a realm falls: anyone may do anything there, and take its
//!   bodies. Should one of them come back, what nobody took is theirs again.
//!
//! The systems of the three powers, and of those who are not of the Earth, are not to be taken.

use serde::{Deserialize, Serialize};

use crate::nav::{Anchor, Frame, Nav};
use crate::sights::SIGHTS;

/// Bodies a realm may hold for each of its people, taken by hand.
pub const BY_HAND: usize = 24;
/// How long none of its people come before a realm falls, seconds of a server at work.
pub const RUIN: f64 = 60.0 * 86_400.0;
/// How long a motion waits for votes, seconds.
pub const VOTING: f64 = 3.0 * 86_400.0;
/// Motions a realm may have open, people invited, laws of their own.
pub const MOST_MOTIONS: usize = 20;
pub const MOST_INVITED: usize = 50;
pub const MOST_LAWS: usize = 200;
/// The lengths of a name, of a regime in one's own words, of a charter, in letters.
pub const NAME: (usize, usize) = (2, 40);
pub const CHARTER: usize = 160;

pub type Id = u64;

// ---- Regimes ----

/// How decisions are taken.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Rule {
    /// The head alone.
    #[default]
    One,
    /// More than half of the council, the head in it.
    Council,
    /// The council, but everyone votes on who is in it, who heads it, and the regime.
    Elected,
    /// More than half of everyone.
    Vote,
    /// Anyone, at once.
    Each,
}

pub const RULES: [Rule; 5] = [
    Rule::One,
    Rule::Council,
    Rule::Elected,
    Rule::Vote,
    Rule::Each,
];

impl Rule {
    pub fn name(self, french: bool) -> &'static str {
        let (en, fr) = match self {
            Rule::One => ("One decides", "Un seul décide"),
            Rule::Council => ("The council decides", "Le conseil décide"),
            Rule::Elected => ("An elected council", "Un conseil élu"),
            Rule::Vote => ("Everyone votes", "Tout le monde vote"),
            Rule::Each => ("Each decides", "Chacun décide"),
        };
        if french { fr } else { en }
    }

    pub fn says(self, french: bool) -> &'static str {
        let (en, fr) = match self {
            Rule::One => (
                "The head decides everything, at once.",
                "La tête du royaume décide de tout, sur-le-champ.",
            ),
            Rule::Council => (
                "A decision takes more than half of the council.",
                "Une décision demande plus de la moitié du conseil.",
            ),
            Rule::Elected => (
                "The council decides; everyone votes on who sits in it, who heads it, and the regime.",
                "Le conseil décide ; tout le monde vote pour y nommer, pour choisir la tête et le \
                 régime.",
            ),
            Rule::Vote => (
                "A decision takes more than half of everyone; after three days, of those who voted.",
                "Une décision demande plus de la moitié de tous ; après trois jours, de ceux qui \
                 ont voté.",
            ),
            Rule::Each => (
                "Anyone decides anything, at once. Choose your friends well.",
                "Chacun décide de tout, sur-le-champ. Choisissez bien vos amis.",
            ),
        };
        if french { fr } else { en }
    }
}

/// What a realm calls the way it is ruled.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default)]
pub enum Regime {
    #[default]
    Autocracy,
    Kingdom,
    Order,
    Council,
    Company,
    Faith,
    Republic,
    Democracy,
    Commune,
    /// None of these: in their own words.
    Own(String),
}

/// Those of the list.
pub const REGIMES: [Regime; 9] = [
    Regime::Autocracy,
    Regime::Kingdom,
    Regime::Order,
    Regime::Council,
    Regime::Company,
    Regime::Faith,
    Regime::Republic,
    Regime::Democracy,
    Regime::Commune,
];

impl Regime {
    pub fn name(&self, french: bool) -> &str {
        let (en, fr) = match self {
            Regime::Autocracy => ("Autocracy", "Autocratie"),
            Regime::Kingdom => ("Kingdom", "Royauté"),
            Regime::Order => ("Order", "Ordre"),
            Regime::Council => ("Council of the wise", "Conseil des sages"),
            Regime::Company => ("Company", "Compagnie"),
            Regime::Faith => ("Theocracy", "Théocratie"),
            Regime::Republic => ("Republic", "République"),
            Regime::Democracy => ("Democracy", "Démocratie"),
            Regime::Commune => ("Commune", "Commune libre"),
            Regime::Own(words) => return words,
        };
        if french { fr } else { en }
    }

    /// How it usually decides: a realm may choose otherwise.
    pub fn rule(&self) -> Rule {
        match self {
            Regime::Autocracy | Regime::Kingdom | Regime::Order | Regime::Own(_) => Rule::One,
            Regime::Council | Regime::Company | Regime::Faith => Rule::Council,
            Regime::Republic => Rule::Elected,
            Regime::Democracy => Rule::Vote,
            Regime::Commune => Rule::Each,
        }
    }

    fn is_sane(&self) -> bool {
        match self {
            Regime::Own(words) => is_name(words),
            _ => true,
        }
    }
}

// ---- Rights ----

/// Whom something is open to, from nobody to anyone.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Who {
    /// Left as it is: a reserve.
    Nobody,
    Head,
    Council,
    People,
    Anyone,
}

pub const WHO: [Who; 5] = [
    Who::Nobody,
    Who::Head,
    Who::Council,
    Who::People,
    Who::Anyone,
];

impl Who {
    pub fn name(self, french: bool) -> &'static str {
        let (en, fr) = match self {
            Who::Nobody => ("Nobody", "Personne"),
            Who::Head => ("The head", "La tête"),
            Who::Council => ("The council", "Le conseil"),
            Who::People => ("The realm", "Le royaume"),
            Who::Anyone => ("Anyone", "Tout le monde"),
        };
        if french { fr } else { en }
    }

    /// The next one, round.
    pub fn next(self) -> Who {
        let at = WHO.iter().position(|w| *w == self).unwrap_or(0);
        WHO[(at + 1) % WHO.len()]
    }
}

/// What one may want to do on a realm's ground.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub enum What {
    /// Start a base, change the voxels of others' and their links.
    Build,
    /// Dig, take ore out of the caves.
    Dig,
    /// Turn the switches of others' machines.
    Work,
}

pub const WHAT: [What; 3] = [What::Build, What::Dig, What::Work];

impl What {
    pub fn name(self, french: bool) -> &'static str {
        let (en, fr) = match self {
            What::Build => ("Build", "Construire"),
            What::Dig => ("Dig", "Creuser"),
            What::Work => ("Use the machines", "Utiliser les machines"),
        };
        if french { fr } else { en }
    }
}

/// Who may do each thing.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rights {
    pub build: Who,
    pub dig: Who,
    pub work: Who,
}

impl Default for Rights {
    /// Its people change it, visitors may use what there is.
    fn default() -> Self {
        Rights {
            build: Who::People,
            dig: Who::People,
            work: Who::Anyone,
        }
    }
}

impl Rights {
    pub fn of(&self, what: What) -> Who {
        match what {
            What::Build => self.build,
            What::Dig => self.dig,
            What::Work => self.work,
        }
    }

    pub fn set(&mut self, what: What, who: Who) {
        match what {
            What::Build => self.build = who,
            What::Dig => self.dig = who,
            What::Work => self.work = who,
        }
    }
}

/// Where rights of their own hold: a body before its system, a system before the realm.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    /// By its beacon.
    Body(#[serde(with = "crate::universe::wire::beacon")] u32),
    System(#[serde(with = "crate::universe::wire::system")] u32),
}

// ---- Decisions ----

/// Something a realm decides.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub enum Act {
    Call(String),
    Govern {
        regime: Regime,
        rule: Rule,
    },
    Charter(String),
    /// The rights of the realm, or of a part of it (none: the same as the rest again).
    Law {
        of: Option<Scope>,
        rights: Option<Rights>,
    },
    Invite(String),
    Dismiss(String),
    /// Into the council, or out of it.
    Seat {
        name: String,
        sits: bool,
    },
    Head(String),
    /// A body given up.
    Leave(#[serde(with = "crate::universe::wire::beacon")] u32),
}

/// An act waiting for those who decide.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Motion {
    pub id: u32,
    pub by: String,
    pub act: Act,
    /// When it is counted whoever has voted, by the universe's clock.
    pub until: f64,
    pub yes: Vec<String>,
    pub no: Vec<String>,
}

/// What a player asks about realms.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub enum Ask {
    /// A new realm, on the body one is at.
    Found {
        name: String,
        regime: Regime,
        rule: Rule,
        #[serde(with = "crate::universe::wire::beacon")]
        body: u32,
    },
    /// One body more, the one one is at.
    Take(#[serde(with = "crate::universe::wire::beacon")] u32),
    Act(Act),
    Vote {
        motion: u32,
        yes: bool,
    },
    /// An invitation taken.
    Join(Id),
    Quit,
}

/// Why something was not done.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// Realms are turned off here.
    Off,
    BadName,
    NameTaken,
    /// One has a realm already, or none.
    HasRealm,
    NoRealm,
    /// One is not there.
    NotThere,
    /// Nothing to hold there: a belt, a station.
    NoGround,
    /// A power's, or the home of those who are not of the Earth.
    Kept,
    /// Already held, or in the system of that realm.
    Held(String),
    /// Someone else has a base there.
    Lived(String),
    /// As many as one holds by hand.
    TooMany,
    /// Not theirs to decide.
    NotYours,
    /// Nobody by that name, or they cannot be asked.
    Nobody,
    /// It makes no sense, or changes nothing.
    Vain,
    /// Its rights say no: whose.
    Forbidden {
        realm: String,
        what: What,
    },
}

impl Refusal {
    pub fn says(&self, french: bool) -> String {
        let (en, fr) = match self {
            Refusal::Off => (
                "There are no realms in this galaxy.",
                "Il n'y a pas de royaumes dans cette galaxie.",
            ),
            Refusal::BadName => (
                "A name takes 2 to 40 letters.",
                "Un nom fait de 2 à 40 lettres.",
            ),
            Refusal::NameTaken => (
                "Another realm has that name.",
                "Un autre royaume porte ce nom.",
            ),
            Refusal::HasRealm => (
                "One realm at a time: leave the other first.",
                "Un seul royaume à la fois : quittez d'abord l'autre.",
            ),
            Refusal::NoRealm => ("You have no realm.", "Vous n'avez pas de royaume."),
            Refusal::NotThere => (
                "Go there first: on its ground, or stopped beside it.",
                "Allez-y d'abord : sur son sol, ou à l'arrêt à côté.",
            ),
            Refusal::NoGround => (
                "Only planets, moons and stars can be held.",
                "On ne tient que des planètes, des lunes et des étoiles.",
            ),
            Refusal::Kept => (
                "This system already has its people: go farther.",
                "Ce système a déjà son peuple : allez plus loin.",
            ),
            Refusal::Held(realm) => {
                return if french {
                    format!("Ce système est à « {realm} » : allez plus loin.")
                } else {
                    format!("This system is held by “{realm}”: go farther.")
                };
            }
            Refusal::Lived(name) => {
                return if french {
                    format!("{name} a une base ici : fondez avec, ou ailleurs.")
                } else {
                    format!("{name} has a base here: found it together, or elsewhere.")
                };
            }
            Refusal::TooMany => (
                "That is as many as your people can hold by hand.",
                "Vous n'êtes pas assez pour en tenir plus à la main.",
            ),
            Refusal::NotYours => (
                "That is not yours to decide.",
                "Ce n'est pas à vous d'en décider.",
            ),
            Refusal::Nobody => (
                "Nobody by that name can be asked.",
                "Personne de ce nom ne peut être invité.",
            ),
            Refusal::Vain => ("That changes nothing.", "Cela ne change rien."),
            Refusal::Forbidden { realm, what } => {
                let what = what.name(french).to_lowercase();
                return if french {
                    format!("« {realm} » : vous n'avez pas le droit d'y {what}.")
                } else {
                    format!("“{realm}”: you may not {what} here.")
                };
            }
        };
        if french { fr } else { en }.to_string()
    }
}

// ---- Where ----

/// The body a frame is at, by its beacon, if it is one a realm may hold.
pub fn body_at(nav: &Nav, frame: Frame) -> Option<u32> {
    let id = match frame {
        Frame::Ground { body, .. } => body,
        Frame::Beacon(id) => id,
        Frame::Station | Frame::Open { .. } => return None,
    };
    matches!(
        nav.beacon(id)?.anchor,
        Anchor::Star | Anchor::Companion(_) | Anchor::Planet(_) | Anchor::Moon(_)
    )
    .then_some(id)
}

/// Whether a system has its people already: one of the powers, or those who are not of the Earth.
pub fn is_kept(system: usize) -> bool {
    static CONTACTS: std::sync::OnceLock<Vec<usize>> = std::sync::OnceLock::new();
    let contacts = CONTACTS.get_or_init(|| {
        (SIGHTS.iter())
            .filter(|s| s.id.starts_with("contact-"))
            .map(|s| s.system())
            .collect()
    });
    crate::powers::power_of(system).is_some() || contacts.contains(&system)
}

// ---- Realms ----

/// A body held, by its beacon, and since when.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq)]
pub struct Land {
    #[serde(with = "crate::universe::wire::beacon")]
    pub body: u32,
    pub since: f64,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Realm {
    pub id: Id,
    pub name: String,
    pub regime: Regime,
    pub rule: Rule,
    /// What it says of itself.
    #[serde(default)]
    pub charter: String,
    pub head: String,
    /// Those who sit in the council (the head does without being named).
    #[serde(default)]
    pub council: Vec<String>,
    /// Everyone, the head too, the oldest first.
    pub people: Vec<String>,
    #[serde(default)]
    pub invited: Vec<String>,
    pub lands: Vec<Land>,
    #[serde(default)]
    pub rights: Rights,
    /// The rights of its parts that have their own.
    #[serde(default)]
    pub laws: Vec<(Scope, Rights)>,
    #[serde(default)]
    pub motions: Vec<Motion>,
    #[serde(default)]
    pub next_motion: u32,
    pub since: f64,
    /// Since when none of its people came, seconds of a server at work.
    #[serde(default)]
    pub absent: f64,
}

/// A name with no more spaces than it needs.
pub fn tidy(name: &str) -> String {
    name.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn is_name(name: &str) -> bool {
    (NAME.0..=NAME.1).contains(&name.chars().count())
        && !name.chars().any(char::is_control)
        && tidy(name) == name
}

impl Realm {
    pub fn new(id: Id, name: String, (regime, rule): (Regime, Rule), by: &str, now: f64) -> Self {
        Realm {
            id,
            name,
            regime,
            rule,
            charter: String::new(),
            head: by.to_string(),
            council: Vec::new(),
            people: vec![by.to_string()],
            invited: Vec::new(),
            lands: Vec::new(),
            rights: Rights::default(),
            laws: Vec::new(),
            motions: Vec::new(),
            next_motion: 1,
            since: now,
            absent: 0.0,
        }
    }

    /// In ruins: none of its people came for so long that it is anyone's.
    pub fn is_fallen(&self) -> bool {
        self.absent >= RUIN
    }

    pub fn has(&self, name: &str) -> bool {
        self.people.iter().any(|p| p == name)
    }

    pub fn sits(&self, name: &str) -> bool {
        self.head == name || self.council.iter().any(|p| p == name)
    }

    pub fn holds(&self, body: u32) -> bool {
        self.lands.iter().any(|l| l.body == body)
    }

    /// How many bodies its people may hold by hand.
    pub fn most(&self) -> usize {
        BY_HAND * self.people.len()
    }

    /// The rights on one of its bodies.
    pub fn rights_on(&self, body: u32, system: u32) -> Rights {
        let of = |scope: Scope| self.laws.iter().find(|(s, _)| *s == scope).map(|(_, r)| *r);
        of(Scope::Body(body))
            .or_else(|| of(Scope::System(system)))
            .unwrap_or(self.rights)
    }

    pub fn may(&self, name: &str, what: What, body: u32, system: u32) -> bool {
        if self.is_fallen() {
            return true;
        }
        match self.rights_on(body, system).of(what) {
            Who::Nobody => false,
            Who::Head => self.head == name,
            Who::Council => self.sits(name),
            Who::People => self.has(name),
            Who::Anyone => true,
        }
    }

    // ---- Deciding ----

    /// Whether someone is among those who decide of an act.
    pub fn decides(&self, name: &str, act: &Act) -> bool {
        match self.rule {
            Rule::One => self.head == name,
            Rule::Council => self.sits(name),
            Rule::Elected => match act {
                Act::Govern { .. } | Act::Seat { .. } | Act::Head(_) => self.has(name),
                _ => self.sits(name),
            },
            Rule::Vote | Rule::Each => self.has(name),
        }
    }

    /// Whether an act makes sense now, and changes something.
    pub fn is_sound(&self, act: &Act) -> Result<(), Refusal> {
        let sound = match act {
            Act::Call(name) if !is_name(name) => return Err(Refusal::BadName),
            Act::Call(name) => *name != self.name,
            Act::Govern { regime, .. } if !regime.is_sane() => return Err(Refusal::BadName),
            Act::Govern { regime, rule } => *regime != self.regime || *rule != self.rule,
            Act::Charter(words) => {
                words.chars().count() <= CHARTER
                    && !words.chars().any(|c| c.is_control() && c != '\n')
                    && *words != self.charter
            }
            Act::Law { of: None, rights } => rights.is_some_and(|r| r != self.rights),
            Act::Law {
                of: Some(scope),
                rights,
            } => {
                let now = self.laws.iter().find(|(s, _)| s == scope).map(|(_, r)| *r);
                let ours = match scope {
                    Scope::Body(body) => self.holds(*body),
                    // (Its bodies' systems are the server's to know: a law of nowhere does nothing.)
                    Scope::System(_) => true,
                };
                let room = now.is_some() || rights.is_none() || self.laws.len() < MOST_LAWS;
                *rights != now && ours && room
            }
            Act::Invite(name) => {
                !self.has(name) && !self.invited.contains(name) && self.invited.len() < MOST_INVITED
            }
            // (An invitation taken back, too.)
            Act::Dismiss(name) => self.has(name) || self.invited.contains(name),
            Act::Seat { name, sits } => {
                self.has(name) && *name != self.head && self.council.contains(name) != *sits
            }
            Act::Head(name) => self.has(name) && *name != self.head,
            Act::Leave(body) => self.holds(*body),
        };
        if sound { Ok(()) } else { Err(Refusal::Vain) }
    }

    /// Someone wants an act done: whether it is done at once, else it waits for the others.
    pub fn propose(&mut self, by: &str, act: Act, now: f64) -> Result<Option<Act>, Refusal> {
        if !self.has(by) {
            return Err(Refusal::NoRealm);
        }
        if !self.decides(by, &act) {
            return Err(Refusal::NotYours);
        }
        self.is_sound(&act)?;
        if let Some(same) = self.motions.iter().find(|m| m.act == act).map(|m| m.id) {
            return self.vote(by, same, true);
        }
        if self.motions.len() >= MOST_MOTIONS {
            return Err(Refusal::Vain);
        }
        let id = self.next_motion;
        self.next_motion = id.wrapping_add(1);
        self.motions.push(Motion {
            id,
            by: by.to_string(),
            act,
            until: now + VOTING,
            yes: vec![by.to_string()],
            no: Vec::new(),
        });
        Ok(self.count(id, false))
    }

    /// Someone says yes or no (and may say otherwise later): what is done now, if that was enough.
    pub fn vote(&mut self, by: &str, motion: u32, yes: bool) -> Result<Option<Act>, Refusal> {
        let of = (self.motions.iter().find(|m| m.id == motion)).ok_or(Refusal::Vain)?;
        if !self.decides(by, &of.act) {
            return Err(Refusal::NotYours);
        }
        if let Some(of) = self.motions.iter_mut().find(|m| m.id == motion) {
            of.yes.retain(|n| n != by);
            of.no.retain(|n| n != by);
            if yes { &mut of.yes } else { &mut of.no }.push(by.to_string());
        }
        Ok(self.count(motion, false))
    }

    /// For and against a motion, and how many decide.
    pub fn tally(&self, motion: &Motion) -> [usize; 3] {
        let count = |names: &[String]| {
            (names.iter())
                .filter(|n| self.decides(n, &motion.act))
                .count()
        };
        [count(&motion.yes), count(&motion.no), count(&self.people)]
    }

    /// A motion counted: gone once it is decided, and done if it passes. `last`: its time is up.
    fn count(&mut self, id: u32, last: bool) -> Option<Act> {
        let at = self.motions.iter().position(|m| m.id == id)?;
        let [yes, no, all] = self.tally(&self.motions[at]);
        let passes = yes * 2 > all || (self.rule == Rule::Each && yes > 0) || (last && yes > no);
        let fails = no * 2 >= all || last;
        if !passes && !fails {
            return None;
        }
        let motion = self.motions.remove(at);
        // (What it was about may have changed meanwhile.)
        if !passes || self.is_sound(&motion.act).is_err() {
            return None;
        }
        self.enact(&motion.act);
        Some(motion.act)
    }

    /// The motions whose time is up, and those that enough of who is left agree on: whether any
    /// was closed.
    pub fn close(&mut self, now: f64) -> bool {
        let before = self.motions.len();
        let all: Vec<(u32, bool)> = (self.motions.iter())
            .map(|m| (m.id, m.until <= now))
            .collect();
        for (id, last) in all {
            self.count(id, last);
        }
        self.motions.len() != before
    }

    fn enact(&mut self, act: &Act) {
        match act {
            Act::Call(name) => self.name.clone_from(name),
            Act::Govern { regime, rule } => {
                self.regime.clone_from(regime);
                self.rule = *rule;
            }
            Act::Charter(words) => self.charter.clone_from(words),
            Act::Law { of: None, rights } => self.rights = rights.unwrap_or_default(),
            Act::Law {
                of: Some(scope),
                rights,
            } => {
                self.laws.retain(|(s, _)| s != scope);
                self.laws.extend(rights.map(|r| (*scope, r)));
            }
            Act::Invite(name) => self.invited.push(name.clone()),
            Act::Dismiss(name) => {
                self.invited.retain(|n| n != name);
                self.leave(name);
            }
            Act::Seat { name, sits } => {
                self.council.retain(|n| n != name);
                if *sits {
                    self.council.push(name.clone());
                }
            }
            Act::Head(name) => {
                // (Who was the head stays in the council.)
                let old = std::mem::replace(&mut self.head, name.clone());
                self.council.retain(|n| n != name);
                self.council.push(old);
            }
            Act::Leave(body) => self.lose(*body),
        }
    }

    /// A body no longer theirs.
    pub fn lose(&mut self, body: u32) {
        self.lands.retain(|l| l.body != body);
        self.laws.retain(|(s, _)| *s != Scope::Body(body));
    }

    /// An invitation taken: whether there was one.
    pub fn join(&mut self, name: &str) -> bool {
        let asked = self.invited.iter().any(|n| n == name);
        if asked {
            self.invited.retain(|n| n != name);
            self.people.push(name.to_string());
        }
        asked
    }

    /// Someone goes. A head who goes is followed by the oldest of the council, else of all; with
    /// the last one the realm is no more: whether anyone is left.
    pub fn leave(&mut self, name: &str) -> bool {
        self.people.retain(|n| n != name);
        self.council.retain(|n| n != name);
        if self.head == name {
            let next = (self.people.iter())
                .find(|n| self.council.contains(n))
                .or(self.people.first())
                .cloned();
            if let Some(next) = next {
                self.council.retain(|n| *n != next);
                self.head = next;
            }
        }
        !self.people.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn realm(rule: Rule, people: &[&str]) -> Realm {
        let mut realm = Realm::new(1, "Ys".into(), (Regime::Council, rule), people[0], 0.0);
        for name in &people[1..] {
            realm.invited.push(name.to_string());
            assert!(realm.join(name));
        }
        realm
    }

    fn call(name: &str) -> Act {
        Act::Call(name.into())
    }

    #[test]
    fn one_decides_at_once_and_the_others_do_not() {
        let mut ys = realm(Rule::One, &["Ada", "Lin"]);
        assert_eq!(
            ys.propose("Lin", call("Lyonesse"), 0.0),
            Err(Refusal::NotYours)
        );
        assert!(ys.propose("Ada", call("Lyonesse"), 0.0).unwrap().is_some());
        assert_eq!(ys.name, "Lyonesse");
        assert_eq!(ys.propose("Ada", call("Lyonesse"), 0.0), Err(Refusal::Vain));
        assert_eq!(ys.propose("Ada", call(" x"), 0.0), Err(Refusal::BadName));
    }

    #[test]
    fn a_vote_takes_more_than_half_or_three_days() {
        let mut ys = realm(Rule::Vote, &["Ada", "Lin", "Bo", "Cy"]);
        assert_eq!(ys.propose("Bo", call("Is"), 0.0), Ok(None));
        let id = ys.motions[0].id;
        assert_eq!(ys.vote("Lin", id, true), Ok(None), "half is not enough");
        // Said again, it is a vote, not another motion; and one may change one's mind.
        assert_eq!(ys.vote("Lin", id, false), Ok(None));
        assert_eq!(ys.propose("Lin", call("Is"), 0.0), Ok(None));
        assert_eq!(ys.tally(&ys.motions[0]), [2, 0, 4]);
        assert_eq!(ys.vote("Cy", id, true), Ok(Some(call("Is"))));
        assert!(ys.motions.is_empty() && ys.name == "Is");

        ys.propose("Ada", call("Ker-Is"), 10.0).unwrap();
        assert!(!ys.close(11.0));
        assert!(ys.close(10.0 + VOTING) && ys.name == "Ker-Is");
        ys.propose("Ada", call("Mag Mell"), 0.0).unwrap();
        let id = ys.motions[0].id;
        ys.vote("Bo", id, false).unwrap();
        assert_eq!(ys.vote("Lin", id, false), Ok(None), "half against");
        assert!(ys.motions.is_empty() && ys.name == "Ker-Is");
    }

    #[test]
    fn everyone_elects_the_council_that_decides_the_rest() {
        let mut ys = realm(Rule::Elected, &["Ada", "Lin", "Bo"]);
        assert_eq!(ys.propose("Lin", call("Is"), 0.0), Err(Refusal::NotYours));
        let head = Act::Head("Lin".into());
        assert_eq!(ys.propose("Lin", head.clone(), 0.0), Ok(None));
        assert_eq!(ys.propose("Bo", head.clone(), 0.0), Ok(Some(head)));
        assert!(ys.head == "Lin" && ys.sits("Ada") && !ys.sits("Bo"));
        assert_eq!(ys.propose("Lin", call("Is"), 0.0), Ok(None));
        assert_eq!(ys.propose("Ada", call("Is"), 0.0), Ok(Some(call("Is"))));
    }

    #[test]
    fn a_realm_outlives_its_head() {
        let mut ys = realm(Rule::One, &["Ada", "Lin", "Bo"]);
        let seat = Act::Seat {
            name: "Bo".into(),
            sits: true,
        };
        ys.propose("Ada", seat, 0.0).unwrap();
        assert!(ys.leave("Ada") && ys.head == "Bo" && ys.council.is_empty());
        assert!(ys.leave("Bo") && ys.head == "Lin");
        assert!(!ys.leave("Lin"));
    }

    #[test]
    fn a_body_s_rights_go_before_its_system_s_and_the_realm_s() {
        let mut ys = realm(Rule::One, &["Ada", "Lin"]);
        ys.lands.push(Land {
            body: 7,
            since: 0.0,
        });
        let dig = |ys: &Realm, name: &str| ys.may(name, What::Dig, 7, 3);
        assert!(dig(&ys, "Lin") && !dig(&ys, "Zoe") && ys.may("Zoe", What::Work, 7, 3));
        let mut law = |of: Scope, dig: Option<Who>| {
            let rights = dig.map(|dig| Rights {
                dig,
                ..Rights::default()
            });
            let act = Act::Law {
                of: Some(of),
                rights,
            };
            ys.propose("Ada", act, 0.0).map(|_| ys.clone())
        };
        let open = law(Scope::System(3), Some(Who::Anyone)).unwrap();
        assert!(dig(&open, "Zoe") && !open.may("Zoe", What::Dig, 8, 4));
        let shut = law(Scope::Body(7), Some(Who::Nobody)).unwrap();
        assert!(!dig(&shut, "Ada"));
        assert_eq!(
            law(Scope::Body(8), Some(Who::Head)),
            Err(Refusal::Vain),
            "not theirs"
        );
        let again = law(Scope::Body(7), None).unwrap();
        assert!(dig(&again, "Zoe"));
        let mut fallen = shut;
        fallen.absent = RUIN;
        assert!(dig(&fallen, "Zoe"));
    }

    #[test]
    fn the_powers_and_the_first_contacts_keep_their_systems() {
        let nav = Nav::new();
        assert!(is_kept(crate::nav::SOL) && is_kept(crate::nav::PROXIMA));
        let contacts = SIGHTS.iter().filter(|s| s.id.starts_with("contact-"));
        assert_eq!(contacts.filter(|s| is_kept(s.system())).count(), 3);
        let free = (0..nav.systems.len()).filter(|s| !is_kept(*s)).count();
        assert_eq!(free, nav.systems.len() - 6);
        assert_eq!(body_at(&nav, Frame::Station), None);
        let star = nav.star_beacon(crate::nav::PROXIMA).unwrap();
        assert_eq!(body_at(&nav, Frame::Beacon(star)), Some(star));
    }

    #[test]
    fn a_realm_is_the_same_once_sent() {
        let mut ys = realm(Rule::Vote, &["Ada", "Lin"]);
        ys.regime = Regime::Own("Guilde des brumes".into());
        ys.laws.push((Scope::System(4), Rights::default()));
        ys.propose("Ada", Act::Leave(7), 0.0).unwrap_err();
        ys.propose("Ada", call("Is"), 0.0).unwrap();
        let sent: Realm = serde_json::from_str(&serde_json::to_string(&ys).unwrap()).unwrap();
        assert_eq!(sent, ys);
    }
}
