//! Realms ([`mmo_protocol::realm`]): who may take which body, what each decides, and what their rights
//! let others do. Everyone is told of every realm; the server alone changes them.

use std::collections::{BTreeMap, HashMap};

use mmo_protocol::nav::Frame;
use mmo_protocol::realm::{self, Act, Ask, Id, Land, Realm, Refusal, What};
use mmo_protocol::{ServerMessage, tester};

use super::Galaxy;

/// How often it is looked at who is there, and what votes are over, seconds.
const LOOK: f64 = 60.0;
/// A refusal is not said again to the same player before that, seconds.
const HUSH: f64 = 3.0;

#[derive(Default)]
pub struct Realms {
    all: BTreeMap<Id, Realm>,
    next: Id,
    /// Whose each body is, by its beacon.
    held: HashMap<u32, Id>,
    /// When it was last looked at.
    looked: f64,
    /// When each player was last refused something.
    refused: HashMap<String, f64>,
}

impl Realms {
    pub fn load(all: Vec<Realm>, now: f64) -> Self {
        let mut realms = Realms {
            next: all.iter().map(|r| r.id + 1).max().unwrap_or(1),
            all: all.into_iter().map(|r| (r.id, r)).collect(),
            looked: now,
            ..Default::default()
        };
        realms.sort();
        realms
    }

    /// What is kept: all but those of who only tries the game.
    pub fn save(&self) -> Vec<Realm> {
        (self.all.values())
            .filter(|r| r.people.iter().all(|p| tester(p).is_none()))
            .cloned()
            .collect()
    }

    pub fn all(&self) -> Vec<Realm> {
        self.all.values().cloned().collect()
    }

    fn sort(&mut self) {
        self.held = (self.all.values())
            .flat_map(|r| r.lands.iter().map(|l| (l.body, r.id)))
            .collect();
    }

    fn on(&self, body: u32) -> Option<&Realm> {
        self.all.get(self.held.get(&body)?)
    }

    fn of(&self, name: &str) -> Option<&Realm> {
        self.all.values().find(|r| r.has(name))
    }

    /// A realm as it is now, to tell everyone; gone when nobody is left in it, or nothing of its ruins.
    fn told(&mut self, id: Id) -> Option<ServerMessage> {
        let realm = self.all.get(&id)?;
        if realm.people.is_empty() || (realm.is_fallen() && realm.lands.is_empty()) {
            self.all.remove(&id);
            self.sort();
            return Some(ServerMessage::RealmGone { realm: id });
        }
        let realm = Box::new(realm.clone());
        self.sort();
        Some(ServerMessage::Realm { realm })
    }
}

impl Galaxy {
    /// Why someone may not do something on a body, if they may not.
    fn forbids(&self, name: &str, what: What, body: u32) -> Option<Refusal> {
        if !self.properties.realms {
            return None;
        }
        let realm = self.realms.on(body)?;
        let system = self.nav.system_of(Frame::Beacon(body)) as u32;
        (!realm.may(name, what, body, system)).then(|| Refusal::Forbidden {
            realm: realm.name.clone(),
            what,
        })
    }

    /// Whether a realm keeps someone from doing something on a body; they are told so.
    pub(super) fn is_kept_from(&mut self, name: &str, what: What, body: u32) -> bool {
        let Some(why) = self.forbids(name, what, body) else {
            return false;
        };
        let now = self.time();
        let last = self.realms.refused.get(name);
        if last.is_none_or(|last| now - last >= HUSH) {
            self.realms.refused.insert(name.to_string(), now);
            self.tell(name, ServerMessage::RealmRefused { why });
        }
        true
    }

    /// The same for something built on the ground of a world: what one built oneself is one's own,
    /// whoever holds the ground.
    pub(super) fn is_kept_off(&mut self, name: &str, what: What, ship: Option<u64>) -> bool {
        let body = ship
            .and_then(|id| self.ships.get(&id))
            .and_then(|s| match s.place.frame {
                Frame::Ground { body, .. } if s.base && s.owner != name => Some(body),
                _ => None,
            });
        body.is_some_and(|body| self.is_kept_from(name, what, body))
    }

