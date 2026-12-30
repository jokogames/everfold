//! The plants of a world: from its seed, some forty species of its own, their forms and colours
//! those of the life that covers it (`mmo_protocol::flora`), a few borrowed from another.

use bevy::prelude::*;
use mmo_protocol::flora::{self, LIVES, Life};
use mmo_protocol::procgen::Rng;
use mmo_protocol::terrain::Terrain;

use super::grow::{Dress, Form, Model, grow};

/// What covers the ground; what comes to one's waist or over one's head; trees; and the giants, one
/// here and there.
pub const TIERS: usize = 4;
/// How many species a world has of each, and how many shapes each species comes in.
const KINDS: [usize; TIERS] = [10, 12, 11, 4];
const SHAPES: usize = 3;
/// How many times bigger the blocks are, seen from farther and farther.
const COARSER: [i32; 3] = [1, 2, 5];

pub struct Species {
    pub form: Form,
    pub name: String,
    /// Its shapes, each at the three distances it is seen from.
    pub shapes: Vec<[Model; 3]>,
    /// How far it goes from its foot, and how high, metres (its first shape's).
    pub reach: (f32, f32),
    /// How thick its trunk is to who walks into it, metres; none when one goes through.
    pub trunk: Option<f32>,
    /// Which groves it is at home in (0 to 1), and how far it strays from them.
    pub grove: f32,
    pub strays: f32,
    /// How often it is met, against the others.
    pub common: f32,
    /// How thick the growth has to be for it to be there.
    pub shy: f32,
    /// Whether it gives light.
    pub lit: bool,
}

/// All that grows on a world.
pub struct Flora {
    pub life: Life,
    pub tiers: [Vec<Species>; TIERS],
}

/// A colour by its hue (degrees), linear.
pub fn hue(h: f32, s: f32, l: f32) -> [f32; 3] {
    let c = Color::hsl(h.rem_euclid(360.0), s, l).to_linear();
    [c.red, c.green, c.blue]
}

/// The colours a world's life has in common.
#[derive(Clone, Copy, Debug)]
pub struct Palette {
    /// The hue of its leaves, how much they differ, how strong and how light they are.
    leaf: f32,
    spread: f32,
    strong: f32,
    light: f32,
    /// The hue of its flowers, and of its lights.
    bloom: f32,
    glow: f32,
    /// How many of its species give light, and how much of each.
    lit: [f32; 2],
    bark: [f32; 3],
    /// The ground under it, where it is thick, and where it is thin (linear).
    pub moss: [f32; 3],
    pub thin: [f32; 3],
}

