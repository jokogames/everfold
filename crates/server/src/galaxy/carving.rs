//! Voxels smaller than a cell ([`mmo_protocol::small`]) set and taken off. A grid's voxels have
//! [`SPLIT`] where a cell is divided, so that all that only asks whether something is there needs
//! know nothing of it. Of the station, the server knows only what was changed: a part of a cell
//! nobody touched is [`KEPT`].

use mmo_protocol::logic::{Cell, Kind, Spot, unlit};
use mmo_protocol::realm::What;
use mmo_protocol::small::{KEPT, Node, SPLIT, Small, SmallEdit};
use mmo_protocol::{MAX_BASE_REACH, MAX_SHIP_REACH, ServerMessage, VoxelEdit};

use super::{Galaxy, MAX_EDIT_REACH, MAX_PAINT};
use crate::properties::Properties;

/// What a cell of the station was before someone changed it: none, as it was built.
pub(super) type Was = Option<(u8, Option<Node>)>;

/// What came of a small voxel's change.
#[derive(Debug, PartialEq)]
pub enum Carving {
    Taken,
    /// The last voxel of a base, taken off.
    Removed,
    /// Refused: what is there still, to tell who asked.
    Refused(Vec<ServerMessage>),
}

impl Galaxy {
    /// What whoever runs the server has set.
    pub fn properties(&self) -> &Properties {
        &self.properties
    }

    pub(super) fn was(&self, at: Cell) -> Was {
        let voxel = *self.station_edits.get(&at)?;
        Some((voxel, self.station_small.get(at).cloned()))
    }

    /// A cell of the station as it was, and what tells it.
    pub(super) fn put_back(&mut self, at: Cell, was: Was) -> Vec<ServerMessage> {
        self.station_small.whole(at);
        let whole = |voxel| ServerMessage::Edited {
            edit: VoxelEdit {
                at,
                voxel,
                ship: None,
            },
        };
        self.dirty = true;
        match was {
            Some((SPLIT, Some(node))) => {
                self.station_edits.insert(at, SPLIT);
                self.rewire(None, at, Small::WHOLE, 0);
                let mut told = vec![whole(0)];
                told.extend(carved(at, None, &node));
                for (small, paint) in node.leaves() {
                    self.rewire(None, at, small, paint);
                }
                self.station_small.put(at, node);
                told
            }
            Some((voxel, _)) => {
                self.edit(VoxelEdit {
                    at,
                    voxel,
                    ship: None,
                });
                vec![whole(voxel)]
            }
            None => {
                self.station_edits.remove(&at);
                self.rewire(None, at, Small::WHOLE, 0);
                vec![whole(0)]
            }
        }
    }

    /// A player changes a voxel smaller than a cell. In survival an ore opens a cell: what one
    /// then sets in it is free.
    pub fn carve_as(&mut self, name: &str, mut edit: SmallEdit) -> Carving {
        edit.voxel = unlit(edit.voxel);
        // What the station was built of is nobody's to take: only what players set there.
        if edit.ship.is_none() && edit.voxel == 0 && !self.set_by_someone(&edit) {
            return Carving::Refused(Vec::new());
        }
        if edit.ship.is_none() && self.lent(name, edit.at) {
            return Carving::Refused(self.still(&edit));
        }
        if self.is_kept_off(name, What::Build, edit.ship) {
            return Carving::Refused(self.still(&edit));
        }
        let empty = self.voxel(edit.ship, edit.at) == 0;
        let ore = if empty {
            self.costs(name, edit.ship, edit.at, edit.voxel)
        } else {
            0
        };
        if !self.may_pay(name, ore) {
            self.tell_purse(name);
            return Carving::Refused(self.still(&edit));
        }
        let was = edit.ship.is_none().then(|| self.was(edit.at));
        if !self.may_carve(&edit) {
            return Carving::Refused(self.still(&edit));
        }
        self.pay(name, ore);
        if let Some(was) = was {
            self.borrow(name, edit.at, was);
        }
        self.carve(edit)
    }

    /// Whether something players set is where a small voxel of the station is to change.
    fn set_by_someone(&self, edit: &SmallEdit) -> bool {
        match self.station_small.get(edit.at) {
            Some(node) if edit.small.is_sane() => {
                let parts = node.leaves_in(edit.small);
                parts.iter().any(|(_, voxel)| ![0, KEPT].contains(voxel))
            }
            Some(_) => false,
            None => self.voxel(None, edit.at) != 0,
        }
    }

