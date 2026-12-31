//! Builds the game's star catalogues from the published tables:
//!
//! - AT-HYG v4.0 (`athyg_40.csv.gz`, https://codeberg.org/astronexus/athyg, CC BY-SA 4.0): about
//!   2.5 million stars from Tycho-2, Gaia DR3, Hipparcos and HYG, with their distances;
//! - the NASA Exoplanet Archive's Planetary Systems Composite table (`pscomppars.csv`), for the
//!   known planets and the stars that hold them.
//!
//! ```text
//! cargo run -p mmo-starmap --release -- <athyg_40.csv.gz> <pscomppars.csv> <out folder>
//! ```
//!
//! It writes `all.bin` (every star placed), and into the out folder's `shipped/` what the game
//! carries (`bright.bin`, `names.tsv`, `planets.tsv`, copied to `crates/protocol/stars/`).
//!
//! The galaxies (`near.rs`, then the far ones, `far.rs`), from the tables of VizieR as `asu-tsv` gives it:
//!
//! ```text
//! cargo run -p mmo-starmap --release -- near <lv-catalog.tsv> crates/protocol/stars/near.tsv
//! cargo run -p mmo-starmap --release -- far <2mrs.tsv> crates/protocol/stars/far.tsv
//! ```
//!
//! The stars and clusters seen one by one in Andromeda and the Triangle (`known.rs` names the tables):
//!
//! ```text
//! cargo run -p mmo-starmap --release -- known <lggs.tsv> <rbc5.tsv> <ap.tsv> crates/protocol/stars/known.tsv
//! ```
//!
//! The sky's diffuse light seen from the Sun is worked out apart: the model's stars and shining clouds
//! through the dust truly measured (`dust.rs`: a folder with its two files):
//!
//! ```text
//! cargo run -p mmo-starmap --release -- sky crates/client/assets/sky.jpg <dust folder>
//! ```

mod dust;
mod far;
mod known;
mod near;
mod view;

use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use mmo_protocol::milkyway;
use mmo_protocol::stars::{
    Catalog, CatalogStar, FLAG_NAMED, FLAG_PLANETS, LY_PER_PARSEC, equatorial_to_game,
    spectral_color_index,
};

