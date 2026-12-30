//! Regions put in blocks ([`mmo_protocol::world`]): made from a box of a grid, kept once, set as
//! often as one likes, each block with a state of its own.

use std::collections::BTreeMap;

use mmo_protocol::logic::{Cell, Circuit, Kind, Spot};
use mmo_protocol::modes::{self, Mode};
use mmo_protocol::small::{Divided, Packed, SmallEdit};
use mmo_protocol::world::{GalaxyIn, Id, Latch, Region, World};
use mmo_protocol::{ServerMessage, VoxelEdit, tester};
use serde::{Deserialize, Serialize};

use super::carving::Carving;
use super::{Galaxy, ShipEdit};

/// Letters of a world's name.
const NAME: usize = 40;

/// A block that holds a world, as it is kept.
#[derive(Serialize, Deserialize, Debug, Clone)]
pub(super) struct Block {
    at: Spot,
    world: Id,
    #[serde(default, skip_serializing_if = "Latch::is_empty")]
    latch: Latch,
}

/// The logic of a grid as it was kept, that of its blocks with it. (What is there works, whatever
/// the properties say now: they only stop more from being set.)
pub(super) fn wired(
    worlds: &BTreeMap<Id, World>,
    voxels: impl IntoIterator<Item = (Cell, u8)>,
    small: &Packed,
    links: &[(Spot, Spot)],
    latched: &[Spot],
    blocks: &[Block],
) -> Circuit {
    let mut circuit = Circuit::read(voxels, &Divided::new(small), &[], latched);
    for block in blocks {
        // (Only where its voxel is still: one set by who is kept for trying the game is not.)
        let world = worlds.get(&block.world);
        let Some(world) = world.filter(|_| circuit.kind(block.at) == Some(Kind::World)) else {
            continue;
        };
        if let Some(inner) = world.circuit(worlds, &block.latch, &mut usize::MAX.clone()) {
            circuit.put(block.at, block.world, inner, &world.ports);
        }
    }
    for (from, to) in links {
        circuit.link(*from, *to);
    }
    circuit
}

impl Galaxy {
    pub fn world(&self, id: Id) -> Option<&World> {
        self.worlds.get(&id)
    }

    /// The blocks of a grid that hold a world, and which.
    pub(super) fn blocks(&self, ship: Option<u64>) -> Vec<(Spot, Id)> {
        self.circuits
            .get(&ship)
            .map(Circuit::blocks)
            .unwrap_or_default()
    }

    pub(super) fn kept_blocks(&self, ship: Option<u64>) -> Vec<Block> {
        let Some(circuit) = self.circuits.get(&ship) else {
            return Vec::new();
        };
        let mut latches: BTreeMap<Spot, Latch> = circuit.latch().within.into_iter().collect();
        let blocks = circuit.blocks().into_iter();
        blocks
            .map(|(at, world)| Block {
                at,
                world,
                latch: latches.remove(&at).unwrap_or_default(),
            })
            .collect()
    }

    /// What a player made, and its name.
    pub(super) fn worlds_of(&self, name: &str) -> Vec<(Id, String)> {
        self.worlds
            .values()
            .filter(|w| w.by == name)
            .map(|w| (w.id, w.name.clone()))
            .collect()
    }

    /// A box of a grid made a world; `None` when there is nothing in it, or one is not there.
    pub fn make_world(
        &mut self,
        presence: u64,
        by: &str,
        ship: Option<u64>,
        (a, b): (Cell, Cell),
        name: &str,
    ) -> Option<World> {
        if !self.at_grid(presence, ship) {
            return None;
        }
        let circuit = self.circuits.get(&ship);
        let (voxels, small) = match ship {
            None => (&self.station_edits, &self.station_small),
            Some(id) => self.ships.get(&id).map(|s| (&s.voxels, &s.small))?,
        };
        let region = Region {
            voxels,
            small,
            circuit,
            station: ship.is_none(),
        };
        let world = World::of(&region, a, b);
        self.keep_world(by, name, world)
    }

    pub fn make_galaxy(&mut self, by: &str, galaxy: GalaxyIn) -> Option<World> {
        let world = World {
            galaxy: Some(galaxy),
            ..World::default()
        };
        self.keep_world(by, "", world)
    }

