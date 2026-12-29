//! The quests: the thread (one after the other, about the Big Rip), those on the side, and places
//! worth going to see. None has to be done. What each one is, how it is done, and what it pays, in
//! one table for the client and the server.
//!
//! A quest is done under its own id; what counts toward one that has several parts are marks, kept
//! the same way ([`counts`]).
//!
//! One starts with none. The thread and those on the side are asked for by people of the station
//! ([`crate::givers`]); being given is a mark too ([`given`]), and nothing is done, nor paid, that
//! was not given. Places worth seeing wait for now: nobody gives them, what one sees is kept.

use crate::sights::{SIGHTS, WONDERS};

type Said = (&'static str, &'static str);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// The thread the game proposes, without saying so.
    Main,
    Side,
    /// Something to go and see.
    Interest,
}

/// What a quest asks for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Goal {
    /// One's own ship reached, on foot.
    Ship,
    /// Ore mined and unloaded.
    Ore,
    /// A sight found, whose id is the quest's.
    Sight,
    /// So many of these marks; all of them when there are no more.
    Marks(usize),
    /// The seed set in the ground of a world.
    Seed,
    /// Something done wherever one likes, that the server sees.
    Deed,
}

pub struct Quest {
    pub id: &'static str,
    pub kind: Kind,
    pub title: Said,
    pub text: Said,
    /// What to do now, in a few words.
    pub now: Said,
    pub goal: Goal,
    /// Photons.
    pub pays: u64,
}

pub const REACH_SHIP: &str = "reach-ship";
pub const FIRST_ORE: &str = "first-ore";
pub const CONTACT: &str = "contact";
pub const SEED: &str = "seed";
pub const FIRST_SALE: &str = "first-sale";
pub const FIRST_BASE: &str = "first-base";
pub const DRONE: &str = "first-drone";
pub const LOT: &str = "first-lot";
pub const COLORS: &str = "five-ores";
pub const RACE: &str = "race";
pub const WONDERS_SEEN: &str = "wonders";
pub const NIGHT: &str = "merry-night";
pub const SEATS: &str = "seats";
pub const PLATFORM: &str = "platform";
pub const POSTS: &str = "posts";
pub const GROUNDS: &str = "grounds";

/// The marks kept for each trading post and each ground: these, and their numbers.
pub const POST_MARK: &str = "post-";
pub const GROUND_MARK: &str = "ground-";
/// The minerals held.
pub const COLOR_MARK: &str = "color-";
/// A quest given: this, and its id; the whole thread is given at once, with its first quest.
pub const GIVEN_MARK: &str = "given-";

