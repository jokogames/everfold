//! Someone's portrait: their head and shoulders, in their own colours, as a small picture. It is
//! painted here, face by face, from the very mesh of their body ([`crate::human`]): no second
//! camera, nothing sent, the same for everyone who sees them.

use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

use crate::avatar::Style;

/// How wide it is, pixels, and how many points are looked at across one, for smooth edges.
const SIZE: usize = 80;
const FINE: usize = 2;
/// What it shows, about the hips' height: its middle, and how far it goes on each side, metres.
const MIDDLE: f32 = 0.655;
const HALF: f32 = 0.2;
/// The body turned a little aside.
const TURN: f32 = 0.42;

pub fn picture(name: &str) -> Image {
    Image::new(
        Extent3d {
            width: SIZE as u32,
            height: SIZE as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        paint(&Style::of_name(name)),
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    )
}

/// Its pixels, row by row from the top.
fn paint(style: &Style) -> Vec<u8> {
    const ACROSS: usize = SIZE * FINE;
    let body = style.bust();
    let (positions, normals, colors, indices) = body.faces();
    let turn = Quat::from_rotation_y(TURN);
    // (A body looks toward -z: seen from there, its right is on the left.)
    let seen: Vec<Vec3> = positions
        .iter()
        .map(|p| {
            let p = turn * Vec3::from(*p);
            let to = ACROSS as f32 / (2.0 * HALF);
            Vec3::new((HALF - p.x) * to, (MIDDLE + HALF - p.y) * to, p.z)
        })
        .collect();
    // The ground behind: dusk, a little of their own light in it.
    let glow = style.glow();
    let ground = |x: usize, y: usize| {
        let at = Vec2::new(x as f32, y as f32) / ACROSS as f32 - Vec2::new(0.5, 0.42);
        let k = (1.0 - at.length() * 1.5).clamp(0.0, 1.0);
        Vec3::new(0.016, 0.02, 0.055) + glow * 0.12 * k * k
    };
    let mut picture: Vec<Vec3> = (0..ACROSS * ACROSS)
        .map(|i| ground(i % ACROSS, i / ACROSS))
        .collect();
    let mut depth = vec![f32::INFINITY; ACROSS * ACROSS];
    let key = Vec3::new(0.45, 0.6, -0.75).normalize();
    let rim = Vec3::new(-0.8, 0.35, 0.35).normalize();
    let shaded = |i: usize| {
        let n = turn * Vec3::from(normals[i]);
        let c = Vec3::new(colors[i][0], colors[i][1], colors[i][2]);
        let light = 0.24 + 0.1 * n.y + 1.05 * n.dot(key).max(0.0);
        c * light + (glow * 0.35 + 0.1) * n.dot(rim).max(0.0).powi(2)
    };
    for face in indices.chunks_exact(3) {
        let [a, b, c] = [face[0], face[1], face[2]].map(|i| i as usize);
        let (p, q, r) = (seen[a], seen[b], seen[c]);
        let area = (q - p).xy().perp_dot((r - p).xy());
        if area.abs() < 1e-6 {
            continue;
        }
        let (low, high) = (p.min(q).min(r), p.max(q).max(r));
        let most = ACROSS as f32 - 1.0;
        if high.x < 0.0 || high.y < 0.0 || low.x > most || low.y > most {
            continue;
        }
        let (ca, cb, cc) = (shaded(a), shaded(b), shaded(c));
        for y in low.y.max(0.0) as usize..=high.y.min(most) as usize {
            for x in low.x.max(0.0) as usize..=high.x.min(most) as usize {
                let at = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
                let u = (r - q).xy().perp_dot(at - q.xy()) / area;
                let v = (p - r).xy().perp_dot(at - r.xy()) / area;
                let w = 1.0 - u - v;
                if u < 0.0 || v < 0.0 || w < 0.0 {
                    continue;
                }
                let far = p.z * u + q.z * v + r.z * w;
                let i = y * ACROSS + x;
                if far < depth[i] {
                    depth[i] = far;
                    picture[i] = ca * u + cb * v + cc * w;
                }
            }
        }
    }
    let mut data = Vec::with_capacity(SIZE * SIZE * 4);
    for y in 0..SIZE {
        for x in 0..SIZE {
            let sum: Vec3 = (0..FINE * FINE)
                .map(|k| picture[(y * FINE + k / FINE) * ACROSS + x * FINE + k % FINE])
                .sum();
            let c = sum / (FINE * FINE) as f32;
            let c = Color::linear_rgb(c.x.min(1.0), c.y.min(1.0), c.z.min(1.0)).to_srgba();
            data.extend([c.red, c.green, c.blue].map(|v| (v * 255.0).round() as u8));
            data.push(255);
        }
    }
    data
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_portrait_shows_a_face_and_no_two_are_alike() {
        let (one, other) = ("Pilot", "Someone");
        let paint = |name: &str| paint(&Style::of_name(name));
        let picture: Vec<u8> = paint(one);
        assert_eq!(picture.len(), SIZE * SIZE * 4);
        assert_eq!(picture, paint(one));
        assert_ne!(picture, paint(other));
        // The face, in the middle, is lighter than the corner behind it.
        let light = |x: usize, y: usize| {
            let i = (y * SIZE + x) * 4;
            picture[i..i + 3].iter().map(|c| u32::from(*c)).sum::<u32>()
        };
        assert!(light(SIZE / 2, SIZE * 2 / 5) > light(2, 2) + 60);
        if let Ok(folder) = std::env::var("PORTRAITS") {
            for name in ["Pilot", "Someone", "Alice", "Malik", "Special", "Testing"] {
                let file = std::path::Path::new(&folder).join(format!("{name}.rgba"));
                std::fs::write(file, self::paint(&Style::of_name(name))).unwrap();
            }
        }
    }
}
