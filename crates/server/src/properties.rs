//! `server.properties`, beside the galaxies: what whoever runs a server may set, a line each,
//! `key=value`. Found when the server starts, or written with what is usual, each key explained. A
//! key it lacks is added at its end; one that makes no sense is said, and the usual one taken.

use std::path::Path;

use anyhow::Result;
use mmo_protocol::small::{self, FINEST, GRAIN};
use mmo_protocol::terrain;

use crate::files;

pub const FILE: &str = "server.properties";

#[derive(Debug, Clone, PartialEq)]
pub struct Properties {
    /// How many times a cell of a quarter of a metre may be halved.
    pub grain: u8,
    /// How many times a block of ground of half a metre is halved.
    pub ground: u8,
    /// Whole voxels a ship or a base may have.
    pub ship_voxels: usize,
    /// Whole voxels of the station that may be changed.
    pub station_voxels: usize,
    /// Voxels, air too, in all the divided cells of a ship, a base or the station.
    pub small_voxels: usize,
    /// Gates of all the circuits together, those in blocks counted at each block.
    pub gates: usize,
    /// Worlds in blocks that may be made, all players together.
    pub worlds: usize,
    pub port: u16,
    pub bots: usize,
    /// Whether the autopilot may take a player to another.
    pub joins: bool,
    /// Whether players may found realms.
    pub realms: bool,
}

impl Default for Properties {
    fn default() -> Self {
        Self {
            grain: GRAIN,
            ground: terrain::FINE,
            ship_voxels: 1_000_000,
            station_voxels: 1_000_000,
            small_voxels: 1_000_000,
            gates: 100_000,
            worlds: 10_000,
            port: mmo_protocol::DEFAULT_PORT,
            bots: 72,
            joins: true,
            realms: true,
        }
    }
}

const HEAD: &str = "\
# The properties of this galaxy's server, read when it starts.
# Les propriétés du serveur de cette galaxie, lues à son démarrage.
";

/// The keys, in their order, each with its lines of explanation.
const KEYS: [(&str, &str); 11] = [
    (
        "min-voxel-cm",
        "\
# The side of the smallest voxel players may set, in centimetres: 25 halved up to 8 times
# (25, 12.5, 6.25, 3.125, ... 0.09765625). Anything else is taken to the nearest of those.
# Finer: nothing that is built changes. Coarser: what is finer stays, and can be taken off.
# Each step finer may take up to 8 times the memory where players build that finely.
# Le côté du plus petit voxel que les joueurs peuvent poser, en centimètres : 25 divisé par deux
# jusqu'à 8 fois. Plus fin : rien de construit ne change. Plus gros : ce qui est plus fin reste,
# et s'enlève. Chaque cran peut demander jusqu'à 8 fois plus de mémoire là où on construit si fin.",
    ),
    (
        "ground-block-cm",
        "\
# The side of the blocks the ground of the worlds is made of, in centimetres: 50 halved up to 5
# times (50, 25, 12.5, 6.25, 3.125, 1.5625). Nothing of the ground is stored: finer only asks a
# little more of the players' machines, near them. What is built stays as it is. The holes players
# dig are drawn at 12.5 whatever is finer.
# Le côté des blocs dont le sol des mondes est fait, en centimètres : 50 divisé par deux jusqu'à 5
# fois. Rien du sol n'est enregistré : plus fin demande seulement un peu plus aux machines des
# joueurs, près d'eux. Ce qui est construit reste tel quel. Les trous que les joueurs creusent sont
# dessinés à 12,5 même si le sol est plus fin.",
    ),
    (
        "max-ship-voxels",
        "\
# Voxels of 25 cm a ship or a base may have.
# Voxels de 25 cm qu'un vaisseau ou une base peut avoir.",
    ),
    (
        "max-station-voxels",
        "\
# Voxels of 25 cm of the station players may change.
# Voxels de 25 cm de la station que les joueurs peuvent changer.",
    ),
    (
        "max-small-voxels",
        "\
# Smaller voxels each ship, base, and the station may have (about 20 bytes of memory each).
# Voxels plus petits que chaque vaisseau, base, et la station peuvent avoir (environ 20 octets de
# mémoire chacun).",
    ),
    (
        "max-gates",
        "\
# Logic blocks at work before no more blocks holding a circuit may be set. Those inside such a
# block count each time it is set: each works by itself.
# Blocs logiques au travail avant qu'on ne puisse plus poser de blocs contenant un circuit. Ceux
# de l'intérieur comptent à chaque pose : chaque bloc travaille pour lui-même.",
    ),
    (
        "max-worlds",
        "\
# Regions put in a block that are kept, all players together (setting one again costs nothing).
# Régions mises dans un bloc qui sont gardées, tous joueurs compris (en reposer une ne coûte rien).",
    ),
    (
        "server-port",
        "\
# The port it listens on (--port goes before).
# Le port où il écoute (--port passe avant).",
    ),
    (
        "bots",
        "\
# Players that play by themselves (--bots goes before).
# Joueurs qui jouent tout seuls (--bots passe avant).",
    ),
    (
        "join-players",
        "\
# Whether the autopilot may take a player to another one (true or false).
# Si le pilote auto peut emmener un joueur jusqu'à un autre (true ou false).",
    ),
    (
        "realms",
        "\
# Whether players may found realms, and say who builds and digs on the worlds they hold (true or
# false). Turned off, those there are stay in the save, and their rights hold no more.
# Si les joueurs peuvent fonder des royaumes, et dire qui construit et creuse sur les astres qu'ils
# tiennent (true ou false). Désactivé, ceux qui existent restent enregistrés, sans que leurs droits
# ne s'appliquent.",
    ),
];