    /// Whoever is on that connection.
    pub(super) fn who(&self, presence: u64) -> Option<String> {
        self.present.get(&presence).map(|p| p.name.clone())
    }

    /// Something asked about realms: what there is to tell everyone. Who asked is told why not.
    pub fn realm_asked(&mut self, presence: u64, name: &str, ask: Ask) -> Vec<ServerMessage> {
        match self.realm_does(presence, name, ask) {
            Ok(told) => {
                self.dirty = true;
                told
            }
            Err(why) => {
                self.tell(name, ServerMessage::RealmRefused { why });
                Vec::new()
            }
        }
    }

    fn realm_does(
        &mut self,
        presence: u64,
        name: &str,
        ask: Ask,
    ) -> Result<Vec<ServerMessage>, Refusal> {
        // (A bot's life is not made for that yet.)
        if !self.properties.realms || self.players.get(name).is_none_or(|r| r.bot) {
            return Err(Refusal::Off);
        }
        let now = self.time();
        let mine = self.realms.of(name).map(|r| r.id);
        match ask {
            Ask::Found {
                name: called,
                regime,
                rule,
                body,
            } => {
                if mine.is_some() {
                    return Err(Refusal::HasRealm);
                }
                let called = realm::tidy(&called);
                let own = Act::Govern {
                    regime: regime.clone(),
                    rule,
                };
                let id = self.realms.next.max(1);
                let mut new = Realm::new(id, called.clone(), Default::default(), name, now);
                // (Its regime as anyone's: the first of the list is what it is until then.)
                if !matches!(new.is_sound(&own), Ok(()) | Err(Refusal::Vain))
                    || !realm::is_name(&called)
                {
                    return Err(Refusal::BadName);
                }
                (new.regime, new.rule) = (regime, rule);
                self.name_free(&called, None)?;
                let fallen = self.claim(presence, name, None, body)?;
                new.lands.push(Land { body, since: now });
                self.realms.next = id + 1;
                self.realms.all.insert(id, new);
                Ok(self.realms_told([fallen, Some(id)]))
            }
            Ask::Take(body) => {
                let id = mine.ok_or(Refusal::NoRealm)?;
                let fallen = self.claim(presence, name, Some(id), body)?;
                if let Some(realm) = self.realms.all.get_mut(&id) {
                    realm.lands.push(Land { body, since: now });
                }
                Ok(self.realms_told([fallen, Some(id)]))
            }
            Ask::Act(act) => {
                let id = mine.ok_or(Refusal::NoRealm)?;
                match &act {
                    Act::Invite(whom) => {
                        let known = self.players.get(whom).is_some_and(|r| !r.bot);
                        if !known || tester(whom).is_some() != tester(name).is_some() {
                            return Err(Refusal::Nobody);
                        }
                    }
                    Act::Call(called) => self.name_free(called, Some(id))?,
                    _ => {}
                }
                let realm = self.realms.all.get_mut(&id).ok_or(Refusal::NoRealm)?;
                realm.propose(name, act, now)?;
                realm.close(now);
                Ok(self.realms_told([Some(id)]))
            }
            Ask::Vote { motion, yes } => {
                let id = mine.ok_or(Refusal::NoRealm)?;
                let realm = self.realms.all.get_mut(&id).ok_or(Refusal::NoRealm)?;
                realm.vote(name, motion, yes)?;
                realm.close(now);
                Ok(self.realms_told([Some(id)]))
            }
            Ask::Join(id) => {
                if mine.is_some() {
                    return Err(Refusal::HasRealm);
                }
                let realm = self.realms.all.get_mut(&id).ok_or(Refusal::NoRealm)?;
                if !realm.join(name) {
                    return Err(Refusal::NotYours);
                }
                realm.absent = 0.0;
                Ok(self.realms_told([Some(id)]))
            }
            Ask::Quit => {
                let id = mine.ok_or(Refusal::NoRealm)?;
                Ok(self.realm_left(id, name))
            }
        }
    }

    fn realms_told<const N: usize>(&mut self, ids: [Option<Id>; N]) -> Vec<ServerMessage> {
        (ids.into_iter().flatten())
            .filter_map(|id| self.realms.told(id))
            .collect()
    }

