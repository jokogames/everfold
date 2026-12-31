//! What was seen one by one in Andromeda and in the Triangle, for `mmo_protocol::known`:
//!
//! - their brightest stars, from the Local Group Galaxies Survey (Massey, Neugent & Smart 2016, AJ
//!   152, 62; VizieR J/AJ/152/62): those whose spectrum says that they belong there;
//! - the clusters of Andromeda confirmed in the Revised Bologna Catalogue, version 5 (Galleti et al.
//!   2004 and after; VizieR V/143);
//! - the smaller ones the Andromeda Project found in Hubble's pictures (Johnson et al. 2015, ApJ 802,
//!   127; VizieR J/ApJ/802/127).

use std::fmt::Write;
use std::path::Path;

use anyhow::{Context, Result};

/// Two sources nearer than this are the same cluster, degrees.
const SAME: f64 = 2.0 / 3600.0;
/// B−V of a cluster, the dust of the way in it: the old are redder.
const OLD: f64 = 0.65;

/// A table of VizieR: the cells of each line, by the names of the columns.
struct Table {
    header: Vec<String>,
    rows: Vec<Vec<String>>,
}

impl Table {
    fn read(path: &Path) -> Result<Table> {
        let text = std::fs::read_to_string(path).with_context(|| path.display().to_string())?;
        let mut rows = text
            .lines()
            .filter(|l| !l.starts_with('#') && !l.is_empty())
            .map(|l| l.split('\t').map(|c| c.trim().to_string()).collect());
        let header = rows.next().context("no header")?;
        Ok(Table {
            header,
            // (The units, then a line of dashes.)
            rows: rows.skip(2).collect(),
        })
    }

    fn text<'a>(&self, row: &'a [String], name: &str) -> &'a str {
        let at = self.header.iter().position(|h| h == name);
        at.and_then(|i| row.get(i)).map_or("", |s| s)
    }

    fn number(&self, row: &[String], name: &str) -> Option<f64> {
        self.text(row, name).parse().ok()
    }
}

struct Lines {
    out: String,
    /// The last number given in each galaxy.
    numbers: [u32; 2],
}

impl Lines {
    fn add(&mut self, galaxy: &str, kind: &str, name: &str, at: [f64; 2], seen: [f64; 2]) {
        let number = &mut self.numbers[usize::from(galaxy != "M31")];
        *number += 1;
        let ([ra, dec], [v, bv]) = (at, seen);
        writeln!(
            self.out,
            "{galaxy}\t{number}\t{kind}\t{name}\t{ra:.6}\t{dec:.6}\t{v:.2}\t{bv:.2}"
        )
        .expect("written to memory");
    }
}

/// The lines of `known.tsv`: the three tables, in that order.
pub fn lines(stars: &Path, bologna: &Path, project: &Path) -> Result<String> {
    let mut lines = Lines {
        out: "# galaxy, number, kind, name, right ascension, declination, V, B-V\n".into(),
        numbers: [0; 2],
    };
    let table = Table::read(stars)?;
    for row in &table.rows {
        // 1: it belongs there, by its spectrum.
        if table.text(row, "Mm") != "1" {
            continue;
        }
        let (Some(ra), Some(dec), Some(v), Some(bv)) = (
            table.number(row, "_RAJ2000"),
            table.number(row, "_DEJ2000"),
            table.number(row, "Vmag"),
            table.number(row, "B-V"),
        ) else {
            continue;
        };
        // (Clouds are in that list too; `+Neb` is a star with one round it.)
        if table.text(row, "SpT").starts_with("HII") {
            continue;
        }
        // A colour no star has was spoilt by a neighbour's light.
        let bv = if (-0.5..2.6).contains(&bv) { bv } else { 0.1 };
        let galaxy = table.text(row, "Gal");
        lines.add(galaxy, "star", table.text(row, "LGGS"), [ra, dec], [v, bv]);
    }
    let after_stars = lines.numbers;
    let mut placed: Vec<[f64; 2]> = Vec::new();
    let table = Table::read(bologna)?;
    for row in &table.rows {
        // 1: a confirmed cluster.
        if table.text(row, "f") != "1" {
            continue;
        }
        let (Some(ra), Some(dec), Some(v)) = (
            table.number(row, "RAJ2000"),
            table.number(row, "DEJ2000"),
            table.number(row, "Vmag"),
        ) else {
            continue;
        };
        let dust = table.number(row, "E(B-V)1").unwrap_or(0.13);
        let bv = table
            .number(row, "Bmag")
            .map_or(0.75 + dust, |b| b - v)
            .clamp(-0.3, 2.5);
        // Its age as Caldwell et al. (2009) or Peacock et al. (2010) judged it, else by its colour.
        let kind = match (table.text(row, "ac"), table.text(row, "p2")) {
            ("1", _) => "young",
            ("3", _) => "old",
            (_, "3") => "young",
            (_, "1") => "old",
            _ if bv - dust < OLD - 0.13 => "young",
            _ => "old",
        };
        let better = [table.text(row, "AName"), table.text(row, "Name")];
        let name = better.iter().find(|n| !n.is_empty()).unwrap_or(&"?");
        lines.add("M31", kind, name, [ra, dec], [v, bv]);
        placed.push([ra, dec]);
    }
    let after_bologna = lines.numbers;
    let table = Table::read(project)?;
    for row in &table.rows {
        let (Some(ra), Some(dec), Some(blue), Some(red)) = (
            table.number(row, "RAJ2000"),
            table.number(row, "DEJ2000"),
            table.number(row, "F475W"),
            table.number(row, "F814W"),
        ) else {
            continue;
        };
        let limits = ["l_F475W", "l_F814W"].map(|l| table.text(row, l));
        let twice = placed.iter().any(|[a, d]| {
            let east = (a - ra) * dec.to_radians().cos();
            east.hypot(d - dec) < SAME
        });
        if twice || limits.contains(&">") {
            continue;
        }
        // From Hubble's bands to V and B−V, near enough for a point of light.
        let across = blue - red;
        let (v, bv) = (blue - 0.4 * across, (0.62 * across - 0.05).clamp(-0.3, 2.0));
        let kind = if bv < OLD { "young" } else { "old" };
        let name = format!("AP{}", table.text(row, "APID"));
        lines.add("M31", kind, &name, [ra, dec], [v, bv]);
        placed.push([ra, dec]);
    }
    eprintln!(
        "{after_stars:?} stars of Andromeda and the Triangle; clusters: {} of Bologna, {} of the Andromeda Project",
        after_bologna[0] - after_stars[0],
        lines.numbers[0] - after_bologna[0]
    );
    Ok(lines.out)
}
