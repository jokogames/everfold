//! The divided cells of a grid ([`mmo_protocol::small`]): voxels smaller than its own. The grid has
//! [`SPLIT`] in such a cell, and here is what it is made of: what is solid of it, what a ray meets
//! in it, and its faces, merged as the others are, within the cell.

use std::collections::BTreeMap;

use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use mmo_protocol::small::{FINEST, KEPT, Node, SPLIT, Small, gates};

use mmo_protocol::logic::Spot;

use super::{AIR, CHUNK, CHUNK_VOLUME, Faces, Finish, GLOW, Grid, Voxel, VoxelBody, device};

/// What a ray meets.
#[derive(Clone, Copy, Debug)]
pub struct Hit {
    pub cell: IVec3,
    /// The face it meets, pointing back; zero when it starts inside.
    pub normal: IVec3,
    /// How far, metres.
    pub far: f32,
}

/// Faces that look the same, on one plane: their axis and side, the plane, the grain, their paint
/// and their corners' shading.
type Plane = (usize, bool, u16, u8, Voxel, [u8; 4]);

impl Grid {
    /// A cell given its parts, air too: it is one voxel if they are all alike.
    pub fn divide(&mut self, cell: IVec3, node: Node) {
        match node {
            Node::Full(paint) => self.set(cell, paint),
            node => {
                self.set(cell, SPLIT);
                self.small.insert(cell, node);
            }
        }
    }

    /// What is in a cell, whole or not.
    pub fn node(&self, cell: IVec3) -> Node {
        self.small
            .get(&cell)
            .cloned()
            .unwrap_or(Node::Full(self.get(cell)))
    }

    /// Part of a cell set.
    pub fn carve(&mut self, cell: IVec3, small: Small, voxel: Voxel) {
        let mut node = self.node(cell);
        node.set(small, voxel);
        self.divide(cell, node);
    }

    /// The divided cells a server sends, over the grid as it was built.
    pub fn divide_all(&mut self, packed: &mmo_protocol::small::Packed) {
        for (at, text) in packed {
            let cell = IVec3::from_array(*at);
            let Some(node) = Node::unpack(text) else {
                continue;
            };
            let mut here = self.node(cell);
            for (small, voxel) in node.leaves() {
                if voxel != KEPT && usize::from(voxel) < self.palette.len() {
                    here.set(small, voxel);
                }
            }
            self.divide(cell, here);
        }
    }

    /// The voxel, small or not, that has a point in it: `at` in cells.
    pub fn leaf(&self, cell: IVec3, at: Vec3) -> (Small, Voxel) {
        let Some(node) = self.small.get(&cell) else {
            return (Small::WHOLE, self.get(cell));
        };
        let n = f32::from(1u16 << FINEST);
        let within = ((at - cell.as_vec3()) * n).floor();
        let at = within.clamp(Vec3::ZERO, Vec3::splat(n - 1.0)).to_array();
        node.voxel(Small {
            grain: FINEST,
            at: at.map(|c| c as u16),
        })
        .unwrap_or((Small::WHOLE, AIR))
    }

    /// What is exactly there: nothing where the voxel is larger, or divided.
    pub fn at_spot(&self, spot: Spot) -> Voxel {
        let cell = IVec3::from_array(spot.cell);
        match self.small.get(&cell) {
            None if spot.is_whole() => self.get(cell),
            None => AIR,
            Some(node) => node
                .voxel(spot.small)
                .filter(|(small, _)| *small == spot.small)
                .map_or(AIR, |(_, paint)| paint),
        }
    }

    /// Its middle, in the grid's frame, and its side, metres.
    pub fn spot_box(&self, spot: Spot) -> (Vec3, f32) {
        let middle = self.origin + Vec3::from_array(spot.middle()) * self.scale;
        (middle, spot.small.corner().1 * self.scale)
    }

    /// A point (in the grid's frame) from a cell's corner, the cell being 1.
    pub fn within(&self, cell: IVec3, p: Vec3) -> Vec3 {
        (p - self.origin) / self.scale - cell.as_vec3()
    }

    /// Where a ray meets a divided cell: `o` and `dir` with the cells being 1.
    pub(super) fn meets_small(&self, cell: IVec3, o: Vec3, dir: Vec3) -> Option<(f32, IVec3)> {
        let node = self.small.get(&cell)?;
        let from = o - cell.as_vec3();
        let mut first: Option<(f32, IVec3)> = None;
        node.walk(Small::WHOLE, &mut |here, paint| {
            let (corner, side) = here.corner();
            let Some(met) = enters(from, dir, Vec3::from_array(corner), side)
                .filter(|m| first.is_none_or(|f| m.0 < f.0))
            else {
                return false;
            };
            if paint.is_some_and(|p| p != AIR) {
                first = Some(met);
            }
            true
        });
        first
    }

