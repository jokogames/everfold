//! The clouds of gas and dust of the Milky Way that have a name: where astronomers put them, how
//! wide they are, what makes them seen. They are the dark lanes and the coloured patches of the sky
//! ([`crate::milkyway::glow`]), and they are places one can go to, to be inside of: the same cloud,
//! by the same function, from the Earth and from within.
//!
//! Places are galactic longitudes and latitudes and distances (Zucker et al. 2020 for the dark
//! clouds near the Sun, Gaia parallaxes of their stars for the glowing ones), rounded; widths are
//! those seen in the sky. What is finer than that is made, always the same.

use crate::milkyway::{SUN_ABOVE_PLANE, SUN_FROM_CENTRE, galactic_direction_to_game};
use crate::orbit::{SOLAR_MASS, SOLAR_RADIUS};
use crate::stars::{LY_PER_PARSEC, blackbody};
use crate::{Source, Star, StarKind, StarSystem};
use std::sync::OnceLock;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Glow {
    /// Dust alone: seen as a hole in the stars behind.
    Dark,
    /// Hydrogen lit by hot young stars: red, and teal near them.
    Lit,
    /// Dust near a bright star, whose light it sends back: blue.
    Mirror,
    /// The same near a cool giant: amber.
    Amber,
}

/// A cloud, a ball or (between two places) a long roll of gas.
#[derive(Clone)]
pub struct Nebula {
    pub en: &'static str,
    pub fr: &'static str,
    pub glow: Glow,
    /// Its ends, galactocentric, light years (the same twice for a ball).
    pub ends: [[f64; 3]; 2],
    /// How wide it is from its middle, light years.
    pub radius: f64,
    /// How opaque it is through its middle (an optical depth in green light).
    pub dust: f64,
    /// How bright it looks, against the middle of the galaxy.
    pub light: f64,
}

/// A place of the galaxy from its longitude and latitude (degrees) and distance (parsecs), in the
/// galactocentric frame, light years.
pub fn place(l: f64, b: f64, parsecs: f64) -> [f64; 3] {
    let (l, b, d) = (l.to_radians(), b.to_radians(), parsecs * LY_PER_PARSEC);
    [
        d * b.cos() * l.cos() - SUN_FROM_CENTRE,
        d * b.cos() * l.sin(),
        d * b.sin() + SUN_ABOVE_PLANE,
    ]
}

impl Nebula {
    pub fn middle(&self) -> [f64; 3] {
        let [a, b] = self.ends;
        [0, 1, 2].map(|k| (a[k] + b[k]) * 0.5)
    }

    /// Where its middle is, light years from the Sun in the game's frame.
    pub fn from_sun(&self) -> [f64; 3] {
        let m = self.middle();
        galactic_direction_to_game([m[0] + SUN_FROM_CENTRE, m[1], m[2] - SUN_ABOVE_PLANE])
    }