/// A size in centimetres as it is written: no zeros that say nothing.
fn centimetres(grain: u8) -> String {
    format!("{}", small::size_of(grain as i8) * 100.0)
}

/// The grain nearest a size in centimetres.
fn grain_of(cm: f64) -> Option<u8> {
    let halved = (small::CELL * 100.0 / cm).log2().round();
    (cm > 0.0 && halved.is_finite()).then(|| halved.clamp(0.0, f64::from(FINEST)) as u8)
}

/// The same for the ground, from its blocks of half a metre.
fn ground_of(cm: f64) -> Option<u8> {
    let halved = (terrain::BLOCK * 100.0 / cm).log2().round();
    (cm > 0.0 && halved.is_finite()).then(|| halved.clamp(0.0, f64::from(terrain::FINEST)) as u8)
}

impl Properties {
    fn said(&self, key: &str) -> String {
        match key {
            "min-voxel-cm" => centimetres(self.grain),
            "ground-block-cm" => {
                format!("{}", terrain::BLOCK * 100.0 / f64::from(1 << self.ground))
            }
            "max-ship-voxels" => self.ship_voxels.to_string(),
            "max-station-voxels" => self.station_voxels.to_string(),
            "max-small-voxels" => self.small_voxels.to_string(),
            "max-gates" => self.gates.to_string(),
            "max-worlds" => self.worlds.to_string(),
            "server-port" => self.port.to_string(),
            "join-players" => self.joins.to_string(),
            "realms" => self.realms.to_string(),
            _ => self.bots.to_string(),
        }
    }

    /// Whether the value was understood.
    fn take(&mut self, key: &str, value: &str) -> bool {
        fn into<T: std::str::FromStr>(value: &str, to: &mut T) -> bool {
            value.parse().map(|v| *to = v).is_ok()
        }
        match key {
            "min-voxel-cm" => value
                .replace(',', ".")
                .parse()
                .ok()
                .and_then(grain_of)
                .map(|g| self.grain = g)
                .is_some(),
            "ground-block-cm" => value
                .replace(',', ".")
                .parse()
                .ok()
                .and_then(ground_of)
                .map(|g| self.ground = g)
                .is_some(),
            "max-ship-voxels" => into(value, &mut self.ship_voxels),
            "max-station-voxels" => into(value, &mut self.station_voxels),
            "max-small-voxels" => into(value, &mut self.small_voxels),
            "max-gates" => into(value, &mut self.gates),
            "max-worlds" => into(value, &mut self.worlds),
            "server-port" => into(value, &mut self.port),
            "bots" => into(value, &mut self.bots),
            "join-players" => into(value, &mut self.joins),
            "realms" => into(value, &mut self.realms),
            _ => false,
        }
    }