/// Cells of the full catalogue, light years.
const CELL_LY: f32 = 500.0;
/// Further than this is a bad parallax: the Milky Way's disc is 100 000 light years across, and
/// the catalogues see but a few thousand light years into it.
const FURTHEST_LY: f64 = 65_000.0;
/// What the game carries: brighter than this from the Sun, or nearer than [`NEAR_LY`], or with
/// known planets.
const SHIPPED_MAGNITUDE: f64 = 8.0;
const NEAR_LY: f64 = 100.0;
/// Ids of the planets' stars that no AT-HYG star matched start here.
const EXTRA_IDS: u32 = 10_000_000;

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let [what, photo, out, map @ ..] = args.as_slice()
        && what == "view"
    {
        return view::view(photo, out, map.first().map(String::as_str));
    }
    if let [what, stars, bologna, project, out] = args.as_slice()
        && what == "known"
    {
        let [stars, bologna, project] = [stars, bologna, project].map(Path::new);
        return Ok(std::fs::write(out, known::lines(stars, bologna, project)?)?);
    }
    if let [what, out, dust] = args.as_slice()
        && what == "sky"
    {
        return sky(Path::new(out), &dust::Dust::read(Path::new(dust))?);
    }
    if let [what, table, out] = args.as_slice()
        && let ("near", first) | ("far", first) = (
            what.as_str(),
            if what == "near" {
                near::FIRST
            } else {
                far::FIRST
            },
        )
    {
        // (What came before them, in the file read by hand or the near one.)
        let listed: Vec<_> = (mmo_protocol::galaxies::all().iter())
            .filter(|e| e.id < first)
            .cloned()
            .collect();
        let lines = if what == "near" {
            near::lines
        } else {
            far::lines
        };
        return Ok(std::fs::write(out, lines(Path::new(table), &listed)?)?);
    }
    let [athyg, planets, out] = args.as_slice() else {
        bail!("usage: mmo-starmap <athyg_40.csv.gz> <pscomppars.csv> <out folder>");
    };
    let out = PathBuf::from(out);
    std::fs::create_dir_all(out.join("shipped"))?;

    let mut built = read_athyg(Path::new(athyg))?;
    eprintln!(
        "AT-HYG: {} stars placed, {} without a distance, {} too far to be true",
        built.stars.len(),
        built.no_distance,
        built.too_far
    );
    let planet_lines = read_planets(Path::new(planets), &mut built)?;
    eprintln!(
        "planets: {} known, around {} stars ({} not in AT-HYG)",
        planet_lines.len(),
        built
            .stars
            .iter()
            .filter(|s| s.flags & FLAG_PLANETS != 0)
            .count(),
        built.extra
    );

    let shipped: Vec<CatalogStar> = built
        .stars
        .iter()
        .filter(|s| {
            let p = s.position_ly();
            let d = (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt();
            s.magnitude_from([0.0; 3]) <= SHIPPED_MAGNITUDE
                || d <= NEAR_LY
                || s.flags & FLAG_PLANETS != 0
        })
        .copied()
        .collect();
    let shipped_count = shipped.len();
    let bright = Catalog::write(shipped, CELL_LY);
    std::fs::write(out.join("shipped/bright.bin"), &bright)?;
    let all = Catalog::write(std::mem::take(&mut built.stars), CELL_LY);
    std::fs::write(out.join("all.bin"), &all)?;
    eprintln!(
        "written: all.bin {:.1} MB, bright.bin {} stars {:.2} MB",
        all.len() as f64 / 1e6,
        shipped_count,
        bright.len() as f64 / 1e6
    );

    let mut names: Vec<_> = built.names.into_iter().collect();
    names.sort();
    let names: String = names
        .iter()
        .map(|(id, name)| format!("{id}\t{name}\n"))
        .collect();
    std::fs::write(out.join("shipped/names.tsv"), names)?;
    let mut planets = String::from(PLANETS_HEADER);
    for line in planet_lines {
        planets.push_str(&line);
        planets.push('\n');
    }
    std::fs::write(out.join("shipped/planets.tsv"), planets)?;
    Ok(())
}

/// The light of the uncatalogued galaxy and its clouds, seen from the Sun through the dust measured,
/// as a picture.
fn sky(out: &Path, dust: &dust::Dust) -> Result<()> {
    let (width, height) = (milkyway::MAP_WIDTH, milkyway::MAP_HEIGHT);
    let mut map = vec![[0.0; 3]; width * height];
    view::by_rows(&mut map, width, |y, row| {
        let fine = std::f64::consts::TAU / width as f64;
        for (x, light) in row.iter_mut().enumerate() {
            // (The dust's pixels are finer than the picture's: four of them.)
            let mut through = 0.0;
            for k in 0..4 {
                let part =
                    |i: usize, n: usize, of: usize| (i as f64 + 0.25 + 0.5 * n as f64) / of as f64;
                let d = milkyway::sky_map_direction(part(x, k & 1, width), part(y, k >> 1, height));
                let (l, b) = milkyway::galactic_coordinates(d);
                through += dust.through(l.to_radians(), b.to_radians()) * 0.25;
            }
            let (u, v) = (
                (x as f64 + 0.5) / width as f64,
                (y as f64 + 0.5) / height as f64,
            );
            let to = milkyway::sky_map_direction(u, v);
            let [b, g, r] = milkyway::glow_measured(to, fine, through);
            *light = [r, g, b].map(|c| (c / milkyway::BRIGHTEST) as f32);
        }
    });
    let picture =
        image::RgbImage::from_raw(width as u32, height as u32, milkyway::encode_map(&map))
            .context("a map of its size")?;
    let mut file = std::io::BufWriter::new(std::fs::File::create(out)?);
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut file, 90).encode_image(&picture)?;
    Ok(())
}

const PLANETS_HEADER: &str = "# star\tname\ta_au\teccentricity\tinclination_deg\tperiod_days\tradius_earths\tmass_earths\ttemperature_k\n";