pub const QUESTS: [Quest; 16] = [
    Quest {
        id: REACH_SHIP,
        kind: Kind::Main,
        title: ("Reach your ship", "Rejoindre votre vaisseau"),
        text: (
            "Your ship, drawn just for you, is waiting on its pad, in the hangar of the Eternal \
             Encounter: follow the green lane on the ground. Until you first take off, you may \
             have another drawn.",
            "Votre vaisseau, dessiné rien que pour vous, vous attend sur son pad, dans le hangar \
             de l'Éternelle Rencontre : suivez la voie verte au sol. Jusqu'à votre premier \
             décollage, vous pouvez en tirer un autre.",
        ),
        now: (
            "Follow the green lane on the ground",
            "Suivez la voie verte au sol",
        ),
        goal: Goal::Ship,
        pays: 50,
    },
    Quest {
        id: "sight-clock",
        kind: Kind::Main,
        title: ("The clock is late", "L'horloge retarde"),
        text: (
            "The Clock of Worlds has kept time for three hundred years without being wound. This \
             month it is late, by less than a hair. Clockmakers blame the clock. Go and see.",
            "L'Horloge des Mondes donne l'heure depuis trois cents ans sans qu'on la remonte. Ce \
             mois-ci elle retarde, de moins d'un cheveu. Les horlogers accusent l'horloge. Allez \
             voir.",
        ),
        now: ("Go to the Clock of Worlds", "Allez à l'Horloge des Mondes"),
        goal: Goal::Sight,
        pays: 60,
    },
    Quest {
        id: "sight-light",
        kind: Kind::Main,
        title: ("The far lanterns", "Les lanternes qui s'éloignent"),
        text: (
            "Round the Lighthouse of the Lost, a lantern hangs for each who came aboard this \
             galaxy. Its keeper measures them every evening: the farthest are drifting away, and \
             nobody has pushed them.",
            "Autour du Phare des Disparus, une lanterne pend pour chacun de ceux qui sont venus \
             dans cette galaxie. Son gardien les mesure chaque soir : les plus lointaines \
             s'éloignent, et personne ne les a poussées.",
        ),
        now: (
            "Go to the Lighthouse of the Lost",
            "Allez au Phare des Disparus",
        ),
        goal: Goal::Sight,
        pays: 60,
    },
    Quest {
        id: "power-proxima",
        kind: Kind::Main,
        title: ("An enemy like any other", "Un ennemi comme un autre"),
        text: (
            "What makes clocks late and lanterns drift has a name, the Big Rip, and the Service, \
             at Proxima, has declared war on it. Its Citadel aims forty warships at nothing at \
             all. See what they are looking at.",
            "Ce qui fait retarder les horloges et dériver les lanternes a un nom, le Big Rip, et \
             le Service, à Proxima, lui a déclaré la guerre. Sa Citadelle pointe quarante \
             vaisseaux sur rien du tout. Voyez ce qu'ils regardent.",
        ),
        now: (
            "Go to the Citadel, by Proxima",
            "Allez à la Citadelle, près de Proxima",
        ),
        goal: Goal::Sight,
        pays: 120,
    },
    Quest {
        id: CONTACT,
        kind: Kind::Main,
        title: ("We are not alone", "Nous ne sommes pas seuls"),
        text: (
            "Others have noticed too. Three signals no human sent: from the double pulsar PSR \
             J0737−3039, from the black hole Gaia BH1, from the Helix Nebula. Go there, listen, \
             and answer. Ask them about the Big Rip.",
            "D'autres l'ont remarqué aussi. Trois signaux qu'aucun humain n'a émis : du pulsar \
             double PSR J0737−3039, du trou noir Gaia BH1, de la nébuleuse de l'Hélice. Allez-y, \
             écoutez, répondez. Interrogez-les sur le Big Rip.",
        ),
        now: (
            "Go to the next signal, and answer it",
            "Allez au prochain signal, et répondez",
        ),
        goal: Goal::Marks(3),
        pays: 400,
    },
    Quest {
        id: SEED,
        kind: Kind::Main,
        title: ("For now", "Pour maintenant"),
        text: (
            "One heard that what is torn may be tied, another that it has a grain, and the last \
             gave you a seed: “not for now”. Nobody saves a garden by holding on to the leaves. \
             Land on a world where there is nothing, any one, and set it in the ground.",
            "Les uns disent que ce qui se déchire peut se nouer, les autres qu'il a un fil, et les \
             derniers vous ont donné une graine : « pas pour maintenant ». On ne sauve pas un \
             jardin en s'accrochant aux feuilles. Posez-vous sur un monde où il n'y a rien, \
             n'importe lequel, et mettez-la en terre.",
        ),
        now: (
            "On the ground of any world, sow the seed",
            "Au sol d'un monde, n'importe lequel, semez la graine",
        ),
        goal: Goal::Seed,
        pays: 1_000,
    },
    Quest {
        id: FIRST_ORE,
        kind: Kind::Side,
        title: ("Mine the great asteroid", "Miner le gros astéroïde"),
        text: (
            "Take your ship's controls: it leaves the hangar by itself. Fly to the great asteroid, \
             fire the laser within its range to fill your hold, then unload in the hangar, or at a \
             trading post. Ore is what one builds with.",
            "Prenez les commandes de votre vaisseau : il sort seul du hangar. Volez jusqu'au gros \
             astéroïde, tirez au laser à sa portée pour remplir la soute, puis déchargez dans le \
             hangar, ou à un comptoir. Le minerai sert à construire.",
        ),
        now: ("Fill your hold", "Remplissez la soute"),
        goal: Goal::Ore,
        pays: 60,
    },
    Quest {
        id: FIRST_SALE,
        kind: Kind::Side,
        title: ("First sale", "Première vente"),
        text: (
            "Sell something at a trading post: at a kiosk of the station's Promenade, or out in \
             space, near the stars that have one. Prices are not the same everywhere.",
            "Vendez quelque chose à un comptoir : à un kiosque de la Promenade de la station, ou \
             dans l'espace, près des étoiles qui en ont un. Les prix ne sont pas partout les mêmes.",
        ),
        now: ("Sell at a trading post", "Vendez à un comptoir"),
        goal: Goal::Deed,
        pays: 40,
    },
    Quest {
        id: LOT,
        kind: Kind::Side,
        title: ("To the highest bidder", "Au plus offrant"),
        text: (
            "Offer a lot at the auctions, at any trading post, for the price you like. Whoever \
             takes it, wherever they are, you are paid.",
            "Mettez un lot en vente à l'hôtel des ventes, à n'importe quel comptoir, au prix qui \
             vous plaît. Qui que ce soit qui le prenne, où que ce soit, vous êtes payé.",
        ),
        now: (
            "Offer a lot at the auctions",
            "Proposez un lot à l'hôtel des ventes",
        ),
        goal: Goal::Deed,
        pays: 60,
    },
    Quest {
        id: FIRST_BASE,
        kind: Kind::Side,
        title: ("A place of one's own", "Un chez-soi"),
        text: (
            "Land on a world, take out the Compass, and set the first block of a base in its \
             ground. It stays, and everyone can see it.",
            "Posez-vous sur un monde, sortez le Compas, et posez au sol le premier bloc d'une base. \
             Elle reste, et tout le monde peut la voir.",
        ),
        now: (
            "Build on the ground of a world",
            "Construisez au sol d'un monde",
        ),
        goal: Goal::Deed,
        pays: 80,
    },
    Quest {
        id: COLORS,
        kind: Kind::Side,
        title: ("Five colours", "Cinq couleurs"),
        text: (
            "Under the ground of the worlds, caves, and in their walls, veins: iron, copper, \
             titanium, cobalt, gold. Bring back some of each.",
            "Sous le sol des mondes, des grottes, et dans leurs parois, des filons : fer, cuivre, \
             titane, cobalt, or. Rapportez de chacun.",
        ),
        now: (
            "Look for veins in the caves",
            "Cherchez des filons dans les grottes",
        ),
        goal: Goal::Marks(5),
        pays: 200,
    },
    Quest {
        id: RACE,
        kind: Kind::Side,
        title: ("Through the rings", "Par les anneaux"),
        text: (
            "Not far from the station, a circuit of rings. Go through them all fast enough for a \
             medal, any medal.",
            "Non loin de la station, un circuit d'anneaux. Passez-les tous assez vite pour une \
             médaille, n'importe laquelle.",
        ),
        now: (
            "Win a medal on the circuit",
            "Gagnez une médaille sur le circuit",
        ),
        goal: Goal::Marks(1),
        pays: 100,
    },
    Quest {
        id: DRONE,
        kind: Kind::Side,
        title: ("Someone to do it for you", "Quelqu'un pour le faire"),
        text: (
            "A mining drone goes to the asteroid, fills up, comes back, unloads, and starts again. \
             Aboard the station, the Compass in hand, start one.",
            "Un drone mineur va à l'astéroïde, se remplit, revient, décharge, et recommence. À bord \
             de la station, le Compas en main, lancez-en un.",
        ),
        now: (
            "Start a mining drone at the station",
            "Lancez un drone mineur à la station",
        ),
        goal: Goal::Deed,
        pays: 100,
    },
    Quest {
        id: WONDERS_SEEN,
        kind: Kind::Interest,
        title: (
            "The wonders of the Encounter",
            "Les merveilles de la Rencontre",
        ),
        text: (
            "Eight wonders stand round the station, a few seconds of ultra-boost away. The \
             autopilot goes round each, for the view.",
            "Huit merveilles entourent la station, à quelques secondes d'ultra-boost. Le pilote \
             automatique fait le tour de chacune, pour la vue.",
        ),
        now: ("Go to the next one", "Allez à la prochaine"),
        goal: Goal::Marks(WONDERS),
        pays: 200,
    },
    Quest {
        id: NIGHT,
        kind: Kind::Interest,
        title: ("A night in Merrynight", "Une nuit à Nuit-Blanche"),
        text: (
            "On TRAPPIST-1 d stands a city where it is always night, and always a feast. Land \
             beside it, then: have a pint, go up in the great wheel, ask your fortune.",
            "Sur TRAPPIST-1 d se dresse une ville où il fait toujours nuit, et toujours fête. \
             Posez-vous à côté, puis : buvez une pinte, montez dans la grande roue, tirez la bonne \
             aventure.",
        ),
        now: (
            "The autopilot knows the way to the city",
            "Le pilote automatique connaît le chemin de la ville",
        ),
        goal: Goal::Marks(3),
        pays: 120,
    },
    Quest {
        id: SEATS,
        kind: Kind::Interest,
        title: ("Three ways to hold on", "Trois façons de tenir"),
        text: (
            "The House of the Assembly talks, the Citadel of the Service drills, the Great Orbital \
             Brewery drinks. Three great powers, three seats: see them all.",
            "La Maison de l'Assemblée parle, la Citadelle du Service manœuvre, la Grande Brasserie \
             orbitale trinque. Trois grandes puissances, trois sièges : voyez-les tous.",
        ),
        now: ("Go to the next seat", "Allez au prochain siège"),
        goal: Goal::Marks(3),
        pays: 150,
    },
];

