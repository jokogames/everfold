//! Whole regions in one block: what is built in a box, its logic with it, kept as a [`World`] and
//! set as a single block of any size, as many times as one likes. Its logic works in there,
//! unseen; what of it reaches the box's sides is linked from outside by the block's ports.
//!
//! A world never changes once made, and holds only ones made before it: a block in a block, as
//! deep as one likes, and never in itself. Each block of it has a state of its own ([`Latch`]).

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::logic::{Cell, Circuit, Kind, Spot};
use crate::packed;
use crate::small::{Divided, KEPT, Node, Packed, SPLIT, Small};

/// Its ports are numbered from 1, on a byte.
pub const MAX_PORTS: usize = 255;

/// The number a world is known by, in the galaxy it was made in.
pub type Id = u32;

/// A galaxy in a block: only what it is known by, whatever its size. (What was changed in it is
/// kept with the galaxy, not here.)
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub struct GalaxyIn {
    /// 0: worked out from nothing but its seed; 1: the Milky Way; 2: Andromeda.
    pub kind: u8,
    #[serde(default)]
    pub seed: u64,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
pub struct World {
    pub id: Id,
    pub name: String,
    /// Who made it.
    pub by: String,
    /// Cells, each way.
    pub size: [u32; 3],
    #[serde(default, with = "packed")]
    pub voxels: Vec<(Cell, u8)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub small: Packed,
    /// Its lowest cell in the station, when it was taken there: where it is as it was built, those
    /// who have its plan know what there is ([`KEPT`], or nothing said).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub station: Option<Cell>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<(Spot, Spot)>,
    /// What was on when it was made: how each block of it starts.
    #[serde(default, skip_serializing_if = "Latch::is_empty")]
    pub latch: Latch,
    /// The worlds in it, each where it is.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub worlds: Vec<(Spot, Id)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ports: Vec<Port>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub galaxy: Option<GalaxyIn>,
}

/// A gate on a side of the box, linked from outside.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Port {
    pub at: Spot,
    /// It says something out; else it is told something.
    pub out: bool,
    /// The side it is on, as [`crate::logic::WAYS`].
    pub side: u8,
}

/// The state of a circuit: its activators on, and the state of the blocks in it.
#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
pub struct Latch {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub on: Vec<Spot>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub within: Vec<(Spot, Latch)>,
}

impl Latch {
    pub fn is_empty(&self) -> bool {
        self.on.is_empty() && self.within.is_empty()
    }
}

/// What a grid has, to take a box of it.
pub struct Region<'a> {
    pub voxels: &'a BTreeMap<Cell, u8>,
    pub small: &'a Divided,
    /// Its logic, and the blocks in it that hold a world.
    pub circuit: Option<&'a Circuit>,
    pub station: bool,
}

impl World {
    /// The box between two cells, both in it.
    pub fn of(region: &Region, a: Cell, b: Cell) -> World {
        let low = [0, 1, 2].map(|k| a[k].min(b[k]));
        let high = [0, 1, 2].map(|k| a[k].max(b[k]));
        let size = [0, 1, 2].map(|k| (i64::from(high[k]) - i64::from(low[k]) + 1) as u32);
        let inside = |c: Cell| (0..3).all(|k| (low[k]..=high[k]).contains(&c[k]));
        let moved = |c: Cell| [0, 1, 2].map(|k| c[k] - low[k]);
        let here = |s: Spot| Spot {
            cell: moved(s.cell),
            ..s
        };
        // (By slices of x: the cells in the box, without going through all the others.)
        let slice = [low[0], i32::MIN, i32::MIN]..=[high[0], i32::MAX, i32::MAX];
        let voxels: Vec<(Cell, u8)> = region
            .voxels
            .range(slice)
            .filter(|(at, _)| inside(**at))
            .map(|(at, paint)| (moved(*at), *paint))
            .collect();
        let mut small = Divided::default();
        for (at, _) in voxels.iter().filter(|(_, paint)| *paint == SPLIT) {
            let from = [0, 1, 2].map(|k| at[k] + low[k]);
            if let Some(node) = region.small.get(from) {
                small.put(*at, node.clone());
            }
        }
        let (mut links, mut latch, mut worlds) = (Vec::new(), Latch::default(), Vec::new());
        if let Some(circuit) = region.circuit {
            worlds = circuit.blocks();
            worlds.retain(|(at, _)| inside(at.cell));
            for (at, _) in &mut worlds {
                *at = here(*at);
            }
            links = circuit.links();
            links.retain(|(from, to)| inside(from.cell) && inside(to.cell));
            for (from, to) in &mut links {
                (*from, *to) = (here(*from), here(*to));
            }
            latch = circuit.latch();
            latch.on.retain(|at| inside(at.cell));
            latch.within.retain(|(at, _)| inside(at.cell));
            for at in latch
                .on
                .iter_mut()
                .chain(latch.within.iter_mut().map(|(at, _)| at))
            {
                *at = here(*at);
            }
        }
        let mut world = World {
            size,
            voxels,
            small: small.packed(),
            station: region.station.then_some(low),
            links,
            latch,
            worlds,
            ..World::default()
        };
        world.ports = world.find_ports(&small);
        world
    }