#[derive(Default)]
struct Built {
    stars: Vec<CatalogStar>,
    names: HashMap<u32, String>,
    by_hip: HashMap<String, usize>,
    by_hd: HashMap<String, usize>,
    by_gaia: HashMap<String, usize>,
    by_name: HashMap<String, usize>,
    no_distance: usize,
    too_far: usize,
    extra: usize,
}

/// The fields of a line of CSV, quotes taken off.
fn split_csv(line: &str) -> Vec<String> {
    let mut fields = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                field.push('"');
                chars.next();
            }
            '"' => quoted = !quoted,
            ',' if !quoted => fields.push(std::mem::take(&mut field)),
            _ => field.push(c),
        }
    }
    fields.push(field);
    fields
}

struct Columns(HashMap<String, usize>);

impl Columns {
    fn new(header: &str) -> Self {
        Columns(
            split_csv(header)
                .into_iter()
                .enumerate()
                .map(|(i, n)| (n.trim().to_string(), i))
                .collect(),
        )
    }

    fn get<'a>(&self, row: &'a [String], name: &str) -> &'a str {
        self.0
            .get(name)
            .and_then(|&i| row.get(i))
            .map(|s| s.trim())
            .unwrap_or("")
    }

    fn number(&self, row: &[String], name: &str) -> Option<f64> {
        self.get(row, name)
            .parse()
            .ok()
            .filter(|x: &f64| x.is_finite())
    }
}

fn encode_bv(bv: Option<f64>) -> u8 {
    match bv {
        Some(bv) => ((bv.clamp(-0.5, 2.0) + 0.5) * 100.0).round() as u8,
        None => 255,
    }
}

fn place(ly: [f64; 3]) -> [i32; 3] {
    ly.map(|c| (c * 1000.0).round() as i32)
}

fn read_athyg(path: &Path) -> Result<Built> {
    let file = std::fs::File::open(path).with_context(|| format!("{}", path.display()))?;
    let mut lines = BufReader::new(flate2::read::GzDecoder::new(file)).lines();
    let columns = Columns::new(&lines.next().context("an empty table")??);
    let mut built = Built::default();
    for line in lines {
        let row = split_csv(&line?);
        let c = |name| columns.get(&row, name);
        let n = |name| columns.number(&row, name);
        let Ok(id) = c("id").parse::<u32>() else {
            continue;
        };
        let (Some(dist), Some(x), Some(y), Some(z)) = (n("dist"), n("x0"), n("y0"), n("z0")) else {
            built.no_distance += 1;
            continue;
        };
        let ly = dist * LY_PER_PARSEC;
        if ly > FURTHEST_LY || ly <= 0.0 {
            built.too_far += 1;
            continue;
        }
        let absmag = match (n("absmag"), n("mag")) {
            (Some(a), _) => a,
            // m − M = 5 log10(d / 10 pc).
            (None, Some(m)) => m - 5.0 * dist.log10() + 5.0,
            _ => continue,
        };
        let position = equatorial_to_game([x, y, z]).map(|c| c * LY_PER_PARSEC);
        let bv = n("ci").or_else(|| spectral_color_index(c("spect")));
        let proper = c("proper");
        let mut flags = 0;
        if !proper.is_empty() {
            flags |= FLAG_NAMED;
            built.names.insert(id, proper.to_string());
        }
        let index = built.stars.len();
        built.stars.push(CatalogStar {
            id,
            position: place(position),
            absmag: (absmag.clamp(-30.0, 30.0) * 1000.0).round() as i16,
            bv: encode_bv(bv),
            flags,
        });
        for (map, key) in [
            (&mut built.by_hip, c("hip")),
            (&mut built.by_hd, c("hd")),
            (&mut built.by_gaia, c("gaia")),
        ] {
            if !key.is_empty() {
                map.insert(key.to_string(), index);
            }
        }
        if !proper.is_empty() {
            built.by_name.insert(proper.to_lowercase(), index);
        }
    }
    Ok(built)
}