/// More to see; apart, for the table above to stay readable.
pub const MORE: [Quest; 3] = [
    Quest {
        id: PLATFORM,
        kind: Kind::Interest,
        title: ("Things that think", "Des choses qui pensent"),
        text: (
            "Round TRAPPIST-1 e turns a platform where blocks count, open doors, pull crates, and \
             make a computer of eight bits. Everything on it can be made anywhere.",
            "Autour de TRAPPIST-1 e tourne une plateforme où des blocs comptent, ouvrent des portes, \
             tirent des caisses, et font un ordinateur de huit bits. Tout ce qui s'y trouve peut se \
             refaire ailleurs.",
        ),
        now: ("Go to the platform", "Allez à la plateforme"),
        goal: Goal::Deed,
        pays: 60,
    },
    Quest {
        id: POSTS,
        kind: Kind::Interest,
        title: ("From post to post", "De comptoir en comptoir"),
        text: (
            "One star in four has a trading post. Stop at five of them, by five stars: they are \
             marked in the list of the stars.",
            "Une étoile sur quatre a son comptoir. Faites halte à cinq d'entre eux, près de cinq \
             étoiles : ils sont marqués dans la liste des étoiles.",
        ),
        now: (
            "Stop at another trading post",
            "Faites halte à un autre comptoir",
        ),
        goal: Goal::Marks(5),
        pays: 200,
    },
    Quest {
        id: GROUNDS,
        kind: Kind::Interest,
        title: ("Five grounds", "Cinq sols"),
        text: (
            "Land on five worlds, planets or moons. They are all as big as they are.",
            "Posez-vous sur cinq mondes, planètes ou lunes. Ils sont tous grandeur nature.",
        ),
        now: ("Land on another world", "Posez-vous sur un autre monde"),
        goal: Goal::Marks(5),
        pays: 200,
    },
];

