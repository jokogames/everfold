//! The galaxies beyond the near ones: from the 2MASS Redshift Survey (Huchra et al. 2012, ApJS 199,
//! 26; VizieR J/ApJS/199/26, table 3), 44 600 of them over the whole sky but for the Milky Way's own
//! band, where its dust hides them.

use std::collections::HashMap;
use std::fmt::Write;
use std::path::Path;

use anyhow::{Context, Result};
use mmo_protocol::galaxies::Entry;
use mmo_protocol::procgen::Rng;

/// Its numbers start here, before the line's own.
pub const FIRST: u32 = 20_000_000;
/// The speed of light, km/s, and how fast space grows (km/s for a megaparsec).
const LIGHT: f64 = 299_792.458;
const HUBBLE: f64 = 70.0;
/// Nearer than this (megaparsecs) the near catalogue would have it: its own motion misleads.
const NEAREST: f64 = 11.0;

/// The great clusters: right ascension, declination, redshift (km/s), distance (megaparsecs). Their
/// galaxies rush about by a thousand kilometres a second, so a redshift does not tell where in the
/// cluster each is: the depth of those within [`CLUSTER`] is drawn, as spread as they look on the sky.
const CLUSTERS: [[f64; 4]; 9] = [
    [187.70, 12.39, 1_283.0, 16.5],
    [54.62, -35.45, 1_425.0, 19.3],
    [192.20, -41.31, 3_400.0, 47.0],
    [159.18, -27.53, 3_777.0, 55.0],
    [243.59, -60.87, 4_871.0, 69.0],
    [49.95, 41.51, 5_366.0, 74.0],
    [176.12, 19.84, 6_595.0, 96.0],
    [194.95, 27.98, 7_090.0, 102.0],
    [247.16, 39.55, 9_156.0, 131.0],
];
const CLUSTER: f64 = 1.8;
const RUSH: f64 = 2_000.0;

