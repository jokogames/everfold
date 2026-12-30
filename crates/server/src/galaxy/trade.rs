//! The markets ([`market`]) and what quests pay: photons, minerals, auctions.

use mmo_protocol::market::{self, Deal, GOODS, Good, Lot, Purse};
use mmo_protocol::nav::Frame;
use mmo_protocol::procgen::Rng;
use mmo_protocol::quests::{self, Goal};
use mmo_protocol::{Mode, ServerMessage, givers};

use super::{Galaxy, MAX_QUEST_ID, MAX_QUESTS, MAX_SHIPS, now};

/// How often the traders of the station look at the auctions, seconds, how many lots they have
/// there at most, and how many there may be in all.
const LOOK_EVERY: f64 = 45.0;
const HOUSE_LOTS: usize = 9;
const MAX_LOTS: usize = 400;

impl Galaxy {
    pub fn purse(&self, name: &str) -> Purse {
        self.players
            .get(name)
            .map_or_else(Purse::default, |r| Purse {
                photons: r.photons,
                ore: r.ore,
                goods: r.goods.iter().map(|(g, n)| (*g, *n)).collect(),
            })
    }

    /// Something for a player alone, told with what is next sent to them.
    pub(super) fn tell(&mut self, name: &str, message: ServerMessage) {
        if self.present.values().any(|p| p.name == name && !p.bot) {
            let told = self.told.entry(name.to_string()).or_default();
            if told.len() < 64 {
                told.push(message);
            }
        }
    }

    pub(super) fn tell_purse(&mut self, name: &str) {
        let purse = self.purse(name);
        self.tell(name, ServerMessage::Purse { purse });
    }

    /// What there is to tell a player alone.
    pub fn take_told(&mut self, name: &str) -> Vec<ServerMessage> {
        self.told.remove(name).unwrap_or_default()
    }

    /// A quest a player says is done, or a mark toward one.
    pub fn quest_done(&mut self, name: &str, quest: &str) {
        if let Some(given) = quest.strip_prefix(quests::GIVEN_MARK) {
            if self.before_giver(name, given) {
                self.achieve(name, quest);
            }
            return;
        }
        // (Those of several parts are done with their last one.)
        let parts = quests::quest(quest).is_some_and(|q| matches!(q.goal, Goal::Marks(_)));
        if !quests::seen_by_server(quest) && !parts {
            self.achieve(name, quest);
        }
    }

    /// Whether a player stands before who gives that quest.
    fn before_giver(&self, name: &str, quest: &str) -> bool {
        let Some(giver) = givers::giver_of(quest) else {
            return false;
        };
        let at = mmo_protocol::deck::deck().givers[giver].at;
        self.present.values().any(|p| {
            p.name == name
                && p.frame == Frame::Station
                && p.from[1].abs() < 4.0
                && (p.from[0] - at[0]).hypot(p.from[2] - at[1]) < givers::HEARD
        })
    }

    /// A quest done, or a mark kept, once: what it pays is paid. One that was not given is not
    /// done; but what was found is found.
    pub(super) fn achieve(&mut self, name: &str, id: &str) {
        let Some(record) = self.players.get_mut(name) else {
            return;
        };
        if record.bot
            || id.is_empty()
            || id.len() > MAX_QUEST_ID
            || record.quests_done.len() >= MAX_QUESTS
            || record.quests_done.iter().any(|q| q == id)
        {
            return;
        }
        let has = |id: &str| record.quests_done.iter().any(|q| q == id);
        if quests::quest(id).is_some_and(|q| q.goal != Goal::Sight && !quests::given(q, has)) {
            return;
        }
        record.quests_done.push(id.to_string());
        let paid = quests::pays(id);
        record.photons += paid;
        self.dirty = true;
        self.tell(
            name,
            ServerMessage::Done {
                quest: id.to_string(),
                paid,
            },
        );
        if paid > 0 {
            self.tell_purse(name);
        }
        self.settle_quests(name);
    }

    /// The quests of several parts that are all done now, done.
    pub(super) fn settle_quests(&mut self, name: &str) {
        let Some(record) = self.players.get(name) else {
            return;
        };
        let done: Vec<&str> = quests::all()
            .filter(|q| !record.quests_done.iter().any(|d| d == q.id))
            .filter(|q| quests::given(q, |id| record.quests_done.iter().any(|d| d == id)))
            .filter(|q| {
                quests::progress(q, record.quests_done.iter().map(String::as_str))
                    .is_some_and(|(done, wanted)| done >= wanted)
            })
            .map(|q| q.id)
            .collect();
        for id in done {
            self.achieve(name, id);
        }
    }