impl Palette {
    pub fn of(terrain: &Terrain, life: Life) -> Self {
        let mut rng = Rng::new(flora::seed_of(terrain) ^ 0xC010_0125);
        // hue, spread, saturation, lightness, bloom, glow, [lit species, lit blocks], bark hue
        let (leaf, spread, strong, light, bloom, glow, lit, bark) = match life {
            Life::Lush => (112.0, 38.0, 0.62, 0.27, 330.0, 175.0, [0.3, 0.5], 28.0),
            Life::Savanna => (64.0, 24.0, 0.5, 0.36, 18.0, 45.0, [0.08, 0.4], 30.0),
            Life::Dark => (300.0, 45.0, 0.36, 0.13, 350.0, 8.0, [0.3, 0.45], 270.0),
            Life::Fungal => (22.0, 60.0, 0.55, 0.42, 48.0, 150.0, [0.45, 0.6], 40.0),
            Life::Glow => (190.0, 60.0, 0.6, 0.24, 290.0, 180.0, [0.85, 0.9], 230.0),
            Life::Thorn => (92.0, 45.0, 0.32, 0.34, 340.0, 30.0, [0.12, 0.5], 24.0),
            Life::Crystal => (200.0, 80.0, 0.55, 0.55, 300.0, 200.0, [0.7, 0.8], 220.0),
            Life::Frost => (205.0, 30.0, 0.45, 0.68, 260.0, 195.0, [0.35, 0.6], 210.0),
            Life::Ember => (14.0, 20.0, 0.35, 0.1, 28.0, 22.0, [0.75, 0.75], 10.0),
        };
        // Each world a little off the others of its kind.
        let leaf = leaf + rng.range(-0.45, 0.45) * spread;
        let own = rng.range(-14.0, 14.0);
        let ground = |l: f32, s: f32| hue(leaf + own, strong * s, light * l);
        Palette {
            leaf,
            spread,
            strong,
            light,
            bloom: bloom + rng.range(-40.0, 40.0),
            glow: glow + rng.range(-25.0, 25.0),
            lit,
            bark: hue(
                bark + own,
                0.28,
                if life == Life::Frost { 0.5 } else { 0.27 },
            ),
            moss: match life {
                // (Glass and ice let the ground be seen; so do embers.)
                Life::Crystal => hue(leaf, 0.22, 0.34),
                Life::Frost => hue(leaf, 0.3, 0.72),
                Life::Ember => [0.05, 0.03, 0.028],
                _ => ground(0.72, 0.9),
            },
            thin: match life {
                Life::Lush => hue(leaf - 14.0, 0.5, 0.25),
                Life::Savanna => hue(42.0 + own * 0.5, 0.5, 0.45),
                Life::Glow => hue(leaf + 40.0, 0.3, 0.2),
                Life::Crystal => hue(leaf + 60.0, 0.2, 0.42),
                Life::Frost => hue(leaf, 0.2, 0.82),
                Life::Ember => [0.09, 0.05, 0.04],
                _ => ground(1.1, 0.55),
            },
        }
    }

    fn dress(&self, rng: &mut Rng) -> Dress {
        let h = self.leaf + rng.range(-0.5, 0.5) * self.spread;
        // Now and then, a species like no other.
        let odd = rng.unit() < 0.12;
        let h = if odd { self.bloom } else { h };
        // (Of the flowers' colour from foot to top, it would be loud.)
        let strong = self.strong * if odd { 0.62 } else { 1.0 };
        let l = self.light * rng.range(0.75, 1.3);
        let lit = if rng.unit() < self.lit[0] {
            self.lit[1] * rng.range(0.6, 1.0)
        } else {
            0.0
        };
        let bloom = self.bloom + rng.range(-55.0, 55.0);
        let glow = self.glow + rng.range(-35.0, 35.0);
        let own = rng.range(0.7, 1.35);
        Dress {
            bark: self.bark.map(|c| c * own),
            leaf: hue(h, strong, l * 0.72),
            tip: hue(h - 14.0, strong * 0.85, (l * 1.32).min(0.85)),
            bloom: hue(bloom, 0.62, rng.range(0.4, 0.58)),
            glow: hue(glow, 1.0, rng.range(0.58, 0.72)),
            lit,
        }
    }
}