/// Every quest, in the order of the journal.
pub fn all() -> impl Iterator<Item = &'static Quest> {
    QUESTS.iter().chain(&MORE)
}

pub fn quest(id: &str) -> Option<&'static Quest> {
    all().find(|q| q.id == id)
}

/// Whether a quest was given to who has these marks. (The first of the thread was everyone's
/// before anyone gave it: who has done it has the thread.)
pub fn given(quest: &Quest, has: impl Fn(&str) -> bool) -> bool {
    match quest.kind {
        Kind::Main => has(REACH_SHIP) || has(&format!("{GIVEN_MARK}{REACH_SHIP}")),
        Kind::Side => has(&format!("{GIVEN_MARK}{}", quest.id)),
        Kind::Interest => false,
    }
}

/// Whether a mark counts toward a quest.
pub fn counts(quest: &str, mark: &str) -> bool {
    match quest {
        CONTACT => matches!(mark, "met-beat" | "met-eye" | "met-garden"),
        COLORS => mark.starts_with(COLOR_MARK),
        RACE => matches!(mark, "race-gold" | "race-silver" | "race-bronze"),
        WONDERS_SEEN => SIGHTS[..WONDERS].iter().any(|s| s.id == mark),
        NIGHT => matches!(mark, "merry-beer" | "merry-wheel" | "merry-fortune"),
        SEATS => mark.starts_with("power-"),
        POSTS => mark.starts_with(POST_MARK),
        GROUNDS => mark.starts_with(GROUND_MARK),
        _ => false,
    }
}

