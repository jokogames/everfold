//! Voxels smaller than a quarter of a metre. A cell of a grid is one voxel, as it always was, until
//! something smaller is set in it or taken off it: it is then divided in eight, and those again,
//! only where there is something to tell apart ([`Node`]). What nobody works on finely costs
//! nothing more than before.
//!
//! How small one may build is the server's to say ([`crate::Welcome::grain`]): a grain is how many
//! times a cell is halved. What was built finer than that before stays.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::logic::{Cell, Kind, Spot};
use crate::packed;

/// Metres a side of a whole cell.
pub const CELL: f64 = 0.25;
/// In place of a paint: the cell is divided, its [`Node`] says how.
pub const SPLIT: u8 = 255;
/// In place of a paint, in what the server keeps of the station: as the station was built.
pub const KEPT: u8 = 254;

/// The grain of a server nobody has set: a sixteenth of a metre, a quarter of a cell.
pub const GRAIN: u8 = 2;
/// The finest there can be, about a millimetre: smaller, single precision no longer tells two
/// neighbours apart at the far end of a great base.
pub const FINEST: u8 = 8;

/// Metres a side of a voxel of that grain (whole cells are 0, larger brushes less).
pub fn size_of(grain: i8) -> f64 {
    CELL * 2f64.powi(-i32::from(grain))
}

/// Part of a cell: halved `grain` times, the one at `at` on each axis, from 0 to 2^grain - 1.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Small {
    pub grain: u8,
    pub at: [u16; 3],
}

impl Small {
    /// The whole cell.
    pub const WHOLE: Small = Small {
        grain: 0,
        at: [0; 3],
    };

    pub fn is_sane(&self) -> bool {
        self.grain <= FINEST && self.at.iter().all(|c| u32::from(*c) < 1 << self.grain)
    }

    /// Whether one is in the other, or is it.
    pub fn meets(&self, other: &Small) -> bool {
        let common = self.grain.min(other.grain);
        (0..3).all(|k| self.at[k] >> (self.grain - common) == other.at[k] >> (other.grain - common))
    }

    /// Its lowest corner and its side, the cell being 1.
    pub fn corner(&self) -> ([f32; 3], f32) {
        let side = 1.0 / (1u32 << self.grain) as f32;
        (self.at.map(|c| f32::from(c) * side), side)
    }

    fn child(self, i: usize) -> Small {
        Small {
            grain: self.grain + 1,
            at: [0, 1, 2].map(|k| self.at[k] * 2 + (i >> k & 1) as u16),
        }
    }

    /// Which of the eighths it is in, `deep` halvings down.
    fn way(&self, deep: u8) -> usize {
        let shift = self.grain - 1 - deep;
        (0..3)
            .map(|k| usize::from(self.at[k] >> shift & 1) << k)
            .sum()
    }
}

/// A small voxel changed: [`crate::VoxelEdit`]'s, within its cell.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub struct SmallEdit {
    pub at: Cell,
    pub small: Small,
    pub voxel: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ship: Option<u64>,
}

/// What a cell is made of: one paint (0 is air), or eighths, x first, then y, then z.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Node {
    Full(u8),
    Split(Box<[Node; 8]>),
}

impl Node {
    fn eight(paint: u8) -> Box<[Node; 8]> {
        Box::new(std::array::from_fn(|_| Node::Full(paint)))
    }

    pub fn set(&mut self, small: Small, paint: u8) {
        self.set_from(small, 0, paint);
    }

    fn set_from(&mut self, small: Small, deep: u8, paint: u8) {
        if deep >= small.grain {
            *self = Node::Full(paint);
            return;
        }
        if let Node::Full(was) = *self {
            if was == paint {
                return;
            }
            // (An active block cannot be cut: it goes.)
            let rest = if Kind::of(was).is_some() { 0 } else { was };
            *self = Node::Split(Self::eight(rest));
        }
        if let Node::Split(parts) = self {
            parts[small.way(deep)].set_from(small, deep + 1, paint);
            // (Eight alike are one again, but active blocks: each is its own.)
            if let Node::Full(one) = parts[0]
                && Kind::of(one).is_none()
                && parts[1..].iter().all(|p| *p == Node::Full(one))
            {
                *self = Node::Full(one);
            }
        }
    }

    /// What is there: a part of it, or what that part is in.
    pub fn part(&self, small: Small) -> &Node {
        let mut node = self;
        for deep in 0..small.grain {
            match node {
                Node::Full(_) => break,
                Node::Split(parts) => node = &parts[small.way(deep)],
            }
        }
        node
    }

    /// The voxel a part is, or is in: none when it is divided.
    pub fn voxel(&self, small: Small) -> Option<(Small, u8)> {
        let mut node = self;
        for deep in 0..=small.grain {
            match node {
                Node::Full(paint) => {
                    let up = small.grain - deep;
                    let here = Small {
                        grain: deep,
                        at: small.at.map(|c| c >> up),
                    };
                    return Some((here, *paint));
                }
                Node::Split(_) if deep == small.grain => break,
                Node::Split(parts) => node = &parts[small.way(deep)],
            }
        }
        None
    }

