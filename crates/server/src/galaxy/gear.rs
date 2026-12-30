//! What a player digs with, bettered ([`gear`]): paid for in what they dug, wherever they are.

use mmo_protocol::gear::{self, Gear, Piece};
use mmo_protocol::market::Good;
use mmo_protocol::{Mode, ServerMessage};

use super::Galaxy;

impl Galaxy {
    /// What a player digs with; who does not play survival has the best.
    pub fn gear(&self, name: &str) -> Gear {
        if self.mode(name) != Mode::Survival {
            let most = gear::MOST;
            return Gear {
                pick: most,
                laser: most,
                suit: most,
                scanner: most,
            };
        }
        self.players.get(name).map(|r| r.gear).unwrap_or_default()
    }

    /// A piece bettered by one, when they have what it asks for.
    pub fn better(&mut self, name: &str, piece: Piece) {
        let goods = self.purse(name).goods;
        let survival = self.mode(name) == Mode::Survival;
        if let Some(record) = self.players.get_mut(name).filter(|_| survival)
            && let Some(asks) = gear::price(piece, record.gear.of(piece))
            && asks.iter().all(|ask| ask.held(&goods) >= ask.count)
        {
            for ask in asks {
                let mut left = ask.count;
                while left > 0 {
                    // (What they have the most of goes first.)
                    let most: Option<(&Good, &mut u64)> = (record.goods.iter_mut())
                        .filter(|(good, _)| ask.any.contains(good))
                        .max_by_key(|(_, n)| **n);
                    let Some((_, held)) = most.filter(|(_, n)| **n > 0) else {
                        break;
                    };
                    *held -= 1;
                    left -= 1;
                }
            }
            record.goods.retain(|_, n| *n > 0);
            record.gear.better(piece);
            self.dirty = true;
            self.tell_purse(name);
        }
        // (Told whatever came of it.)
        let gear = self.gear(name);
        self.tell(name, ServerMessage::Gear { gear });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pick_is_bettered_with_what_one_dug() {
        let dir = std::env::temp_dir().join(format!("mmo-gear-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        let mut galaxy = Galaxy::load_or_create(&dir, "test", 1).unwrap();
        galaxy.arrive("Miner", false);
        galaxy.come_aboard("Miner", false);
        galaxy.better("Miner", Piece::Pick);
        assert_eq!(galaxy.gear("Miner"), Gear::default());
        // Any of the metals, taken together.
        let goods = [(Good::Iron, 20), (Good::Nickel, 12), (Good::Gold, 2)];
        galaxy.players.get_mut("Miner").unwrap().goods = goods.into();
        galaxy.better("Miner", Piece::Pick);
        assert_eq!(galaxy.gear("Miner").pick, 1);
        let left = galaxy.purse("Miner").goods;
        assert_eq!(left.iter().map(|(_, n)| n).sum::<u64>(), 4);
        assert!(left.contains(&(Good::Gold, 2)));
        galaxy.better("Miner", Piece::Pick);
        assert_eq!(galaxy.gear("Miner").pick, 1);
        galaxy.save().unwrap();
        drop(galaxy);
        let mut again = Galaxy::load_or_create(&dir, "test", 1).unwrap();
        assert_eq!(again.gear("Miner").pick, 1);
        again.set_mode("Miner", Mode::Creative);
        assert_eq!(again.gear("Miner").suit, gear::MOST);
        std::fs::remove_dir_all(dir).ok();
    }
}
