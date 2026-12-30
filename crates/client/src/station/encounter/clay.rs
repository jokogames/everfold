//! Free shapes, drawn by code: sheets bent at will, turned vases, tubes, beams, leaves. What comes
//! out is a mesh with a colour at each corner and nothing else, as the voxels': the same materials
//! draw it, and no shader more is compiled for it.

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use std::f32::consts::TAU;

pub type Tone = [f32; 4];

/// Shapes gathered in one mesh.
#[derive(Default)]
pub struct Clay {
    positions: Vec<Vec3>,
    normals: Vec<Vec3>,
    tones: Vec<Tone>,
    indices: Vec<u32>,
}

impl Clay {
    /// A sheet of `nu` by `nv` faces: where each of its points is (`u` and `v` from 0 to 1), which
    /// side of it is seen, and its colour. It closes on itself smoothly where its two ends meet.
    pub fn sheet(
        &mut self,
        (nu, nv): (usize, usize),
        at: impl Fn(f32, f32) -> Vec3,
        seen_from: impl Fn(f32, f32, Vec3) -> Vec3,
        tone: impl Fn(f32, f32) -> Tone,
    ) {
        let first = self.positions.len();
        let share = |i: usize, n: usize| i as f32 / n as f32;
        let wide = nu + 1;
        for j in 0..=nv {
            for i in 0..=nu {
                self.positions.push(at(share(i, nu), share(j, nv)));
            }
        }
        for j in 0..=nv {
            let row = |i: usize, j: usize| self.positions[first + j * wide + i];
            let closed = nu > 2 && row(0, j).distance_squared(row(nu, j)) < 1e-8;
            for i in 0..=nu {
                let p = row(i, j);
                let (before, after) = match i {
                    0 if closed => (nu - 1, 1),
                    _ if closed && i == nu => (nu - 1, 1),
                    _ => (i.saturating_sub(1), (i + 1).min(nu)),
                };
                let across = row(after, j) - row(before, j);
                let up = row(i, (j + 1).min(nv)) - row(i, j.saturating_sub(1));
                let toward = seen_from(share(i, nu), share(j, nv), p).normalize_or(Vec3::Y);
                // (At a pole, there is no going across.)
                let normal = across.cross(up).try_normalize().unwrap_or(toward);
                self.normals.push(if normal.dot(toward) < 0.0 {
                    -normal
                } else {
                    normal
                });
                self.tones.push(tone(share(i, nu), share(j, nv)));
            }
        }
        for j in 0..nv {
            for i in 0..nu {
                let a = first + j * wide + i;
                self.face([a, a + 1, a + wide + 1]);
                self.face([a, a + wide + 1, a + wide]);
            }
        }
    }

    /// A triangle through points already there, turned the way they look; none if it is flat.
    fn face(&mut self, mut corners: [usize; 3]) {
        let [a, b, c] = corners.map(|k| self.positions[k]);
        let turned = (b - a).cross(c - a);
        if turned.length_squared() < 1e-12 {
            return;
        }
        let looks: Vec3 = corners.iter().map(|k| self.normals[*k]).sum();
        if turned.dot(looks) < 0.0 {
            corners.swap(1, 2);
        }
        self.indices.extend(corners.map(|k| k as u32));
    }

    /// The same sheet seen from both its sides.
    pub fn cloth(
        &mut self,
        faces: (usize, usize),
        at: impl Fn(f32, f32) -> Vec3,
        side: Vec3,
        tone: impl Fn(f32, f32) -> Tone,
    ) {
        self.sheet(faces, &at, |_, _, _| side, &tone);
        self.sheet(faces, &at, |_, _, _| -side, &tone);
    }

    /// A shape turned round an upright axis: its outline as (radius, height), going up along its
    /// outside. Round from one ring to the next, or each with an edge of its own.
    pub fn turned(&mut self, foot: Vec3, outline: &[Vec2], sides: usize, round: bool, tone: Tone) {
        let point = |u: f32, p: Vec2| {
            let (s, c) = (u * TAU).sin_cos();
            foot + Vec3::new(c * p.x, p.y, s * p.x)
        };
        let out = |u: f32, way: Vec2| {
            let (s, c) = (u * TAU).sin_cos();
            Vec3::new(c * way.y, -way.x, s * way.y)
        };
        let last = outline.len() - 1;
        if round {
            self.sheet(
                (sides, last),
                |u, v| point(u, outline[(v * last as f32).round() as usize]),
                |u, v, _| {
                    let k = ((v * last as f32).round() as usize).clamp(1, last);
                    out(u, outline[k] - outline[k - 1])
                },
                |_, _| tone,
            );
            return;
        }
        for pair in outline.windows(2) {
            self.sheet(
                (sides, 1),
                |u, v| point(u, if v < 0.5 { pair[0] } else { pair[1] }),
                |u, _, _| out(u, pair[1] - pair[0]),
                |_, _| tone,
            );
        }
    }

