//! How large a piece the Compas sets and takes off at once: from the smallest voxel the server
//! allows up to a metre. A smaller one than a cell divides it ([`mmo_protocol::small`]); a larger
//! one is many cells. R goes from one size to the next.

use bevy::prelude::*;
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

    /// Its middle, in the grid's frame, and its side, metres.
    pub fn placed(&self, grid: &Grid) -> (Vec3, f32) {
        let middle = self.corner + self.side / 2.0;
        (grid.origin + middle * grid.scale, self.side * grid.scale)
    }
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
