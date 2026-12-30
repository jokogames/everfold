//! The fronts: places two sides fight over, all the time, whether a player is there or not. Each
//! has its beacon, its battle a little way from where ships arrive, and a line that moves: with the
//! tide of the war, the same for everyone, and with every ship shot down there. A line pushed to
//! its end, the place changes hands, and the war starts again from there.
//!
//! Players enlist with one of the powers, or fight for nobody. The Torn take no one in, and shoot
//! at everyone.

use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

use crate::arms::Side;
use crate::nav::{Frame, Nav};

pub struct Front {
    /// Its beacon, by its English name.
    pub beacon: &'static str,
    /// Who held it when the war began, and who wants it.
    pub sides: [Side; 2],
    /// Why.
    pub story: (&'static str, &'static str),
}

pub const FRONTS: [Front; 6] = [
    Front {
        beacon: "Main belt",
        sides: [Side::Sol, Side::Torn],
        story: (
            "The miners' road to the station. The Torn strip the convoys here.",
            "La route des mineurs vers la station. Les Déchirés y dépouillent les convois.",
        ),
    },
    Front {
        beacon: "Jupiter's Trojans",
        sides: [Side::Sol, Side::Proxima],
        story: (
            "Whoever holds the Trojans watches the portal. Neither side calls it a war.",
            "Qui tient les Troyens surveille le portail. Aucun des deux camps ne parle de guerre.",
        ),
    },
    Front {
        beacon: "Kuiper belt",
        sides: [Side::Torn, Side::Sol],
        story: (
            "The Torn sew their ships back together in the ice, where nobody looked for them.",
            "Les Déchirés recousent leurs vaisseaux dans la glace, là où nul ne les cherchait.",
        ),
    },
    Front {
        beacon: "Proxima c (candidate)",
        sides: [Side::Proxima, Side::Torn],
        story: (
            "Recruits of the Command earn their vote here, or do not come back.",
            "Les recrues du Commandement gagnent ici leur droit de vote, ou ne rentrent pas.",
        ),
    },
    Front {
        beacon: "TRAPPIST-1 h",
        sides: [Side::Merry, Side::Proxima],
        story: (
            "The Command wants the ice; the festival committee wants its ice cubes. It is worse \
             than it sounds.",
            "Le Commandement veut la glace, le comité des fêtes ses glaçons. C'est plus grave que \
             ça n'en a l'air.",
        ),
    },
    Front {
        beacon: "TRAPPIST-1 g",
        sides: [Side::Merry, Side::Torn],
        story: (
            "The monks of the far shore ring their bells when the Torn are sighted.",
            "Les moines de l'autre rive sonnent les cloches quand paraissent les Déchirés.",
        ),
    },
];

/// Where the battle is in a front's frame, and how wide it is, metres.
pub const MIDDLE: [f32; 3] = [0.0, 400.0, -4_000.0];
pub const WIDE: f32 = 2_500.0;

/// The beacons of the fronts, in their order.
pub fn beacons(nav: &Nav) -> &'static [Option<u32>] {
    static AT: OnceLock<Vec<Option<u32>>> = OnceLock::new();
    AT.get_or_init(|| {
        FRONTS
            .iter()
            .map(|f| {
                (nav.beacons.iter().position(|b| b.en == f.beacon)).map(|i| i as u32)
            })
            .collect()
    })
}

/// The front a frame is on, by its number.
pub fn at(nav: &Nav, frame: Frame) -> Option<usize> {
    let Frame::Beacon(id) = frame else {
        return None;
    };
    beacons(nav).iter().position(|b| *b == Some(id))
}

/// How a front is.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Line {
    /// Whether it is in the hands of the second of its sides.
    #[serde(default)]
    pub taken: bool,
    /// How far who holds it is from losing it: 1, all theirs; 0, lost.
    pub held: f32,
}

impl Default for Line {
    fn default() -> Self {
        Line {
            taken: false,
            held: 0.65,
        }
    }
}

/// What one ship shot down moves a line, and one shot down by a player.
pub const PUSH: f32 = 0.008;
pub const PUSH_BY_PLAYER: f32 = 0.02;

impl Line {
    pub fn holder(&self, front: usize) -> Side {
        FRONTS[front].sides[usize::from(self.taken)]
    }

    pub fn attacker(&self, front: usize) -> Side {
        FRONTS[front].sides[usize::from(!self.taken)]
    }

    /// Pushed for a side, by so much: whether the place just changed hands.
    pub fn push(&mut self, front: usize, side: Side, much: f32) -> bool {
        if side == self.holder(front) {
            self.held = (self.held + much).min(1.0);
        } else if side == self.attacker(front) {
            self.held -= much;
        }
        if self.held > 0.0 {
            return false;
        }
        self.taken = !self.taken;
        self.held = 0.4;
        true
    }
}

