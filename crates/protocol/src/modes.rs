//! How one plays: survival, where building is paid for with ore; creative, where it is free but
//! nothing is traded; spectator, where one goes anywhere, unseen, and changes nothing.
//!
//! Three names are kept for trying the game, with or without a number behind them (`Testing`,
//! `Testing7`): whoever takes one is made anew each time they come, and nothing of them is kept.

use serde::{Deserialize, Serialize};

use crate::logic;

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    #[default]
    Survival,
    Creative,
    Spectator,
}

pub const MODES: [Mode; 3] = [Mode::Survival, Mode::Creative, Mode::Spectator];

impl Mode {
    pub fn name(self, french: bool) -> &'static str {
        match (self, french) {
            (Mode::Survival, false) => "Survival",
            (Mode::Survival, true) => "Survie",
            (Mode::Creative, false) => "Creative",
            (Mode::Creative, true) => "Créatif",
            (Mode::Spectator, false) => "Spectator",
            (Mode::Spectator, true) => "Spectateur",
        }
    }
}

/// The name of the player kept for tests: they start deep in the station, their ship on its pad.
pub const TESTING: &str = "Testing";

/// The name of the player who starts on their own platform round TRAPPIST-1 e
/// ([`crate::platform`]), their ship beside them.
pub const SPECIAL: &str = "Special";

/// The name of the player who only looks.
pub const OBSERVER: &str = "Observer";

/// Who a name kept for trying the game stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tester {
    Testing,
    Special,
    Observer,
}

impl Tester {
    /// The mode they start in.
    pub fn mode(self) -> Mode {
        match self {
            Tester::Testing => Mode::Survival,
            Tester::Special => Mode::Creative,
            Tester::Observer => Mode::Spectator,
        }
    }
}

/// Whether a name is one of those kept for trying the game, a number behind it or not.
pub fn tester(name: &str) -> Option<Tester> {
    [
        (TESTING, Tester::Testing),
        (SPECIAL, Tester::Special),
        (OBSERVER, Tester::Observer),
    ]
    .into_iter()
    .find(|(kept, _)| {
        name.strip_prefix(kept)
            .is_some_and(|rest| rest.chars().all(|c| c.is_ascii_digit()))
    })
    .map(|(_, who)| who)
}

/// What a new player has at first: ore to build with, and photons.
pub const FIRST_ORE: u64 = 100;
pub const FIRST_PHOTONS: u64 = 100;

/// What a whole mining drone costs in survival, photons.
pub const DRONE_PRICE: u64 = 400;

/// The ore it takes to place a voxel in survival (taking one off gives nothing back).
pub fn cost(voxel: u8) -> u64 {
    match voxel {
        0 => 0,
        v if logic::Kind::of(v).is_some() => 5,
        _ => 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_names_kept_for_trying_the_game() {
        assert_eq!(tester("Testing"), Some(Tester::Testing));
        assert_eq!(tester("Testing42"), Some(Tester::Testing));
        assert_eq!(tester("Special3"), Some(Tester::Special));
        assert_eq!(tester("Observer"), Some(Tester::Observer));
        for other in ["Tester", "Testing-1", "TestingBob", "testing", "MySpecial"] {
            assert_eq!(tester(other), None, "{other}");
        }
        assert_eq!(Tester::Special.mode(), Mode::Creative);
    }

    #[test]
    fn a_logic_block_costs_more() {
        assert_eq!(cost(0), 0);
        assert_eq!(cost(1), 1);
        assert_eq!(cost(logic::Kind::Pull.paint()), 5);
    }
}