    /// What is at a small voxel's place, counted from a cell across its neighbours.
    fn part(&self, cell: IVec3, grain: u8, at: IVec3) -> Part<'_> {
        let n = 1 << grain;
        let cell = cell + at.div_euclid(IVec3::splat(n));
        match self.small.get(&cell) {
            Some(node) => {
                let at = at.rem_euclid(IVec3::splat(n)).to_array().map(|c| c as u16);
                Part::Of(node.part(Small { grain, at }))
            }
            None => Part::Whole(self.get(cell)),
        }
    }

    /// The faces of the divided cells of a chunk.
    pub(super) fn mesh_small(
        &self,
        key: IVec3,
        chunk: &[Voxel; CHUNK_VOLUME],
        out: &mut HashMap<Finish, Faces>,
    ) {
        if self.small.is_empty() {
            return;
        }
        for (i, _) in chunk.iter().enumerate().filter(|(_, v)| **v == SPLIT) {
            let i = i as i32;
            let local = IVec3::new(i % CHUNK, (i / CHUNK) % CHUNK, i / (CHUNK * CHUNK));
            let cell = key * CHUNK + local;
            if let Some(node) = self.small.get(&cell) {
                self.mesh_cell(cell, node, out);
                self.small_devices(cell, node, false, out);
            }
        }
    }

    /// The active blocks of a divided cell: all of them, or their screens.
    pub(super) fn small_devices(
        &self,
        cell: IVec3,
        node: &Node,
        screens: bool,
        out: &mut HashMap<Finish, Faces>,
    ) {
        let hides =
            |v: Voxel| v != AIR && !matches!(self.finish(v), Finish::Glass | Finish::Screen);
        let empty = |v: Voxel| v == AIR || self.finish(v) == Finish::Glass;
        for (spot, paint) in gates(cell.to_array(), node) {
            let at = IVec3::from_array(spot.small.at.map(i32::from));
            let near = device::SIDES_OF.map(|n| self.part(cell, spot.small.grain, at + n));
            // (An active block fills little of its cell, but not of a small one's.)
            let open = near.each_ref().map(|part| part.any(&empty));
            if near.iter().all(|part| part.all(&hides)) || open == [false; 6] {
                continue;
            }
            let (center, scale) = self.spot_box(spot);
            let place = device::Place { center, scale };
            device::draw_small(out, place, paint, self.color(paint), open, screens);
        }
    }

    fn mesh_cell(&self, cell: IVec3, node: &Node, out: &mut HashMap<Finish, Faces>) {
        // (Active blocks do not fill their cell.)
        let opaque =
            |v: Voxel| v != AIR && !matches!(self.finish(v), Finish::Glass | Finish::Screen);
        let full = |v: Voxel| v != AIR && self.finish(v) != Finish::Screen;
        let mut planes: BTreeMap<Plane, BTreeMap<(u16, u16), ()>> = BTreeMap::new();
        for (small, paint) in node.leaves() {
            let finish = self.finish(paint);
            // (Active blocks are drawn apart: `small_devices`.)
            if paint == AIR || finish == Finish::Screen {
                continue;
            }
            let glass = finish == Finish::Glass;
            let at = IVec3::from_array(small.at.map(i32::from));
            let is = |p: IVec3| self.part(cell, small.grain, p).all(&opaque);
            for axis in 0..3 {
                let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
                let (eu, ev) = (IVec3::AXES[u], IVec3::AXES[v]);
                for positive in [false, true] {
                    let front = at + IVec3::AXES[axis] * if positive { 1 } else { -1 };
                    let there = self.part(cell, small.grain, front);
                    if if glass {
                        there.all(&full)
                    } else {
                        there.all(&opaque)
                    } {
                        continue;
                    }
                    let mut ao = [3u8; 4];
                    if finish != Finish::Glow && !glass {
                        let corners = [(-1, -1), (1, -1), (1, 1), (-1, 1)];
                        for (k, (su, sv)) in corners.into_iter().enumerate() {
                            let (s1, s2) = (is(front + eu * su), is(front + ev * sv));
                            let c = is(front + eu * su + ev * sv);
                            ao[k] = if s1 && s2 {
                                0
                            } else {
                                3 - (s1 as u8 + s2 as u8 + c as u8)
                            };
                        }
                    }
                    let plane = small.at[axis] + u16::from(positive);
                    planes
                        .entry((axis, positive, plane, small.grain, paint, ao))
                        .or_default()
                        .insert((small.at[v], small.at[u]), ());
                }
            }
        }
        for ((axis, positive, plane, grain, paint, ao), mut faces) in planes {
            let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
            let side = 1.0 / (1u32 << grain) as f32;
            // Greedy: the widest run, then as many rows of it as match.
            while let Some(((j, i), ())) = faces.pop_first() {
                let mut w = 1;
                while faces.remove(&(j, i + w)).is_some() {
                    w += 1;
                }
                let mut h = 1;
                while (i..i + w).all(|k| faces.contains_key(&(j + h, k))) {
                    for k in i..i + w {
                        faces.remove(&(j + h, k));
                    }
                    h += 1;
                }
                let mut base = Vec3::ZERO;
                base[axis] = f32::from(plane) * side;
                base[u] = f32::from(i) * side;
                base[v] = f32::from(j) * side;
                let base = base + cell.as_vec3();
                let du = Vec3::AXES[u] * f32::from(w) * side;
                let dv = Vec3::AXES[v] * f32::from(h) * side;
                let normal = Vec3::AXES[axis] * if positive { 1.0 } else { -1.0 };
                let mut color = self.color(paint);
                let finish = self.finish(paint);
                if finish == Finish::Glow {
                    for c in &mut color[..3] {
                        *c *= GLOW;
                    }
                }
                out.entry(finish).or_default().quad(
                    [base, base + du, base + du + dv, base + dv]
                        .map(|c| self.origin + c * self.scale),
                    normal,
                    color,
                    ao,
                    positive,
                );
            }
        }
    }
}