/// The forms a life takes, by size: what is there more than once is met more often.
fn forms(life: Life, tier: usize) -> &'static [Form] {
    use Form::{
        Blades, Broad, Bush, Column, Cone, Coral, Curl, Fern, Flower, Grass, Lantern, Palm,
        Parasol, Pod, Reed, Shelves, Shroom, Spires, Stilt, Weeper,
    };
    match (life, tier) {
        (Life::Lush, 0) => &[Grass, Grass, Fern, Flower, Grass, Flower, Bush, Shroom, Pod],
        (Life::Lush, 1) => &[
            Fern, Bush, Flower, Blades, Curl, Palm, Pod, Fern, Reed, Bush, Lantern, Shroom,
        ],
        (Life::Lush, 2) => &[
            Broad, Palm, Stilt, Weeper, Broad, Reed, Palm, Curl, Shelves, Broad, Parasol,
        ],
        (Life::Lush, _) => &[Broad, Stilt, Weeper, Parasol],
        (Life::Savanna, 0) => &[Grass, Grass, Grass, Grass, Flower, Grass, Bush],
        (Life::Savanna, 1) => &[Grass, Bush, Blades, Bush, Reed, Flower, Grass, Pod],
        (Life::Savanna, 2) => &[Parasol, Parasol, Broad, Palm, Parasol, Column, Weeper],
        (Life::Savanna, _) => &[Parasol, Broad, Parasol],
        (Life::Dark, 0) => &[Fern, Grass, Bush, Shroom, Fern, Flower],
        (Life::Dark, 1) => &[Fern, Curl, Bush, Blades, Coral, Pod, Fern, Flower],
        (Life::Dark, 2) => &[Cone, Broad, Weeper, Cone, Coral, Stilt, Shelves, Curl],
        (Life::Dark, _) => &[Cone, Weeper, Coral, Stilt],
        (Life::Fungal, 0) => &[Shroom, Shroom, Pod, Shroom, Grass, Shroom],
        (Life::Fungal, 1) => &[Shroom, Pod, Shelves, Coral, Shroom, Curl, Lantern],
        (Life::Fungal, 2) => &[Shroom, Shroom, Shelves, Shroom, Coral, Lantern, Pod],
        (Life::Fungal, _) => &[Shroom, Shelves, Shroom],
        (Life::Glow, 0) => &[Flower, Grass, Fern, Shroom, Flower, Pod],
        (Life::Glow, 1) => &[Lantern, Fern, Flower, Curl, Pod, Bush, Lantern, Reed],
        (Life::Glow, 2) => &[Weeper, Lantern, Broad, Curl, Lantern, Shelves, Palm, Coral],
        (Life::Glow, _) => &[Weeper, Lantern, Broad, Curl],
        (Life::Thorn, 0) => &[Blades, Grass, Column, Flower, Blades, Bush],
        (Life::Thorn, 1) => &[Column, Blades, Column, Bush, Coral, Blades, Pod],
        (Life::Thorn, 2) => &[Column, Column, Coral, Parasol, Column, Reed],
        (Life::Thorn, _) => &[Column, Coral],
        (Life::Crystal, 0) => &[Spires, Spires, Grass, Flower, Spires, Blades],
        (Life::Crystal, 1) => &[Spires, Coral, Blades, Spires, Lantern, Flower],
        (Life::Crystal, 2) => &[Spires, Coral, Spires, Lantern, Spires, Cone],
        (Life::Crystal, _) => &[Spires, Coral, Spires],
        (Life::Frost, 0) => &[Fern, Spires, Grass, Fern, Flower, Curl],
        (Life::Frost, 1) => &[Fern, Curl, Spires, Fern, Curl, Bush, Coral],
        (Life::Frost, 2) => &[Curl, Cone, Coral, Curl, Spires, Weeper, Cone],
        (Life::Frost, _) => &[Curl, Coral, Spires],
        (Life::Ember, 0) => &[Grass, Pod, Spires, Grass, Blades, Bush],
        (Life::Ember, 1) => &[Coral, Pod, Reed, Blades, Coral, Lantern],
        (Life::Ember, 2) => &[Coral, Reed, Coral, Column, Shelves, Lantern],
        (Life::Ember, _) => &[Coral, Shelves],
    }
}

/// How high the plants of each size are, metres.
fn height(tier: usize, form: Form, rng: &mut Rng) -> f32 {
    let u = rng.unit();
    let high = match tier {
        0 => 0.22 + 0.6 * u * u,
        1 => 0.9 + 3.6 * u * u,
        2 => 8.0 + 20.0 * u,
        _ => 55.0 + 75.0 * u * u,
    };
    high * match form {
        Form::Column | Form::Spires if tier == 2 => 0.6,
        Form::Bush | Form::Blades | Form::Pod | Form::Fern if tier > 1 => 0.35,
        Form::Bush | Form::Blades if tier == 1 => 0.6,
        Form::Grass if tier == 1 => 0.5,
        _ => 1.0,
    }
}

const FIRST: [&str; 16] = [
    "Ael", "Bry", "Cal", "Dro", "Eph", "Fil", "Gly", "Hel", "Isi", "Lyr", "Myr", "Nym", "Oph",
    "Phyl", "Sel", "Thal",
];
const MIDDLE: [&str; 8] = ["o", "a", "i", "an", "or", "e", "il", "ur"];