    /// A ball, or an egg.
    pub fn ball(&mut self, middle: Vec3, radii: Vec3, sides: usize, tone: Tone) {
        self.sheet(
            (sides, sides / 2),
            |u, v| {
                let (s, c) = (u * TAU).sin_cos();
                let (rise, wide) = ((v - 0.5) * TAU / 2.0).sin_cos();
                middle + Vec3::new(c * wide, rise, s * wide) * radii
            },
            |_, _, p| p - middle,
            |_, _| tone,
        );
    }

    /// A tube along a way, as thick as wished at each share of it.
    pub fn tube(
        &mut self,
        way: &[Vec3],
        sides: usize,
        thick: impl Fn(f32) -> f32,
        tone: impl Fn(f32) -> Tone,
    ) {
        let last = way.len() - 1;
        // The two directions across it, carried along without a twist.
        let mut across = Vec::with_capacity(way.len());
        let mut side = Vec3::ZERO;
        for k in 0..=last {
            let ahead = (way[(k + 1).min(last)] - way[k.saturating_sub(1)]).normalize_or(Vec3::Y);
            side = (side - ahead * side.dot(ahead))
                .try_normalize()
                .unwrap_or_else(|| ahead.any_orthonormal_vector());
            across.push((side, ahead.cross(side)));
        }
        let knot = |v: f32| (v * last as f32).round() as usize;
        let out = |u: f32, v: f32| {
            let (s, c) = (u * TAU).sin_cos();
            let (a, b) = across[knot(v)];
            a * c + b * s
        };
        self.sheet(
            (sides, last),
            |u, v| way[knot(v)] + out(u, v) * thick(v),
            |u, v, _| out(u, v),
            |_, v| tone(v),
        );
    }

    /// A beam along a way, its edges cut: `out` is which way its face looks at each share of it,
    /// `half` its half width and half depth there.
    pub fn beam(
        &mut self,
        way: &[Vec3],
        out: impl Fn(f32) -> Vec3,
        half: impl Fn(f32) -> Vec2,
        tone: impl Fn(f32) -> Tone,
    ) {
        const CUT: f32 = 0.7;
        const SECTION: [Vec2; 8] = [
            Vec2::new(-CUT, 1.0),
            Vec2::new(CUT, 1.0),
            Vec2::new(1.0, CUT),
            Vec2::new(1.0, -CUT),
            Vec2::new(CUT, -1.0),
            Vec2::new(-CUT, -1.0),
            Vec2::new(-1.0, -CUT),
            Vec2::new(-1.0, CUT),
        ];
        let last = way.len() - 1;
        let knot = |v: f32| (v * last as f32).round() as usize;
        let axes = |v: f32| {
            let k = knot(v);
            let ahead = way[(k + 1).min(last)] - way[k.saturating_sub(1)];
            let out = out(v).normalize_or(Vec3::Y);
            (ahead.cross(out).normalize_or(Vec3::X), out)
        };
        for k in 0..SECTION.len() {
            let (a, b) = (SECTION[k], SECTION[(k + 1) % SECTION.len()]);
            self.sheet(
                (1, last),
                |u, v| {
                    let (side, out) = axes(v);
                    let p = a.lerp(b, u) * half(v);
                    way[knot(v)] + side * p.x + out * p.y
                },
                |_, v, _| {
                    let (side, out) = axes(v);
                    let p = (a + b) / 2.0;
                    side * p.x + out * p.y
                },
                |_, v| tone(v),
            );
        }
    }

    /// A leaf from its stalk to its tip, folded along its middle, seen from both sides.
    pub fn leaf(&mut self, stalk: Vec3, tip: Vec3, wide: f32, up: Vec3, tone: Tone) {
        let along = tip - stalk;
        let side = along.cross(up).normalize_or(Vec3::X) * wide * 0.5;
        let up = side.cross(along).normalize_or(Vec3::Y);
        let up = if up.y < 0.0 { -up } else { up };
        let middle = stalk + along * 0.45 + up * wide * 0.18;
        for face in [1.0, -1.0] {
            let first = self.positions.len();
            for (p, lean) in [
                (stalk, 0.0),
                (middle + side, 0.5),
                (tip, 0.0),
                (middle - side, -0.5),
            ] {
                self.positions.push(p);
                let normal = up + side.normalize_or(Vec3::X) * lean;
                self.normals.push(normal.normalize_or(Vec3::Y) * face);
                self.tones.push(tone);
            }
            self.face([first, first + 1, first + 2]);
            self.face([first, first + 2, first + 3]);
        }
    }

