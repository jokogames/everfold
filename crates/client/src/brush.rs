//! How large a piece the Compas sets and takes off at once: from the smallest voxel the server
//! allows up to a metre. A smaller one than a cell divides it ([`mmo_protocol::small`]); a larger
//! one is many cells. R goes from one size to the next.

use bevy::prelude::*;
use mmo_protocol::logic::{turned, way_of};
use mmo_protocol::small::{Small, size_of};

use crate::voxel::{AIR, Finish, Grid, Voxel};

/// The largest: a metre.
pub const LARGEST: i8 = -2;

/// A change to make: which cell, which part of it, what is to be there.
pub type Change = (IVec3, Small, Voxel);

/// A cube of a grid lined up with its cells: its lowest corner and side in cells, and the cells
/// it is made of, or the part of one.
pub struct Piece {
    pub corner: Vec3,
    pub side: f32,
    pub parts: Vec<(IVec3, Small)>,
}

impl Piece {
    /// The one that has a point (in cells) in it. A large one starts there along `on`, so that it
    /// touches the face aimed at.
    pub fn at(point: Vec3, on: IVec3, grain: i8) -> Self {
        let cell = point.floor().as_ivec3();
        if grain > 0 {
            let grain = grain as u8;
            let n = 1u32 << grain;
            let at = ((point - cell.as_vec3()) * n as f32)
                .floor()
                .clamp(Vec3::ZERO, Vec3::splat(n as f32 - 1.0));
            let small = Small {
                grain,
                at: at.to_array().map(|c| c as u16),
            };
            let (corner, side) = small.corner();
            return Self {
                corner: cell.as_vec3() + Vec3::from_array(corner),
                side,
                parts: vec![(cell, small)],
            };
        }
        let n = 1i32 << -grain;
        let mut low = cell.div_euclid(IVec3::splat(n)) * n;
        for k in 0..3 {
            match on[k] {
                0 => {}
                way if way > 0 => low[k] = cell[k],
                _ => low[k] = cell[k] + 1 - n,
            }
        }
        let parts = (0..n * n * n)
            .map(|i| {
                (
                    low + IVec3::new(i % n, i / n % n, i / (n * n)),
                    Small::WHOLE,
                )
            })
            .collect();
        Self {
            corner: low.as_vec3(),
            side: n as f32,
            parts,
        }
    }

    /// The cell alone.
    #[cfg(test)]
    pub fn whole(cell: IVec3) -> Self {
        Self::at(cell.as_vec3() + 0.5, IVec3::ZERO, 0)
    }

    /// What taking it off changes.
    pub fn take(&self, grid: &Grid) -> Vec<Change> {
        self.parts
            .iter()
            .filter(|(cell, small)| !grid.node(*cell).part(*small).all(&|v| v == AIR))
            .map(|(cell, small)| (*cell, *small, AIR))
            .collect()
    }

    /// What filling it changes: only where nothing is.
    pub fn fill(&self, grid: &Grid, voxel: Voxel) -> Vec<Change> {
        let active = grid.finish(voxel) == Finish::Screen;
        self.parts
            .iter()
            .flat_map(|(cell, small)| {
                let leaves = grid.node(*cell).leaves_in(*small);
                // (An active block needs its cell to itself.)
                let room = !active || leaves.iter().all(|(_, v)| *v == AIR);
                leaves
                    .into_iter()
                    .filter(move |(_, v)| room && *v == AIR)
                    .map(|(small, _)| (*cell, small, voxel))
            })
            .collect()
    }

    /// The same on the other side of a ship: its left and its right change places round its core.
    pub fn mirrored(&self) -> Self {
        let parts = self.parts.iter().map(|(cell, small)| {
            let (cell, small, _) = mirror((*cell, *small, AIR));
            (cell, small)
        });
        Self {
            // (The core is the middle of its cell, not a side of it.)
            corner: self.corner.with_x(1.0 - self.corner.x - self.side),
            side: self.side,
            parts: parts.collect(),
        }
    }

    /// Its middle, in the grid's frame, and its side, metres.
    pub fn placed(&self, grid: &Grid) -> (Vec3, f32) {
        let middle = self.corner + self.side / 2.0;
        (grid.origin + middle * grid.scale, self.side * grid.scale)
    }
}

/// A change on the other side of a ship; what looks somewhere looks the other way across.
pub fn mirror((cell, small, voxel): Change) -> Change {
    let mut there = small;
    there.at[0] = ((1u32 << small.grain) - 1) as u16 - small.at[0];
    let voxel = match way_of(voxel) {
        Some([x, y, z]) => turned(voxel, [-x, y, z]),
        None => voxel,
    };
    (cell.with_x(-cell.x), there, voxel)
}

/// How many cells a volume filled at once may have.
pub const MOST: i32 = 4_096;

