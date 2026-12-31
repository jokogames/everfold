//! How each one plays ([`Mode`]): what building costs them, what those who look on may ask; and
//! those whose name is kept for trying the game ([`tester`]), of whom nothing stays.

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::Result;
use mmo_protocol::logic::Kind;
use mmo_protocol::nav::Frame;
use mmo_protocol::small::{Packed, SPLIT};
use mmo_protocol::{ClientMessage, Mode, ServerMessage, Tester, VoxelEdit, balance, modes, tester};

use super::carving::Was;
use super::gear::spent;
use super::platform::{is_toy, is_toys};
use super::{Galaxy, Saved, ShipEdit};

/// Whoever is kept for trying the game taken out of a save, with all that is theirs but the
/// platform and its small ships. The file as it was is kept aside the first time. Whether anything
/// was taken out.
pub(super) fn forget_testers(saved: &mut Saved, path: &Path) -> Result<bool> {
    let theirs = |name: &str| tester(name).is_some();
    let of_platform = |s: &super::SavedShip| {
        s.base && s.place.frame == Frame::platform() || is_toys(&s.owner, &s.name)
    };
    let known = saved.players.keys().any(|name| theirs(name));
    let built = (saved.ships.values()).any(|s| theirs(&s.owner) && !of_platform(s));
    if !known && !built {
        return Ok(false);
    }
    let aside = path.with_extension("before-testers.json");
    if crate::files::copy(path, &aside, true)? {
        println!(
            "Testing, Special and Observer are made anew each time now: what they had is set aside \
             in {}",
            aside.display()
        );
    }
    saved.players.retain(|name, _| !theirs(name));
    saved
        .ships
        .retain(|_, s| !theirs(&s.owner) || of_platform(s));
    Ok(true)
}

impl Galaxy {
    /// How a player plays now.
    pub fn mode(&self, name: &str) -> Mode {
        match self.players.get(name) {
            Some(r) if r.watching => Mode::Spectator,
            Some(r) => r.mode,
            None => Mode::Survival,
        }
    }

    /// Another way of playing: whether it is taken. Who looks on is out of their body, which stays
    /// where it is, unseen; the presences to tell everyone of again when they are back in it, or
    /// gone when they leave it.
    pub fn set_mode(&mut self, name: &str, mode: Mode) -> Option<Vec<ServerMessage>> {
        let record = self.players.get_mut(name)?;
        // (Who came only to look has no body.)
        if tester(name) == Some(Tester::Observer) || record.bot {
            return None;
        }
        let watched = record.watching;
        record.watching = mode == Mode::Spectator;
        if mode != Mode::Spectator {
            record.mode = mode;
        }
        self.dirty = true;
        if watched == (mode == Mode::Spectator) {
            return Some(Vec::new());
        }
        let now = self.time();
        let mut told = Vec::new();
        for (&presence, here) in self.present.iter_mut().filter(|(_, p)| p.name == name) {
            here.ghost = !watched;
            here.since = now;
            told.push(if here.ghost {
                ServerMessage::Left { presence }
            } else {
                ServerMessage::Joined {
                    presence,
                    name: name.to_string(),
                    place: here.place,
                    bot: false,
                }
            });
        }
        Some(told)
    }

    /// Whether a player may ask that: who looks on touches nothing.
    pub fn allows(&self, name: &str, message: &ClientMessage) -> bool {
        self.mode(name) != Mode::Spectator
            || matches!(
                message,
                ClientMessage::Mode { .. }
                    | ClientMessage::IgnoreQuests { .. }
                    | ClientMessage::Bookmark { .. }
                    | ClientMessage::Friend { .. }
                    | ClientMessage::Find { .. }
                    | ClientMessage::Holes { .. }
            )
    }

    pub fn ignore_quests(&mut self, name: &str, ignored: bool) {
        if let Some(record) = self.players.get_mut(name) {
            record.quests_ignored = ignored;
            self.dirty = true;
        }
    }

    /// What a voxel costs a player there, in ore: nothing to who does not play survival, nor for a
    /// block only turned.
    pub(super) fn costs(&self, name: &str, ship: Option<u64>, at: [i32; 3], voxel: u8) -> u64 {
        let free =
            self.mode(name) != Mode::Survival || self.players.get(name).is_none_or(|r| r.bot);
        let same = Kind::of(voxel).is_some() && Kind::of(voxel) == Kind::of(self.voxel(ship, at));
        if free || same { 0 } else { modes::cost(voxel) }
    }

