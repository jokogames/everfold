//! Special's platform ([`mmo_protocol::platform`]) among the ships of the galaxy: a base in its
//! own beacon's frame, and the small ships that go with it.

use std::collections::{BTreeMap, BTreeSet};

use mmo_protocol::logic::{Cell, Circuit};
use mmo_protocol::nav::Frame;
use mmo_protocol::{BASE_FOOT, Place, SPECIAL, ServerMessage, ShipPlace, platform};

use super::{Galaxy, ShipRecord};

fn there(position: [f32; 3]) -> ShipPlace {
    ShipPlace {
        position,
        rotation: [0.0, 0.0, 0.0, 1.0],
        frame: Frame::platform(),
    }
}

fn record(name: &str, place: ShipPlace, voxels: BTreeMap<Cell, u8>, base: bool) -> ShipRecord {
    ShipRecord {
        name: name.to_string(),
        owner: SPECIAL.to_string(),
        place,
        voxels,
        starter: false,
        design: None,
        fresh: false,
        hold: 0.0,
        gas: BTreeMap::new(),
        base,
        tree: false,
        small: Default::default(),
    }
}

impl Galaxy {
    fn add(&mut self, record: ShipRecord, links: &[(Cell, Cell)]) -> u64 {
        let id = self.next_ship.max(1);
        self.next_ship = id + 1;
        let mut circuit = Circuit::new(
            record.voxels.iter().map(|(at, v)| (*at, *v)),
            links.iter().copied(),
            if record.base {
                platform::latched()
            } else {
                Vec::new()
            },
        );
        circuit.settle();
        if !circuit.is_empty() {
            self.circuits.insert(Some(id), circuit);
        }
        self.ships.insert(id, record);
        self.dirty = true;
        id
    }

    /// The platform there, and its ships: built the first time, or when its plan has changed so
    /// much that nothing of what was done to it holds. What the plan has more than the one it was
    /// kept from starts as it was built.
    pub(super) fn ready_platform(&mut self, plan: u32) {
        let old: Vec<u64> = self
            .ships
            .iter()
            .filter(|(id, s)| !platform::keeps(plan) && (self.is_platform(**id) || is_toy(s)))
            .map(|(id, _)| *id)
            .collect();
        for id in old {
            self.ships.remove(&id);
            self.circuits.remove(&Some(id));
        }
        if !self.ships.keys().any(|id| self.is_platform(*id)) {
            let (voxels, links) = platform::plan();
            let place = there([0.0, BASE_FOOT, 0.0]);
            self.add(
                record("Plateforme de Special", place, voxels.clone(), true),
                links,
            );
            self.ready_toys();
        } else if plan < platform::PLAN {
            let there = (self.ships.keys().copied()).filter(|id| self.is_platform(*id));
            for id in there.collect::<Vec<u64>>() {
                if let Some(circuit) = self.circuits.get_mut(&Some(id)) {
                    for at in platform::latched() {
                        if !circuit.is_on(at) {
                            circuit.press(at);
                        }
                    }
                }
            }
            self.dirty = true;
        }
    }

    pub(super) fn is_platform(&self, id: u64) -> bool {
        self.ships
            .get(&id)
            .is_some_and(|s| s.base && s.place.frame == Frame::platform())
    }

    /// Its small ships where they start, those taken apart built again: what they are now, to tell
    /// everyone.
    fn ready_toys(&mut self) -> Vec<ServerMessage> {
        let mut told = Vec::new();
        for toy in platform::toys() {
            let id = self
                .ships
                .iter()
                .find(|(_, s)| is_toy(s) && s.name == toy.name)
                .map(|(id, _)| *id);
            let place = there(toy.position);
            let Some(id) = id else {
                let voxels = toy.voxels.into_iter().collect();
                let id = self.add(record(toy.name, place, voxels, false), &toy.links);
                told.extend(self.ship(id).map(|ship| ServerMessage::ShipAdded {
                    ship: Box::new(ship),
                }));
                continue;
            };
            if self.pilots.contains_key(&id) {
                continue;
            }
            self.drifts.remove(&id);
            self.spins.remove(&id);
            let built: BTreeMap<Cell, u8> = toy.voxels.into_iter().collect();
            let Some(ship) = self.ships.get_mut(&id) else {
                continue;
            };
            ship.place = place;
            if ship.voxels == built {
                told.push(ServerMessage::ShipMoved { ship: id, place });
                continue;
            }
            // Changed since: as it was built.
            ship.voxels = built;
            ship.small = Default::default();
            self.hulls.remove(&id);
            self.wire(id, &toy.links, &[]);
            told.extend(self.ship(id).map(|ship| ServerMessage::Redrawn {
                ship: Box::new(ship),
            }));
        }
        self.dirty = true;
        told
    }