    /// Every voxel under a part, air too, the largest there can be.
    pub fn leaves_in(&self, small: Small) -> Vec<(Small, u8)> {
        let mut out = Vec::new();
        self.part(small).gather(small, &mut out);
        out
    }

    pub fn leaves(&self) -> Vec<(Small, u8)> {
        self.leaves_in(Small::WHOLE)
    }

    fn gather(&self, here: Small, out: &mut Vec<(Small, u8)>) {
        match self {
            Node::Full(paint) => out.push((here, *paint)),
            Node::Split(parts) => {
                for (i, part) in parts.iter().enumerate() {
                    part.gather(here.child(i), out);
                }
            }
        }
    }

    /// How many voxels it has, air too: what it costs to keep.
    pub fn count(&self) -> usize {
        match self {
            Node::Full(_) => 1,
            Node::Split(parts) => parts.iter().map(Node::count).sum(),
        }
    }

    /// Whether all of it is such paints.
    pub fn all(&self, is: &impl Fn(u8) -> bool) -> bool {
        match self {
            Node::Full(paint) => is(*paint),
            Node::Split(parts) => parts.iter().all(|p| p.all(is)),
        }
    }

    /// The voxel at a point, the cell being from 0 to 1.
    pub fn at_point(&self, mut p: [f32; 3]) -> u8 {
        let mut node = self;
        loop {
            match node {
                Node::Full(paint) => return *paint,
                Node::Split(parts) => {
                    let mut i = 0;
                    for (k, c) in p.iter_mut().enumerate() {
                        *c *= 2.0;
                        if *c >= 1.0 {
                            *c -= 1.0;
                            i |= 1 << k;
                        }
                    }
                    node = &parts[i];
                }
            }
        }
    }

    /// The top of the highest voxel that meets a box, no higher than `under`; the cell being from
    /// 0 to 1.
    pub fn top_in(&self, low: [f32; 3], high: [f32; 3], under: f32) -> Option<f32> {
        self.visit(low, high, &mut |corner, side| {
            Some(corner[1] + side).filter(|top| *top <= under)
        })
    }

    /// Whether any voxel meets a box, the cell being from 0 to 1.
    pub fn meets(&self, low: [f32; 3], high: [f32; 3]) -> bool {
        self.visit(low, high, &mut |_, _| Some(1.0)).is_some()
    }

    /// The most that is said of the voxels that meet a box.
    fn visit(
        &self,
        low: [f32; 3],
        high: [f32; 3],
        say: &mut impl FnMut([f32; 3], f32) -> Option<f32>,
    ) -> Option<f32> {
        let mut most: Option<f32> = None;
        self.walk(Small::WHOLE, &mut |here, paint| {
            let (corner, side) = here.corner();
            let near = (0..3).all(|k| corner[k] < high[k] && corner[k] + side > low[k]);
            if near
                && paint.is_some_and(|p| p != 0)
                && let Some(said) = say(corner, side)
            {
                most = Some(most.map_or(said, |m| m.max(said)));
            }
            near
        });
        most
    }

    /// Each part from the largest, with its paint when it is one voxel; its own parts too while
    /// `on` says so.
    pub fn walk(&self, here: Small, on: &mut impl FnMut(Small, Option<u8>) -> bool) {
        match self {
            Node::Full(paint) => {
                on(here, Some(*paint));
            }
            Node::Split(parts) => {
                if on(here, None) {
                    for (i, part) in parts.iter().enumerate() {
                        part.walk(here.child(i), on);
                    }
                }
            }
        }
    }

    /// In few letters: each part from the largest, [`SPLIT`] before the eight of one divided.
    pub fn pack(&self) -> String {
        let mut out = String::new();
        self.walk(Small::WHOLE, &mut |_, paint| {
            packed::write(u32::from(paint.unwrap_or(SPLIT)), &mut out);
            true
        });
        out
    }

    /// None if it is no such thing.
    pub fn unpack(text: &str) -> Option<Node> {
        fn read(letters: &mut impl Iterator<Item = u8>, deep: u8) -> Option<Node> {
            let paint = u8::try_from(packed::read(letters)?).ok()?;
            if paint != SPLIT {
                return Some(Node::Full(paint));
            }
            if deep >= FINEST {
                return None;
            }
            let mut parts = Node::eight(0);
            for part in parts.iter_mut() {
                *part = read(letters, deep + 1)?;
            }
            Some(Node::Split(parts))
        }
        let mut letters = text.bytes();
        let node = read(&mut letters, 0)?;
        letters.next().is_none().then_some(node)
    }
}