/// The cells of the box between two, both in it; none when there are too many.
pub fn volume(a: IVec3, b: IVec3) -> Option<Vec<IVec3>> {
    let (low, high) = (a.min(b), a.max(b));
    let size = (high - low).as_i64vec3() + 1;
    if size.x * size.y * size.z > i64::from(MOST) {
        return None;
    }
    let mut cells = Vec::new();
    for y in low.y..=high.y {
        for z in low.z..=high.z {
            cells.extend((low.x..=high.x).map(|x| IVec3::new(x, y, z)));
        }
    }
    Some(cells)
}

/// The next size: finer, or larger; round again from the end.
pub fn next(grain: i8, finest: u8, larger: bool) -> i8 {
    let count = finest as i8 - LARGEST + 1;
    LARGEST + (grain - LARGEST + if larger { -1 } else { 1 }).rem_euclid(count)
}

/// A size in words.
pub fn words(grain: i8) -> String {
    let metres = size_of(grain);
    let (n, unit) = if metres >= 1.0 {
        (metres, "m")
    } else if metres >= 0.01 {
        (metres * 100.0, "cm")
    } else {
        (metres * 1000.0, "mm")
    };
    let text = format!("{:.2}", n);
    let text = text.trim_end_matches('0').trim_end_matches('.');
    let text = if crate::lang::french() {
        text.replace('.', ",")
    } else {
        text.to_string()
    };
    format!("{text} {unit}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_piece_touches_the_face_it_is_set_on() {
        // On the top of the cell at y = 0, at a metre: from there up, lined up aside.
        let piece = Piece::at(Vec3::new(5.5, 1.001, -0.5), IVec3::Y, -2);
        assert_eq!((piece.corner, piece.side), (Vec3::new(4.0, 1.0, -4.0), 4.0));
        assert_eq!(piece.parts.len(), 64);
        // Under a ceiling: down from it.
        let piece = Piece::at(Vec3::new(5.5, 2.999, -0.5), IVec3::NEG_Y, -2);
        assert_eq!(piece.corner.y, -1.0);
        let piece = Piece::at(Vec3::new(-0.01, 0.3, 0.0), IVec3::Y, 2);
        assert_eq!(piece.corner, Vec3::new(-0.25, 0.25, 0.0));
        assert_eq!(piece.parts[0].0, IVec3::new(-1, 0, 0));
    }

    #[test]
    fn it_fills_only_what_is_empty() {
        let mut grid = Grid::new(0.25);
        let a = grid.paint([1.0; 3], Finish::Matte);
        let gate = grid.paint([1.0; 3], Finish::Screen);
        let corner = Small {
            grain: 1,
            at: [0; 3],
        };
        grid.carve(IVec3::ZERO, corner, a);
        let cell = Piece::whole(IVec3::ZERO);
        assert_eq!(cell.fill(&grid, a).len(), 7);
        assert!(cell.fill(&grid, gate).is_empty());
        assert_eq!(cell.take(&grid), vec![(IVec3::ZERO, Small::WHOLE, AIR)]);
        assert!(Piece::whole(IVec3::X).take(&grid).is_empty());
    }

    #[test]
    fn the_other_side_is_the_same_the_other_way_round() {
        use mmo_protocol::logic::Kind;
        let small = Small {
            grain: 2,
            at: [0, 1, 3],
        };
        let left = Kind::Thruster.facing([-1, 0, 0]);
        let there = mirror((IVec3::new(4, 1, -2), small, left));
        assert_eq!(there.0, IVec3::new(-4, 1, -2));
        assert_eq!(there.1.at, [3, 1, 3]);
        assert_eq!(there.2, Kind::Thruster.facing([1, 0, 0]));
        assert_eq!(mirror(there), (IVec3::new(4, 1, -2), small, left));
        // A large piece: from 2 to 6 across, so from -5 to -1.
        let piece = Piece::at(Vec3::new(2.5, 0.5, 0.5), IVec3::X, -2).mirrored();
        assert_eq!((piece.corner.x, piece.side), (-5.0, 4.0));
        let lowest = piece.parts.iter().map(|(c, _)| c.x).min();
        assert_eq!(lowest, Some(-5));
    }

    #[test]
    fn a_volume_has_both_its_corners() {
        let cells = volume(IVec3::new(1, 0, 0), IVec3::new(-1, 2, 1)).unwrap();
        assert_eq!(cells.len(), 18);
        assert!(cells.contains(&IVec3::new(1, 0, 0)) && cells.contains(&IVec3::new(-1, 2, 1)));
        assert!(volume(IVec3::ZERO, IVec3::splat(200)).is_none());
    }

    #[test]
    fn the_sizes_go_round() {
        let mut grain = 0;
        let mut seen = Vec::new();
        for _ in 0..5 {
            seen.push(words(grain).replace(',', "."));
            grain = next(grain, 2, false);
        }
        assert_eq!(seen, ["25 cm", "12.5 cm", "6.25 cm", "1 m", "50 cm"]);
        assert_eq!((grain, next(-2, 2, true)), (0, 2));
        assert_eq!(words(8).replace(',', "."), "0.98 mm");
    }
}
