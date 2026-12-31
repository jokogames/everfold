//! The near galaxies: from the "Updated Nearby Galaxy Catalog" (Karachentsev, Makarov & Kaisina 2013,
//! AJ 145, 101; VizieR J/AJ/145/101), what `mmo_protocol::galaxies` makes each of them from.

use std::fmt::Write;
use std::path::Path;

use anyhow::{Context, Result};
use mmo_protocol::galaxies::Entry;

/// Its numbers start here, before the line's own: the catalogue gives no PGC number.
pub const FIRST: u32 = 10_000_000;
/// What a galaxy with no diameter of its own is given by its light: magnitudes for a square second
/// of arc, those of a faint dwarf.
const FAINT: f64 = 25.5;

/// Names better known than those of the catalogue: its own, the sign, in English, in French.
const BETTER: [[&str; 4]; 14] = [
    ["NGC0205", "M110", "M110", ""],
    ["MESSIER032", "M32", "M32", ""],
    ["NGC4258", "M106", "M106", ""],
    ["NGC5055", "M63", "Sunflower Galaxy", "Galaxie du Tournesol"],
    [
        "NGC4826",
        "M64",
        "Black Eye Galaxy",
        "Galaxie de l'Œil noir",
    ],
    [
        "NGC6946",
        "N6946",
        "Fireworks Galaxy",
        "Galaxie du Feu d'artifice",
    ],
    ["NGC6822", "N6822", "Barnard's Galaxy", "Galaxie de Barnard"],
    ["NGC4631", "N4631", "Whale Galaxy", "Galaxie de la Baleine"],
    [
        "Sag dSph",
        "SgrD",
        "Sagittarius Dwarf",
        "Naine du Sagittaire",
    ],
    ["Sculptor", "Scl", "Sculptor Dwarf", "Naine du Sculpteur"],
    ["Fornax", "For", "Fornax Dwarf", "Naine du Fourneau"],
    ["Carina", "Car", "Carina Dwarf", "Naine de la Carène"],
    ["Draco", "Dra", "Draco Dwarf", "Naine du Dragon"],
    [
        "UMin",
        "UMi",
        "Ursa Minor Dwarf",
        "Naine de la Petite Ourse",
    ],
];

/// `NGC0253` as one writes it: `NGC 253`.
fn tidy(name: &str) -> String {
    for (from, to) in [
        ("MESSIER", "M"),
        ("NGC", "NGC "),
        ("UGC", "UGC "),
        ("IC", "IC "),
    ] {
        if let Some(number) = name.strip_prefix(from)
            && number.starts_with(|c: char| c.is_ascii_digit())
        {
            return format!("{to}{}", number.trim_start_matches('0'));
        }
    }
    name.to_string()
}

/// `12 30 49.4` or `-15 27 40`, in its own unit.
fn sixtieths(text: &str) -> Option<f64> {
    let mut parts = text.trim_start_matches(['+', '-']).split_whitespace();
    let mut next = || parts.next()?.parse::<f64>().ok();
    let value = next()? + next()? / 60.0 + next()? / 3600.0;
    Some(if text.starts_with('-') { -value } else { value })
}

/// B−V of a galaxy of a type, on the whole (Roberts & Haynes 1994).
fn color(stage: f64) -> f64 {
    match stage {
        s if s < -1.0 => 0.9,
        s if s < 2.0 => 0.78,
        s if s < 4.0 => 0.65,
        s if s < 7.0 => 0.52,
        _ => 0.42,
    }
}

/// The lines of `near.tsv`, for the galaxies of the catalogue but those already `listed`.
pub fn lines(table: &Path, listed: &[Entry]) -> Result<String> {
    let text = std::fs::read_to_string(table).with_context(|| table.display().to_string())?;
    let mut rows = text
        .lines()
        .filter(|l| !l.starts_with('#') && !l.is_empty());
    let header: Vec<&str> = rows.next().context("no header")?.split('\t').collect();
    let mut out = String::new();
    let (mut kept, mut known, mut unmeasured) = (0, Vec::new(), Vec::new());
    for row in rows.skip(2) {
        let cells: Vec<&str> = row.split('\t').map(str::trim).collect();
        let text = |name: &str| {
            let at = header.iter().position(|h| h.trim() == name);
            at.and_then(|i| cells.get(i).copied()).unwrap_or("")
        };
        let number = |name: &str| text(name).parse::<f64>().ok();
        let name = text("Name");
        let ra = sixtieths(text("RAJ2000")).context("right ascension")? * 15.0;
        let dec = sixtieths(text("DEJ2000")).context("declination")?;
        let apart = |e: &Entry| {
            let east = (ra - e.right_ascension) * dec.to_radians().cos();
            east.hypot(dec - e.declination)
        };
        let ours = ["Milky Way", "MESSIER031"].contains(&name);
        if ours
            || listed
                .iter()
                .any(|e| apart(e) < 0.04 + e.across[0] / 60.0 * 0.02)
        {
            known.push(name);
            continue;
        }
        // (No galaxy, but what NGC 3077 lost to its two great neighbours.)
        if name == "GARLAND" {
            continue;
        }
        let (Some(distance), Some(blue)) = (number("Dist"), number("Bmag")) else {
            unmeasured.push(name);
            continue;
        };
        // What the catalogue calls spheroidal is an elliptical dwarf, not a lenticular one.
        let stage = match text("Mcl") {
            "Sph" | "dE" | "dEem" => -5.0,
            _ => number("TT").unwrap_or(10.0).clamp(-3.0, 10.0),
        };
        // (Its neighbour's, whose stars it moves among; the catalogue has it at 0.49.)
        let distance = if name == "MESSIER032" {
            0.785
        } else {
            distance
        };
        let magnitude = blue - number("AB").unwrap_or(0.0) - color(stage);
        let long = number("a26").filter(|a| *a > 0.0).unwrap_or_else(|| {
            let area = 10f64.powf(0.4 * (FAINT - blue));
            2.0 * (area / std::f64::consts::PI).sqrt() / 60.0
        });
        let short = long * number("b/a").filter(|r| *r > 0.0).unwrap_or(0.8);
        let id = FIRST + text("recno").parse::<u32>().context("recno")?;
        let better = BETTER.iter().find(|b| b[0] == name);
        let tidied = tidy(name);
        let (sign, en, fr) = match better {
            Some([_, sign, en, fr]) => (sign.to_string(), en.to_string(), *fr),
            None => (tidied.replace(' ', ""), tidied, ""),
        };
        writeln!(
            out,
            "{id}\t{sign}\t{en}\t{fr}\t{ra:.4}\t{dec:.4}\t{distance}\t{stage}\t{magnitude:.2}\t{long:.2}\t{short:.2}\t\t\t"
        )?;
        kept += 1;
    }
    eprintln!("{kept} galaxies, already listed: {known:?}; not measured enough: {unmeasured:?}");
    Ok(out)
}