    /// What a text says, what is to be added to it, and what there is to say of it.
    fn read(text: &str) -> (Self, String, Vec<String>) {
        let mut found = Self::default();
        let (mut seen, mut said) = (Vec::new(), Vec::new());
        for line in text.trim_start_matches('\u{feff}').lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with(['#', '!']) {
                continue;
            }
            let (key, value) = line.split_once('=').unwrap_or((line, ""));
            let (key, value) = (key.trim(), value.trim());
            if !KEYS.iter().any(|(k, _)| *k == key) {
                said.push(format!("{FILE}: no such key as {key}"));
                continue;
            }
            seen.push(key.to_string());
            if !found.take(key, value) {
                let usual = found.said(key);
                said.push(format!(
                    "{FILE}: {key}={value} is no such thing, {usual} it is"
                ));
            } else if key.ends_with("-cm") && value.replace(',', ".") != found.said(key) {
                said.push(format!("{FILE}: {key} taken to {}", found.said(key)));
            }
        }
        let missing = KEYS
            .iter()
            .filter(|(key, _)| !seen.iter().any(|s| s == key))
            .map(|(key, words)| format!("\n{words}\n{key}={}\n", found.said(key)))
            .collect();
        (found, missing, said)
    }

    /// The file of that folder, made or completed.
    pub fn load_or_create(data: &Path) -> Result<Self> {
        let path = data.join(FILE);
        let old = files::read(&path)?;
        let text = old.as_deref().unwrap_or(HEAD);
        let (found, missing, said) = Self::read(text);
        for line in said {
            println!("{line}");
        }
        if !missing.is_empty() {
            let end = if text.ends_with('\n') { "" } else { "\n" };
            files::write(&path, &format!("{text}{end}{missing}"))?;
            println!("{} written", path.display());
        }
        Ok(found)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_written_then_found_as_it_was_changed() {
        let data = std::env::temp_dir().join(format!("mmo-properties-{}", std::process::id()));
        std::fs::remove_dir_all(&data).ok();
        assert_eq!(
            Properties::load_or_create(&data).unwrap(),
            Properties::default()
        );
        let path = data.join(FILE);
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("\nmin-voxel-cm=6.25\n"), "{text}");
        let finer = text.replace("min-voxel-cm=6.25", "min-voxel-cm = 0,1");
        std::fs::write(&path, &finer).unwrap();
        assert_eq!(Properties::load_or_create(&data).unwrap().grain, FINEST);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), finer);
        std::fs::remove_dir_all(&data).ok();
    }

    #[test]
    fn nonsense_leaves_the_usual_and_what_is_missing_is_added() {
        let (found, missing, said) = Properties::read("bots=3\nmin-voxel-cm=tiny\nwhat=1");
        assert_eq!((found.bots, found.grain, said.len()), (3, GRAIN, 2));
        assert!(missing.contains("join-players=true"));
        assert!(!Properties::read("join-players=false").0.joins);
        assert!(missing.contains("server-port=7777") && !missing.contains("bots=3"));
        for (cm, ground) in [(50.0, 0), (12.5, 2), (13.0, 2), (0.1, terrain::FINEST)] {
            assert_eq!(ground_of(cm), Some(ground), "{cm}");
        }
        assert_eq!(ground_of(0.0), None);
        for (cm, grain) in [(25.0, 0), (400.0, 0), (6.25, 2), (6.0, 2), (0.0001, FINEST)] {
            assert_eq!(grain_of(cm), Some(grain), "{cm}");
        }
        assert_eq!(
            (grain_of(0.0), grain_of(-1.0), grain_of(f64::NAN)),
            (None, None, None)
        );
    }
}