    fn may_carve(&self, edit: &SmallEdit) -> bool {
        let (divided, reach, whole, most) = match edit.ship {
            None => (
                &self.station_small,
                MAX_EDIT_REACH,
                self.station_edits.len(),
                self.properties.station_voxels,
            ),
            Some(id) => {
                let Some(ship) = self.ships.get(&id).filter(|s| !s.starter) else {
                    return false;
                };
                // (Not its core.)
                if !ship.base && edit.at == [0; 3] {
                    return false;
                }
                let reach = if ship.base {
                    MAX_BASE_REACH
                } else {
                    MAX_SHIP_REACH
                };
                let most = self.properties.ship_voxels;
                (&ship.small, reach, ship.voxels.len(), most)
            }
        };
        let here = self.voxel(edit.ship, edit.at);
        // (Setting one adds eight at each halving.)
        let room = edit.voxel == 0
            || divided.count() + 8 * usize::from(edit.small.grain) <= self.properties.small_voxels
                && (whole < most || here != 0);
        edit.small.is_sane()
            && (1..=self.properties.grain).contains(&edit.small.grain)
            && edit.at.iter().all(|c| c.abs() <= reach)
            && edit.voxel <= MAX_PAINT
            // (Not all active blocks may be small, and none is cut.)
            && Kind::of(edit.voxel).is_none_or(Kind::may_be_small)
            && Kind::of(here).is_none()
            && divided
                .get(edit.at)
                .and_then(|node| node.voxel(edit.small))
                .is_none_or(|(there, paint)| there == edit.small || Kind::of(paint).is_none())
            && room
    }

    fn carve(&mut self, edit: SmallEdit) -> Carving {
        let SmallEdit {
            at,
            small,
            voxel,
            ship,
        } = edit;
        self.dirty = true;
        let Some(id) = ship else {
            let was = self.station_edits.get(&at).copied().unwrap_or(KEPT);
            // (Taken off where the station is as it was built: so it is again, nothing to keep.)
            let untouched = match self.station_small.get(at) {
                Some(node) => node.leaves().iter().any(|(_, v)| *v == KEPT),
                None => was == KEPT,
            };
            let left = if voxel == 0 && untouched { KEPT } else { voxel };
            match self.station_small.set(at, small, left, was) {
                KEPT => self.station_edits.remove(&at),
                now => self.station_edits.insert(at, now),
            };
            self.rewire(None, at, small, voxel);
            return Carving::Taken;
        };
        let Some(record) = self.ships.get_mut(&id) else {
            return Carving::Refused(Vec::new());
        };
        self.hulls.remove(&id);
        let was = record.voxels.get(&at).copied().unwrap_or(0);
        match record.small.set(at, small, voxel, was) {
            0 => record.voxels.remove(&at),
            now => record.voxels.insert(at, now),
        };
        if record.base && record.voxels.is_empty() {
            self.ships.remove(&id);
            self.circuits.remove(&Some(id));
            return Carving::Removed;
        }
        self.rewire(ship, at, small, voxel);
        Carving::Taken
    }

    /// A grid's logic told of a voxel changed.
    fn rewire(&mut self, ship: Option<u64>, at: Cell, small: Small, voxel: u8) {
        if Kind::of(voxel).is_none() && !self.circuits.contains_key(&ship) {
            return;
        }
        let circuit = self.circuits.entry(ship).or_default();
        circuit.set(Spot::new(at, small), voxel);
        if circuit.is_empty() {
            self.circuits.remove(&ship);
        }
    }

    /// What is where a refused change was to be. (Of what was never changed of the station, the
    /// server knows nothing; but one places in the air.)
    pub(super) fn still(&self, edit: &SmallEdit) -> Vec<ServerMessage> {
        if !edit.small.is_sane() {
            return Vec::new();
        }
        let divided = match edit.ship {
            None => self.station_small.get(edit.at),
            Some(id) => self.ships.get(&id).and_then(|s| s.small.get(edit.at)),
        };
        let whole = self.voxel(edit.ship, edit.at);
        if Kind::of(whole).is_some() {
            let edit = VoxelEdit {
                at: edit.at,
                voxel: whole,
                ship: edit.ship,
            };
            return vec![ServerMessage::Edited { edit }];
        }
        let leaves = match divided {
            Some(node) => match node.voxel(edit.small) {
                Some((gate, paint)) if Kind::of(paint).is_some() => vec![(gate, paint)],
                _ => node.leaves_in(edit.small),
            },
            None => vec![(edit.small, whole)],
        };
        leaves
            .into_iter()
            .map(|(small, voxel)| ServerMessage::Carved {
                edit: SmallEdit {
                    small,
                    voxel: if voxel == KEPT { 0 } else { voxel },
                    ..*edit
                },
            })
            .collect()
    }
}