    /// Its gates, small ones too.
    pub fn gates(&self) -> usize {
        let small = Divided::new(&self.small);
        gates_of(&self.voxels, &small).count()
    }

    /// Whether it holds nothing at all.
    pub fn is_empty(&self) -> bool {
        self.galaxy.is_none() && self.station.is_none() && self.voxels.iter().all(|(_, v)| *v == 0)
    }

    /// The gates on the sides of the box which nothing in it tells anything are its entries; those
    /// which tell nothing in it, its exits.
    fn find_ports(&self, small: &Divided) -> Vec<Port> {
        let told: BTreeSet<Spot> = self.links.iter().map(|(_, to)| *to).collect();
        let telling: BTreeSet<Spot> = self.links.iter().map(|(from, _)| *from).collect();
        let mut ports: Vec<Port> = gates_of(&self.voxels, small)
            .filter(|(_, kind)| kind.may_be_small())
            .filter_map(|(at, _)| {
                let out = match (told.contains(&at), telling.contains(&at)) {
                    (false, true) => false,
                    (true, false) => true,
                    _ => return None,
                };
                let side = side_of(at, self.size)?;
                Some(Port { at, out, side })
            })
            .collect();
        ports.sort_by_key(|p| (p.side, p.at));
        ports.truncate(MAX_PORTS);
        ports
    }

    /// Its logic, and that of the worlds in it, as a block of it was left; `None` when it holds
    /// more gates than `room`, or one that is not there.
    pub fn circuit(
        &self,
        worlds: &BTreeMap<Id, World>,
        latch: &Latch,
        room: &mut usize,
    ) -> Option<Circuit> {
        let small = Divided::new(&self.small);
        *room = room.checked_sub(gates_of(&self.voxels, &small).count())?;
        // (The blocks first: links go to their ports.)
        let mut circuit = Circuit::read(self.voxels.iter().copied(), &small, &[], &latch.on);
        let nothing = Latch::default();
        for (at, id) in &self.worlds {
            // (Only ones made before: it cannot go round.)
            let world = worlds.get(id).filter(|_| *id < self.id)?;
            let state = latch.within.iter().find(|(there, _)| there == at);
            let inner = world.circuit(worlds, state.map_or(&nothing, |(_, l)| l), room)?;
            circuit.put(*at, *id, inner, &world.ports);
        }
        for (from, to) in &self.links {
            circuit.link(*from, *to);
        }
        Some(circuit)
    }
}

fn gates_of<'a>(
    voxels: &'a [(Cell, u8)],
    small: &'a Divided,
) -> impl Iterator<Item = (Spot, Kind)> + 'a {
    voxels
        .iter()
        .map(|(at, paint)| (Spot::from(*at), *paint))
        .chain(small.gates())
        .filter_map(|(at, paint)| Some((at, Kind::of(paint)?)))
}