    pub(super) fn may_pay(&self, name: &str, ore: u64) -> bool {
        ore == 0 || self.players.get(name).is_some_and(|r| r.ore >= ore)
    }

    pub(super) fn pay(&mut self, name: &str, ore: u64) {
        if let Some(record) = self.players.get_mut(name) {
            record.ore = record.ore.saturating_sub(ore);
        }
    }

    /// Whether a player has what a voxel costs: so much ore, and the minerals a good module asks
    /// for ([`balance::goods`]). (What costs no ore costs nothing.)
    pub(super) fn may_set(&self, name: &str, voxel: u8, ore: u64) -> bool {
        self.may_pay(name, ore)
            && (ore == 0
                || Kind::of(voxel).and_then(balance::goods).is_none_or(|ask| {
                    (self.players.get(name)).is_some_and(|r| spent(&r.goods, &[ask]).is_some())
                }))
    }

    pub(super) fn pay_for(&mut self, name: &str, voxel: u8, ore: u64) {
        self.pay(name, ore);
        if ore > 0
            && let Some(ask) = Kind::of(voxel).and_then(balance::goods)
            && let Some(record) = self.players.get_mut(name)
            && let Some(goods) = spent(&record.goods, &[ask])
        {
            record.goods = goods;
            self.tell_purse(name);
        }
    }

    /// A player changes a voxel of the station, paying for it: `Err` with what is there still when
    /// they cannot, or it was refused.
    pub fn edit_as(&mut self, name: &str, edit: VoxelEdit) -> Result<(), Option<VoxelEdit>> {
        let ore = self.costs(name, None, edit.at, edit.voxel);
        let before = self.was(edit.at);
        // What the station was built of is nobody's to take: only what players set there.
        if edit.voxel == 0 && before.as_ref().is_none_or(|(voxel, _)| *voxel == 0) {
            return Err(None);
        }
        if self.lent(name, edit.at) {
            let voxel = Kind::World.paint();
            let whole = before.is_some_and(|(there, _)| there == voxel);
            return Err(whole.then_some(VoxelEdit { voxel, ..edit }));
        }
        if !self.may_set(name, edit.voxel, ore) {
            self.tell_purse(name);
            // (Of what was never changed, the server knows nothing; but one places in the air.)
            let voxel = before.map_or(0, |(voxel, _)| voxel);
            // (Divided: only the game that asked has it wrong, until it comes back.)
            let voxel = if voxel == SPLIT { 0 } else { voxel };
            return Err(Some(VoxelEdit { voxel, ..edit }));
        }
        if !self.edit(edit) {
            return Err(None);
        }
        self.pay_for(name, edit.voxel, ore);
        self.borrow(name, edit.at, before);
        Ok(())
    }

    /// Whether a cell of the station has a block that holds a world, which someone kept for trying
    /// the game may not change: it would not be put back as it was.
    pub(super) fn lent(&self, name: &str, at: [i32; 3]) -> bool {
        tester(name).is_some()
            && self.blocks(None).iter().any(|(spot, _)| spot.cell == at)
            && !(self.borrowed.get(name)).is_some_and(|theirs| theirs.contains_key(&at))
    }

    /// Notes what a cell of the station was before someone kept for trying the game changed it.
    pub(super) fn borrow(&mut self, name: &str, at: [i32; 3], before: Was) {
        if tester(name).is_some() {
            self.borrowed
                .entry(name.to_string())
                .or_default()
                .entry(at)
                .or_insert(before);
        }
    }

    /// The same for a ship's or a base's.
    pub fn edit_ship_as(
        &mut self,
        name: &str,
        edit: VoxelEdit,
    ) -> Result<ShipEdit, Option<VoxelEdit>> {
        let ore = self.costs(name, edit.ship, edit.at, edit.voxel);
        if !self.may_set(name, edit.voxel, ore) || !self.may_rebuild(name, edit.ship) {
            self.tell_purse(name);
            let voxel = self.voxel(edit.ship, edit.at);
            let voxel = if voxel == SPLIT { 0 } else { voxel };
            return Err(Some(VoxelEdit { voxel, ..edit }));
        }
        let outcome = self.edit_ship(edit);
        if outcome == ShipEdit::Taken {
            self.pay_for(name, edit.voxel, ore);
        }
        Ok(outcome)
    }

