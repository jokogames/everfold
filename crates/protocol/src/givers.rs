//! Who gives the quests. One starts with none: in the hangar, beside the entrance, someone has the
//! thread to give; in the places of the station worth seeing, others have something on the side.
//! Each stands among the station's people ([`crate::deck::Deck::givers`]), where they are is known
//! to the server, who gives them away only to who stands before them.
//!
//! A quest given is a mark kept with the others ([`crate::quests::given`]).

use crate::deck::{Kind, Role};
use crate::quests::{COLORS, DRONE, FIRST_BASE, FIRST_ORE, FIRST_SALE, LOT, RACE, REACH_SHIP};

type Said = (&'static str, &'static str);

/// How near one speaks to them, in metres; and how near the server has them, who hears of a step
/// a little late.
pub const TALK: f32 = 3.2;
pub const HEARD: f32 = 9.0;

pub struct Giver {
    pub name: &'static str,
    /// What they do aboard.
    pub trade: Said,
    pub role: Role,
    /// The room they are in, and where in it: from its middle, 0.5 being its walls.
    pub room: Kind,
    pub at: [f32; 2],
    /// What they ask, one after the other: the quest, and how they say it. (Of the thread, its
    /// first quest: the others follow by themselves.)
    pub asks: &'static [(&'static str, Said)],
    /// While what they asked is being done.
    pub meanwhile: Said,
    /// Once it is all done.
    pub thanks: Said,
}

/// The one who has the thread; the others come after.
pub const THREAD_GIVER: usize = 0;