/// The side of a box a block touches, the first in the order of [`crate::logic::WAYS`].
fn side_of(at: Spot, size: [u32; 3]) -> Option<u8> {
    let Small { grain, at: part } = at.small;
    let last = (1u16 << grain) - 1;
    (0..6u8).find(|side| {
        let k = usize::from(side / 2);
        if side % 2 == 0 {
            at.cell[k] == 0 && part[k] == 0
        } else {
            at.cell[k] as u32 + 1 == size[k] && part[k] == last
        }
    })
}

/// A divided cell without what is only as the station was built.
pub fn bare(node: &Node) -> Node {
    let mut bare = Node::Full(0);
    for (small, paint) in node.leaves() {
        if paint != KEPT {
            bare.set(small, paint);
        }
    }
    bare
}

#[cfg(test)]
mod tests {
    use super::*;

    /// x: a switch, a NOT, a relay on the far side, then a lamp outside.
    fn inverter() -> World {
        let row = [Kind::Or, Kind::Not, Kind::Or];
        let voxels: BTreeMap<Cell, u8> = row
            .iter()
            .enumerate()
            .map(|(x, k)| ([10 + x as i32, 5, 5], k.paint()))
            .chain([([13, 5, 5], 7)])
            .collect();
        let links = [([10, 5, 5], [11, 5, 5]), ([11, 5, 5], [12, 5, 5])];
        let circuit = Circuit::new(voxels.iter().map(|(a, p)| (*a, *p)), links, []);
        let region = Region {
            voxels: &voxels,
            small: &Divided::default(),
            circuit: Some(&circuit),
            station: false,
        };
        World {
            id: 1,
            ..World::of(&region, [12, 5, 5], [10, 5, 5])
        }
    }

    fn port(at: Spot, port: u8) -> Spot {
        Spot { port, ..at }
    }

    fn run(c: &mut Circuit) {
        for _ in 0..12 {
            c.step();
        }
    }

    #[test]
    fn a_box_knows_its_entries_and_its_exits() {
        let world = inverter();
        assert_eq!(world.size, [3, 1, 1]);
        assert_eq!(world.voxels.len(), 3);
        let ports: Vec<(Cell, bool)> = (world.ports.iter()).map(|p| (p.at.cell, p.out)).collect();
        assert_eq!(ports, [([0, 0, 0], false), ([2, 0, 0], true)]);
        assert_eq!([world.ports[0].side, world.ports[1].side], [0, 1]);
        let text = serde_json::to_string(&world).unwrap();
        assert_eq!(serde_json::from_str::<World>(&text).unwrap(), world);
    }