    /// A mark toward a quest, by its number: none once that quest is done.
    pub(super) fn mark(&mut self, name: &str, mark: &str, number: u64, quest: &str) {
        let done = self
            .players
            .get(name)
            .is_none_or(|r| r.quests_done.iter().any(|q| q == quest));
        if !done {
            self.achieve(name, &format!("{mark}{number}"));
        }
    }

    /// The system whose market a player is at.
    fn at_market(&self, presence: u64, name: &str) -> Option<usize> {
        let flown = self
            .pilots
            .iter()
            .find(|(_, p)| *p == name)
            .map(|(id, _)| id);
        if let Some(id) = flown {
            let place = self.ships.get(id)?.place;
            let away = self
                .flights
                .get(id)
                .is_some_and(|f| self.time() < f.arrives);
            return market::market_at(&self.nav, place.frame, place.position, true)
                .filter(|_| !away);
        }
        let here = self.present.get(&presence)?;
        market::market_at(&self.nav, here.frame, here.from, false)
    }

    /// What a player asks at the market they are at: the auctions as they are then, and whether it
    /// was done; what is to be told to everyone. None when they are at no market.
    pub fn deal(
        &mut self,
        presence: u64,
        name: &str,
        deal: Deal,
    ) -> Option<(ServerMessage, Option<ServerMessage>)> {
        let system = self.at_market(presence, name)?;
        let post = mmo_protocol::universe::stable_system(system);
        self.mark(name, quests::POST_MARK, post, quests::POSTS);
        let mut told = None;
        let done = match deal {
            Deal::Look => Some(()),
            // (What costs nothing to make is not sold.)
            _ if self.mode(name) != Mode::Survival => None,
            deal => self.trade(name, system, deal, &mut told),
        };
        if done.is_some() && deal != Deal::Look {
            self.dirty = true;
            self.tell_purse(name);
        }
        let lots = self.lots.clone();
        let done = done.is_some();
        Some((ServerMessage::Market { lots, done }, told))
    }

    fn trade(
        &mut self,
        name: &str,
        system: usize,
        deal: Deal,
        told: &mut Option<ServerMessage>,
    ) -> Option<()> {
        let time = self.time();
        match deal {
            Deal::Look => {}
            Deal::Sell { good, count } => {
                self.take(name, good, count)?;
                let record = self.players.get_mut(name)?;
                record.photons += market::sold_for(system, good, count, time);
                self.achieve(name, quests::FIRST_SALE);
            }
            Deal::Buy { good, count } => {
                self.room_for(name, good, count)?;
                self.spend(name, market::bought_for(system, good, count, time))?;
                self.give(name, good, count);
            }
            Deal::Offer { good, count, price } => {
                let theirs = self.lots.iter().filter(|l| l.seller == name).count();
                if theirs >= market::MOST_LOTS
                    || self.lots.len() >= MAX_LOTS
                    || !(1..=market::DEAREST).contains(&price)
                {
                    return None;
                }
                self.take(name, good, count)?;
                self.offer(name.to_string(), good, count, price);
                self.achieve(name, quests::LOT);
            }
            Deal::Withdraw { lot } => {
                let i = (self.lots.iter()).position(|l| l.id == lot && l.seller == name)?;
                let lot = self.lots.remove(i);
                self.give(name, lot.good, lot.count);
            }
            Deal::Take { lot } => {
                let i = (self.lots.iter()).position(|l| l.id == lot && l.seller != name)?;
                let lot = self.lots[i].clone();
                self.room_for(name, lot.good, lot.count)?;
                self.spend(name, lot.price)?;
                self.give(name, lot.good, lot.count);
                *told = self.sold(i);
            }
        }
        Some(())
    }

    fn offer(&mut self, seller: String, good: Good, count: u64, price: u64) {
        let id = self.next_lot.max(1);
        self.next_lot = id + 1;
        self.lots.push(Lot {
            id,
            seller,
            good,
            count,
            price,
        });
    }

    /// A lot taken: its seller paid, what is to be told of it.
    fn sold(&mut self, i: usize) -> Option<ServerMessage> {
        let lot = self.lots.remove(i);
        self.dirty = true;
        let record = self.players.get_mut(&lot.seller)?;
        record.photons += lot.price;
        let purse = self.purse(&lot.seller);
        Some(ServerMessage::Sold { lot, purse })
    }

    /// So many of a good taken from what a player has, if they have that many.
    fn take(&mut self, name: &str, good: Good, count: u64) -> Option<()> {
        let record = self.players.get_mut(name)?;
        let held = match good {
            Good::Ore => &mut record.ore,
            _ => record.goods.get_mut(&good)?,
        };
        if count == 0 {
            return None;
        }
        *held = held.checked_sub(count)?;
        Some(())
    }

