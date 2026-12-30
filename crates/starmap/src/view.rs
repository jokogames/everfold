//! `mmo-starmap view <photo> <out.png> [map.jpg or dust folder]`: the game's sky as `sky.rs` and its shaders draw
//! it, seen from the Earth with the lens and the frame of the photograph the user gave as the
//! goal (the Milky Way over the VLT), side by side with it, with the means of a few zones of both.
//! Without a map, the sky is worked out anew for each pixel (through the measured dust, given its
//! folder): to try a change quickly.

use std::path::Path;

use anyhow::Result;
use image::{Rgb, RgbImage, imageops};
use mmo_protocol::{milkyway as mw, stars};

use crate::dust::Dust;

/// The photograph is 1180 by 784 once reduced: its focal length in those pixels, where the
/// galaxy's middle is in it, and how its plane leans there (degrees), measured on Antares and
/// Alpha Centauri.
const SIZE: (u32, u32) = (1180, 784);
const FOCAL: f64 = 544.0;
const MIDDLE: (f64, f64) = (539.0, 240.0);
const LEANS: f64 = 16.4;

/// As in the client's `sky.rs`.
const GLOW: f32 = 0.55;
const AIR: f32 = 0.0;

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn unit(a: [f64; 3]) -> [f64; 3] {
    let l = a.iter().map(|c| c * c).sum::<f64>().sqrt();
    a.map(|c| c / l)
}

/// The photograph's camera: its right, up and forward in galactic axes.
pub fn camera() -> [[f64; 3]; 3] {
    let middle = unit([
        MIDDLE.0 - f64::from(SIZE.0) / 2.0,
        f64::from(SIZE.1) / 2.0 - MIDDLE.1,
        FOCAL,
    ]);
    let (s, c) = LEANS.to_radians().sin_cos();
    // Longitudes grow to the right, the galaxy's north is down.
    let along = [c, s, 0.0];
    let dot: f64 = (0..3).map(|k| along[k] * middle[k]).sum();
    let along = unit([0, 1, 2].map(|k| along[k] - middle[k] * dot));
    // (Right, up, forward is left-handed.)
    let north = cross(along, middle);
    [0, 1, 2].map(|axis| [middle[axis], along[axis], north[axis]])
}

fn srgb(x: f32) -> u8 {
    let x = x.clamp(0.0, 1.0);
    let s = if x <= 0.003_130_8 {
        x * 12.92
    } else {
        1.055 * x.powf(1.0 / 2.4) - 0.055
    };
    (s * 255.0).round() as u8
}

/// Each row worked out, on two threads.
pub fn by_rows(all: &mut [[f32; 3]], width: usize, work: impl Fn(usize, &mut [[f32; 3]]) + Sync) {
    let rows = std::sync::Mutex::new(all.chunks_mut(width).enumerate());
    std::thread::scope(|scope| {
        for _ in 0..2 {
            scope.spawn(|| {
                loop {
                    let next = rows.lock().ok().and_then(|mut rows| rows.next());
                    let Some((y, row)) = next else {
                        return;
                    };
                    work(y, row);
                }
            });
        }
    });
}