    fn realm_left(&mut self, id: Id, name: &str) -> Vec<ServerMessage> {
        let now = self.time();
        if let Some(realm) = self.realms.all.get_mut(&id)
            && realm.leave(name)
        {
            // (Fewer to agree: some motions may pass now.)
            realm.close(now);
        }
        self.realms_told([Some(id)])
    }

    fn name_free(&self, called: &str, but: Option<Id>) -> Result<(), Refusal> {
        let called = called.to_lowercase();
        let taken = (self.realms.all.values())
            .any(|r| Some(r.id) != but && r.name.to_lowercase() == called);
        if taken {
            Err(Refusal::NameTaken)
        } else {
            Ok(())
        }
    }

    /// Whether someone may take a body for a realm (or for a new one), by being there. A realm in ruins
    /// loses it to them: which.
    fn claim(
        &mut self,
        presence: u64,
        name: &str,
        realm: Option<Id>,
        body: u32,
    ) -> Result<Option<Id>, Refusal> {
        let now = self.time();
        let flown = self
            .pilots
            .iter()
            .find(|(_, p)| *p == name)
            .map(|(id, _)| *id);
        let frame = match flown {
            Some(id) if self.flights.get(&id).is_some_and(|f| f.arrives > now) => None,
            Some(id) => self.ships.get(&id).map(|s| s.place.frame),
            None => self.present.get(&presence).map(|p| p.frame),
        };
        let frame = frame.ok_or(Refusal::NotThere)?;
        let there = realm::body_at(&self.nav, frame).ok_or(Refusal::NoGround)?;
        if there != body {
            return Err(Refusal::NotThere);
        }
        let system = self.nav.system_of(frame);
        if realm::is_kept(system) {
            return Err(Refusal::Kept);
        }
        let ours = realm.and_then(|id| self.realms.all.get(&id));
        if ours.is_some_and(|r| r.holds(body)) {
            return Err(Refusal::Vain);
        }
        if ours.is_some_and(|r| r.lands.len() >= r.most()) {
            return Err(Refusal::TooMany);
        }
        let near = (self.realms.all.values()).find(|r| {
            Some(r.id) != realm
                && !r.is_fallen()
                && (r.lands.iter()).any(|l| self.nav.system_of(Frame::Beacon(l.body)) == system)
        });
        if let Some(near) = near {
            return Err(Refusal::Held(near.name.clone()));
        }
        let fallen = self.realms.held.get(&body).copied();
        if fallen.is_none() {
            // Nobody finds their base in someone else's hands.
            let lived = self.ships.values().find(|s| {
                let on = matches!(s.place.frame, Frame::Ground { body: b, .. } if b == body);
                let theirs = s.owner != name && !ours.is_some_and(|r| r.has(&s.owner));
                on && s.base
                    && !s.tree
                    && theirs
                    && self.players.get(&s.owner).is_some_and(|r| !r.bot)
            });
            if let Some(base) = lived {
                return Err(Refusal::Lived(base.owner.clone()));
            }
        }
        if let Some(ruins) = fallen.and_then(|id| self.realms.all.get_mut(&id)) {
            ruins.lose(body);
        }
        Ok(fallen)
    }

    /// One of a realm's people is back: told to everyone when it rises from its ruins.
    pub(super) fn realm_seen(&mut self, name: &str) -> Vec<ServerMessage> {
        let Some(id) = self.realms.of(name).map(|r| r.id) else {
            return Vec::new();
        };
        let Some(realm) = self.realms.all.get_mut(&id) else {
            return Vec::new();
        };
        let fallen = realm.is_fallen();
        if realm.absent > 0.0 {
            realm.absent = 0.0;
            self.dirty = true;
        }
        if fallen {
            self.realms_told([Some(id)])
        } else {
            Vec::new()
        }
    }

    /// Someone kept for trying the game is gone.
    pub(super) fn realm_forgets(&mut self, name: &str) -> Vec<ServerMessage> {
        self.realms.refused.remove(name);
        match self.realms.of(name).map(|r| r.id) {
            Some(id) => self.realm_left(id, name),
            None => Vec::new(),
        }
    }