    /// The logic of one of its grids as it was built.
    fn wire(&mut self, id: u64, links: &[(Cell, Cell)], latched: &[Cell]) {
        let Some(ship) = self.ships.get(&id) else {
            return;
        };
        let mut circuit = Circuit::new(
            ship.voxels.iter().map(|(at, v)| (*at, *v)),
            links.iter().copied(),
            latched.iter().copied(),
        );
        circuit.settle();
        if circuit.is_empty() {
            self.circuits.remove(&Some(id));
        } else {
            self.circuits.insert(Some(id), circuit);
        }
    }

    /// The platform as its plan has it, and its small ships at their places, unless someone is
    /// there: what changed, to tell everyone.
    pub(super) fn platform_anew(&mut self) -> Vec<ServerMessage> {
        if self.on_the_platform() {
            return Vec::new();
        }
        let mut told = Vec::new();
        let (voxels, links) = platform::plan();
        let ids: Vec<u64> = (self.ships.keys().copied())
            .filter(|id| self.is_platform(*id))
            .collect();
        for id in ids {
            let changed = self.ships.get_mut(&id).is_some_and(|ship| {
                let changed = ship.voxels != *voxels;
                if changed {
                    ship.voxels.clone_from(voxels);
                    ship.small = Default::default();
                }
                changed
            });
            let linked = |g: &Self| g.circuits.get(&Some(id)).map(Circuit::links);
            let before = linked(self);
            self.wire(id, links, &platform::latched());
            self.hulls.remove(&id);
            if changed || before != linked(self) {
                told.extend(self.ship(id).map(|ship| ServerMessage::Redrawn {
                    ship: Box::new(ship),
                }));
            }
        }
        told.extend(self.ready_toys());
        self.dirty = true;
        told
    }

    /// Special comes, on the platform, their ship beside them; it is as its plan has it, its small
    /// ships at their places, if nobody else is there. What changed, to tell everyone.
    pub(super) fn special_comes(&mut self, name: &str, starter: Option<u64>) -> Vec<ServerMessage> {
        if let Some(record) = self.players.get_mut(name) {
            record.place = Some(Place {
                position: platform::ARRIVAL,
                heading: platform::HEADING,
                frame: Frame::platform(),
                drift: None,
            });
            record.helm = None;
        }
        if let Some(id) = starter {
            self.homes.remove(&id);
            self.flights.remove(&id);
            self.drifts.remove(&id);
            if let Some(ship) = self.ships.get_mut(&id) {
                ship.place = there(platform::DOCK);
            }
        }
        self.platform_anew()
    }

    /// Whether anyone is there, on foot or flying: its circuits rest otherwise.
    pub(super) fn on_the_platform(&self) -> bool {
        let at = Frame::platform();
        let flown = |id: &u64| self.ships.get(id).is_some_and(|s| s.place.frame == at);
        self.pilots.keys().any(flown)
            || self.present.values().any(|p| {
                p.frame == at && !p.ghost && !self.pilots.values().any(|name| *name == p.name)
            })
    }

    /// The grids that rest now: those there, while nobody is to see them.
    pub(super) fn resting(&self) -> BTreeSet<Option<u64>> {
        if self.on_the_platform() {
            return BTreeSet::new();
        }
        self.ships
            .iter()
            .filter(|(_, s)| s.place.frame == Frame::platform())
            .map(|(id, _)| Some(*id))
            .collect()
    }
}

pub(super) fn is_toy(ship: &ShipRecord) -> bool {
    is_toys(&ship.owner, &ship.name)
}