    /// The same for the first voxel of a base.
    pub fn found_as(
        &mut self,
        presence: u64,
        name: &str,
        frame: Frame,
        voxel: u8,
        height: f32,
    ) -> Option<u64> {
        let ore = self.costs(name, None, [i32::MAX; 3], voxel);
        if !self.may_set(name, voxel, ore) {
            self.tell_purse(name);
            return None;
        }
        let id = self.found(presence, name, frame, voxel, height)?;
        self.pay_for(name, voxel, ore);
        self.achieve(name, mmo_protocol::quests::FIRST_BASE);
        Some(id)
    }

    /// A mining drone, which costs photons in survival.
    pub fn new_drone_as(&mut self, name: &str, place: mmo_protocol::ShipPlace) -> Option<u64> {
        let free = self.mode(name) != Mode::Survival;
        let has = self.players.get(name).map_or(0, |r| r.photons);
        if !free && has < modes::DRONE_PRICE {
            self.tell_purse(name);
            return None;
        }
        let id = self.new_drone(name, place)?;
        if !free && let Some(record) = self.players.get_mut(name) {
            record.photons -= modes::DRONE_PRICE;
            self.tell_purse(name);
        }
        self.achieve(name, mmo_protocol::quests::DRONE);
        Some(id)
    }

    /// The station's changes that stay: those of who is kept for trying the game undone.
    pub(super) fn lasting_edits(&self) -> (Vec<VoxelEdit>, Packed) {
        let mut edits: BTreeMap<[i32; 3], u8> = self.station_edits.clone();
        let mut small = self.station_small.clone();
        for (at, before) in self.borrowed.values().flatten() {
            small.whole(*at);
            match before {
                Some((voxel, node)) => {
                    if let Some(node) = node {
                        small.put(*at, node.clone());
                    }
                    edits.insert(*at, *voxel)
                }
                None => edits.remove(at),
            };
        }
        let edits = edits
            .into_iter()
            .map(|(at, voxel)| VoxelEdit {
                at,
                voxel,
                ship: None,
            })
            .collect();
        (edits, small.packed())
    }

    /// A player kept for trying the game is gone, and all that was theirs: what that changed, to
    /// tell everyone. Nothing for any other.
    pub fn forget(&mut self, name: &str) -> Vec<ServerMessage> {
        let Some(who) = tester(name) else {
            return Vec::new();
        };
        let mut told = Vec::new();
        let theirs: Vec<u64> = self
            .ships
            .iter()
            .filter(|(id, s)| s.owner == name && !self.is_platform(**id) && !is_toy(s))
            .map(|(id, _)| *id)
            .collect();
        for id in theirs {
            // (Someone else flies it: theirs now, out there.)
            if let Some(pilot) = self.pilots.get(&id).filter(|p| *p != name).cloned() {
                if let Some(ship) = self.ships.get_mut(&id) {
                    ship.owner = pilot;
                }
                continue;
            }
            self.ships.remove(&id);
            self.circuits.remove(&Some(id));
            self.pilots.remove(&id);
            self.flights.remove(&id);
            self.homes.remove(&id);
            self.drifts.remove(&id);
            self.spins.remove(&id);
            self.hulls.remove(&id);
            told.push(ServerMessage::ShipRemoved { ship: id });
        }
        for (at, before) in self.borrowed.remove(name).unwrap_or_default() {
            // (What the station had there at first, its plan alone knows: the others see it as it
            // was when they next come.)
            told.extend(self.put_back(at, before));
        }
        told.extend(self.fill_again(name));
        self.lots.retain(|l| l.seller != name);
        self.players.remove(name);
        self.told.remove(name);
        if who == Tester::Special {
            told.extend(self.platform_anew());
        }
        self.dirty = true;
        told
    }

    /// A connection is gone ([`Galaxy::leave`]): with the last one of a player kept for trying the
    /// game, so are they.
    pub fn gone(&mut self, name: &str) -> Vec<ServerMessage> {
        if self.present.values().any(|p| p.name == name) {
            return Vec::new();
        }
        self.told.remove(name);
        self.forget(name)
    }