    fn give(&mut self, name: &str, good: Good, count: u64) {
        if let Some(record) = self.players.get_mut(name) {
            match good {
                Good::Ore => record.ore += count,
                _ => *record.goods.entry(good).or_default() += count,
            }
        }
    }

    fn room_for(&self, name: &str, good: Good, count: u64) -> Option<()> {
        let held = self.purse(name).has(good);
        (count > 0 && held.checked_add(count)? <= good.most()).then_some(())
    }

    fn spend(&mut self, name: &str, photons: u64) -> Option<()> {
        let record = self.players.get_mut(name)?;
        record.photons = record.photons.checked_sub(photons)?;
        Some(())
    }

    /// The traders of the station at the auctions, now and then: they offer a few lots, and take
    /// one a player offers at a fair price. What to tell everyone.
    pub fn tick_market(&mut self) -> Option<ServerMessage> {
        let time = self.time();
        if time < self.trading {
            return None;
        }
        self.trading = time + LOOK_EVERY;
        // (Nobody there: nothing to do it for.)
        if !self.present.values().any(|p| !p.bot) {
            return None;
        }
        let mut rng = Rng::new(now().to_bits() ^ self.next_lot);
        let by_house = |g: &Self, l: &Lot| g.players.get(&l.seller).is_none_or(|r| r.bot);
        let fair: Vec<usize> = (0..self.lots.len())
            .filter(|i| {
                let lot = &self.lots[*i];
                !by_house(self, lot)
                    && lot.price as f64 <= lot.good.worth() * lot.count as f64 * 1.2
            })
            .collect();
        if !fair.is_empty() && rng.unit() < 0.5 {
            return self.sold(*rng.pick(&fair));
        }
        let house: Vec<usize> = (0..self.lots.len())
            .filter(|i| by_house(self, &self.lots[*i]))
            .collect();
        if house.len() >= HOUSE_LOTS {
            // Its oldest one goes, for another to come.
            self.lots.remove(house[0]);
        }
        let traders: Vec<String> = (self.players.iter())
            .filter(|(_, r)| r.bot)
            .map(|(name, _)| name.clone())
            .collect();
        let seller = if traders.is_empty() {
            "Comptoir".to_string()
        } else {
            rng.pick(&traders).clone()
        };
        let good = *rng.pick(&GOODS);
        let count = match good {
            Good::Ore => 50 * (1 + rng.next_u64() % 10),
            _ => 3 + rng.next_u64() % 22,
        };
        let price = good.worth() * count as f64 * rng.range64(0.75, 1.3);
        self.offer(seller, good, count, (price.round() as u64).max(1));
        self.dirty = true;
        None
    }