/// The known planets, one line each; their stars flagged, and added when AT-HYG lacks them.
fn read_planets(path: &Path, built: &mut Built) -> Result<Vec<String>> {
    let text = std::fs::read_to_string(path).with_context(|| format!("{}", path.display()))?;
    let mut lines = text.lines();
    let columns = Columns::new(lines.next().context("an empty table")?);
    let mut rows: Vec<Vec<String>> = lines.map(split_csv).collect();
    rows.sort_by(|a, b| {
        (columns.get(a, "hostname"), columns.get(a, "pl_name"))
            .cmp(&(columns.get(b, "hostname"), columns.get(b, "pl_name")))
    });
    let mut hosts: HashMap<String, usize> = HashMap::new();
    let mut out = Vec::with_capacity(rows.len());
    for row in &rows {
        let c = |name| columns.get(row, name);
        let n = |name| columns.number(row, name);
        let host = c("hostname").to_string();
        let found = hosts.get(&host).copied().or_else(|| {
            let hip = c("hip_name").strip_prefix("HIP ");
            let hd = c("hd_name").strip_prefix("HD ");
            let gaia = c("gaia_dr3_id").strip_prefix("Gaia DR3 ");
            gaia.and_then(|g| built.by_gaia.get(g))
                .or_else(|| hip.and_then(|h| built.by_hip.get(h)))
                .or_else(|| hd.and_then(|h| built.by_hd.get(h)))
                .or_else(|| built.by_name.get(&host.to_lowercase()))
                .copied()
        });
        let index = match found {
            Some(i) => i,
            None => {
                let (Some(ra), Some(dec), Some(pc)) = (n("ra"), n("dec"), n("sy_dist")) else {
                    continue;
                };
                let (a, d) = (ra.to_radians(), dec.to_radians());
                let ly = pc * LY_PER_PARSEC;
                let q = [d.cos() * a.cos(), d.cos() * a.sin(), d.sin()];
                let position = equatorial_to_game(q).map(|c| c * ly);
                // Without a magnitude, a star like the Sun.
                let absmag = n("sy_vmag").map_or(4.83, |m| m - 5.0 * pc.log10() + 5.0);
                let bv = n("st_teff")
                    .map(|t| {
                        // Ballesteros' formula, the other way round.
                        let a = 0.92 * 0.92 * t;
                        let b = 0.92 * (2.32 * t - 2.0 * 4600.0);
                        let c = 1.054 * t - 4600.0 * 2.32;
                        (-b + (b * b - 4.0 * a * c).sqrt()) / (2.0 * a)
                    })
                    .or_else(|| spectral_color_index(c("st_spectype")));
                let id = EXTRA_IDS + built.extra as u32;
                built.extra += 1;
                built.names.insert(id, host.clone());
                built.stars.push(CatalogStar {
                    id,
                    position: place(position),
                    absmag: (absmag.clamp(-30.0, 30.0) * 1000.0).round() as i16,
                    bv: encode_bv(bv),
                    flags: FLAG_NAMED,
                });
                built.stars.len() - 1
            }
        };
        hosts.insert(host, index);
        let star = &mut built.stars[index];
        star.flags |= FLAG_PLANETS;
        let field = |v: Option<f64>| v.map(|x| format!("{x}")).unwrap_or_default();
        out.push(format!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            star.id,
            c("pl_name"),
            field(n("pl_orbsmax")),
            field(n("pl_orbeccen")),
            field(n("pl_orbincl")),
            field(n("pl_orbper")),
            field(n("pl_rade")),
            field(n("pl_bmasse")),
            field(n("pl_eqt")),
        ));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn csv_fields_keep_their_commas_inside_quotes() {
        assert_eq!(
            split_csv(r#"1,"HD 1, b","say ""hi""",,x"#),
            vec!["1", "HD 1, b", r#"say "hi""#, "", "x"]
        );
    }

    #[test]
    fn colour_indices_are_packed_in_a_byte() {
        assert_eq!(encode_bv(None), 255);
        assert_eq!(encode_bv(Some(0.65)), 115);
        assert_eq!(encode_bv(Some(-3.0)), 0);
        assert_eq!(encode_bv(Some(9.0)), 250);
    }
}