pub const GIVERS: [Giver; 7] = [
    Giver {
        name: "Solveig Arno",
        trade: ("Port captain", "Capitaine du port"),
        role: Role::Explorer,
        room: Kind::Hangar,
        at: [0.0; 2],
        asks: &[(
            REACH_SHIP,
            (
                "There you are. Three months aboard, and today you leave for good. Your ship is \
                 ready. Before you go: a clock out there is late, by less than a hair, and nobody \
                 here wants to know why. I do. Will you look into it for me? Start with your ship.",
                "Vous voilà. Trois mois à bord, et c'est aujourd'hui que vous partez pour de bon. \
                 Votre vaisseau est prêt. Avant de filer : il y a dehors une horloge qui retarde, \
                 de moins d'un cheveu, et personne ici ne veut savoir pourquoi. Moi, si. Vous iriez \
                 voir ? Commencez par votre vaisseau.",
            ),
        )],
        meanwhile: (
            "Still here? What you are looking for is out there. I am staying by the door.",
            "Encore là ? Ce que vous cherchez est dehors. Moi, je reste près de la porte.",
        ),
        thanks: (
            "A tree, then. I had imagined an answer; I like this better.",
            "Un arbre, donc. J'avais imaginé une réponse ; j'aime mieux ça.",
        ),
    },
    Giver {
        name: "Gaspard Oke",
        trade: ("Miner, retired twice", "Mineur, deux fois retraité"),
        role: Role::Technician,
        room: Kind::Lounge,
        at: [0.12, -0.1],
        asks: &[(
            FIRST_ORE,
            (
                "Everything you see here came out of that great rock outside. Forty years I dug in \
                 it, and it has not noticed. Go and fill a hold, just once: you will never look at \
                 a wall the same way.",
                "Tout ce que vous voyez ici est sorti du gros caillou, dehors. Quarante ans que je \
                 l'ai creusé, et il ne s'en est pas aperçu. Allez remplir une soute, rien qu'une \
                 fois : vous ne regarderez plus un mur pareil.",
            ),
        )],
        meanwhile: (
            "The laser, the rock, the hold, the hangar. In that order. I have seen others tried.",
            "Le laser, le caillou, la soute, le hangar. Dans cet ordre. J'en ai vu essayer d'autres.",
        ),
        thanks: (
            "A full hold! Sit down. The chair creaks, it is from the same rock.",
            "Une soute pleine ! Asseyez-vous. La chaise grince, elle vient du même caillou.",
        ),
    },
    Giver {
        name: "Mirela Tan",
        trade: ("Trader", "Négociante"),
        role: Role::Resident,
        room: Kind::Promenade,
        at: [0.0, 0.22],
        asks: &[
            (
                FIRST_SALE,
                (
                    "You have something in your pockets, everyone does. Sell me the idea of selling \
                     it: any counter of the Promenade will do. What you get matters less than \
                     knowing what it is worth.",
                    "Vous avez bien quelque chose dans les poches, comme tout le monde. Vendez-le : \
                     n'importe quel comptoir de la Promenade fera l'affaire. Ce que vous en tirerez \
                     compte moins que de savoir ce que ça vaut.",
                ),
            ),
            (
                LOT,
                (
                    "Good. Now the real game: the auctions. You name the price, and someone you \
                     will never meet, at some star you have never seen, says yes. Put up a lot.",
                    "Bien. Maintenant, le vrai jeu : les enchères. Vous fixez le prix, et quelqu'un \
                     que vous ne verrez jamais, près d'une étoile où vous n'irez pas, dit oui. \
                     Mettez un lot en vente.",
                ),
            ),
        ],
        meanwhile: (
            "The counters are right there. They do not bite, they only take a cut.",
            "Les comptoirs sont juste là. Ils ne mordent pas, ils prennent leur part.",
        ),
        thanks: (
            "You bargain well. I will count my photons again when you have left.",
            "Vous négociez bien. Je recompterai mes photons quand vous serez loin.",
        ),
    },
    Giver {
        name: "Teodor Lind",
        trade: ("Astronomer, and timekeeper", "Astronome et chronométreur"),
        role: Role::Scientist,
        room: Kind::Observatory,
        at: [0.15, 0.2],
        asks: &[(
            RACE,
            (
                "I am supposed to look at galaxies. Between us, I watch the ring circuit: one can \
                 see it from here. Nobody has flown it properly since Tuesday. Win a medal, any \
                 colour, I will be holding the stopwatch.",
                "Je suis censé regarder des galaxies. Entre nous, je regarde le circuit d'anneaux : \
                 on le voit d'ici. Personne ne l'a couru proprement depuis mardi. Gagnez une \
                 médaille, de n'importe quelle couleur, je tiens le chronomètre.",
            ),
        )],
        meanwhile: (
            "The amber ring starts the clock. Look at the next ring, never at this one.",
            "L'anneau ambre lance le chrono. Regardez l'anneau d'après, jamais celui-ci.",
        ),
        thanks: (
            "I saw it all! I missed a supernova for it, and I regret nothing.",
            "J'ai tout vu ! J'ai raté une supernova pour ça, et je ne regrette rien.",
        ),
    },
    Giver {
        name: "Bahia Holm",
        trade: ("Gardener", "Jardinière"),
        role: Role::Steward,
        room: Kind::Greenhouse,
        at: [0.0, 0.1],
        asks: &[(
            FIRST_BASE,
            (
                "Everything here grows in pots. It is pretty, but it is not at home. Find some real \
                 ground, on any world, and set one block in it. A single one: that is how a house \
                 begins, and a village too.",
                "Ici, tout pousse en pot. C'est joli, mais ce n'est pas chez soi. Trouvez un vrai \
                 sol, sur n'importe quel monde, et posez-y un bloc. Un seul : c'est comme ça qu'une \
                 maison commence, et un village aussi.",
            ),
        )],
        meanwhile: (
            "Any ground will do. Those nobody wants are often the best.",
            "N'importe quel sol fera l'affaire. Ceux dont personne ne veut sont souvent les \
             meilleurs.",
        ),
        thanks: (
            "Someone lives there now. Water it from time to time.",
            "Quelqu'un habite là, maintenant. Arrosez de temps en temps.",
        ),
    },
    Giver {
        name: "Ansel Moreau",
        trade: ("Researcher on the Big Rip", "Chercheur sur le Big Rip"),
        role: Role::Scientist,
        room: Kind::Cosmology,
        at: [0.05, 0.15],
        asks: &[(
            COLORS,
            (
                "If everything is to be torn, I should like to know what holds the longest. I need \
                 the five metals of the caves: iron, copper, titanium, cobalt, gold. A crumb of \
                 each. What you already brought back counts.",
                "Si tout doit se déchirer, j'aimerais savoir ce qui tient le plus longtemps. Il me \
                 faut les cinq métaux des grottes : fer, cuivre, titane, cobalt, or. Une miette de \
                 chacun. Ce que vous avez déjà rapporté compte.",
            ),
        )],
        meanwhile: (
            "Not every world has them all. That is what makes it science, and not shopping.",
            "Aucun monde ne les a tous. C'est ce qui en fait de la science, et pas des courses.",
        ),
        thanks: (
            "Gold gives first. Everyone here was a little disappointed.",
            "C'est l'or qui cède en premier. Tout le monde ici en a été un peu déçu.",
        ),
    },
    Giver {
        name: "Pia Quint",
        trade: ("Drone mechanic", "Mécanicienne des drones"),
        role: Role::Technician,
        room: Kind::Drones,
        at: [0.0, 0.15],
        asks: &[(
            DRONE,
            (
                "My drones go to the rock and back all day and never complain. I would like to see \
                 one that I did not build. Take out your Compass, here in the station, and start a \
                 mining drone: it knows the way.",
                "Mes drones font l'aller-retour jusqu'au caillou toute la journée, sans se plaindre. \
                 J'aimerais en voir un que je n'ai pas construit. Sortez votre Compas, ici, dans la \
                 station, et lancez un drone mineur : il connaît le chemin.",
            ),
        )],
        meanwhile: (
            "Not in the corridor, please. We had one in the canteen last week.",
            "Pas dans le couloir, s'il vous plaît. La semaine dernière, on en a eu un au réfectoire.",
        ),
        thanks: (
            "It flies a little askew. So do mine. Leave it alone, it is happy.",
            "Il vole un peu de travers. Les miens aussi. Laissez-le, il est heureux.",
        ),
    },
];