    /// Of a ball holding it all.
    pub fn reach(&self) -> f64 {
        let [a, b] = self.ends;
        let long = (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f64>().sqrt();
        long * 0.5 + self.radius
    }

    /// How deep inside a point is: 1 on its middle line, 0 at its edge and beyond.
    pub fn depth(&self, p: [f64; 3]) -> f64 {
        let [a, b] = self.ends;
        let along = [0, 1, 2].map(|k| b[k] - a[k]);
        let from = [0, 1, 2].map(|k| p[k] - a[k]);
        let long: f64 = along.iter().map(|c| c * c).sum();
        let t = if long > 0.0 {
            let dot: f64 = (0..3).map(|k| along[k] * from[k]).sum();
            (dot / long).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let off: f64 = (0..3).map(|k| (from[k] - along[k] * t).powi(2)).sum();
        1.0 - (off.sqrt() / self.radius).min(1.0)
    }
}

/// Name, French name, what it is, (l, b) of its two ends, parsecs, its radius in degrees seen from
/// the Sun, opacity, brightness.
type Row = (
    &'static str,
    &'static str,
    Glow,
    [(f64, f64); 2],
    f64,
    f64,
    f64,
    f64,
);

const fn ball(l: f64, b: f64) -> [(f64, f64); 2] {
    [(l, b), (l, b)]
}

const fn roll(l: f64, b: f64, l2: f64, b2: f64) -> [(f64, f64); 2] {
    [(l, b), (l2, b2)]
}

use Glow::{Amber, Dark, Lit, Mirror};

#[rustfmt::skip]
const ROWS: &[Row] = &[
    // Toward the galaxy's middle: what makes its dark lanes.
    ("Rho Ophiuchi Cloud", "Nuage de Rho Ophiuchi", Dark, ball(353.2, 16.6), 139.0, 3.2, 4.0, 0.0),
    ("Rho Ophiuchi's blue veil", "Voile bleu de Rho Ophiuchi", Mirror, ball(353.7, 17.7), 139.0, 1.7, 0.4, 0.16),
    ("Antares' amber veil", "Voile ambré d'Antarès", Amber, ball(351.9, 15.1), 160.0, 2.0, 0.3, 0.20),
    ("Dark River", "Rivière sombre", Dark, roll(354.2, 15.6, 356.6, 8.4), 142.0, 0.75, 2.2, 0.0),
    ("Dark River's northern arm", "Bras nord de la Rivière sombre", Dark, roll(355.0, 16.8, 0.8, 11.5), 142.0, 0.6, 1.6, 0.0),
    ("Pipe Nebula, the stem", "Nébuleuse de la Pipe, le tuyau", Dark, roll(356.9, 7.2, 359.6, 4.9), 152.0, 0.8, 3.2, 0.0),
    ("Pipe Nebula, the bowl", "Nébuleuse de la Pipe, le fourneau", Dark, ball(1.3, 3.9), 152.0, 1.9, 3.6, 0.0),
    ("Snake Nebula", "Nébuleuse du Serpent", Dark, roll(1.2, 6.6, 2.2, 7.6), 160.0, 0.45, 2.5, 0.0),
    ("Lupus 1 Cloud", "Nuage du Loup 1", Dark, roll(338.2, 17.2, 339.6, 14.6), 155.0, 1.1, 1.8, 0.0),
    ("Lupus 3 Cloud", "Nuage du Loup 3", Dark, roll(339.2, 9.6, 341.6, 8.6), 162.0, 1.0, 2.0, 0.0),
    ("Scorpius' curtain", "Rideau du Scorpion", Dark, roll(344.0, 3.5, 356.0, 2.0), 250.0, 1.8, 1.5, 0.0),
    ("Heart of the Great Rift", "Cœur de la Grande Faille", Dark, roll(355.0, 0.8, 8.0, 2.4), 400.0, 1.7, 2.6, 0.0),
    ("Sagittarius' ink", "Encre du Sagittaire", Dark, roll(6.0, 4.0, 17.0, 3.0), 260.0, 2.4, 2.2, 0.0),
    ("Aquila Rift", "Faille de l'Aigle", Dark, roll(17.0, 4.0, 40.0, 4.5), 330.0, 4.2, 3.0, 0.0),
    ("Serpens Cloud", "Nuage du Serpent", Dark, roll(27.0, 3.6, 31.5, 5.4), 436.0, 1.8, 3.0, 0.0),
    ("Ophiuchus' wing", "Aile d'Ophiuchus", Dark, roll(8.0, 9.0, 26.0, 9.5), 220.0, 2.6, 1.1, 0.0),
    ("Corona Australis Cloud", "Nuage de la Couronne australe", Dark, roll(359.6, -17.8, 3.5, -20.0), 151.0, 0.8, 2.6, 0.0),
    ("Vulpecula Rift", "Faille du Petit Renard", Dark, roll(42.0, 2.5, 62.0, 1.5), 500.0, 2.8, 2.2, 0.0),
    ("Ara's ribbon", "Ruban de l'Autel", Dark, roll(330.0, -1.6, 344.0, -0.6), 550.0, 1.3, 1.8, 0.0),
    ("Norma's smoke", "Fumée de la Règle", Dark, roll(318.0, 1.8, 336.0, 2.2), 600.0, 1.5, 1.5, 0.0),
    // The rest of the sky's great clouds.
    ("Coalsack", "Sac de Charbon", Dark, roll(300.8, -1.2, 304.0, 0.2), 188.0, 2.4, 2.6, 0.0),
    ("Musca Cloud", "Nuage de la Mouche", Dark, roll(300.8, -9.6, 301.6, -7.2), 171.0, 0.4, 2.0, 0.0),
    ("Chamaeleon I Cloud", "Nuage du Caméléon I", Dark, ball(297.0, -15.5), 190.0, 1.5, 2.4, 0.0),
    ("Chamaeleon II Cloud", "Nuage du Caméléon II", Dark, ball(303.2, -14.4), 181.0, 1.2, 2.2, 0.0),
    ("Taurus Cloud", "Nuage du Taureau", Dark, roll(168.5, -16.2, 174.5, -14.2), 141.0, 2.8, 2.8, 0.0),
    ("Perseus Cloud", "Nuage de Persée", Dark, roll(158.2, -20.8, 160.8, -17.6), 294.0, 1.3, 2.6, 0.0),
    ("California Cloud", "Nuage de Californie", Dark, roll(155.5, -9.2, 166.0, -8.4), 470.0, 1.4, 2.2, 0.0),
    ("Orion A Cloud", "Nuage d'Orion A", Dark, roll(208.8, -19.2, 214.4, -19.8), 432.0, 1.1, 3.0, 0.0),
    ("Orion B Cloud", "Nuage d'Orion B", Dark, roll(204.6, -11.4, 206.8, -16.4), 423.0, 1.4, 2.8, 0.0),
    ("Monoceros R2 Cloud", "Nuage de la Licorne R2", Dark, ball(213.8, -12.6), 778.0, 1.3, 2.4, 0.0),
    ("Cepheus Flare", "Éruption de Céphée", Dark, roll(104.0, 14.0, 115.5, 16.0), 360.0, 2.4, 1.8, 0.0),
    ("Cygnus Rift", "Faille du Cygne", Dark, roll(66.0, 1.8, 90.0, 2.4), 700.0, 3.0, 2.6, 0.0),
    ("Polaris Flare", "Éruption de la Polaire", Dark, ball(123.5, 25.5), 352.0, 3.0, 0.8, 0.0),
    ("Vela Ridge", "Crête des Voiles", Dark, roll(259.0, 0.6, 270.0, 1.0), 900.0, 1.6, 2.4, 0.0),
    // Gas alight round its young stars.
    ("Lagoon Nebula", "Nébuleuse de la Lagune", Lit, ball(6.05, -1.25), 1_250.0, 0.75, 1.0, 0.95),
    ("Trifid Nebula", "Nébuleuse Trifide", Lit, ball(7.0, -0.25), 1_260.0, 0.30, 1.2, 0.85),
    ("Eagle Nebula", "Nébuleuse de l'Aigle", Lit, ball(16.95, 0.8), 1_740.0, 0.45, 1.3, 0.70),
    ("Omega Nebula", "Nébuleuse Oméga", Lit, ball(15.05, -0.7), 1_680.0, 0.40, 1.2, 0.95),
    ("Cat's Paw Nebula", "Nébuleuse de la Patte de Chat", Lit, ball(351.2, 0.7), 1_750.0, 0.45, 1.2, 0.55),
    ("War and Peace Nebula", "Nébuleuse Guerre et Paix", Lit, ball(353.2, 0.9), 1_770.0, 0.50, 1.2, 0.60),
    ("Prawn Nebula", "Nébuleuse de la Crevette", Lit, ball(345.2, 1.4), 1_850.0, 0.70, 0.8, 0.40),
    ("Sharpless 27", "Sharpless 27", Lit, ball(6.3, 23.6), 182.0, 4.5, 0.2, 0.05),
    ("Orion Nebula", "Nébuleuse d'Orion", Lit, ball(209.0, -19.4), 412.0, 0.55, 1.2, 1.60),
    ("Horsehead Nebula", "Nébuleuse de la Tête de Cheval", Lit, ball(206.9, -16.7), 400.0, 0.75, 1.6, 0.40),
    ("Barnard's Loop", "Boucle de Barnard", Lit, ball(207.0, -18.5), 420.0, 6.0, 0.1, 0.05),
    ("Lambda Orionis Ring", "Anneau de Lambda Orionis", Lit, ball(195.0, -12.0), 402.0, 3.8, 0.4, 0.05),
    ("Rosette Nebula", "Nébuleuse de la Rosette", Lit, ball(206.3, -2.1), 1_550.0, 0.65, 0.8, 0.50),
    ("Carina Nebula", "Nébuleuse de la Carène", Lit, ball(287.6, -0.7), 2_350.0, 1.0, 1.0, 1.20),
    ("Gum Nebula", "Nébuleuse de Gum", Lit, ball(258.0, -2.0), 450.0, 15.0, 0.1, 0.04),
    ("North America Nebula", "Nébuleuse de l'Amérique du Nord", Lit, ball(85.2, -0.9), 795.0, 1.3, 1.4, 0.35),
    ("California Nebula", "Nébuleuse Californie", Lit, roll(159.8, -12.6, 161.6, -11.8), 410.0, 0.4, 0.4, 0.25),
    ("Heart Nebula", "Nébuleuse du Cœur", Lit, ball(134.8, 0.9), 2_000.0, 1.0, 0.6, 0.30),
    ("Soul Nebula", "Nébuleuse de l'Âme", Lit, ball(137.3, 1.1), 2_000.0, 0.8, 0.6, 0.30),
    ("Elephant's Trunk Nebula", "Nébuleuse de la Trompe d'Éléphant", Lit, ball(99.3, 3.7), 900.0, 1.4, 0.8, 0.20),
    ("Pleiades Nebula", "Nébuleuse des Pléiades", Mirror, ball(166.6, -23.5), 136.0, 0.9, 0.2, 0.25),
];

/// The star ships arrive by in a nebula: one as those that light its kind (a hot young one, a
/// supergiant for the amber veils), or in the dark ones, one being born.
pub fn system(n: &Nebula) -> StarSystem {
    let (suns, radii, kelvin) = match n.glow {
        Glow::Lit => (34.0, 9.0, 38_000.0),
        Glow::Mirror => (7.0, 4.2, 19_000.0),
        Glow::Amber => (13.0, 680.0, 3_600.0),
        Glow::Dark => (0.8, 2.1, 4_100.0),
    };
    StarSystem {
        // (Its number is given where the systems are listed.)
        index: 0,
        name: n.en.to_string(),
        galactic_position: n.middle(),
        star: Star {
            radius: radii * SOLAR_RADIUS,
            mass: suns * SOLAR_MASS,
            color: blackbody(kelvin),
            kind: StarKind::Shining,
        },
        planets: Vec::new(),
        companions: Vec::new(),
        cloud: None,
        source: Source::Real,
    }
}

/// The nebula a system is the middle of.
pub fn of(system: usize) -> Option<&'static Nebula> {
    nebulae().get(system.checked_sub(crate::nav::first_nebula())?)
}

pub fn nebulae() -> &'static [Nebula] {
    static ALL: OnceLock<Vec<Nebula>> = OnceLock::new();
    ALL.get_or_init(|| {
        ROWS.iter()
            .map(|&(en, fr, glow, ends, pc, degrees, dust, light)| Nebula {
                en,
                fr,
                glow,
                ends: ends.map(|(l, b)| place(l, b, pc)),
                radius: pc * degrees.to_radians().tan() * LY_PER_PARSEC
                    // (Round the dense part that has a name, thinner veils.)
                    * if glow == Dark { 1.15 } else { 1.0 },
                dust,
                light,
            })
            .collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_clouds_are_where_they_should_be() {
        let all = nebulae();
        let find = |en: &str| all.iter().find(|n| n.en == en).unwrap();
        // The Orion nebula is some 25 light years across, 1 300 away.
        let orion = find("Orion Nebula");
        assert!((10.0..15.0).contains(&orion.radius), "{}", orion.radius);
        let m = orion.middle();
        let sun = [-SUN_FROM_CENTRE, 0.0, SUN_ABOVE_PLANE];
        let far = (0..3).map(|k| (m[k] - sun[k]).powi(2)).sum::<f64>().sqrt();
        assert!((1_300.0..1_400.0).contains(&far), "{far}");
        for n in all {
            assert!(n.depth(n.middle()) > 0.99, "{}", n.en);
            assert!(n.depth(sun) == 0.0 || n.reach() > 200.0, "{}", n.en);
        }
        let names: std::collections::HashSet<_> = all.iter().map(|n| n.en).collect();
        assert_eq!(names.len(), all.len());
    }
}
