//! The dust of the Milky Way as measured: the map of Schlegel, Finkbeiner and Davis (1998), from
//! its glow in the far infrared (IRAS, COBE). How much it reddens what lies behind all of it, in
//! every direction, in two squares of 4 096 pixels, one for each half of the sky.
//! `SFD_dust_4096_ngp.fits` and `SFD_dust_4096_sgp.fits`: https://github.com/kbarbary/sfddata

use std::path::Path;

use anyhow::{Context, Result, ensure};

const SIDE: usize = 4096;
/// Pixels from the pole to the galaxy's plane.
const SCALE: f64 = 2048.0;
/// The files' header, bytes.
const HEADER: usize = 2880;
/// Optical depth in green light for one magnitude of the map's reddening: 3.1 times as much
/// extinction, the map taken down by 14 % (Schlafly and Finkbeiner 2011).
const OPACITY: f64 = 3.1 * 0.86 / 1.086;

/// The nearest galaxies have dust of their own, far behind every star of ours: where they are
/// (galactic degrees), how wide, and how much of ours is before them (magnitudes of reddening).
const BEHIND: [(f64, f64, f64, f64); 3] = [
    // The Magellanic Clouds, Andromeda.
    (279.8, -33.2, 5.5, 0.075),
    (302.4, -44.2, 3.2, 0.037),
    (121.2, -21.6, 1.8, 0.062),
];

/// How far round a point its surroundings are looked at, radians.
const ROUND: f64 = 0.004_4;

pub struct Dust {
    /// The north half and the south one.
    halves: [Vec<f32>; 2],
}

impl Dust {
    pub fn read(folder: &Path) -> Result<Self> {
        let half = |name: &str| -> Result<Vec<f32>> {
            let path = folder.join(name);
            let bytes = std::fs::read(&path).with_context(|| format!("{}", path.display()))?;
            let header = bytes.get(..HEADER).context("a file too short")?;
            let header = String::from_utf8_lossy(header);
            for told in [
                "BITPIX  =                  -32",
                "NAXIS1  =                 4096",
            ] {
                ensure!(header.contains(told), "{name}: not the map expected");
            }
            // (Their header is longer than a block: the pixels are the last whole blocks.)
            let size = SIDE * SIDE * 4;
            let start = (bytes.len() - size) / HEADER * HEADER;
            let pixels = (bytes.get(start..start + size)).context("a file too short")?;
            let number = |b: &[u8; 4]| f32::from_be_bytes(*b);
            Ok(pixels.as_chunks().0.iter().map(number).collect())
        };
        Ok(Dust {
            halves: [
                half("SFD_dust_4096_ngp.fits")?,
                half("SFD_dust_4096_sgp.fits")?,
            ],
        })
    }

    /// How opaque to green light the galaxy's dust is, all of it, in a direction (galactic
    /// longitude and latitude, radians).
    pub fn through(&self, l: f64, b: f64) -> f64 {
        let mut reddening = self.reddening(l, b);
        // Nearer the plane, the map kept its brightest points, stars being born and the like, each
        // as wide as the satellite's eye: no blacker than twice what is round them.
        if b.abs() < 8f64.to_radians() {
            let mut round = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11].map(|k| {
                let a = f64::from(k) * std::f64::consts::TAU / 12.0;
                self.reddening(l + ROUND * a.cos() / b.cos(), b + ROUND * a.sin())
            });
            round.sort_by(f64::total_cmp);
            reddening = reddening.min(round[6] * 1.8);
        }
        for (l0, b0, wide, ours) in BEHIND {
            let (l0, b0) = (f64::to_radians(l0), f64::to_radians(b0));
            let near = b.sin() * b0.sin() + b.cos() * b0.cos() * (l - l0).cos();
            let away = near.clamp(-1.0, 1.0).acos().to_degrees() / wide;
            let most = ours * (1.0 + 30.0 * (away - 1.0).max(0.0));
            reddening = reddening.min(most.max(if away < 1.5 { 0.0 } else { f64::MAX }));
        }
        // (The map reads too much in thick clouds, by a quarter and more: Arce and Goodman 1999.)
        let thick = (reddening / 0.8).min(1.0);
        reddening / (1.0 + 0.25 * thick) * OPACITY
    }

    /// The map itself, magnitudes.
    fn reddening(&self, l: f64, b: f64) -> f64 {
        let side = if b >= 0.0 { 1.0 } else { -1.0 };
        let r = (1.0 - side * b.sin()).max(0.0).sqrt() * SCALE;
        let x = r * l.cos() + SCALE - 0.5;
        let y = -side * r * l.sin() + SCALE - 0.5;
        let half = &self.halves[usize::from(b < 0.0)];
        let at = |x: f64, y: f64| {
            let i = |v: f64| v.clamp(0.0, (SIDE - 1) as f64) as usize;
            f64::from(half[i(y) * SIDE + i(x)])
        };
        let (fx, fy) = (x - x.floor(), y - y.floor());
        let (x, y) = (x.floor(), y.floor());
        let above = at(x, y) * (1.0 - fx) + at(x + 1.0, y) * fx;
        let below = at(x, y + 1.0) * (1.0 - fx) + at(x + 1.0, y + 1.0) * fx;
        (above * (1.0 - fy) + below * fy).max(0.0)
    }
}