/// Who gives a quest.
pub fn giver_of(quest: &str) -> Option<usize> {
    GIVERS
        .iter()
        .position(|g| g.asks.iter().any(|(id, _)| *id == quest))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::deck::{PASSAGE, deck, rooms};
    use crate::nav::{Frame, Nav};
    use crate::quests::{self, all};
    use crate::{market, rules};

    #[test]
    fn every_quest_of_the_thread_and_on_the_side_has_someone_to_give_it() {
        for quest in all().filter(|q| q.kind == quests::Kind::Side) {
            assert!(giver_of(quest.id).is_some_and(|g| g != THREAD_GIVER));
        }
        for (i, giver) in GIVERS.iter().enumerate() {
            assert!(!giver.asks.is_empty());
            for (id, _) in giver.asks {
                assert_eq!(giver_of(id), Some(i));
                assert_ne!(quests::quest(id).unwrap().kind, quests::Kind::Interest);
            }
        }
        assert_eq!(giver_of(REACH_SHIP), Some(THREAD_GIVER));
    }

    #[test]
    fn they_stand_where_one_can_come_and_speak_to_them() {
        let deck = deck();
        let nav = Nav::default();
        let entrance = [rules::ENTRANCE[0], rules::ENTRANCE[2]];
        assert_eq!(deck.givers.len(), GIVERS.len());
        for (i, (giver, npc)) in GIVERS.iter().zip(&deck.givers).enumerate() {
            let room = deck.room_index(npc.at[0], npc.at[1]).unwrap();
            assert!(room != PASSAGE && rooms()[room].kind == giver.room);
            assert!(deck.on_deck(npc.at[0], npc.at[1], 0.5), "{}", giver.name);
            // Someone before them, whom they look at, can come from the entrance, and does not have
            // a counter there too.
            let ahead = [-npc.heading.sin(), -npc.heading.cos()];
            let before = [npc.at[0] + ahead[0] * 1.5, npc.at[1] + ahead[1] * 1.5];
            assert!(deck.walkable(before[0], before[1], 0.3), "{}", giver.name);
            assert!(!deck.path(entrance, before).is_empty(), "{}", giver.name);
            let feet = [npc.at[0], 0.0, npc.at[1]];
            assert_eq!(market::market_at(&nav, Frame::Station, feet, false), None);
            for other in &deck.givers[i + 1..] {
                let far = (npc.at[0] - other.at[0]).hypot(npc.at[1] - other.at[1]);
                assert!(far > 2.0 * HEARD);
            }
        }
        // The first is right there as one arrives, in the view, off the way to the ships.
        let first = &deck.givers[THREAD_GIVER];
        let arrival = [rules::ARRIVAL[0], rules::ARRIVAL[2]];
        let off = [first.at[0] - arrival[0], first.at[1] - arrival[1]];
        assert!(off[0].hypot(off[1]) < 6.0 && off[1] < -2.0 && off[0].abs() > 1.5);
        assert!(off[0].abs() < 0.7 * -off[1]);
    }
}
