//! What one digs with, bettered with what one digs: the pick, the hand laser, the suit and the
//! scanner, three times each. Each step asks for minerals found a little deeper than the last.

use serde::{Deserialize, Serialize};

use crate::dig::Tool;
use crate::market::Good;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Piece {
    Pick,
    Laser,
    Suit,
    Scanner,
}

pub const PIECES: [Piece; 4] = [Piece::Pick, Piece::Laser, Piece::Suit, Piece::Scanner];

/// How many times each may be bettered.
pub const MOST: u8 = 3;

/// How far each of a player's is, from 0 to [`MOST`].
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Gear {
    pub pick: u8,
    pub laser: u8,
    pub suit: u8,
    pub scanner: u8,
}

impl Gear {
    pub fn of(&self, piece: Piece) -> u8 {
        match piece {
            Piece::Pick => self.pick,
            Piece::Laser => self.laser,
            Piece::Suit => self.suit,
            Piece::Scanner => self.scanner,
        }
    }

    pub fn better(&mut self, piece: Piece) {
        let level = match piece {
            Piece::Pick => &mut self.pick,
            Piece::Laser => &mut self.laser,
            Piece::Suit => &mut self.suit,
            Piece::Scanner => &mut self.scanner,
        };
        *level = (*level + 1).min(MOST);
    }

    /// Seconds between two strokes of a tool.
    pub fn pace(&self, tool: Tool) -> f64 {
        let level = match tool {
            Tool::Pick => self.pick,
            Tool::Laser => self.laser,
            Tool::Ship | Tool::Fallen => 0,
        };
        tool.pace() * [1.0, 0.84, 0.7, 0.58][usize::from(level.min(MOST))]
    }

    /// How much deeper one goes before the rock is too much, metres; and of what wears the suit,
    /// the share that still does.
    pub fn deeper(&self) -> f64 {
        [0.0, 6.0, 13.0, 21.0][usize::from(self.suit.min(MOST))]
    }

    pub fn spared(&self) -> f64 {
        [1.0, 0.85, 0.7, 0.55][usize::from(self.suit.min(MOST))]
    }

    /// How far the scanner hears through the rock, metres.
    pub fn hears(&self) -> f64 {
        [26.0, 38.0, 52.0, 70.0][usize::from(self.scanner.min(MOST))]
    }
}

/// What a piece asks for, to be bettered from the level it is at; none when it is at its best. Every
/// good of a step may be any one of its kind: worlds do not all have the same.
pub fn price(piece: Piece, level: u8) -> Option<[Ask; 2]> {
    let hard = Ask::new(
        &[Good::Iron, Good::Nickel, Good::Titanium],
        [12, 30, 60],
        level,
    );
    let clear = Ask::new(
        &[Good::Copper, Good::Ice, Good::Salt, Good::Opal],
        [10, 24, 48],
        level,
    );
    let warm = Ask::new(
        &[Good::Graphite, Good::Tholin, Good::Gypsum, Good::Sulfur],
        [10, 24, 48],
        level,
    );
    let rare = Ask::new(
        &[
            Good::Gold,
            Good::Cobalt,
            Good::Platinum,
            Good::Iridium,
            Good::Diamond,
            Good::Peridot,
        ],
        [0, 6, 18],
        level,
    );
    let first = match piece {
        Piece::Pick => hard?,
        Piece::Laser | Piece::Scanner => clear?,
        Piece::Suit => warm?,
    };
    Some([first, rare?])
}

/// So many of any of these goods, taken together.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ask {
    pub any: &'static [Good],
    pub count: u64,
}

impl Ask {
    fn new(any: &'static [Good], counts: [u64; 3], level: u8) -> Option<Self> {
        let count = *counts.get(usize::from(level))?;
        Some(Ask { any, count })
    }

    /// How many of them there are among one's goods.
    pub fn held(&self, goods: &[(Good, u64)]) -> u64 {
        (goods.iter())
            .filter(|(good, _)| self.any.contains(good))
            .map(|(_, n)| n)
            .sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_step_is_worth_more_and_asks_for_more() {
        for piece in PIECES {
            assert!(price(piece, MOST).is_none());
            for level in 1..MOST {
                let sum = |level| price(piece, level).unwrap().map(|a| a.count);
                assert!(sum(level)[0] > sum(level - 1)[0] && sum(level)[1] > sum(level - 1)[1]);
            }
            let mut gear = Gear::default();
            for _ in 0..5 {
                gear.better(piece);
            }
            assert_eq!(gear.of(piece), MOST);
        }
        let best = Gear {
            pick: 3,
            laser: 3,
            suit: 3,
            scanner: 3,
        };
        let plain = Gear::default();
        assert!(best.pace(Tool::Pick) < plain.pace(Tool::Pick));
        assert_eq!(best.pace(Tool::Ship), plain.pace(Tool::Ship));
        assert!(best.deeper() > plain.deeper() && best.hears() > plain.hears());
    }
}