    /// Kept, unless they already have the same: that one, then.
    fn keep_world(&mut self, by: &str, name: &str, mut world: World) -> Option<World> {
        if world.is_empty() {
            return None;
        }
        // (What someone kept for trying the game made goes with them: it is not to be in others'.)
        let lent = |id: &Id| self.worlds.get(id).is_none_or(|w| tester(&w.by).is_some());
        if tester(by).is_none() && world.worlds.iter().any(|(_, id)| lent(id)) {
            return None;
        }
        world.by = by.to_string();
        let same = self.worlds.values().find(|w| {
            let named = World {
                id: w.id,
                name: w.name.clone(),
                ..world.clone()
            };
            w.by == by && w.size == world.size && **w == named
        });
        if let Some(same) = same {
            return Some(same.clone());
        }
        if self.worlds.len() >= self.properties.worlds {
            return None;
        }
        world.name = name.trim().chars().take(NAME).collect();
        world.id = self.worlds.keys().next_back().map_or(1, |last| last + 1);
        self.worlds.insert(world.id, world.clone());
        self.dirty = true;
        Some(world)
    }

    fn gates(&self) -> usize {
        self.circuits.values().map(Circuit::gates).sum()
    }

    /// A block that holds a world set; else what is there still, to tell who asked.
    pub fn put_world(
        &mut self,
        presence: u64,
        name: &str,
        ship: Option<u64>,
        at: Spot,
        id: Id,
    ) -> Result<(), Vec<ServerMessage>> {
        let paint = Kind::World.paint();
        let small = SmallEdit {
            at: at.cell,
            small: at.small,
            voxel: paint,
            ship,
        };
        if at.port != 0 || !self.at_grid(presence, ship) {
            return Err(self.still(&small));
        }
        let theirs = |w: &&World| tester(&w.by).is_none() || tester(name).is_some();
        let Some(world) = self.worlds.get(&id).filter(theirs) else {
            return Err(self.still(&small));
        };
        let pays = self.mode(name) == Mode::Survival;
        let ore = if pays {
            modes::world_cost(world, &self.worlds)
        } else {
            0
        };
        let mut room = self.properties.gates.saturating_sub(self.gates());
        let Some(circuit) = world.circuit(&self.worlds, &world.latch, &mut room) else {
            return Err(self.still(&small));
        };
        let ports = world.ports.clone();
        if !self.may_pay(
            name,
            ore.saturating_add(modes::cost(paint) * u64::from(pays)),
        ) {
            self.tell_purse(name);
            return Err(self.still(&small));
        }
        if at.is_whole() {
            let edit = VoxelEdit {
                at: at.cell,
                voxel: paint,
                ship,
            };
            let done = match ship {
                None => self.edit_as(name, edit).is_ok(),
                Some(_) => matches!(self.edit_ship_as(name, edit), Ok(ShipEdit::Taken)),
            };
            if !done {
                return Err(self.still(&small));
            }
        } else if let Carving::Refused(still) = self.carve_as(name, small) {
            return Err(still);
        }
        // (The game only counts what a voxel costs: it is told of the rest.)
        if ore > 0 {
            self.pay(name, ore);
            self.tell_purse(name);
        }
        let grid = self.circuits.entry(ship).or_default();
        grid.put(at, id, circuit, &ports);
        self.dirty = true;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mmo_protocol::ShipPlace;
    use mmo_protocol::small::Small;

    #[test]
    fn a_region_in_a_block_works_is_kept_and_can_hold_another() {
        let dir = std::env::temp_dir().join(format!("mmo-worlds-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        let mut galaxy = Galaxy::load_or_create(&dir, "test", 1).unwrap();
        galaxy.arrive("Ada", true);
        let (presence, _) = galaxy.come_aboard("Ada", true);
        galaxy.players.get_mut("Ada").unwrap().mode = Mode::Creative;
        let place = ShipPlace {
            position: [0.0, 2.0, 0.0],
            rotation: [0.0, 0.0, 0.0, 1.0],
            frame: Default::default(),
        };
        let id = galaxy.new_ship("Ada", place).unwrap();
        // (Whoever is aboard is at the station's; a ship's from its controls.)
        galaxy.pilots.insert(id, "Ada".into());
        let ship = None;
        let set = |galaxy: &mut Galaxy, x: i32, kind: Kind| {
            let edit = VoxelEdit {
                at: [x, 40, 0],
                voxel: kind.paint(),
                ship,
            };
            assert!(galaxy.edit_as("Ada", edit).is_ok());
        };
        for (x, kind) in [
            (0, Kind::Or),
            (1, Kind::Not),
            (2, Kind::Or),
            (10, Kind::Activator),
        ] {
            set(&mut galaxy, x, kind);
        }
        let at = |x: i32| Spot::from([x, 40, 0]);
        for (from, to) in [(0, 1), (1, 2)] {
            assert_eq!(galaxy.link(presence, ship, at(from), at(to)), Some(true));
        }
        let (a, b) = ([0, 40, 0], [2, 40, 0]);
        let world = galaxy.make_world(presence, "Ada", ship, (a, b), " Inverseur ");
        let world = world.unwrap();
        assert_eq!(
            (world.id, world.name.as_str(), world.ports.len()),
            (1, "Inverseur", 2)
        );
        // The same again is the same; nothing is nothing.
        let again = galaxy
            .make_world(presence, "Ada", ship, (b, a), "x")
            .unwrap();
        assert_eq!(again.id, 1);
        let station = galaxy.make_world(presence, "Ada", ship, ([5, 99, 0], [6, 99, 0]), "");
        assert!(station.is_some_and(|w| w.voxels.is_empty() && w.station == Some([5, 99, 0])));
        // Set small, linked from a switch and to a gate.
        let small = Small {
            grain: 2,
            at: [1, 2, 3],
        };
        let block = Spot::new([11, 40, 0], small);
        assert_eq!(galaxy.put_world(presence, "Ada", ship, block, 1), Ok(()));
        set(&mut galaxy, 12, Kind::Or);
        let port = |port: u8| Spot { port, ..block };
        let links = [(at(10), port(1)), (port(2), at(12))];
        for (from, to) in links {
            assert_eq!(galaxy.link(presence, ship, from, to), Some(true));
        }
        assert_eq!(galaxy.link(presence, ship, port(1), at(12)), None);
        let run = |galaxy: &mut Galaxy| (0..12).for_each(|_| drop(galaxy.tick_logic()));
        run(&mut galaxy);
        assert!(galaxy.circuits[&ship].is_on(at(12)));
        assert!(galaxy.press(presence, ship, at(10)));
        run(&mut galaxy);
        assert!(!galaxy.circuits[&ship].is_on(at(12)));
        // The block and what is round it, in another block.
        let (a, b) = ([11, 40, 0], [12, 40, 0]);
        let outer = galaxy
            .make_world(presence, "Ada", ship, (a, b), "")
            .unwrap();
        assert_eq!(outer.worlds, vec![(Spot::new([0; 3], small), 1)]);
        let whole = at(20);
        assert_eq!(
            galaxy.put_world(presence, "Ada", ship, whole, outer.id),
            Ok(())
        );
        // Kept, with its links and its state.
        galaxy.save().unwrap();
        let mut back = Galaxy::load_or_create(&dir, "test", 1).unwrap();
        assert_eq!(back.blocks(ship), galaxy.blocks(ship));
        assert_eq!(back.circuits[&ship].links(), galaxy.circuits[&ship].links());
        assert_eq!(back.worlds, galaxy.worlds);
        run(&mut back);
        assert!(!back.circuits[&ship].is_on(at(12)));
        // No more gates than there may be.
        back.properties.gates = back.gates() + 2;
        back.arrive("Ada", true);
        let (presence, _) = back.come_aboard("Ada", true);
        assert!(back.put_world(presence, "Ada", ship, at(21), 1).is_err());
        // What a block holds is paid for with all that is in it.
        let price = |id: Id| modes::world_cost(&back.worlds[&id], &back.worlds);
        assert!(price(outer.id) > price(1));
        // Taken off: gone with its links.
        let off = SmallEdit {
            at: block.cell,
            small,
            voxel: 0,
            ship,
        };
        assert_eq!(back.carve_as("Ada", off), Carving::Taken);
        assert_eq!(back.blocks(ship).len(), 1);
        assert!(
            back.circuits[&ship]
                .links()
                .iter()
                .all(|(a, b)| a.port + b.port == 0)
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_galaxy_in_a_block_weighs_nothing_and_costs_a_lot() {
        let dir = std::env::temp_dir().join(format!("mmo-galaxies-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        let mut galaxy = Galaxy::load_or_create(&dir, "test", 1).unwrap();
        galaxy.arrive("Ada", false);
        let (presence, _) = galaxy.come_aboard("Ada", false);
        let milky_way = GalaxyIn { kind: 1, seed: 0 };
        let world = galaxy.make_galaxy("Ada", milky_way).unwrap();
        assert!(serde_json::to_string(&world).unwrap().len() < 120);
        let at = Spot::from([0, 40, 0]);
        galaxy.players.get_mut("Ada").unwrap().mode = Mode::Survival;
        assert!(
            galaxy
                .put_world(presence, "Ada", None, at, world.id)
                .is_err()
        );
        galaxy.players.get_mut("Ada").unwrap().ore = modes::GALAXY + 100;
        assert_eq!(
            galaxy.put_world(presence, "Ada", None, at, world.id),
            Ok(())
        );
        assert!(galaxy.players["Ada"].ore <= 100);
        assert_eq!(galaxy.blocks(None), vec![(at, world.id)]);
        std::fs::remove_dir_all(&dir).ok();
    }
}