/// How far a quest of several parts is: how many done, of how many.
pub fn progress<'a>(quest: &Quest, marks: impl Iterator<Item = &'a str>) -> Option<(usize, usize)> {
    let Goal::Marks(wanted) = quest.goal else {
        return None;
    };
    let done = marks.filter(|m| counts(quest.id, m)).count();
    Some((done.min(wanted), wanted))
}

/// What the server alone sees and says is done: a client that says so is not heard.
pub fn seen_by_server(id: &str) -> bool {
    matches!(
        id,
        FIRST_ORE | FIRST_SALE | FIRST_BASE | DRONE | LOT | SEED | COLORS | POSTS | GROUNDS
    ) || [POST_MARK, GROUND_MARK, COLOR_MARK]
        .iter()
        .any(|m| id.starts_with(m))
}

/// What a quest pays, and a sight found; nothing else does.
pub fn pays(id: &str) -> u64 {
    if let Some(quest) = quest(id) {
        return quest.pays;
    }
    if SIGHTS.iter().any(|s| s.id == id) {
        10
    } else {
        0
    }
}

/// The tree that grows of the seed: its voxels, from the ground up (the first at the origin),
/// each tree its own.
pub fn tree(seed: u64) -> Vec<([i32; 3], u8)> {
    use crate::procgen::Rng;
    use std::collections::BTreeMap;
    let mut rng = Rng::new(seed);
    let mut voxels: BTreeMap<[i32; 3], u8> = BTreeMap::new();
    let mut ball = |c: [f32; 3], r: f32, paint: u8, rng: &mut Rng| {
        let reach = r.ceil() as i32;
        for x in -reach..=reach {
            for y in -reach..=reach {
                for z in -reach..=reach {
                    let far = ((x * x + y * y + z * z) as f32).sqrt();
                    if far <= r - 0.5 * rng.unit() * f32::from(r > 2.0) {
                        let at = [
                            (c[0]).round() as i32 + x,
                            (c[1]).round() as i32 + y,
                            (c[2]).round() as i32 + z,
                        ];
                        if at[1] >= 0 {
                            voxels.entry(at).or_insert(paint);
                        }
                    }
                }
            }
        }
    };
    // Its trunk, a little bent, then its boughs, and leaves about their ends.
    let high = 22 + (rng.next_u64() % 9) as i32;
    let lean = [rng.range(-0.18, 0.18), rng.range(-0.18, 0.18)];
    let at = |k: f32| [lean[0] * k, k, lean[1] * k];
    for k in 0..=high {
        let thick = 2.4 - 1.3 * k as f32 / high as f32;
        ball(at(k as f32), thick, BARK, &mut rng);
    }
    let boughs = 6 + (rng.next_u64() % 3) as usize;
    let mut ends = vec![(at(high as f32), 6.0)];
    for b in 0..boughs {
        let from = at(high as f32 * rng.range(0.5, 0.9));
        let a = (b as f32 + rng.range(-0.3, 0.3)) / boughs as f32 * std::f32::consts::TAU;
        let long = rng.range(6.0, 11.0);
        let up = rng.range(0.35, 0.8);
        let mut end = from;
        for k in 0..=long as i32 {
            let k = k as f32;
            end = [
                from[0] + a.cos() * k,
                from[1] + up * k,
                from[2] + a.sin() * k,
            ];
            ball(end, 1.0, BARK, &mut rng);
        }
        ends.push((end, rng.range(3.6, 5.2)));
    }
    for (end, r) in ends {
        ball(end, r, LEAF, &mut rng);
    }
    // A few lanterns in it, as the gardeners are.
    let leaves: Vec<[i32; 3]> = voxels
        .iter()
        .filter(|(at, v)| **v == LEAF && !voxels.contains_key(&[at[0], at[1] - 1, at[2]]))
        .map(|(at, _)| *at)
        .collect();
    for _ in 0..9 {
        if let Some(at) = (!leaves.is_empty()).then(|| *rng.pick(&leaves)) {
            voxels.insert([at[0], at[1] - 1, at[2]], LIGHT);
        }
    }
    voxels.insert([0, 0, 0], BARK);
    voxels.into_iter().collect()
}