    /// The votes that are over, and the realms nobody came to for too long.
    pub fn tick_realms(&mut self) -> Vec<ServerMessage> {
        let now = self.time();
        let gone = now - self.realms.looked;
        if gone < LOOK || !self.properties.realms {
            return Vec::new();
        }
        self.realms.looked = now;
        self.realms.refused.retain(|_, last| now - *last < LOOK);
        // (A machine that slept does not count: nobody could come.)
        let gone = gone.min(2.0 * LOOK);
        let mut changed = Vec::new();
        for realm in self.realms.all.values_mut() {
            let here = self.present.values().any(|p| realm.has(&p.name));
            let (was, before) = (realm.is_fallen(), realm.absent);
            realm.absent = if here { 0.0 } else { realm.absent + gone };
            // (Kept now and then, not every minute.)
            self.dirty |= (before / 3_600.0).floor() != (realm.absent / 3_600.0).floor();
            if realm.close(now) || realm.is_fallen() != was {
                changed.push(realm.id);
            }
        }
        self.dirty |= !changed.is_empty();
        (changed.into_iter())
            .filter_map(|id| self.realms.told(id))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mmo_protocol::nav::Anchor;
    use mmo_protocol::realm::{Regime, Rights, Rule, Scope, Who};
    use mmo_protocol::{TESTING, VoxelEdit};

    fn galaxy(name: &str) -> (std::path::PathBuf, Galaxy) {
        let dir = std::env::temp_dir().join(format!("mmo-realms-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        let galaxy = Galaxy::load_or_create(&dir, "test", 1).unwrap();
        (dir, galaxy)
    }

    /// Two landable worlds of a system nobody holds, and one of another.
    fn worlds(galaxy: &Galaxy) -> [u32; 3] {
        let nav = &galaxy.nav;
        let worlds = |system: usize| -> Vec<u32> {
            (nav.beacons_of(system).into_iter())
                .filter(|(id, b)| b.anchor.body().is_some() && nav.landable(*id))
                .map(|(id, _)| id)
                .collect()
        };
        let mut free = (0..nav.systems.len())
            .filter(|s| !realm::is_kept(*s))
            .map(worlds)
            .filter(|w| w.len() >= 2);
        let (a, b) = (free.next().unwrap(), free.next().unwrap());
        [a[0], a[1], b[0]]
    }

    fn ground(body: u32) -> Frame {
        Frame::Ground {
            body,
            face: 0,
            cell: [9_000, 9_000],
        }
    }

    /// Someone standing on a world.
    fn on(galaxy: &mut Galaxy, name: &str, body: u32) -> u64 {
        galaxy.arrive(name, false);
        let (presence, _) = galaxy.come_aboard(name, false);
        go(galaxy, presence, body);
        presence
    }

    fn go(galaxy: &mut Galaxy, presence: u64, body: u32) {
        let here = galaxy.present.get_mut(&presence).unwrap();
        (here.frame, here.from) = (ground(body), [0.0; 3]);
    }

    fn found(name: &str, body: u32) -> Ask {
        Ask::Found {
            name: name.into(),
            regime: Regime::Own("Guilde des brumes".into()),
            rule: Rule::One,
            body,
        }
    }

    fn refusal(galaxy: &mut Galaxy, name: &str) -> Option<Refusal> {
        galaxy.take_told(name).into_iter().find_map(|m| match m {
            ServerMessage::RealmRefused { why } => Some(why),
            _ => None,
        })
    }

    #[test]
    fn a_realm_is_founded_by_being_there_and_keeps_its_system() {
        let (dir, mut galaxy) = galaxy("found");
        let [one, two, far] = worlds(&galaxy);
        let a = on(&mut galaxy, "Alpha", one);
        let b = on(&mut galaxy, "Beta", two);
        assert!(galaxy.realm_asked(a, "Alpha", found("Ys", two)).is_empty());
        assert_eq!(refusal(&mut galaxy, "Alpha"), Some(Refusal::NotThere));
        let told = galaxy.realm_asked(a, "Alpha", found("  Ys ", one));
        assert!(matches!(&told[..], [ServerMessage::Realm { realm }] if realm.name == "Ys"));

        galaxy.realm_asked(b, "Beta", found("Is", two));
        let held = Refusal::Held("Ys".into());
        assert_eq!(refusal(&mut galaxy, "Beta"), Some(held));
        go(&mut galaxy, b, far);
        galaxy.realm_asked(b, "Beta", found("YS", far));
        assert_eq!(refusal(&mut galaxy, "Beta"), Some(Refusal::NameTaken));
        assert_eq!(galaxy.realm_asked(b, "Beta", found("Is", far)).len(), 1);

        // One body more, then the same again.
        go(&mut galaxy, a, two);
        assert_eq!(galaxy.realm_asked(a, "Alpha", Ask::Take(two)).len(), 1);
        galaxy.realm_asked(a, "Alpha", Ask::Take(two));
        assert_eq!(refusal(&mut galaxy, "Alpha"), Some(Refusal::Vain));
        // At home with a power, nothing is to be taken.
        let moon = (galaxy.nav.beacons_of(mmo_protocol::nav::SOL).into_iter())
            .find(|(_, b)| matches!(b.anchor, Anchor::Moon(_)))
            .unwrap()
            .0;
        go(&mut galaxy, a, moon);
        galaxy.realm_asked(a, "Alpha", Ask::Take(moon));
        assert_eq!(refusal(&mut galaxy, "Alpha"), Some(Refusal::Kept));

        galaxy.save().unwrap();
        let again = Galaxy::load_or_create(&dir, "test", 1).unwrap();
        assert_eq!(again.realms.all(), galaxy.realms.all());
        assert_eq!(again.realms.on(two).unwrap().name, "Ys");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn rights_say_who_changes_what() {
        let (dir, mut galaxy) = galaxy("rights");
        let [body, ..] = worlds(&galaxy);
        let a = on(&mut galaxy, "Alpha", body);
        on(&mut galaxy, "Beta", body);
        let base = |galaxy: &mut Galaxy, name: &str| {
            let voxels = BTreeMap::from([([0; 3], 1), ([1, 0, 0], 1)]);
            galaxy.stand(format!("Base de {name}"), name, ground(body), voxels)
        };
        let theirs = base(&mut galaxy, "Alpha");
        let voxel = |ship: u64, voxel: u8| VoxelEdit {
            at: [2, 0, 0],
            voxel,
            ship: Some(ship),
        };
        // Nobody's ground: as ever.
        assert!(galaxy.edit_ship_as("Beta", voxel(theirs, 1)).is_ok());
        galaxy.realm_asked(a, "Alpha", found("Ys", body));
        assert!(galaxy.realms.on(body).is_some());
        assert_eq!(
            galaxy.edit_ship_as("Beta", voxel(theirs, 0)),
            Err(Some(voxel(theirs, 1)))
        );
        let no = |what| Refusal::Forbidden {
            realm: "Ys".into(),
            what,
        };
        assert_eq!(refusal(&mut galaxy, "Beta"), Some(no(What::Build)));
        assert!(galaxy.forbids("Beta", What::Dig, body).is_some());
        assert!(galaxy.forbids("Beta", What::Work, body).is_none());
        assert!(galaxy.edit_ship_as("Alpha", voxel(theirs, 0)).is_ok());

        // Opened to all, then a reserve; one's own base stays one's own.
        let law = |build: Who| {
            Ask::Act(Act::Law {
                of: Some(Scope::Body(body)),
                rights: Some(Rights {
                    build,
                    ..Rights::default()
                }),
            })
        };
        galaxy.realm_asked(a, "Alpha", law(Who::Anyone));
        assert!(galaxy.edit_ship_as("Beta", voxel(theirs, 1)).is_ok());
        let guest = base(&mut galaxy, "Beta");
        galaxy.realm_asked(a, "Alpha", law(Who::Nobody));
        assert!(galaxy.edit_ship_as("Beta", voxel(guest, 1)).is_ok());
        assert!(galaxy.edit_ship_as("Alpha", voxel(guest, 0)).is_err());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn nobody_founds_over_someone_else_s_base() {
        let (dir, mut galaxy) = galaxy("lived");
        let [body, ..] = worlds(&galaxy);
        let a = on(&mut galaxy, "Alpha", body);
        on(&mut galaxy, "Beta", body);
        let voxels = BTreeMap::from([([0; 3], 1)]);
        galaxy.stand("Base".into(), "Beta", ground(body), voxels);
        galaxy.realm_asked(a, "Alpha", found("Ys", body));
        let lived = Refusal::Lived("Beta".into());
        assert_eq!(refusal(&mut galaxy, "Alpha"), Some(lived));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn one_joins_when_asked_and_a_realm_ends_with_its_last() {
        let (dir, mut galaxy) = galaxy("join");
        let [body, ..] = worlds(&galaxy);
        let a = on(&mut galaxy, "Alpha", body);
        let b = on(&mut galaxy, "Beta", body);
        galaxy.realm_asked(a, "Alpha", found("Ys", body));
        let id = galaxy.realms.of("Alpha").unwrap().id;
        assert!(galaxy.realm_asked(b, "Beta", Ask::Join(id)).is_empty());
        let invite = |name: &str| Ask::Act(Act::Invite(name.into()));
        galaxy.realm_asked(a, "Alpha", invite("Nobody"));
        assert_eq!(refusal(&mut galaxy, "Alpha"), Some(Refusal::Nobody));
        galaxy.realm_asked(a, "Alpha", invite("Beta"));
        assert_eq!(galaxy.realm_asked(b, "Beta", Ask::Join(id)).len(), 1);
        assert!(galaxy.forbids("Beta", What::Build, body).is_none());
        galaxy.realm_asked(a, "Alpha", Ask::Quit);
        assert_eq!(galaxy.realms.of("Beta").unwrap().head, "Beta");
        let gone = galaxy.realm_asked(b, "Beta", Ask::Quit);
        assert_eq!(gone, [ServerMessage::RealmGone { realm: id }]);
        assert!(galaxy.realms.on(body).is_none());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_realm_nobody_comes_to_falls_and_is_taken_or_rises_again() {
        let (dir, mut galaxy) = galaxy("ruins");
        let [one, two, _] = worlds(&galaxy);
        let a = on(&mut galaxy, "Alpha", one);
        let b = on(&mut galaxy, "Beta", two);
        galaxy.realm_asked(a, "Alpha", found("Ys", one));
        go(&mut galaxy, a, two);
        galaxy.realm_asked(a, "Alpha", Ask::Take(two));
        galaxy.leave(a);
        let id = galaxy.realms.of("Alpha").unwrap().id;
        galaxy.realms.all.get_mut(&id).unwrap().absent = realm::RUIN - 1.0;
        assert!(galaxy.tick_realms().is_empty(), "looked at a moment ago");
        galaxy.realms.looked -= 2.0 * LOOK;
        let told = galaxy.tick_realms();
        assert!(matches!(&told[..], [ServerMessage::Realm { realm }] if realm.is_fallen()));
        assert!(galaxy.forbids("Beta", What::Build, one).is_none());

        // Both are told of: the ruins with a body less, and the new realm.
        assert_eq!(galaxy.realm_asked(b, "Beta", found("Is", two)).len(), 2);
        assert_eq!(galaxy.realms.on(two).unwrap().name, "Is");
        let (_, _, back) = galaxy.arrive("Alpha", false);
        assert!(
            back.iter()
                .any(|m| matches!(m, ServerMessage::Realm { .. }))
        );
        assert!(galaxy.forbids("Beta", What::Build, one).is_some());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn nothing_stays_of_the_realm_of_who_tries_the_game() {
        let (dir, mut galaxy) = galaxy("tester");
        let [body, ..] = worlds(&galaxy);
        let a = on(&mut galaxy, TESTING, body);
        assert_eq!(galaxy.realm_asked(a, TESTING, found("Ys", body)).len(), 1);
        assert!(galaxy.realms.save().is_empty());
        galaxy.leave(a);
        let told = galaxy.gone(TESTING);
        assert!(
            told.iter()
                .any(|m| matches!(m, ServerMessage::RealmGone { .. }))
        );
        assert!(galaxy.realms.all().is_empty());
        std::fs::remove_dir_all(&dir).ok();
    }
}