    /// Whether a connection is that of someone who looks on: the others are not told of them.
    pub fn is_ghost(&self, presence: u64) -> bool {
        self.present.get(&presence).is_some_and(|p| p.ghost)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mmo_protocol::{OBSERVER, ShipPlace};

    fn galaxy(name: &str) -> (std::path::PathBuf, Galaxy) {
        let dir = std::env::temp_dir().join(format!("mmo-lives-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        let galaxy = Galaxy::load_or_create(&dir, "test", 1).unwrap();
        (dir, galaxy)
    }

    fn voxel(at: [i32; 3], voxel: u8, ship: Option<u64>) -> VoxelEdit {
        VoxelEdit { at, voxel, ship }
    }

    fn pad(y: f32) -> ShipPlace {
        ShipPlace {
            position: [6.0, y, -80.0],
            rotation: [0.0, 0.0, 0.0, 1.0],
            frame: Frame::Station,
        }
    }

    #[test]
    fn nothing_stays_of_who_tries_the_game() {
        let (dir, mut galaxy) = galaxy("tester");
        galaxy.arrive("Alpha", false);
        let kept = galaxy.new_ship("Alpha", pad(2.0)).unwrap();
        galaxy.edit(voxel([1, 1, 1], 2, None));
        let ships = galaxy.ships.len();
        let known = galaxy.players.len();
        for round in 0..2 {
            let (welcome, out, _) = galaxy.arrive("Testing3", false);
            assert_eq!(welcome.mode, Mode::Survival);
            assert_eq!((welcome.ore, welcome.purse.photons), (100, 100));
            assert!(welcome.quests_done.is_empty() && out.is_some());
            let (me, _) = galaxy.come_aboard("Testing3", false);
            let mine = galaxy.new_ship("Testing3", pad(4.0)).unwrap();
            let given = &mut galaxy.players.get_mut("Testing3").unwrap().quests_done;
            given.push("given-reach-ship".into());
            galaxy.quest_done("Testing3", "reach-ship");
            assert_eq!(galaxy.players["Testing3"].photons, 150);
            galaxy
                .edit_as("Testing3", voxel([1, 1, 1], 5, None))
                .unwrap();
            galaxy
                .edit_as("Testing3", voxel([2, 2, 2], 5, None))
                .unwrap();
            // While they are there, the save has nothing of them.
            galaxy.save().unwrap();
            let read = Galaxy::load_or_create(&dir, "test", 1).unwrap();
            assert_eq!(read.players.len(), known);
            assert_eq!(read.ships.len(), ships);
            assert_eq!(read.station_edits.len(), 1);
            assert_eq!(read.station_edits[&[1, 1, 1]], 2);
            galaxy.let_go(me, "Testing3");
            galaxy.leave(me);
            let told = galaxy.gone("Testing3");
            assert!(
                told.contains(&ServerMessage::ShipRemoved { ship: mine }),
                "{round}"
            );
            assert_eq!(galaxy.station_edits.len(), 1);
            assert_eq!(galaxy.station_edits[&[1, 1, 1]], 2);
            assert_eq!(galaxy.ships.len(), ships);
            assert!(galaxy.ships.contains_key(&kept));
            assert!(!galaxy.players.contains_key("Testing3"));
        }
        // Nor is anyone else forgotten.
        assert!(galaxy.gone("Alpha").is_empty() && galaxy.players.contains_key("Alpha"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_save_from_before_loses_its_testers_alone_and_is_kept_aside() {
        let (dir, mut galaxy) = galaxy("before");
        galaxy.arrive("Alpha", false);
        galaxy.save().unwrap();
        let path = galaxy.path.clone();
        let mut saved: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        // As it was written before there were modes, photons and auctions.
        let mut old = saved["players"]["Alpha"].clone();
        for gone in ["mode", "photons", "goods", "quests_ignored"] {
            old.as_object_mut().unwrap().remove(gone);
        }
        old["ore"] = 7.into();
        saved["players"]["Alpha"] = old.clone();
        saved["players"]["Testing"] = old;
        saved.as_object_mut().unwrap().remove("lots");
        std::fs::write(&path, saved.to_string()).unwrap();
        let ships = galaxy.ships.len();
        let galaxy = Galaxy::load_or_create(&dir, "test", 1).unwrap();
        assert_eq!(galaxy.players.keys().collect::<Vec<_>>(), ["Alpha"]);
        assert_eq!(galaxy.ships.len(), ships);
        let alpha = &galaxy.players["Alpha"];
        assert_eq!((alpha.ore, alpha.photons), (7, modes::FIRST_PHOTONS));
        assert!(path.with_extension("before-testers.json").exists());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn building_is_paid_for_in_survival_and_free_in_creative() {
        let (dir, mut galaxy) = galaxy("cost");
        galaxy.arrive("Alpha", false);
        galaxy.come_aboard("Alpha", false);
        let ship = galaxy.new_ship("Alpha", pad(2.0)).unwrap();
        let ore = |g: &Galaxy| g.players["Alpha"].ore;
        let gate = Kind::Pull.paint();
        galaxy
            .edit_ship_as("Alpha", voxel([1, 0, 0], 1, Some(ship)))
            .unwrap();
        galaxy
            .edit_ship_as("Alpha", voxel([2, 0, 0], gate, Some(ship)))
            .unwrap();
        assert_eq!(ore(&galaxy), 94);
        // Turned: the same block. Taken off: nothing back.
        let turned = Kind::Pull.facing([1, 0, 0]);
        galaxy
            .edit_ship_as("Alpha", voxel([2, 0, 0], turned, Some(ship)))
            .unwrap();
        galaxy
            .edit_ship_as("Alpha", voxel([1, 0, 0], 0, Some(ship)))
            .unwrap();
        assert_eq!(ore(&galaxy), 94);
        galaxy.players.get_mut("Alpha").unwrap().ore = 0;
        let refused = galaxy.edit_ship_as("Alpha", voxel([2, 0, 0], 3, Some(ship)));
        assert_eq!(refused, Err(Some(voxel([2, 0, 0], turned, Some(ship)))));
        let refused = galaxy.edit_as("Alpha", voxel([9, 0, 0], 3, None));
        assert_eq!(refused, Err(Some(voxel([9, 0, 0], 0, None))));
        assert!(galaxy.new_drone_as("Alpha", pad(6.0)).is_none());
        // Creative: free.
        assert_eq!(galaxy.set_mode("Alpha", Mode::Creative), Some(Vec::new()));
        galaxy.edit_as("Alpha", voxel([9, 0, 0], 3, None)).unwrap();
        let given = &mut galaxy.players.get_mut("Alpha").unwrap().quests_done;
        given.push("given-first-drone".into());
        assert!(galaxy.new_drone_as("Alpha", pad(6.0)).is_some());
        assert_eq!(
            (ore(&galaxy), galaxy.players["Alpha"].photons),
            (0, 100 + mmo_protocol::quests::pays("first-drone"))
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn who_looks_on_is_unseen_and_touches_nothing() {
        let (dir, mut galaxy) = galaxy("ghost");
        let ships = galaxy.ships.len();
        let (welcome, out, told) = galaxy.arrive("Observer2", false);
        assert_eq!(welcome.mode, Mode::Spectator);
        assert!(out.is_none() && told.is_empty());
        assert_eq!(galaxy.ships.len(), ships, "no ship made for them");
        let (watcher, _) = galaxy.come_aboard("Observer2", false);
        assert!(galaxy.is_ghost(watcher));
        assert_eq!(galaxy.set_mode("Observer2", Mode::Survival), None);
        galaxy.arrive("Alpha", false);
        let (alpha, others) = galaxy.come_aboard("Alpha", false);
        assert!(others.is_empty());
        let edit = voxel([0; 3], 1, None);
        assert!(!galaxy.allows("Observer2", &ClientMessage::Edit { edit }));
        assert!(galaxy.allows("Alpha", &ClientMessage::Edit { edit }));
        galaxy.leave(watcher);
        assert!(galaxy.gone("Observer2").is_empty());
        assert!(!galaxy.players.contains_key(OBSERVER));

        // Another leaves their body where it stands, and is back in it.
        let place = mmo_protocol::Place {
            position: [6.0, 0.0, -79.0],
            heading: 0.0,
            frame: Frame::Station,
            drift: None,
        };
        assert!(galaxy.moved(alpha, "Alpha", place));
        let told = galaxy.set_mode("Alpha", Mode::Spectator).unwrap();
        assert_eq!(told, vec![ServerMessage::Left { presence: alpha }]);
        assert!(galaxy.is_ghost(alpha));
        let told = galaxy.set_mode("Alpha", Mode::Survival).unwrap();
        assert!(matches!(&told[..], [ServerMessage::Joined { place: Some(p), .. }] if *p == place));
        // Gone while looking on: back in their body the next time.
        galaxy.set_mode("Alpha", Mode::Spectator).unwrap();
        galaxy.leave(alpha);
        let (welcome, _, _) = galaxy.arrive("Alpha", false);
        assert_eq!(welcome.mode, Mode::Survival);
        assert_eq!(welcome.place, Some(place));
        std::fs::remove_dir_all(&dir).ok();
    }
}