fn direction(ra: f64, dec: f64) -> [f64; 3] {
    let ((a, b), (c, d)) = (ra.to_radians().sin_cos(), dec.to_radians().sin_cos());
    [b * d, a * d, c]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// How far a galaxy is, megaparsecs, by its redshift (km/s, from the Sun).
fn distance(way: [f64; 3], redshift: f64, rng: &mut Rng) -> f64 {
    for [ra, dec, speed, far] in CLUSTERS {
        let toward = dot(way, direction(ra, dec));
        let aside = far * (1.0 - toward * toward).max(0.0).sqrt();
        if toward > 0.0 && aside < CLUSTER && (redshift - speed).abs() < RUSH {
            let depth = (0..3).map(|_| rng.range64(-1.0, 1.0)).sum::<f64>() / 3.0;
            return far * toward + depth * CLUSTER;
        }
    }
    // Against the oldest light, toward which we go at 370 km/s (Planck 2018); what is near goes along
    // with us, and is told better against our own group (Karachentsev & Makarov 1996).
    let to_light = redshift + 369.8 * dot(way, direction(167.94, -6.94));
    let to_group = redshift + 316.0 * dot(way, direction(343.0, 53.0));
    let share = ((to_group - 2_000.0) / 3_000.0).clamp(0.0, 1.0);
    let speed = to_group + (to_light - to_group) * share;
    let z = speed / LIGHT;
    (speed / HUBBLE * (1.0 - 0.225 * z)).max(NEAREST)
}

/// The type, of which the survey has a code; drawn as often as they are for the many never looked at.
fn stage(code: &str, round: f64, rng: &mut Rng) -> f64 {
    match code.trim().parse::<i32>() {
        Ok(t @ -5..=10) => f64::from(t),
        Ok(-9..=-6) => -5.0,
        Ok(11..=14 | 16) => 10.0,
        Ok(15 | 20) => 4.0,
        _ => {
            // (None so flat is an elliptical.)
            let from = if round < 0.5 { 0.25 } else { 0.0 };
            match rng.range64(from, 1.0) {
                x if x < 0.25 => -5.0,
                x if x < 0.45 => -2.0,
                x if x < 0.6 => 1.0,
                x if x < 0.8 => 3.0,
                _ => 5.0,
            }
        }
    }
}

/// V−K of a galaxy of a type, on the whole (Aaronson 1978).
fn color(stage: f64) -> f64 {
    match stage {
        s if s < -1.0 => 3.25,
        s if s < 2.0 => 3.15,
        s if s < 4.0 => 3.0,
        s if s < 7.0 => 2.75,
        _ => 2.3,
    }
}

/// `NGC_0253` as one writes it: `NGC 253`; the many with no better name go by the 2MASS one, a
/// shorter one as the sign of their stars.
fn names(id: &str, name: &str) -> [String; 2] {
    let catalogue = name.split_once('_').filter(|(kind, number)| {
        [
            "NGC", "UGC", "IC", "ESO", "CGCG", "MCG", "MRK", "ARK", "MESSIER",
        ]
        .contains(kind)
            && number.starts_with(|c: char| c.is_ascii_digit() || c == '-' || c == '+')
    });
    match catalogue {
        Some((kind, number)) => {
            let number = match number.trim_start_matches('0') {
                n if n.starts_with(|c: char| c.is_ascii_digit()) => n.replace('_', " "),
                _ => number.replace('_', " "),
            };
            let name = match kind {
                "MESSIER" => format!("M{number}"),
                _ => format!("{kind} {number}"),
            };
            [name.clone(), name]
        }
        // `00424433+4116074`: hours, minutes and seconds, then degrees.
        None => match (id.get(..4), id.get(8..13)) {
            (Some(ra), Some(dec)) => [format!("J{ra}{dec}"), format!("2MASX J{id}")],
            _ => [id.to_string(), id.to_string()],
        },
    }
}

/// The lines of `far.tsv`, for the galaxies of the survey but those already `listed`.
pub fn lines(table: &Path, listed: &[Entry]) -> Result<String> {
    let text = std::fs::read_to_string(table).with_context(|| table.display().to_string())?;
    let mut rows = text
        .lines()
        .filter(|l| !l.starts_with('#') && !l.is_empty());
    let header: Vec<&str> = rows.next().context("no header")?.split('\t').collect();
    // Those listed, by the square degree or so they are in.
    let place = |ra: f64, dec: f64| (ra.floor() as i32, dec.floor() as i32);
    let mut by_place: HashMap<(i32, i32), Vec<&Entry>> = HashMap::new();
    for e in listed {
        let at = place(e.right_ascension, e.declination);
        by_place.entry(at).or_default().push(e);
    }
    let mut taken: HashMap<String, u32> = HashMap::new();
    let mut out = String::new();
    let (mut kept, mut known, mut without) = (0, 0, 0);
    for (row, line) in rows.skip(2).zip(1u32..) {
        let cells: Vec<&str> = row.split('\t').collect();
        let text = |name: &str| {
            let at = header.iter().position(|h| h.trim() == name);
            at.and_then(|i| cells.get(i).copied()).unwrap_or("")
        };
        let number = |name: &str| text(name).trim().parse::<f64>().ok();
        let (Some(ra), Some(dec)) = (number("RAJ2000"), number("DEJ2000")) else {
            anyhow::bail!("no place: {row}");
        };
        let (Some(redshift), Some(infrared), Some(size)) =
            (number("cz"), number("Ktmag"), number("Riso"))
        else {
            without += 1;
            continue;
        };
        let (x, y) = place(ra, dec);
        let mut round = (-1..=1).flat_map(|i| (-1..=1).map(move |j| (x + i, y + j)));
        let is_known = round.any(|at| {
            by_place.get(&at).is_some_and(|there| {
                there.iter().any(|e| {
                    let east = (ra - e.right_ascension) * dec.to_radians().cos();
                    let near = 0.01 + (e.across[0] / 60.0 * 0.1).min(0.1);
                    east.hypot(dec - e.declination) < near
                })
            })
        });
        let name = text("CAT").trim();
        if is_known || name == "MESSIER_031" {
            known += 1;
            continue;
        }
        let id = FIRST + line;
        let mut rng = Rng::new(0xFA2_0000_0000 ^ u64::from(id));
        let round = number("b/a").filter(|r| *r > 0.0).unwrap_or(0.8).min(1.0);
        let stage = stage(text("type").get(..2).unwrap_or(""), round, &mut rng);
        let distance = distance(direction(ra, dec), redshift, &mut rng);
        let magnitude = infrared + color(stage);
        // In the infrared one sees two thirds of the way to the edge seen on blue plates.
        let long = 2.0 * 10f64.powf(size) * 1.5 / 60.0;
        let [mut sign, mut name] = names(text("ID").trim(), name);
        // (Two of a pair may share a name.)
        let count = taken.entry(name.clone()).or_default();
        *count += 1;
        if *count > 1 {
            sign = format!("{sign} ({count})");
            name = format!("{name} ({count})");
        }
        writeln!(
            out,
            "{id}\t{sign}\t{}\t\t{ra:.3}\t{dec:.3}\t{distance:.1}\t{stage}\t{magnitude:.1}\t{long:.2}\t{:.2}",
            if name == sign { "" } else { &name },
            long * round,
        )?;
        kept += 1;
    }
    eprintln!("{kept} far galaxies, {known} already listed, {without} not measured enough");
    Ok(out)
}