use crate::starter::paint::{BARK, LEAF, LIGHT};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_quest_is_its_own_and_can_be_done() {
        let mut ids: Vec<&str> = all().map(|q| q.id).collect();
        let count = ids.len();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), count);
        for quest in all() {
            assert!(quest.pays > 0 && quest.pays == pays(quest.id));
            match quest.goal {
                Goal::Sight => assert!(SIGHTS.iter().any(|s| s.id == quest.id)),
                Goal::Marks(wanted) => assert!(wanted > 0),
                _ => {}
            }
        }
        for kind in [Kind::Main, Kind::Side, Kind::Interest] {
            assert!(all().filter(|q| q.kind == kind).count() >= 5);
        }
        assert_eq!(all().next().unwrap().id, REACH_SHIP);
    }

    #[test]
    fn nothing_is_given_at_first() {
        assert!(all().all(|q| !given(q, |_| false)));
        let thread = |mark: &str| mark == "given-reach-ship";
        assert!(all().all(|q| given(q, thread) == (q.kind == Kind::Main)));
        // Who set out before anyone gave anything goes on.
        let before = |mark: &str| mark == REACH_SHIP;
        assert!(given(quest(SEED).unwrap(), before));
        assert!(!given(quest(FIRST_ORE).unwrap(), before));
        assert!(given(quest(LOT).unwrap(), |m| m == "given-first-lot"));
    }

    #[test]
    fn marks_add_up() {
        let marks = ["power-sol", "power-merry", "sight-tree", "ground-12"];
        let of = |id| progress(quest(id).unwrap(), marks.into_iter());
        assert_eq!(of(SEATS), Some((2, 3)));
        assert_eq!(of(WONDERS_SEEN), Some((1, 8)));
        assert_eq!(of(GROUNDS), Some((1, 5)));
        assert_eq!(of(SEED), None);
        assert!(seen_by_server("ground-12") && !seen_by_server(REACH_SHIP));
    }

    #[test]
    fn the_tree_stands_and_each_is_its_own() {
        let one = tree(1);
        assert!(one.len() > 600 && one.len() < 6_000, "{}", one.len());
        assert!(one.contains(&([0, 0, 0], BARK)));
        assert!(one.iter().all(|(at, _)| at[1] >= 0 && at[1] < 60));
        assert!(one.iter().any(|(_, v)| *v == LIGHT));
        assert_ne!(one, tree(2));
        assert_eq!(one, tree(1));
    }
}