    /// The seed set in the ground there, by who was given it, once: the tree that grew.
    pub fn sow(&mut self, presence: u64, name: &str, frame: Frame) -> Option<u64> {
        let record = self.players.get(name)?;
        let has = |id: &str| record.quests_done.iter().any(|q| q == id);
        let flying = self.pilots.values().any(|p| p == name);
        if !has(quests::CONTACT)
            || has(quests::SEED)
            || flying
            || self.ships.len() >= MAX_SHIPS
            || !self.on_ground_near(presence, frame, 0.0)
        {
            return None;
        }
        if let Frame::Ground { body, .. } = frame
            && self.is_kept_from(name, What::Build, body)
        {
            return None;
        }
        let voxels = quests::tree(self.next_ship ^ 0x5eed).into_iter().collect();
        let id = self.stand(format!("Arbre de {name}"), name, frame, voxels);
        self.ships.get_mut(&id)?.tree = true;
        self.achieve(name, quests::SEED);
        Some(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn galaxy(name: &str) -> (std::path::PathBuf, Galaxy) {
        let dir = std::env::temp_dir().join(format!("mmo-trade-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        let galaxy = Galaxy::load_or_create(&dir, "test", 1).unwrap();
        (dir, galaxy)
    }

    /// Someone standing at a counter of the station.
    fn at_counter(galaxy: &mut Galaxy, name: &str) -> u64 {
        galaxy.arrive(name, false);
        let (presence, _) = galaxy.come_aboard(name, false);
        galaxy.present.get_mut(&presence).unwrap().from = market::COUNTERS[0];
        presence
    }

    fn asked(galaxy: &mut Galaxy, presence: u64, name: &str, deal: Deal) -> bool {
        match galaxy.deal(presence, name, deal) {
            Some((ServerMessage::Market { done, .. }, _)) => done,
            other => panic!("{other:?}"),
        }
    }

    /// A quest given, wherever one is.
    fn give(galaxy: &mut Galaxy, name: &str, quest: &str) {
        let given = format!("{}{quest}", quests::GIVEN_MARK);
        galaxy
            .players
            .get_mut(name)
            .unwrap()
            .quests_done
            .push(given);
    }

    #[test]
    fn nothing_is_done_that_was_not_given_by_someone_there() {
        let (dir, mut galaxy) = galaxy("givers");
        let (welcome, ..) = galaxy.arrive("Alpha", false);
        assert!(welcome.quests_done.is_empty());
        let (a, _) = galaxy.come_aboard("Alpha", false);
        let has = |g: &Galaxy, id: &str| g.players["Alpha"].quests_done.iter().any(|q| q == id);
        galaxy.quest_done("Alpha", quests::REACH_SHIP);
        assert!(!has(&galaxy, quests::REACH_SHIP));
        // What is found is found, given or not; and the five metals count.
        galaxy.quest_done("Alpha", "sight-clock");
        assert!(has(&galaxy, "sight-clock"));
        for metal in 0..5 {
            galaxy.mark("Alpha", quests::COLOR_MARK, metal, quests::COLORS);
        }
        assert!(!has(&galaxy, quests::COLORS));
        let photons = galaxy.purse("Alpha").photons;
        let colors = "given-five-ores";
        galaxy.quest_done("Alpha", colors);
        assert!(!has(&galaxy, colors), "nobody is there to give it");
        let giver = givers::giver_of(quests::COLORS).unwrap();
        let [x, z] = mmo_protocol::deck::deck().givers[giver].at;
        galaxy.present.get_mut(&a).unwrap().from = [x + 2.0, 0.0, z];
        galaxy.quest_done("Alpha", colors);
        assert!(has(&galaxy, colors) && has(&galaxy, quests::COLORS));
        let paid = quests::pays(quests::COLORS);
        assert_eq!(galaxy.purse("Alpha").photons, photons + paid);
        // Nobody gives the others from there, nor what does not exist.
        for other in ["given-reach-ship", "given-wonders", "given-nothing"] {
            galaxy.quest_done("Alpha", other);
            assert!(!has(&galaxy, other), "{other}");
        }
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn one_buys_and_sells_what_one_has() {
        let (dir, mut galaxy) = galaxy("counter");
        let a = at_counter(&mut galaxy, "Alpha");
        give(&mut galaxy, "Alpha", quests::FIRST_SALE);
        let good = Good::Iron;
        assert!(asked(&mut galaxy, a, "Alpha", Deal::Buy { good, count: 5 }));
        let purse = galaxy.purse("Alpha");
        assert_eq!(purse.has(good), 5);
        assert!(purse.photons < 100);
        assert!(!asked(
            &mut galaxy,
            a,
            "Alpha",
            Deal::Buy { good, count: 100 }
        ));
        assert!(!asked(
            &mut galaxy,
            a,
            "Alpha",
            Deal::Sell { good, count: 6 }
        ));
        assert!(!asked(
            &mut galaxy,
            a,
            "Alpha",
            Deal::Sell { good, count: 0 }
        ));
        assert_eq!(galaxy.purse("Alpha"), purse);
        assert!(asked(
            &mut galaxy,
            a,
            "Alpha",
            Deal::Sell { good, count: 5 }
        ));
        let after = galaxy.purse("Alpha");
        // (The first sale is a quest, and pays.)
        assert!(after.photons > purse.photons + quests::pays(quests::FIRST_SALE));
        assert!(after.photons < 100 + quests::pays(quests::FIRST_SALE));
        let told = galaxy.take_told("Alpha");
        assert!(told.contains(&ServerMessage::Done {
            quest: quests::FIRST_SALE.into(),
            paid: 40
        }));
        // Away from any counter, nothing; nor in creative.
        galaxy.set_mode("Alpha", Mode::Creative);
        assert!(!asked(
            &mut galaxy,
            a,
            "Alpha",
            Deal::Sell {
                good: Good::Ore,
                count: 1
            }
        ));
        galaxy.present.get_mut(&a).unwrap().from = [0.0; 3];
        assert!(galaxy.deal(a, "Alpha", Deal::Look).is_none());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_lot_goes_from_one_to_the_other_and_is_kept() {
        let (dir, mut galaxy) = galaxy("auction");
        let a = at_counter(&mut galaxy, "Alpha");
        let offer = Deal::Offer {
            good: Good::Ore,
            count: 60,
            price: 80,
        };
        assert!(asked(&mut galaxy, a, "Alpha", offer));
        assert!(!asked(&mut galaxy, a, "Alpha", offer), "only 40 left");
        let lot = galaxy.lots[0].id;
        assert!(!asked(&mut galaxy, a, "Alpha", Deal::Take { lot }));
        // Its seller gone, and the server started again.
        galaxy.leave(a);
        galaxy.save().unwrap();
        let mut galaxy = Galaxy::load_or_create(&dir, "test", 1).unwrap();
        let before = galaxy.purse("Alpha").photons;
        let b = at_counter(&mut galaxy, "Beta");
        let (_, told) = galaxy.deal(b, "Beta", Deal::Take { lot }).unwrap();
        let Some(ServerMessage::Sold { lot: sold, purse }) = told else {
            panic!("{told:?}");
        };
        assert_eq!(
            (sold.seller.as_str(), purse.photons),
            ("Alpha", before + 80)
        );
        let beta = galaxy.purse("Beta");
        assert_eq!((beta.ore, beta.photons), (160, 20));
        assert!(galaxy.lots.is_empty());
        // Taken back.
        let good = Good::Ore;
        let offer = Deal::Offer {
            good,
            count: 160,
            price: 1,
        };
        assert!(asked(&mut galaxy, b, "Beta", offer));
        let lot = galaxy.lots[0].id;
        assert!(asked(&mut galaxy, b, "Beta", Deal::Withdraw { lot }));
        assert_eq!(galaxy.purse("Beta").ore, 160);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn the_house_offers_lots_and_takes_the_fair_ones() {
        let (dir, mut galaxy) = galaxy("house");
        let a = at_counter(&mut galaxy, "Alpha");
        for (count, price) in [(50, 40), (50, 5_000)] {
            let good = Good::Ore;
            assert!(asked(
                &mut galaxy,
                a,
                "Alpha",
                Deal::Offer { good, count, price }
            ));
        }
        let mut sold = 0;
        for _ in 0..80 {
            galaxy.trading = 0.0;
            sold += usize::from(galaxy.tick_market().is_some());
        }
        assert_eq!(sold, 1);
        let mine = galaxy.lots.iter().filter(|l| l.seller == "Alpha").count();
        assert_eq!((mine, galaxy.lots.len()), (1, 1 + HOUSE_LOTS));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_quest_of_several_parts_is_done_with_the_last() {
        let (dir, mut galaxy) = galaxy("quests");
        galaxy.arrive("Alpha", false);
        galaxy.come_aboard("Alpha", false);
        give(&mut galaxy, "Alpha", quests::REACH_SHIP);
        let has = |g: &Galaxy, id: &str| g.players["Alpha"].quests_done.iter().any(|q| q == id);
        for claimed in [quests::CONTACT, quests::FIRST_SALE, "ground-1"] {
            galaxy.quest_done("Alpha", claimed);
            assert!(!has(&galaxy, claimed), "{claimed}");
        }
        for part in ["met-beat", "met-eye", "met-eye", "met-garden"] {
            assert!(!has(&galaxy, quests::CONTACT));
            galaxy.quest_done("Alpha", part);
        }
        assert!(has(&galaxy, quests::CONTACT));
        assert_eq!(
            galaxy.purse("Alpha").photons,
            100 + quests::pays(quests::CONTACT)
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn the_seed_grows_once_for_who_was_given_it() {
        let (dir, mut galaxy) = galaxy("seed");
        galaxy.arrive("Alpha", false);
        let (a, _) = galaxy.come_aboard("Alpha", false);
        let ground = mmo_protocol::town::placed().frame;
        let here = galaxy.present.get_mut(&a).unwrap();
        here.frame = ground;
        here.from = [0.0; 3];
        give(&mut galaxy, "Alpha", quests::REACH_SHIP);
        assert!(galaxy.sow(a, "Alpha", ground).is_none());
        for part in ["met-beat", "met-eye", "met-garden"] {
            galaxy.quest_done("Alpha", part);
        }
        assert!(galaxy.sow(a, "Alpha", Frame::Station).is_none());
        let tree = galaxy.sow(a, "Alpha", ground).unwrap();
        assert!(galaxy.ships[&tree].voxels.len() > 500);
        assert!(galaxy.sow(a, "Alpha", ground).is_none());
        // It is kept, and leaves room for as many bases.
        galaxy.save().unwrap();
        let read = Galaxy::load_or_create(&dir, "test", 1).unwrap();
        assert!(read.ships[&tree].tree && read.ships[&tree].base);
        std::fs::remove_dir_all(&dir).ok();
    }
}