pub(super) fn is_toys(owner: &str, name: &str) -> bool {
    owner == SPECIAL && platform::TOYS.contains(&name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use mmo_protocol::VoxelEdit;
    use mmo_protocol::logic::{Kind, RATE};
    use mmo_protocol::platform::EXPERIMENTS;

    fn galaxy(name: &str) -> (std::path::PathBuf, Galaxy) {
        let dir = std::env::temp_dir().join(format!("mmo-platform-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        let galaxy = Galaxy::load_or_create(&dir, "test", 1).unwrap();
        (dir, galaxy)
    }

    fn run(galaxy: &mut Galaxy, seconds: usize) {
        for _ in 0..seconds * RATE as usize {
            galaxy.tick_senses();
            galaxy.tick_logic();
            galaxy.tick_moves();
        }
    }

    fn the_platform(galaxy: &Galaxy) -> u64 {
        let found: Vec<u64> = (galaxy.ships.keys())
            .filter(|id| galaxy.is_platform(**id))
            .copied()
            .collect();
        assert_eq!(found.len(), 1);
        found[0]
    }

    fn toy(galaxy: &Galaxy, name: &str) -> ShipPlace {
        galaxy
            .ships
            .values()
            .find(|s| s.name == name)
            .unwrap()
            .place
    }

    /// A platform kept from the plan before the computer's: what was built there stays, and the
    /// computer comes with its program.
    #[test]
    fn a_new_plan_keeps_what_was_built() {
        let (dir, mut galaxy) = galaxy("plan");
        let id = the_platform(&galaxy);
        let mine = [0, 0, 0];
        let edit = VoxelEdit {
            at: mine,
            voxel: Kind::Activator.paint(),
            ship: Some(id),
        };
        assert_eq!(galaxy.edit_ship(edit), crate::galaxy::ShipEdit::Taken);
        galaxy.circuits.get_mut(&Some(id)).unwrap().press(mine);
        galaxy.save().unwrap();
        let path = galaxy.path.clone();
        let mut saved: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(saved["platform"], platform::PLAN);
        saved["platform"] = 1.into();
        saved["ships"][id.to_string()]["latched"] = serde_json::json!([mine]);
        std::fs::write(&path, saved.to_string()).unwrap();
        for _ in 0..2 {
            let mut galaxy = Galaxy::load_or_create(&dir, "test", 1).unwrap();
            assert_eq!(the_platform(&galaxy), id);
            assert_eq!(galaxy.ships[&id].voxels[&mine], Kind::Activator.paint());
            let latched = galaxy.circuits[&Some(id)].latched();
            let on: BTreeSet<Cell> = latched.into_iter().map(|at| at.cell).collect();
            let mut wanted: BTreeSet<Cell> = platform::latched().into_iter().collect();
            wanted.insert(mine);
            assert_eq!(on, wanted);
            galaxy.save().unwrap();
        }
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn special_always_comes_to_the_platform_their_ship_beside() {
        let (dir, mut galaxy) = galaxy("comes");
        let (welcome, out, _) = galaxy.arrive(SPECIAL, false);
        let place = welcome.place.unwrap();
        assert_eq!(
            (place.position, place.frame),
            (platform::ARRIVAL, Frame::platform())
        );
        assert_eq!(out.unwrap().place, there(platform::DOCK));
        let sent = welcome.ships.iter().find(|s| s.platform).unwrap();
        assert!(sent.voxels.is_empty() && sent.links.is_empty());
        let (presence, _) = galaxy.come_aboard(SPECIAL, false);
        // They fly off, and are back there the next time.
        let ship = galaxy.players[SPECIAL].starter.unwrap();
        galaxy.present.get_mut(&presence).unwrap().from = platform::DOCK;
        assert_eq!(galaxy.pilot(presence, SPECIAL, Some(ship)).len(), 1);
        assert!(galaxy.may_leave_controls(SPECIAL));
        galaxy.let_go(presence, SPECIAL);
        galaxy.leave(presence);
        // What was built there, by them or anyone, is gone when they come back, and so is what
        // was done to its small ships; under whatever number.
        let id = the_platform(&galaxy);
        let toy_id = |g: &Galaxy| *g.ships.iter().find(|(_, s)| s.name == "Palet").unwrap().0;
        let palet = toy_id(&galaxy);
        let edit = |ship, at, voxel| VoxelEdit {
            at,
            voxel,
            ship: Some(ship),
        };
        for (name, reload) in [("Special", false), ("Special7", true)] {
            galaxy.edit_ship(edit(id, [0, 0, 0], 1));
            galaxy.edit_ship(edit(id, [0, -1, 0], 0));
            galaxy.edit_ship(edit(palet, [0, 9, 0], 1));
            if reload {
                galaxy.save().unwrap();
                galaxy = Galaxy::load_or_create(&dir, "test", 1).unwrap();
                assert_eq!(the_platform(&galaxy), id);
                assert_eq!(galaxy.ships[&id].voxels[&[0, 0, 0]], 1);
            }
            let (welcome, _, told) = galaxy.arrive(name, false);
            assert_eq!(welcome.mode, mmo_protocol::Mode::Creative);
            assert_eq!(welcome.place.unwrap().position, platform::ARRIVAL);
            let sent = welcome.ships.iter().find(|s| s.platform).unwrap();
            assert!(sent.voxels.is_empty() && sent.links.is_empty());
            assert!(!galaxy.ships[&palet].voxels.contains_key(&[0, 9, 0]));
            let redrawn = told
                .iter()
                .filter(|m| matches!(m, ServerMessage::Redrawn { .. }));
            assert_eq!(redrawn.count(), 2, "{name}");
        }
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn its_experiments_move_things_while_someone_is_there() {
        let (dir, mut galaxy) = galaxy("moves");
        galaxy.arrive(SPECIAL, false);
        let id = the_platform(&galaxy);
        let start = toy(&galaxy, "Palet");
        run(&mut galaxy, 2);
        assert_eq!(toy(&galaxy, "Palet"), start, "nobody there: it rests");
        let (presence, _) = galaxy.come_aboard(SPECIAL, false);
        let mut seen = (f32::MAX, f32::MIN);
        let (mut turned, mut beacons) = (false, (false, false));
        for second in 0..45 {
            run(&mut galaxy, 1);
            if second >= 8 {
                let x = toy(&galaxy, "Palet").position[0];
                seen = (seen.0.min(x), seen.1.max(x));
            }
            turned |= toy(&galaxy, "Toupie").rotation[1].abs() > 0.9;
            let shuttle = toy(&galaxy, "Navette à balises").position[0];
            beacons = (beacons.0 || shuttle < -9.0, beacons.1 || shuttle > 9.0);
        }
        let middle = EXPERIMENTS[8].at[0] as f32 * 0.25;
        assert!(seen.0 < middle - 3.0 && seen.1 > middle + 3.0, "{seen:?}");
        assert!(turned && beacons == (true, true), "{turned} {beacons:?}");
        // The crate was drawn down, and goes up when asked.
        let low = toy(&galaxy, "Caisse").position[1];
        let [x, z] = EXPERIMENTS[7].at;
        assert!(galaxy.press(presence, Some(id), [x, 4, z + 12].into()));
        run(&mut galaxy, 5);
        let high = toy(&galaxy, "Caisse").position[1];
        assert!(low < 4.0 && high > 4.5, "{low} {high}");
        // The door sees who comes.
        let [x, z] = EXPERIMENTS[4].at;
        let door = [x, 4, z];
        let open = |g: &Galaxy| g.circuits[&Some(id)].is_on(door);
        assert!(!open(&galaxy));
        for (step, wanted) in [(1.5, true), (0.0, true), (-1.5, true), (-9.0, false)] {
            let here = galaxy.present.get_mut(&presence).unwrap();
            here.from = [x as f32 * 0.25, 0.0, z as f32 * 0.25 + step];
            run(&mut galaxy, 1);
            assert_eq!(open(&galaxy), wanted, "{step}");
        }
        assert!(galaxy.circuits[&Some(id)].has(|k| k == Kind::Beacon));
        std::fs::remove_dir_all(&dir).ok();
    }
}