enum Part<'a> {
    Whole(Voxel),
    Of(&'a Node),
}

impl Part<'_> {
    fn all(&self, is: &impl Fn(Voxel) -> bool) -> bool {
        match self {
            Part::Whole(v) => is(*v),
            Part::Of(node) => node.all(is),
        }
    }

    fn any(&self, is: &impl Fn(Voxel) -> bool) -> bool {
        !self.all(&|v| !is(v))
    }
}

/// Where a ray enters a cube, and by which face (none from inside).
fn enters(from: Vec3, dir: Vec3, corner: Vec3, side: f32) -> Option<(f32, IVec3)> {
    let (mut near, mut far, mut normal) = (0.0f32, f32::INFINITY, IVec3::ZERO);
    for k in 0..3 {
        let (low, high) = (corner[k] - from[k], corner[k] + side - from[k]);
        if dir[k] == 0.0 {
            if low > 0.0 || high <= 0.0 {
                return None;
            }
            continue;
        }
        let (a, b) = (low / dir[k], high / dir[k]);
        if a.min(b) > near {
            near = a.min(b);
            normal = IVec3::ZERO;
            normal[k] = -dir[k].signum() as i32;
        }
        far = far.min(a.max(b));
    }
    (near < far).then_some((near, normal))
}

impl VoxelBody {
    /// Part of a cell changed.
    pub fn carve(&mut self, cell: IVec3, small: Small, voxel: Voxel) {
        let spot = Spot {
            cell: cell.to_array(),
            small,
        };
        let was = self.grid.at_spot(spot);
        self.grid.carve(cell, small, voxel);
        // (Only turned on or off: its look alone.)
        if device::same_block(was, voxel) {
            self.relit(cell, voxel);
        } else {
            self.touched(cell);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mmo_protocol::logic::{Kind, look};

    fn grid() -> (Grid, Voxel, Voxel) {
        let mut grid = Grid::new(0.25);
        let (a, b) = (
            grid.paint([1.0; 3], Finish::Matte),
            grid.paint([0.5; 3], Finish::Matte),
        );
        (grid, a, b)
    }

    fn small(at: [u16; 3]) -> Small {
        Small { grain: 2, at }
    }

    fn triangles(grid: &Grid) -> usize {
        let indices = |m: &Mesh| m.indices().map_or(0, |i| i.len());
        grid.meshes().iter().map(|(_, m)| indices(m) / 3).sum()
    }

    #[test]
    fn a_ray_and_a_body_go_through_what_was_taken_off() {
        let (mut grid, a, _) = grid();
        grid.set(IVec3::ZERO, a);
        // A slot right through, along x.
        for x in 0..4 {
            grid.carve(IVec3::ZERO, small([x, 1, 1]), AIR);
        }
        let slot = 0.25 * 0.375;
        let ray = |y: f32| grid.cast(Vec3::new(-1.0, y, slot), Vec3::X, 5.0);
        assert!(ray(slot).is_none());
        let hit = ray(0.01).unwrap();
        assert_eq!((hit.cell, hit.normal), (IVec3::ZERO, IVec3::NEG_X));
        assert!((hit.far - 1.0).abs() < 1e-4);
        let near = |r: f32| {
            (
                Vec3::new(0.1, slot - r, slot - r),
                Vec3::new(0.2, slot + r, slot + r),
            )
        };
        assert!(!grid.solid_in(near(0.03).0, near(0.03).1));
        assert!(grid.solid_in(near(0.04).0, near(0.04).1));
        assert_eq!(grid.at_point(Vec3::splat(slot)), AIR);
        assert_eq!(grid.at_point(Vec3::splat(0.01)), a);
    }

    #[test]
    fn small_active_blocks_are_told_apart_and_drawn() {
        let (mut grid, _, _) = grid();
        crate::logic::paints(&mut grid);
        let (gate, lit) = (Kind::And.paint(), look(Kind::And.paint(), true));
        for x in 0..2 {
            for y in 0..2 {
                for z in 0..2 {
                    grid.carve(IVec3::ZERO, small([x, y, z]), gate);
                }
            }
        }
        // Eight alike are eight still.
        let spot = |at| Spot {
            cell: [0; 3],
            small: small(at),
        };
        assert_eq!(grid.at_spot(spot([1, 1, 1])), gate);
        let coarse = Small {
            grain: 1,
            at: [0; 3],
        };
        let one = Spot {
            cell: [0; 3],
            small: coarse,
        };
        assert_eq!(grid.at_spot(one), AIR);
        assert_eq!(
            grid.leaf(IVec3::ZERO, Vec3::splat(0.3)),
            (small([1, 1, 1]), gate)
        );
        let (middle, side) = grid.spot_box(spot([1, 0, 0]));
        assert!((middle.x - 0.09375).abs() < 1e-6 && side == 0.0625);
        // Each shows its three open sides, on or off.
        let screens = |grid: &Grid| {
            let mut out = HashMap::new();
            grid.small_devices(IVec3::ZERO, &grid.node(IVec3::ZERO), true, &mut out);
            let mesh = out.remove(&Finish::Screen).unwrap().build();
            mesh.indices().unwrap().len() / 6
        };
        assert_eq!(screens(&grid), 24);
        grid.carve(IVec3::ZERO, small([1, 1, 1]), lit);
        assert_eq!(screens(&grid), 24);
        assert_eq!(grid.at_spot(spot([1, 1, 1])), lit);
        // The whole region drawn again has the same screens, and nothing else among them.
        let all = grid.region_meshes(IVec3::ZERO);
        let (_, mesh) = all.iter().find(|(f, _)| *f == Finish::Screen).unwrap();
        assert_eq!(mesh.indices().unwrap().len() / 6, 24);
        let uvs = mesh.attribute(Mesh::ATTRIBUTE_UV_0).unwrap();
        assert_eq!(uvs.len(), mesh.count_vertices());
    }

    #[test]
    fn a_thin_floor_holds_at_its_own_height() {
        let (mut grid, a, _) = grid();
        for x in 0..4 {
            for z in 0..4 {
                grid.carve(IVec3::ZERO, small([x, 0, z]), a);
            }
        }
        let under = |from| grid.floor_under(Vec2::splat(0.1), Vec2::splat(0.2), from, -1.0);
        assert_eq!(under(1.0), Some(0.0625));
        assert_eq!(under(0.03), None);
    }

    #[test]
    fn faces_are_merged_and_the_hidden_ones_left_out() {
        let (mut grid, a, b) = grid();
        grid.set(IVec3::ZERO, a);
        assert_eq!(triangles(&grid), 12);
        // A thin coat of another paint on it: its top, four sides; under it, both faces hide.
        for x in 0..4 {
            for z in 0..4 {
                grid.carve(IVec3::Y, small([x, 0, z]), b);
            }
        }
        let coat = triangles(&grid) - 12;
        assert_eq!(coat, 5 * 2);
        // All of it filled: a whole voxel again.
        for y in 1..4 {
            for x in 0..4 {
                for z in 0..4 {
                    grid.carve(IVec3::Y, small([x, y, z]), b);
                }
            }
        }
        assert_eq!((grid.get(IVec3::Y), grid.small.len()), (b, 0));
        grid.set(IVec3::Y, AIR);
        assert_eq!(triangles(&grid), 12);
    }
}