/// The active blocks of a divided cell.
pub fn gates(cell: Cell, node: &Node) -> impl Iterator<Item = (Spot, u8)> + use<> {
    node.leaves()
        .into_iter()
        .filter(|(_, paint)| Kind::of(*paint).is_some())
        .map(move |(small, paint)| (Spot::new(cell, small), paint))
}

/// The divided cells of a grid as they travel and are kept.
pub type Packed = Vec<(Cell, String)>;

/// The divided cells of a grid. The grid itself has [`SPLIT`] where each of them is.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Divided {
    cells: BTreeMap<Cell, Node>,
    count: usize,
}

impl Divided {
    pub fn new(packed: &Packed) -> Self {
        let mut divided = Self::default();
        for (at, text) in packed {
            if let Some(node @ Node::Split(_)) = Node::unpack(text) {
                divided.put(*at, node);
            }
        }
        divided
    }

    pub fn packed(&self) -> Packed {
        self.cells.iter().map(|(at, n)| (*at, n.pack())).collect()
    }

    pub fn get(&self, at: Cell) -> Option<&Node> {
        self.cells.get(&at)
    }

    /// The active blocks among them.
    pub fn gates(&self) -> impl Iterator<Item = (Spot, u8)> + '_ {
        self.cells.iter().flat_map(|(at, node)| gates(*at, node))
    }

    pub fn cells(&self) -> impl Iterator<Item = Cell> + '_ {
        self.cells.keys().copied()
    }

    /// How many voxels they have, air too.
    pub fn count(&self) -> usize {
        self.count
    }

    pub fn put(&mut self, at: Cell, node: Node) {
        self.count += node.count();
        if let Some(was) = self.cells.insert(at, node) {
            self.count -= was.count();
        }
    }

    /// The cell is one voxel, or none, again.
    pub fn whole(&mut self, at: Cell) -> Option<Node> {
        let was = self.cells.remove(&at)?;
        self.count -= was.count();
        Some(was)
    }

    /// A part of a cell set, `was` what the grid had there: what it has now.
    pub fn set(&mut self, at: Cell, small: Small, paint: u8, was: u8) -> u8 {
        let mut node = self.whole(at).unwrap_or(Node::Full(was));
        node.set(small, paint);
        match node {
            Node::Full(one) => one,
            split => {
                self.put(at, split);
                SPLIT
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn small(grain: u8, at: [u16; 3]) -> Small {
        Small { grain, at }
    }

    #[test]
    fn a_cell_divides_only_where_it_must_and_becomes_one_again() {
        let mut node = Node::Full(3);
        node.set(small(2, [3, 0, 1]), 0);
        // Seven eighths, and the eight of the one that was cut.
        assert_eq!(node.count(), 15);
        assert_eq!(node.at_point([0.9, 0.1, 0.3]), 0);
        assert_eq!(node.at_point([0.9, 0.3, 0.3]), 3);
        assert_eq!(node.leaves_in(small(2, [3, 0, 1])).len(), 1);
        assert_eq!(node.leaves_in(small(1, [1, 0, 0])).len(), 8);
        assert_eq!(*node.part(small(4, [15, 0, 4])), Node::Full(0));
        node.set(small(2, [3, 0, 1]), 3);
        assert_eq!(node, Node::Full(3));
    }

    #[test]
    fn it_is_solid_where_it_has_voxels_only() {
        let mut node = Node::Full(0);
        for x in 0..4 {
            for z in 0..4 {
                node.set(small(2, [x, 0, z]), 5);
            }
        }
        let all = ([0.0; 3], [1.0; 3]);
        assert_eq!(node.top_in(all.0, all.1, 1.0), Some(0.25));
        assert_eq!(node.top_in(all.0, all.1, 0.2), None);
        assert!(node.meets([0.1, 0.2, 0.1], [0.2, 0.5, 0.2]));
        assert!(!node.meets([0.1, 0.25, 0.1], [0.2, 0.5, 0.2]));
    }

    #[test]
    fn it_travels_whole_and_nonsense_is_refused() {
        let mut divided = Divided::default();
        assert_eq!(divided.set([1, 2, 3], small(8, [255, 0, 7]), 9, 0), SPLIT);
        assert_eq!(divided.set([1, 2, 3], small(1, [0, 1, 0]), KEPT, 0), SPLIT);
        assert_eq!(Divided::new(&divided.packed()), divided);
        assert_eq!(divided.count(), 1 + 7 * 8);
        assert_eq!(divided.set([1, 2, 3], Small::WHOLE, 4, 0), 4);
        assert_eq!((divided.count(), divided.cells().count()), (0, 0));
        let mut deep = String::new();
        for _ in 0..40 {
            packed::write(u32::from(SPLIT), &mut deep);
        }
        assert!(Node::unpack(&deep).is_none() && Node::unpack("").is_none());
        assert!(!small(2, [4, 0, 0]).is_sane() && !small(9, [0; 3]).is_sane());
    }
}