/// A divided cell told voxel by voxel, over air.
fn carved(at: Cell, ship: Option<u64>, node: &Node) -> Vec<ServerMessage> {
    node.leaves()
        .into_iter()
        .filter(|(_, voxel)| ![0, KEPT].contains(voxel))
        .map(|(small, voxel)| ServerMessage::Carved {
            edit: SmallEdit {
                at,
                small,
                voxel,
                ship,
            },
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::galaxy::ShipEdit;
    use mmo_protocol::ShipPlace;

    fn galaxy(name: &str) -> (std::path::PathBuf, Galaxy) {
        let dir = std::env::temp_dir().join(format!("mmo-small-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        let galaxy = Galaxy::load_or_create(&dir, "test", 1).unwrap();
        (dir, galaxy)
    }

    fn edit(ship: Option<u64>, at: Cell, small: (u8, [u16; 3]), voxel: u8) -> SmallEdit {
        SmallEdit {
            at,
            small: Small {
                grain: small.0,
                at: small.1,
            },
            voxel,
            ship,
        }
    }

    fn a_ship(galaxy: &mut Galaxy) -> u64 {
        let place = ShipPlace {
            position: [0.0, 2.0, 0.0],
            rotation: [0.0, 0.0, 0.0, 1.0],
            frame: Default::default(),
        };
        galaxy.new_ship("Ada", place).unwrap()
    }

    #[test]
    fn small_voxels_stay_from_one_time_to_the_next() {
        let (dir, mut galaxy) = galaxy("stay");
        galaxy.arrive("Ada", true);
        let id = a_ship(&mut galaxy);
        let mine = [1, 0, 0];
        let one = edit(Some(id), mine, (2, [3, 0, 1]), 7);
        assert_eq!(galaxy.carve_as("Ada", one), Carving::Taken);
        let deck = edit(None, [4, -1, 4], (2, [0, 3, 0]), 9);
        let built = SmallEdit { voxel: 0, ..deck };
        let no = Carving::Refused(Vec::new());
        assert_eq!(galaxy.carve_as("Ada", built), no);
        assert_eq!(galaxy.carve_as("Ada", deck), Carving::Taken);
        galaxy.save().unwrap();
        let mut again = Galaxy::load_or_create(&dir, "test", 1).unwrap();
        for galaxy in [&galaxy, &again] {
            let ship = galaxy.ship(id).unwrap();
            assert_eq!(ship.voxels, vec![(mine, SPLIT)]);
            assert_eq!(ship.small, galaxy.ships[&id].small.packed());
            let node = galaxy.ships[&id].small.get(mine).unwrap();
            assert_eq!(*node.part(one.small), Node::Full(7));
            let kept = galaxy.station_small.get([4, -1, 4]).unwrap();
            assert_eq!(*kept.part(deck.small), Node::Full(9));
            assert_eq!(kept.at_point([0.9; 3]), KEPT);
        }
        // Taken off again, nothing is left of it; a whole voxel over small ones is whole.
        let off = SmallEdit { voxel: 0, ..one };
        assert_eq!(again.carve_as("Ada", off), Carving::Taken);
        assert!(again.ships[&id].voxels.is_empty());
        let off = SmallEdit { voxel: 0, ..deck };
        assert_eq!(again.carve_as("Ada", off), Carving::Taken);
        assert!(again.station_small.get(deck.at).is_none());
        assert!(!again.station_edits.contains_key(&deck.at));
        again.carve_as("Ada", one);
        let whole = VoxelEdit {
            at: mine,
            voxel: 3,
            ship: Some(id),
        };
        assert_eq!(again.edit_ship(whole), ShipEdit::Taken);
        assert_eq!(again.ships[&id].voxels[&mine], 3);
        assert_eq!(again.ships[&id].small.count(), 0);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_coarser_server_keeps_what_is_finer_and_takes_no_more() {
        let (dir, mut galaxy) = galaxy("coarser");
        galaxy.arrive("Ada", true);
        let id = a_ship(&mut galaxy);
        let fine = edit(Some(id), [1, 0, 0], (2, [0, 0, 0]), 7);
        assert_eq!(galaxy.carve_as("Ada", fine), Carving::Taken);
        galaxy.properties = Properties {
            grain: 1,
            ..Properties::default()
        };
        let more = edit(Some(id), [1, 0, 0], (2, [1, 0, 0]), 7);
        let still = ServerMessage::Carved {
            edit: SmallEdit { voxel: 0, ..more },
        };
        assert_eq!(galaxy.carve_as("Ada", more), Carving::Refused(vec![still]));
        assert_eq!(galaxy.ships[&id].voxels[&[1, 0, 0]], SPLIT);
        let off = edit(Some(id), [1, 0, 0], (1, [0, 0, 0]), 0);
        assert_eq!(galaxy.carve_as("Ada", off), Carving::Taken);
        assert!(galaxy.ships[&id].voxels.is_empty());
        // Neither the core, nor active blocks, nor nonsense.
        for refused in [
            edit(Some(id), [0; 3], (1, [0; 3]), 7),
            edit(Some(id), [2, 0, 0], (1, [0; 3]), Kind::Thruster.paint()),
            edit(Some(id), [2, 0, 0], (1, [2, 0, 0]), 7),
            edit(Some(id), [2, 0, 0], (0, [0; 3]), 7),
            edit(Some(id), [2, 0, 0], (1, [0; 3]), KEPT),
        ] {
            let outcome = galaxy.carve_as("Ada", refused);
            assert!(matches!(outcome, Carving::Refused(_)), "{refused:?}");
        }
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn small_gates_are_linked_kept_and_never_cut() {
        let (dir, mut galaxy) = galaxy("gates");
        galaxy.arrive("Ada", true);
        let id = a_ship(&mut galaxy);
        let cell = [1, 0, 0];
        let (switch, gate) = ((2, [0; 3]), (2, [1, 0, 0]));
        let set = |galaxy: &mut Galaxy, small, kind: Kind| {
            galaxy.carve_as("Ada", edit(Some(id), cell, small, kind.paint()))
        };
        assert_eq!(set(&mut galaxy, switch, Kind::Activator), Carving::Taken);
        assert_eq!(set(&mut galaxy, gate, Kind::Not), Carving::Taken);
        let spot = |small: (u8, [u16; 3])| Spot::new(cell, edit(None, cell, small, 0).small);
        let (from, to) = (spot(switch), spot(gate));
        assert_eq!(galaxy.block_at(Some(id), to), Kind::Not.paint());
        assert_eq!(galaxy.block_at(Some(id), spot((1, [0; 3]))), 0);
        let circuit = galaxy.circuits.get_mut(&Some(id)).unwrap();
        assert_eq!(circuit.link(from, to), Some(true));
        assert!(circuit.press(from));
        for _ in 0..3 {
            circuit.step();
        }
        assert!(!circuit.is_on(to));
        // Not a part of one.
        let cut = edit(Some(id), cell, (3, [0; 3]), 0);
        galaxy.properties.grain = 3;
        let refused = galaxy.carve_as("Ada", cut);
        assert!(matches!(refused, Carving::Refused(told) if told.len() == 1));
        galaxy.save().unwrap();
        let mut again = Galaxy::load_or_create(&dir, "test", 1).unwrap();
        let circuit = &again.circuits[&Some(id)];
        assert_eq!(circuit.links(), vec![(from, to)]);
        assert!(circuit.is_on(from));
        // Taken off, all together: nothing of them is left.
        let off = edit(Some(id), cell, (1, [0; 3]), 0);
        assert_eq!(again.carve_as("Ada", off), Carving::Taken);
        assert!(!again.circuits.contains_key(&Some(id)));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn what_a_tester_carved_goes_with_them() {
        let (dir, mut galaxy) = galaxy("tester");
        galaxy.arrive("Ada", true);
        galaxy.arrive("Special", false);
        let at = [4, 0, 4];
        let hers = edit(None, at, (2, [0; 3]), 7);
        assert_eq!(galaxy.carve_as("Ada", hers), Carving::Taken);
        let before = galaxy.station_small.clone();
        let theirs = edit(None, at, (2, [1, 0, 0]), 9);
        assert_eq!(galaxy.carve_as("Special", theirs), Carving::Taken);
        assert_ne!(galaxy.station_small, before);
        galaxy.save().unwrap();
        let saved = Galaxy::load_or_create(&dir, "test", 1).unwrap();
        assert_eq!(saved.station_small, before);
        galaxy.forget("Special");
        assert_eq!(galaxy.station_small, before);
        assert_eq!(galaxy.station_edits[&at], SPLIT);
        std::fs::remove_dir_all(&dir).ok();
    }
}