    #[test]
    fn a_block_works_as_what_it_was_made_of_and_so_does_one_in_another() {
        let one = inverter();
        let mut worlds = BTreeMap::from([(1, one.clone())]);
        // A grid with a switch, two blocks of it one after the other, and a lamp.
        let (switch, lamp) = (Spot::from([0; 3]), Spot::from([5, 0, 0]));
        let (a, b) = (Spot::from([1, 0, 0]), Spot::from([2, 0, 0]));
        let build =
            |worlds: &BTreeMap<Id, World>, blocks: &[(Spot, Id)], links: &[(Spot, Spot)]| {
                let mut c = Circuit::new([([0; 3], Kind::Activator.paint())], [], []);
                let mut room = 100;
                for (at, id) in blocks {
                    let world = &worlds[id];
                    let inner = world.circuit(worlds, &world.latch, &mut room).unwrap();
                    c.put(*at, *id, inner, &world.ports);
                }
                for (from, to) in links {
                    assert_eq!(c.link(*from, *to), Some(true), "{from:?} {to:?}");
                }
                c
            };
        let links = [
            (switch, port(a, 1)),
            (port(a, 2), port(b, 1)),
            (port(b, 2), lamp),
        ];
        let mut c = build(&worlds, &[(a, 1), (b, 1)], &links);
        run(&mut c);
        assert!(c.is_on(port(a, 2)) && !c.is_on(port(b, 2)) && !c.is_on(lamp));
        c.press(switch);
        run(&mut c);
        assert!(!c.is_on(port(a, 2)) && c.is_on(port(b, 2)) && c.is_on(lamp));
        // Not from an entry, nor to an exit.
        assert_eq!(c.link(port(a, 1), lamp), None);
        assert_eq!(c.link(switch, port(a, 2)), None);
        // One in another: the block between two relays, all in a box.
        let voxels: BTreeMap<Cell, u8> = [
            ([0, 0, 0], Kind::Or.paint()),
            ([1, 0, 0], Kind::World.paint()),
            ([2, 0, 0], Kind::Or.paint()),
        ]
        .into();
        let inner = one.circuit(&worlds, &one.latch, &mut 100).unwrap();
        let mut circuit = Circuit::new(voxels.iter().map(|(a, p)| (*a, *p)), [], []);
        circuit.put(a, 1, inner, &one.ports);
        circuit.link([0; 3], port(a, 1));
        circuit.link(port(a, 2), [2, 0, 0]);
        let region = Region {
            voxels: &voxels,
            small: &Divided::default(),
            circuit: Some(&circuit),
            station: false,
        };
        let two = World {
            id: 2,
            ..World::of(&region, [0; 3], [2, 0, 0])
        };
        assert_eq!((two.ports.len(), two.links.len()), (2, 2));
        worlds.insert(2, two);
        let links = [(switch, port(b, 1)), (port(b, 2), lamp)];
        let mut c = build(&worlds, &[(b, 2)], &links);
        run(&mut c);
        assert!(c.is_on(lamp));
        c.press(switch);
        run(&mut c);
        assert!(!c.is_on(lamp));
        assert_eq!(c.gates(), 1 + 1 + 3 + 3);
        // The block taken off: its links go, the lamp goes out.
        c.press(switch);
        run(&mut c);
        assert!(c.is_on(lamp));
        c.set(b, 0);
        run(&mut c);
        assert!(!c.is_on(lamp) && c.links().is_empty());
        // Too many gates, or one that is not there: refused.
        assert!(
            worlds[&2]
                .circuit(&worlds, &Latch::default(), &mut 5)
                .is_none()
        );
        worlds.remove(&1);
        assert!(
            worlds[&2]
                .circuit(&worlds, &Latch::default(), &mut 99)
                .is_none()
        );
    }

    #[test]
    fn each_block_keeps_its_own_state() {
        let voxels: BTreeMap<Cell, u8> = [
            ([0; 3], Kind::Activator.paint()),
            ([1, 0, 0], Kind::Or.paint()),
        ]
        .into();
        let circuit = Circuit::new(
            voxels.iter().map(|(a, p)| (*a, *p)),
            [([0; 3], [1, 0, 0])],
            [],
        );
        let world = World {
            id: 1,
            ..World::of(
                &Region {
                    voxels: &voxels,
                    small: &Divided::default(),
                    circuit: Some(&circuit),
                    station: false,
                },
                [0; 3],
                [1, 0, 0],
            )
        };
        let worlds = BTreeMap::from([(1, world.clone())]);
        let (a, b) = (Spot::from([1, 0, 0]), Spot::from([2, 0, 0]));
        let mut c = Circuit::new([([0; 3], Kind::Activator.paint())], [], []);
        for at in [a, b] {
            let inner = world.circuit(&worlds, &world.latch, &mut 99).unwrap();
            c.put(at, 1, inner, &world.ports);
        }
        c.link([0; 3], port(a, 1));
        c.press([0; 3]);
        run(&mut c);
        assert!(c.is_on(port(a, 2)) && !c.is_on(port(b, 2)));
        // Pressed on its port, as the switch it is.
        assert!(c.press(port(b, 1)));
        run(&mut c);
        assert!(c.is_on(port(b, 2)));
        let latch = c.latch();
        assert_eq!(latch.within.len(), 2);
        let mut room = 99;
        let back = world.circuit(&worlds, &latch.within[1].1, &mut room);
        assert!(back.unwrap().is_on([0; 3]));
    }
}