pub fn view(photo: &str, out: &str, map: Option<&str>) -> Result<()> {
    let (w, h) = SIZE;
    let photo = image::open(photo)?.to_rgb8();
    let photo = imageops::resize(&photo, w, h, imageops::FilterType::Triangle);
    let [right, up, forward] = camera();
    let dust = map.map(Path::new).filter(|m| m.is_dir());
    let dust = &dust.map(Dust::read).transpose()?;
    let map = map.filter(|_| dust.is_none()).map(image::open);
    let map = map.transpose()?.map(|m| m.to_rgb8());
    let map = &map;
    let light_at = |d: [f64; 3], fine: f64| -> [f32; 3] {
        let Some(map) = map else {
            let to = mw::galactic_direction_to_game(d);
            let [b, g, r] = match dust {
                Some(dust) => {
                    let through = dust.through(d[1].atan2(d[0]), d[2].asin());
                    mw::glow_measured(to, fine, through)
                }
                None => mw::glow([0.0; 3], to, fine),
            };
            return [r, g, b].map(|x| (x / mw::BRIGHTEST) as f32);
        };
        let u = d[1].atan2(d[0]) / std::f64::consts::TAU + 0.5;
        let t = d[2].signum() * (1.0 + mw::MAP_CROWD) * d[2].abs() / (d[2].abs() + mw::MAP_CROWD);
        let v = (1.0 - t) * 0.5;
        let p = imageops::sample_bilinear(map, u as f32, v as f32).unwrap_or(Rgb([0; 3]));
        p.0.map(|b| (f32::from(b) / 255.0).powi(2) * mw::MAP_MOST)
    };
    // Every other pixel, each way: a quick look.
    let half = if map.is_some() { 1 } else { 3 };
    let (hw, hh) = (w / half, h / half);
    let mut light = vec![[0f32; 3]; (hw * hh) as usize];
    by_rows(&mut light, hw as usize, |y, row| {
        for (x, light) in (0..hw).zip(row) {
            let a = (f64::from(x) + 0.5) * f64::from(half) - f64::from(w) / 2.0;
            let b = f64::from(h) / 2.0 - (y as f64 + 0.5) * f64::from(half);
            let d = unit([0, 1, 2].map(|k| right[k] * a + up[k] * b + forward[k] * FOCAL));
            *light = light_at(d, f64::from(half) / FOCAL);
        }
    });
    let mut lit = vec![[0f32; 3]; (w * h) as usize];
    for (i, p) in lit.iter_mut().enumerate() {
        let (x, y) = (i as u32 % w / half, i as u32 / w / half);
        // (Smoothed between the pixels worked out, as the map is.)
        let c = shade(light[(y.min(hh - 1) * hw + x.min(hw - 1)) as usize]);
        let a = f64::from(i as u32 % w) + 0.5 - f64::from(w) / 2.0;
        let b = f64::from(h) / 2.0 - f64::from(i as u32 / w) - 0.5;
        let d = unit([0, 1, 2].map(|k| right[k] * a + up[k] * b + forward[k] * FOCAL));
        let k = speckle(d);
        *p = c.map(|c| c * k);
    }
    // The stars, as `stars.wgsl` draws them.
    let catalog = stars::Catalog::parse(stars::BRIGHT).map_err(|e| anyhow::anyhow!("{e:?}"))?;
    let mut points: Vec<([f64; 3], f32, [f32; 3])> = (catalog.stars())
        .filter(|s| s.id != stars::SUN)
        .map(|s| {
            let m = s.magnitude_from([0.0; 3]) as f32;
            (unit(s.position_ly()), m, s.color())
        })
        .filter(|s| s.1 < 8.0)
        .collect();
    let (mw_, mh) = (512usize, 128usize);
    let coarse = mw::sky_map([0.0; 3], mw_, mh);
    let seen = |u: f64, v: f64| {
        let i = (v * mh as f64) as usize * mw_ + (u * mw_ as f64) as usize;
        coarse[i.min(mw_ * mh - 1)][1]
    };
    for s in mw::faint_stars(FAINT, 7.9, seen) {
        points.push((s.direction, s.magnitude, stars::bv_color(f64::from(s.bv))));
    }
    for (d, m, color) in points {
        let g = galactic(d);
        let dot = |a: [f64; 3]| (0..3).map(|k| a[k] * g[k]).sum::<f64>();
        let z = dot(forward);
        if z < 0.1 {
            continue;
        }
        let x = (dot(right) / z * FOCAL + f64::from(w) / 2.0) as f32;
        let y = (f64::from(h) / 2.0 - dot(up) / z * FOCAL) as f32;
        let flux = 10f32.powf(-0.4 * (m - 6.5));
        let radius = (1.25 * flux.powf(0.17)).clamp(1.25, 7.0);
        let color = color.map(|c| c.powf(1.6));
        let peak = (flux * 2.0 / (radius * radius)).min(40.0);
        let r = radius.ceil() as i32;
        for py in (y as i32 - r).max(0)..=(y as i32 + r).min(h as i32 - 1) {
            for px in (x as i32 - r).max(0)..=(x as i32 + r).min(w as i32 - 1) {
                let r2 = ((px as f32 + 0.5 - x).powi(2) + (py as f32 + 0.5 - y).powi(2))
                    / (radius * radius);
                if r2 < 1.0 {
                    let k = peak * (-5.0 * r2).exp();
                    let p = &mut lit[(py as u32 * w + px as u32) as usize];
                    *p = [0, 1, 2].map(|c| p[c] + color[c] * k);
                }
            }
        }
    }
    let ours = RgbImage::from_fn(w, h, |x, y| Rgb(lit[(y * w + x) as usize].map(srgb)));
    for (name, picture) in [("photo", &photo), ("ours", &ours)] {
        println!("{name}");
        let small = imageops::resize(picture, 12, 6, imageops::FilterType::Triangle);
        for y in 0..5 {
            let row: Vec<String> = (0..12)
                .map(|x| {
                    let [r, g, b] = small.get_pixel(x, y).0;
                    format!("{r:3} {g:3} {b:3}")
                })
                .collect();
            println!("  {}", row.join(" | "));
        }
    }
    let mut both = RgbImage::new(w, h * 2 + 6);
    imageops::replace(&mut both, &photo, 0, 0);
    imageops::replace(&mut both, &ours, 0, i64::from(h) + 6);
    both.save(out)?;
    Ok(())
}

const FAINT: usize = 100_000;
const SATURATION: f32 = 0.55;

/// As in `glow.wgsl`.
fn speckle(d: [f64; 3]) -> f32 {
    let hash = |p: [f32; 3]| {
        let q = p.map(|c| (c * 0.1031).rem_euclid(1.0));
        let dot = q[0] * (q[2] + 31.32) + q[1] * (q[1] + 31.32) + q[2] * (q[0] + 31.32);
        let q = q.map(|c| c + dot);
        ((q[0] + q[1]) * q[2]).rem_euclid(1.0)
    };
    let p = d.map(|c| c as f32 * 760.0 + 900.0);
    let i = p.map(f32::floor);
    let mut n = 0.0;
    for corner in 0..8 {
        let on = [0, 1, 2].map(|k| (corner >> k & 1) as f32);
        let share: f32 = (0..3)
            .map(|k| {
                let f = p[k] - i[k];
                let u = f * f * (3.0 - 2.0 * f);
                if on[k] > 0.5 { u } else { 1.0 - u }
            })
            .product();
        n += share * hash([0, 1, 2].map(|k| i[k] + on[k]));
    }
    0.86 + 1.5 * n.powi(4)
}

/// The glow's colour on screen, as `glow.wgsl`.
fn shade(c: [f32; 3]) -> [f32; 3] {
    let grey = c[0] * 0.3 + c[1] * 0.5 + c[2] * 0.2;
    c.map(|x| (grey + (x - grey) * SATURATION) * GLOW + AIR)
}

fn galactic(d: [f64; 3]) -> [f64; 3] {
    let (l, b) = mw::galactic_coordinates(d);
    let (l, b) = (l.to_radians(), b.to_radians());
    [b.cos() * l.cos(), b.cos() * l.sin(), b.sin()]
}