/// The ending of its name, by how it is built.
fn ending(form: Form) -> &'static str {
    match form {
        Form::Shroom | Form::Shelves => "myce",
        Form::Spires => "lithe",
        Form::Lantern => "phore",
        Form::Fern | Form::Curl => "ptéris",
        Form::Flower => "anthe",
        Form::Column | Form::Blades => "cante",
        Form::Coral => "clade",
        Form::Pod => "cyste",
        Form::Grass | Form::Reed => "stipe",
        _ => "dendre",
    }
}

impl Flora {
    /// All of it, from the world's seed: some tenths of a second, in the background.
    pub fn of(terrain: &Terrain, life: Life) -> Self {
        let mut rng = Rng::new(flora::seed_of(terrain) ^ 0xF10A_F10A);
        let palette = Palette::of(terrain, life);
        // What it borrows from.
        let other = loop {
            let other = *rng.pick(&LIVES);
            if other != life {
                break other;
            }
        };
        let tiers = std::array::from_fn(|tier| {
            let own = forms(life, tier);
            (0..KINDS[tier])
                .map(|k| {
                    let borrowed = k >= 3 && rng.unit() < 0.2;
                    let form = if borrowed {
                        *rng.pick(forms(other, tier))
                    } else if k < own.len() {
                        own[k]
                    } else {
                        *rng.pick(own)
                    };
                    species(form, tier, k, &palette, &mut rng)
                })
                .collect()
        });
        Flora { life, tiers }
    }
}

fn species(form: Form, tier: usize, k: usize, palette: &Palette, rng: &mut Rng) -> Species {
    let high = height(tier, form, rng);
    let dress = palette.dress(rng);
    // As many blocks as its size deserves.
    let size = match tier {
        0 => (high / 6.0).clamp(0.05, 0.12),
        1 => (high / 13.0).clamp(0.1, 0.25),
        2 => (high / 30.0).clamp(0.35, 0.8),
        _ => (high / 42.0).clamp(1.5, 3.0),
    };
    let mut reach = (0.0, 0.0);
    let shapes = (0..if tier == 3 { 1 } else { SHAPES })
        .map(|n| {
            let cells = grow(form, high, size, dress, rng.next_u64());
            if n == 0 {
                reach = cells.reach();
            }
            COARSER.map(|k| match k {
                1 => cells.model(),
                // (What covers the ground is never seen from afar.)
                _ if tier == 0 => Model::default(),
                k => cells.coarser(k).model(),
            })
        })
        .collect();
    let name = format!("{}{}{}", rng.pick(&FIRST), rng.pick(&MIDDLE), ending(form));
    let trunk = match form {
        Form::Bush | Form::Fern | Form::Grass | Form::Flower | Form::Blades | Form::Reed => None,
        _ if tier < 2 => None,
        Form::Column => Some(high * 0.08),
        Form::Stilt => Some(high * 0.05),
        Form::Shroom => Some(high * 0.08),
        Form::Spires | Form::Pod => Some(high * 0.08),
        Form::Lantern | Form::Palm | Form::Curl => Some(high * 0.025),
        _ => Some(high * 0.045),
    };
    Species {
        form,
        name,
        shapes,
        reach,
        trunk,
        grove: rng.unit(),
        // (The first few, the world's own look, are nearly everywhere.)
        strays: if k < 3 {
            rng.range(0.6, 1.0)
        } else {
            rng.range(0.12, 0.4)
        },
        common: if k < 3 { 2.0 } else { rng.range(0.25, 1.0) },
        shy: rng.range(0.0, 0.45),
        lit: dress.lit > 0.0,
    }
}

impl Species {
    /// How likely it is in a place, against the others of its size.
    pub fn at_home(&self, climate: &flora::Climate) -> f32 {
        let off = (climate.grove - self.grove).abs() / self.strays;
        let near = (1.0 - off * off).max(0.02);
        if climate.lush < self.shy {
            0.02
        } else {
            self.common * near
        }
    }
}