    /// Darkens what is there by how much of the light reaches it: from 0 to 1, at a point that
    /// looks one way.
    pub fn shade(&mut self, light: impl Fn(Vec3, Vec3) -> f32) {
        for ((p, n), tone) in self
            .positions
            .iter()
            .zip(&self.normals)
            .zip(&mut self.tones)
        {
            let k = light(*p, *n);
            for c in &mut tone[..3] {
                *c *= k;
            }
        }
    }

    pub fn is_empty(&self) -> bool {
        self.indices.is_empty()
    }

    pub fn triangles(&self) -> usize {
        self.indices.len() / 3
    }

    pub fn build(self) -> Mesh {
        let flat = |all: Vec<Vec3>| all.iter().map(Vec3::to_array).collect::<Vec<_>>();
        Mesh::new(
            PrimitiveTopology::TriangleList,
            // (Kept by the graphics card alone.)
            RenderAssetUsages::RENDER_WORLD,
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, flat(self.positions))
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, flat(self.normals))
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, self.tones)
        .with_inserted_indices(Indices::U32(self.indices))
    }
}

/// Points along a curve that leaves the first and arrives at the last, drawn to the middle one.
pub fn bow(from: Vec3, by: Vec3, to: Vec3, faces: usize) -> Vec<Vec3> {
    (0..=faces)
        .map(|k| {
            let t = k as f32 / faces as f32;
            from.lerp(by, t).lerp(by.lerp(to, t), t)
        })
        .collect()
}

#[cfg(test)]
impl Clay {
    /// Every number is one, every triangle looks where its corners do.
    pub fn check(&self, what: &str) {
        assert_eq!(self.positions.len(), self.normals.len(), "{what}");
        assert_eq!(self.positions.len(), self.tones.len(), "{what}");
        for (p, n) in self.positions.iter().zip(&self.normals) {
            assert!(p.is_finite() && n.is_finite(), "{what}: {p} {n}");
            assert!((n.length() - 1.0).abs() < 1e-3, "{what}: {n}");
        }
        for tone in &self.tones {
            assert!(
                tone.iter().all(|c| (0.0..=4.0).contains(c)),
                "{what}: {tone:?}"
            );
        }
        for face in self.indices.chunks(3) {
            let [a, b, c] = [0, 1, 2].map(|k| self.positions[face[k] as usize]);
            let looks: Vec3 = face.iter().map(|k| self.normals[*k as usize]).sum();
            assert!((b - a).cross(c - a).dot(looks) >= 0.0, "{what}");
        }
    }

    /// Its corners' farthest reach.
    pub fn bounds(&self) -> (Vec3, Vec3) {
        self.positions
            .iter()
            .fold((Vec3::MAX, Vec3::MIN), |(lo, hi), p| {
                (lo.min(*p), hi.max(*p))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GREY: Tone = [0.5, 0.5, 0.5, 1.0];

    #[test]
    fn every_shape_is_whole_and_looks_outward() {
        let mut ball = Clay::default();
        ball.ball(Vec3::Y, Vec3::ONE, 12, GREY);
        ball.check("ball");
        for (p, n) in ball.positions.iter().zip(&ball.normals) {
            assert!((*p - Vec3::Y).dot(*n) > 0.8, "{p} {n}");
        }
        let mut tube = Clay::default();
        let way = bow(Vec3::ZERO, Vec3::Y, Vec3::new(1.0, 1.0, 0.0), 8);
        tube.tube(&way, 8, |_| 0.1, |_| GREY);
        tube.check("tube");
        assert_eq!(tube.triangles(), 8 * 8 * 2);
        let mut vase = Clay::default();
        let outline = [
            Vec2::new(1.0, 0.0),
            Vec2::new(1.0, 1.0),
            Vec2::new(0.0, 1.0),
        ];
        vase.turned(Vec3::ZERO, &outline, 16, false, GREY);
        vase.check("vase");
        // Its side looks out, its lid up.
        let up = vase.normals.iter().filter(|n| n.y > 0.99).count();
        assert_eq!(up, 34);
        for (p, n) in vase.positions.iter().zip(&vase.normals) {
            assert!(n.y > 0.99 || p.with_y(0.0).dot(*n) > 0.99, "{p} {n}");
        }
        let mut beam = Clay::default();
        beam.beam(&way, |_| Vec3::Z, |_| Vec2::splat(0.2), |_| GREY);
        beam.check("beam");
        let mut leaf = Clay::default();
        leaf.leaf(Vec3::ZERO, Vec3::X, 0.4, Vec3::Y, GREY);
        leaf.check("leaf");
        assert_eq!(leaf.triangles(), 4);
    }

    #[test]
    fn shade_darkens_colours_and_not_glass() {
        let mut clay = Clay::default();
        clay.ball(Vec3::ZERO, Vec3::ONE, 8, [1.0, 1.0, 1.0, 0.3]);
        clay.shade(|_, _| 0.5);
        assert!(clay.tones.iter().all(|t| *t == [0.5, 0.5, 0.5, 0.3]));
    }
}