/// How the war goes on without anyone, at a time of the universe's clock: what the line of a front
/// moves each second, for its first side. It comes and goes over hours, each front at its own pace.
pub fn tide(front: usize, time: f64) -> f32 {
    let k = front as f64;
    let slow = (time / (5_400.0 + 1_300.0 * k) * std::f64::consts::TAU + k * 2.1).sin();
    let quick = (time / (1_700.0 + 370.0 * k) * std::f64::consts::TAU + k).sin();
    ((slow + 0.6 * quick) * 0.000_25) as f32
}

/// The ranks one goes up by fighting for a side: from how much merit, and their names.
pub const RANKS: [(u32, &str, &str); 7] = [
    (0, "Recruit", "Recrue"),
    (5, "Pilot", "Pilote"),
    (20, "Wingman", "Ailier"),
    (50, "Flight leader", "Chef de patrouille"),
    (120, "Captain", "Capitaine"),
    (260, "Commander", "Commandant"),
    (600, "Admiral", "Amiral"),
];

pub fn rank(merit: u32) -> usize {
    RANKS.iter().rposition(|r| merit >= r.0).unwrap_or(0)
}

pub fn rank_name(merit: u32, french: bool) -> &'static str {
    let (_, en, fr) = RANKS[rank(merit)];
    if french { fr } else { en }
}

/// The photons a side pays for a ship shot down, by rank; and those who fight for nobody.
pub fn pay(merit: Option<u32>) -> u64 {
    merit.map_or(30, |m| 40 + 12 * rank(m) as u64)
}

/// Merit for a ship of the war shot down, and for another player's.
pub const MERIT: u32 = 1;
pub const MERIT_FOR_PLAYER: u32 = 4;
/// Seconds before the same player shot down again counts again.
pub const SAME_AGAIN: f64 = 600.0;

/// Whether someone who fights for a side (or nobody) is a foe of a side's ships.
pub fn foes(of: Side, other: Option<Side>, front: Option<usize>) -> bool {
    match other {
        Some(other) if other == of => false,
        _ if of == Side::Torn => true,
        Some(Side::Torn) => true,
        Some(other) => front.is_some_and(|f| {
            FRONTS[f].sides.contains(&of) && FRONTS[f].sides.contains(&other)
        }),
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_front_is_somewhere() {
        let nav = Nav::new();
        for (f, at_beacon) in FRONTS.iter().zip(beacons(&nav)) {
            assert!(at_beacon.is_some(), "{}", f.beacon);
            assert_ne!(f.sides[0], f.sides[1]);
        }
        let id = beacons(&nav)[2].unwrap();
        assert_eq!(at(&nav, Frame::Beacon(id)), Some(2));
        assert_eq!(at(&nav, Frame::Station), None);
    }

    #[test]
    fn a_line_pushed_to_its_end_changes_hands() {
        let mut line = Line::default();
        assert_eq!(line.holder(0), Side::Sol);
        assert!(!line.push(0, Side::Merry, 5.0), "not their war");
        let mut pushes = 0;
        while !line.push(0, Side::Torn, PUSH_BY_PLAYER) {
            pushes += 1;
        }
        assert!((20..60).contains(&pushes), "{pushes}");
        assert_eq!((line.holder(0), line.attacker(0)), (Side::Torn, Side::Sol));
        line.push(0, Side::Torn, 9.0);
        assert_eq!(line.held, 1.0);
    }

    #[test]
    fn the_war_goes_on_by_itself_and_never_runs_away() {
        for front in 0..FRONTS.len() {
            let mut line = Line::default();
            let mut turns = 0;
            for minute in 0..60 * 24 * 7 {
                let push = tide(front, f64::from(minute) * 60.0) * 60.0;
                let side = FRONTS[front].sides[usize::from(push < 0.0)];
                turns += i32::from(line.push(front, side, push.abs()));
            }
            assert!((1..80).contains(&turns), "front {front}: {turns} in a week");
        }
    }

    #[test]
    fn who_shoots_at_whom() {
        assert!(foes(Side::Torn, None, None) && !foes(Side::Sol, None, Some(0)));
        assert!(foes(Side::Sol, Some(Side::Proxima), Some(1)));
        assert!(!foes(Side::Sol, Some(Side::Proxima), Some(0)));
        assert!(!foes(Side::Sol, Some(Side::Sol), Some(1)));
        assert_eq!(rank(0), 0);
        assert_eq!(rank_name(50, true), "Chef de patrouille");
        assert!(pay(Some(600)) > pay(None));
    }
}
