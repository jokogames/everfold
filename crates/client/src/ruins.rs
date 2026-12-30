//! The ancient constructions of the worlds beyond the solar system (`mmo_protocol::ruins`): those
//! near the player are built in the background, stone by stone from their seed, then worn by time,
//! as voxel bodies one walks in and climbs. Each world's builders had their own stone, metal and
//! light. Seen from afar, a thread of light stands over each. At its heart, an inscription is read
//! when one comes near: bits of the same long story.

use std::collections::{HashMap, HashSet};
use std::f32::consts::{PI, TAU};

use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use bevy::tasks::{AsyncComputeTaskPool, Task, block_on};
use mmo_protocol::flora;
use mmo_protocol::nav::{Frame, Site};
use mmo_protocol::procgen::Rng;
use mmo_protocol::ruins::{self, REACH, Ruin, Work};
use mmo_protocol::terrain::{Terrain, face_direction, noise};

use crate::flora::species::{Palette, hue};
use crate::hud::{Toast, Toasts};
use crate::lang::{french, t};
use crate::player::{Footing, Player};
use crate::ship::{Helmed, Ship};
use crate::sky::MainCamera;
use crate::space::{Cosmos, Rails, Step, WorldPos, dquat, dvec};
use crate::system::SystemThing;
use crate::ui::{self, BRIGHT, Icon};
use crate::voxel::{AIR, Finish, Grid, Voxel, VoxelBody};
use crate::{InGame, Screen, Session};

pub struct RuinsPlugin;

impl Plugin for RuinsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Ruins>()
            .add_systems(OnEnter(Screen::Playing), spawn_words)
            .add_systems(OnExit(Screen::Playing), forget)
            .add_systems(
                Update,
                (settle, read)
                    .chain()
                    .in_set(Step::Late)
                    .run_if(in_state(Screen::Playing)),
            );
    }
}

/// How near the view a ruin is built, metres, and dropped beyond.
const NEAR: f64 = 700.0;
const FAR: f64 = 900.0;
/// How far its light is seen.
const SEEN: f64 = 2_600.0;
/// Its inscription is read this near its heart, metres.
const READ: f32 = 6.0;
/// A stone's side, metres.
const STONE: f32 = 0.5;

/// The ruins near the player: being built, and built; and the lights over those farther.
#[derive(Resource, Default)]
pub struct Ruins {
    site: Option<Site>,
    root: Option<Entity>,
    building: HashMap<Frame, Task<(Ruin, Grid, Vec3)>>,
    built: HashMap<Frame, Entity>,
    lights: HashMap<Frame, Entity>,
    light: Option<(Handle<Mesh>, Handle<StandardMaterial>)>,
    looked: Option<f64>,
    /// Those met already, told once.
    met: HashSet<Frame>,
    /// The nearest one and how far it is, in the site's frame, metres.
    pub nearest: Option<(Work, Vec3, f32)>,
}

/// A ruin built, and where its heart is, in its frame.
#[derive(Component)]
pub struct RuinBody {
    pub ruin: Ruin,
    pub heart: Vec3,
}

fn forget(mut ruins: ResMut<Ruins>) {
    *ruins = Ruins::default();
}

/// The paints of a world's builders.
struct Paints {
    stone: [Voxel; 3],
    metal: Voxel,
    inlay: Voxel,
    glyph: Voxel,
    moss: Voxel,
}

fn paints(terrain: &Terrain, grid: &mut Grid) -> Paints {
    let mut rng = Rng::new(flora::seed_of(terrain) ^ 0xB01D_E125);
    let tint = terrain.tint;
    // Their stone: the world's own, or one they brought.
    let brought = *rng.pick(&[
        [0.62, 0.58, 0.5],
        [0.06, 0.065, 0.08],
        [0.3, 0.4, 0.36],
        [0.45, 0.24, 0.16],
        [0.5, 0.52, 0.6],
    ]);
    let own = rng.range(0.1, 0.5);
    let base: [f32; 3] = std::array::from_fn(|k| brought[k] * (1.0 - own) + tint[k] * 0.6 * own);
    let stone = [0.62, 0.86, 1.12].map(|k| grid.paint(base.map(|c| c * k), Finish::Matte));
    let metal = *rng.pick(&[
        [0.62, 0.42, 0.16],
        [0.2, 0.42, 0.36],
        [0.4, 0.42, 0.46],
        [0.5, 0.22, 0.12],
    ]);
    let light = hue(rng.range(0.0, 360.0), 0.95, 0.62).map(|c| c * 1.7);
    let moss = terrain
        .life
        .map_or([0.1, 0.12, 0.08], |life| Palette::of(terrain, life).moss);
    Paints {
        stone,
        metal: grid.paint(metal, Finish::Metal),
        inlay: grid.paint(base.map(|c| c * 0.35 + 0.02), Finish::Polished),
        glyph: grid.paint(light, Finish::Glow),
        moss: grid.paint(moss, Finish::Matte),
    }
}

/// What a point of a work is made of, before time went over it.
#[derive(Clone, Copy, PartialEq)]
enum Part {
    Stone,
    Metal,
    Inlay,
    /// A band where they wrote: some of its stones give light.
    Script,
    Light,
    /// Hollowed out: whatever stands there otherwise.
    Hollow,
}

fn boxed(p: Vec3, middle: Vec3, half: Vec3) -> bool {
    ((p - middle).abs() - half).max_element() <= 0.0
}

fn turned(p: Vec3, a: f32) -> Vec3 {
    let (s, c) = a.sin_cos();
    Vec3::new(p.x * c + p.z * s, p.y, p.z * c - p.x * s)
}

/// A stand with what they left on it: the heart of most.
fn altar(p: Vec3) -> Option<Part> {
    let r = p.xz().length();
    if r < 2.4 && p.y < 0.5 {
        return Some(Part::Inlay);
    }
    if r < 1.3 && p.y < 1.5 {
        return Some(if p.y > 0.95 {
            Part::Script
        } else {
            Part::Stone
        });
    }
    // It has never come down.
    ((p - Vec3::Y * 3.1).length() < 0.8).then_some(Part::Light)
}

/// The measures of a work, drawn from its seed.
struct Draw {
    many: i32,
    tall: f32,
    turn: f32,
    eyes: i32,
    gap: f32,
    pitch: f32,
}

impl Draw {
    fn of(seed: u64) -> Self {
        let mut rng = Rng::new(seed ^ 0xD4A0);
        Draw {
            many: 9 + (rng.next_u64() % 9) as i32,
            tall: rng.range(0.8, 1.25),
            turn: rng.range(0.0, TAU),
            eyes: 2 + (rng.next_u64() % 3) as i32,
            gap: rng.range(0.0, TAU),
            pitch: rng.range(0.03, 0.055),
        }
    }
}

fn circle(p: Vec3, d: &Draw) -> Option<Part> {
    if let Some(part) = altar(p) {
        return Some(part);
    }
    let r = p.xz().length();
    let a = p.z.atan2(p.x);
    // Two rings of stones; every second pair of the outer one has its lintel.
    for (radius, many, tall, wide) in [
        (27.0, d.many + 5, 7.5 * d.tall, 1.5),
        (14.0, d.many / 2 + 3, 11.0 * d.tall, 1.1),
    ] {
        let step = TAU / many as f32;
        let k = (a / step).round();
        let q = turned(p, k * step) - Vec3::X * radius;
        let high = tall * (0.86 + 0.28 * ((k * 12.9).sin() * 0.5 + 0.5));
        // (Narrower to its top.)
        let slim = 1.0 - 0.28 * (p.y / high).clamp(0.0, 1.0);
        if q.x.abs() < 0.8 * slim && q.z.abs() < wide * slim && p.y < high {
            let written = q.x < -0.3 && (0.55..0.75).contains(&(p.y / high));
            return Some(if written { Part::Script } else { Part::Stone });
        }
        let between = (a / step).floor() as i32;
        if radius > 20.0
            && between.rem_euclid(2) == 0
            && (r - radius).abs() < 0.9
            && (p.y - tall * 0.93).abs() < 0.8
        {
            return Some(Part::Stone);
        }
    }
    // The hours, laid in the ground.
    if p.y < 0.5 && r < 30.0 {
        let ray = ((a - d.turn) * d.many as f32 / TAU).rem_euclid(1.0) < 0.06 && r > 5.0;
        if (r - 20.5).abs() < 0.6 || ray {
            return Some(Part::Script);
        }
        return (r < 21.0).then_some(Part::Inlay);
    }
    None
}

fn pyramid(p: Vec3, d: &Draw) -> Option<Part> {
    const RISE: f32 = 3.0;
    // The way in, from the side, and the chamber under the shrine.
    if p.z.abs() < 1.6 && p.x > 0.0 && p.y > 0.5 && p.y < 4.2 - p.z.abs() * 0.4 {
        return Some(Part::Hollow);
    }
    let room = p - Vec3::Y * 0.5;
    if room.y > 0.0 && (room / Vec3::new(8.0, 7.0, 8.0)).length() < 1.0 {
        return altar(room).or(Some(Part::Hollow));
    }
    if p.y >= 0.0 && ((room / Vec3::new(8.6, 7.6, 8.6)).length() < 1.0) {
        // Its walls are written over.
        return Some(if (p.y * 0.5).fract() < 0.3 {
            Part::Script
        } else {
            Part::Inlay
        });
    }
    let steps = 6 + d.many / 5;
    let level = (p.y / RISE).floor();
    let top = steps as f32 * RISE;
    let half = |level: f32| 31.0 - level * 3.7;
    let wide = p.x.abs().max(p.z.abs());
    // The stair, up its front.
    if p.x.abs() < 3.6 && p.z > 0.0 && p.y < top {
        let front = half(0.0) + 2.5 - p.y * (31.0 + 2.5 - half(steps as f32 - 1.0) + 1.0) / top;
        if p.z < front {
            return Some(if p.x.abs() > 3.0 {
                Part::Metal
            } else {
                Part::Stone
            });
        }
    }
    if level >= 0.0 && level < steps as f32 && wide < half(level) {
        let edge = wide > half(level) - 0.6;
        let up = (p.y / RISE).fract();
        return Some(match (edge, up) {
            (true, up) if up > 0.8 => Part::Metal,
            (true, up) if (0.35..0.6).contains(&up) => Part::Script,
            _ => Part::Stone,
        });
    }
    // The shrine.
    let q = p - Vec3::Y * top;
    if q.y < 0.0 {
        return None;
    }
    if q.y < 5.5
        && boxed(
            Vec3::new(q.x.abs(), 0.0, q.z.abs()),
            Vec3::new(4.0, 0.0, 4.0),
            Vec3::splat(0.8),
        )
    {
        return Some(Part::Stone);
    }
    if (5.5..7.0).contains(&q.y) && wide < 5.6 - (q.y - 5.5) {
        return Some(if q.y < 6.0 { Part::Metal } else { Part::Stone });
    }
    ((q - Vec3::Y * 2.6).length() < 1.0).then_some(Part::Light)
}

fn gate(p: Vec3, d: &Draw) -> Option<Part> {
    let radius = 15.0 * d.tall;
    let q = p - Vec3::Y * (radius + 1.5);
    let r = q.xy().length();
    let a = q.y.atan2(q.x);
    if (r - radius).abs() < 1.7 && q.z.abs() < 1.5 {
        // A piece of it has gone, and hangs a little farther off.
        let off = (a - d.gap + PI).rem_euclid(TAU) - PI;
        if off.abs() < 0.22 && p.y > 4.0 {
            return None;
        }
        let part = (a * 12.0 / TAU).rem_euclid(1.0);
        if part < 0.05 {
            return Some(Part::Metal);
        }
        if (r - radius).abs() < 0.6 && q.z.abs() > 0.95 {
            return Some(Part::Script);
        }
        return Some(if r < radius - 1.1 {
            Part::Metal
        } else {
            Part::Stone
        });
    }
    let (s, c) = d.gap.sin_cos();
    let adrift = q - Vec3::new(c, s, 0.0) * (radius + 5.0) - Vec3::Z * 1.5;
    if p.y > 2.0 && boxed(turned(adrift, 0.5), Vec3::ZERO, Vec3::new(1.6, 2.2, 1.4)) {
        return Some(Part::Stone);
    }
    // Its base: steps on both sides.
    let step = (p.y / 0.5).floor();
    if (0.0..3.0).contains(&step) && p.x.abs() < 13.0 - step && p.z.abs() < 9.0 - step * 1.5 {
        return Some(if step == 2.0 {
            Part::Inlay
        } else {
            Part::Stone
        });
    }
    // Four standing lamps.
    let post = Vec3::new(p.x.abs() - 17.0, p.y, p.z.abs() - 9.0);
    if post.xz().abs().max_element() < 0.8 && p.y < 5.0 {
        return Some(if p.y > 4.0 { Part::Light } else { Part::Stone });
    }
    None
}

fn arches(p: Vec3, d: &Draw) -> Option<Part> {
    const SPAN: f32 = 14.0;
    let high = 17.0 * d.tall;
    if p.x.abs() > 43.0 || p.z.abs() > 2.6 {
        return altar(p - Vec3::Z * 9.0);
    }
    let x = (p.x + SPAN / 2.0).rem_euclid(SPAN) - SPAN / 2.0;
    // (The piers are between the spans.)
    let open = SPAN / 2.0 - 1.6;
    let spring = high - open - 2.0;
    let under = x.abs() < open && (p.y < spring || Vec2::new(x, p.y - spring).length() < open);
    if p.y > high {
        // The channel, dry but for a thread of light.
        let wall = p.z.abs() > 1.8 && p.y < high + 1.5;
        let bed = p.z.abs() < 0.3 && p.y < high + 0.5;
        return if wall {
            Some(Part::Stone)
        } else {
            bed.then_some(Part::Light)
        };
    }
    if under || p.z.abs() > 2.1 {
        return None;
    }
    let ring = Vec2::new(x, p.y - spring).length();
    Some(if p.y > spring && ring < open + 0.6 {
        Part::Metal
    } else if (p.y - high + 1.0).abs() < 0.5 && p.z.abs() > 1.6 {
        Part::Script
    } else {
        Part::Stone
    })
}

fn dome(p: Vec3, d: &Draw) -> Option<Part> {
    if let Some(part) = altar(p) {
        return Some(part);
    }
    let r = p.xz().length();
    let a = p.z.atan2(p.x) - d.turn;
    if p.y < 0.5 {
        let rays = (a * 8.0 / TAU).rem_euclid(1.0) < 0.05;
        return (r < 24.0).then_some(if rays && r > 4.0 {
            Part::Script
        } else {
            Part::Inlay
        });
    }
    let door = {
        let k = (a * 8.0 / TAU).round() * TAU / 8.0;
        let off = (a - k).sin() * r;
        off.abs() < 1.9 && p.y < 5.0 - off * off * 0.4
    };
    if (19.6..21.4).contains(&r) && p.y < 7.0 {
        return (!door).then_some(if p.y > 6.2 { Part::Metal } else { Part::Stone });
    }
    // Columns within.
    let step = TAU / 12.0;
    let q = turned(p, (p.z.atan2(p.x) / step).round() * step) - Vec3::X * 13.5;
    if q.xz().length() < 0.95 && p.y < 15.5 {
        return Some(if (p.y - 9.0).abs() < 0.6 {
            Part::Script
        } else {
            Part::Stone
        });
    }
    // The dome, open at its top.
    let up = (p - Vec3::Y * 6.5) / Vec3::new(21.0, 16.0 * d.tall, 21.0);
    let far = up.length();
    if p.y >= 6.5 && (0.95..1.03).contains(&far) && r > 4.0 {
        let rib = (a * 16.0 / TAU).rem_euclid(1.0) < 0.14;
        return Some(if rib { Part::Metal } else { Part::Stone });
    }
    None
}

fn colossus(p: Vec3, d: &Draw) -> Option<Part> {
    // It leans, as it sank.
    let lean = Quat::from_rotation_z(0.2 * d.turn.sin()) * Quat::from_rotation_x(-0.14);
    let q = lean.inverse() * (p - Vec3::Y * 8.0 * d.tall);
    let half = Vec3::new(9.5, 14.0, 10.5) * d.tall;
    let e = q / half;
    let far = e.length();
    // (Its face looks along +z.)
    let face = q.z > 0.0;
    let eye = |k: i32| {
        let side = (k as f32 - (d.eyes - 1) as f32 / 2.0) * 1.15 * 7.0 / d.eyes as f32;
        let up = if d.eyes == 3 && k == 1 { 5.0 } else { 2.6 };
        Vec2::new(side, up) * d.tall
    };
    if face && far < 1.15 {
        for k in 0..d.eyes {
            let off = q.xy() - eye(k);
            if (off / Vec2::new(1.7, 1.1)).length() < 1.0 {
                // Deep in their sockets, they still burn.
                return if far > 0.8 {
                    None
                } else {
                    Some(if far > 0.72 { Part::Light } else { Part::Inlay })
                };
            }
        }
        let nose = q.x.abs() < (1.5 - (q.y + 1.0) * 0.18) * d.tall
            && (-3.4..2.0).contains(&(q.y / d.tall));
        if nose && far < 1.13 {
            return Some(Part::Stone);
        }
        let mouth = (q.y / d.tall + 6.0).abs() < 0.45 && q.x.abs() < 3.6 * d.tall;
        if mouth && far > 0.86 {
            return None;
        }
        let brow = (4.2..5.2).contains(&(q.y / d.tall)) && d.eyes != 3;
        if brow && far < 1.08 {
            return Some(Part::Stone);
        }
    }
    if far < 1.0 {
        // A band of script round its brow.
        let band = (7.0..8.6).contains(&(q.y / d.tall));
        return Some(if band && far > 0.9 {
            Part::Script
        } else {
            Part::Stone
        });
    }
    // Its crown.
    let a = q.z.atan2(q.x);
    let point = (a * d.many as f32 / TAU).rem_euclid(1.0) - 0.5;
    let r = q.xz().length();
    let ring = (r - 7.6 * d.tall).abs() < 0.8;
    let up = q.y / d.tall - 8.0;
    if ring && up > 0.0 && up < 2.0 + 6.0 * (1.0 - point.abs() * 2.6).max(0.0) {
        return Some(Part::Metal);
    }
    // The fingers of a hand, out of the ground beside it.
    for k in 0..4 {
        let foot = Vec3::new(
            17.0 + k as f32 * 2.6,
            0.0,
            7.0 + (k as f32 * 1.3).sin() * 1.5,
        );
        let high = [5.0, 7.0, 6.6, 4.6][k as usize];
        let bend = Vec3::new(0.0, 0.0, (p.y / high).powi(2) * 2.6);
        if (p - foot - bend).xz().length() < 1.15 - p.y * 0.05 && p.y < high {
            return Some(if p.y > high - 0.9 {
                Part::Metal
            } else {
                Part::Stone
            });
        }
    }
    altar(p - Vec3::new(0.0, 0.0, 19.0))
}

fn spire(p: Vec3, d: &Draw) -> Option<Part> {
    let high = 36.0 * d.tall;
    if p.y > high + 5.0 {
        return None;
    }
    let share = (p.y / high).clamp(0.0, 1.0);
    let half = 7.6 - 2.2 * share;
    let q = turned(p, p.y * d.pitch * 1.6 + d.turn);
    let wide = q.x.abs().max(q.z.abs());
    let r = p.xz().length();
    if p.y > high {
        let crown = (p - Vec3::Y * (high + 3.6)).length() < 1.2;
        let horn = q.x.abs() > half - 1.6 && q.z.abs() > half - 1.6 && wide < half;
        return if crown {
            Some(Part::Light)
        } else {
            horn.then_some(Part::Metal)
        };
    }
    if wide > half {
        // Buttresses at its foot.
        let spread = 3.2 * (1.0 - p.y / 9.0).max(0.0);
        let at_corner = q.x.abs() > half - 1.4 && q.z.abs() > half - 1.4;
        return (at_corner && wide < half + spread).then_some(Part::Stone);
    }
    if wide > half - 1.1 {
        let face = if q.x.abs() > q.z.abs() { q.z } else { q.x };
        // The door, then slits all the way up.
        if p.y < 4.2 && p.x > 0.0 && p.z.abs() < 1.7 {
            return None;
        }
        let slit = face.abs() < 0.8 && (p.y / 6.0).fract() > 0.55 && p.y > 6.0;
        if slit {
            return None;
        }
        let corner = q.x.abs() > half - 1.1 && q.z.abs() > half - 1.1;
        return Some(if corner {
            Part::Metal
        } else if (p.y / 6.0).fract() < 0.12 && wide > half - 0.6 {
            Part::Script
        } else {
            Part::Stone
        });
    }
    if p.y < 0.5 {
        return Some(Part::Inlay);
    }
    if r < 0.8 {
        return Some(if (p.y * 0.25).fract() < 0.25 {
            Part::Light
        } else {
            Part::Inlay
        });
    }
    // The way up, round the pole: a step of half a stone at a time.
    const TURN: f32 = 6.0;
    let a = (p.z.atan2(p.x) / TAU).rem_euclid(1.0);
    let climbs = (p.y - 0.5 - a * TURN).rem_euclid(TURN);
    let there = p.y > 0.5 && p.y - 0.5 - a * TURN > -0.1;
    (there && climbs < 0.55 && p.y < high - 1.0).then_some(Part::Stone)
}

fn part_of(work: Work, p: Vec3, d: &Draw) -> Option<Part> {
    match work {
        Work::Circle => circle(p, d),
        Work::Pyramid => pyramid(p, d),
        Work::Gate => gate(p, d),
        Work::Arches => arches(p, d),
        Work::Dome => dome(p, d),
        Work::Colossus => colossus(p, d),
        Work::Spire => spire(p, d),
    }
}

/// How high the works go, and where their heart is.
fn heart(work: Work, d: &Draw) -> (f32, Vec3) {
    match work {
        Work::Circle => (15.0, Vec3::ZERO),
        Work::Pyramid => (38.0, Vec3::Y * 0.5),
        // (Before the ring, not in its foot.)
        Work::Gate => (44.0, Vec3::new(0.0, 1.5, 4.0)),
        Work::Arches => (24.0, Vec3::Z * 9.0),
        Work::Dome => (28.0, Vec3::ZERO),
        Work::Colossus => (32.0, Vec3::Z * 19.0),
        Work::Spire => (36.0 * d.tall + 5.5, Vec3::ZERO),
    }
}

/// How much of a work is left, the higher the less: what time took from its top and its sides.
fn worn(work: Work, seed: u64, p: Vec3, high: f32) -> bool {
    let at = |k: f32| [f64::from(p.x / k), f64::from(p.y / k), f64::from(p.z / k)];
    let wide = noise(seed, at(11.0)) as f32;
    let fine = noise(seed ^ 0x77, at(2.6)) as f32;
    let share = (p.y / high).clamp(0.0, 1.0);
    if work == Work::Spire && p.xz().length() < 4.8 && p.y < high * 0.8 {
        return false;
    }
    // (What one climbs keeps most of its stones.)
    let old = match work {
        Work::Spire | Work::Pyramid => 0.3,
        Work::Colossus => 0.22,
        Work::Gate => 0.36,
        Work::Arches | Work::Dome => 0.62,
        Work::Circle => 0.5,
    };
    wide * 0.9 + fine * 0.35 > 1.05 - old * (0.35 + 0.9 * share)
}

/// A ruin, stone by stone, and its heart.
fn build(terrain: &Terrain, ruin: &Ruin) -> (Grid, Vec3) {
    let draw = Draw::of(ruin.seed);
    let (high, heart) = heart(ruin.work, &draw);
    let site = Site::new(*terrain, ruin.frame);
    let mut grid = Grid::new(STONE);
    let paints = paints(terrain, &mut grid);
    let n = (REACH as f32 / STONE) as i32;
    // The ground under it, a metre apart.
    let side = n + 1;
    let ground: Vec<f32> = (0..side * side)
        .map(|k| {
            let at = |v: i32| (v * 2 - n) as f32 * STONE;
            site.height(at(k % side), at(k / side))
        })
        .collect();
    let under = |x: i32, z: i32| ground[((z + n) / 2 * side + (x + n) / 2) as usize];
    let seed = ruin.seed;
    let script = |p: IVec3| {
        // Signs of three stones by two, no two alike, now and then a blank.
        let sign = IVec3::new(p.x.div_euclid(4), p.y.div_euclid(3), p.z.div_euclid(4));
        let whole = crate::voxel::hash(sign, seed as u32);
        !whole.is_multiple_of(5) && crate::voxel::hash(p, whole) % 100 < 46
    };
    let shade = |p: IVec3| {
        // Courses of stones, each block of its own shade.
        let row = p.y.div_euclid(2);
        let block = IVec3::new((p.x + row).div_euclid(3), row, (p.z + row).div_euclid(3));
        paints.stone[(crate::voxel::hash(block, 3) % 3) as usize]
    };
    let top = (high / STONE).ceil() as i32;
    for x in -n..n {
        for z in -n..n {
            let across = Vec2::new(x as f32 + 0.5, z as f32 + 0.5) * STONE;
            if across.length() > REACH as f32 {
                continue;
            }
            let low = under(x, z);
            let first = ((low / STONE).floor() as i32 - 2).max(-24);
            for y in first..top {
                let cell = IVec3::new(x, y, z);
                let p = (cell.as_vec3() + 0.5) * STONE;
                // Its foot goes down to the ground, wherever that is.
                let q = p.with_y(p.y.max(0.25));
                let Some(part) = part_of(ruin.work, q, &draw) else {
                    continue;
                };
                if part == Part::Hollow {
                    continue;
                }
                let near_heart = q.distance(heart + Vec3::Y) < 4.5;
                if !near_heart && p.y > 0.5 && worn(ruin.work, seed, q, high) {
                    continue;
                }
                // (And a paving stone here and there.)
                if p.y <= 0.5 && !near_heart && crate::voxel::hash(cell, 9) % 100 < 7 {
                    continue;
                }
                let voxel = match part {
                    Part::Metal => paints.metal,
                    Part::Inlay => paints.inlay,
                    Part::Light => paints.glyph,
                    Part::Script if script(cell) => paints.glyph,
                    Part::Script => paints.inlay,
                    _ => shade(cell),
                };
                grid.set(cell, voxel);
            }
        }
    }
    rubble(&mut grid, &paints, seed, n, &under);
    overgrow(&mut grid, &paints, seed);
    (grid, heart)
}

/// Stones that fell, lying about.
fn rubble(grid: &mut Grid, paints: &Paints, seed: u64, n: i32, under: &dyn Fn(i32, i32) -> f32) {
    let mut rng = Rng::new(seed ^ 0xFA11);
    for _ in 0..70 {
        let a = rng.range(0.0, TAU);
        let r = REACH as f32 * rng.unit().sqrt() * 0.93 / STONE;
        let (x, z) = ((a.cos() * r) as i32, (a.sin() * r) as i32);
        if x.abs().max(z.abs()) > n - 5 {
            continue;
        }
        let y = (under(x, z) / STONE).round() as i32;
        let size = IVec3::new(
            1 + (rng.next_u64() % 4) as i32,
            1 + (rng.next_u64() % 2) as i32,
            1 + (rng.next_u64() % 3) as i32,
        );
        // Not in a doorway, nor on what stands.
        let at = IVec3::new(x, y, z);
        if (0..6).any(|k| grid.get(at + IVec3::Y * k) != AIR) {
            continue;
        }
        let paint = paints.stone[(rng.next_u64() % 3) as usize];
        for i in 0..size.x {
            for j in -1..size.y {
                for k in 0..size.z {
                    // (A corner of it broken.)
                    if j > 0 && i == 0 && k == 0 {
                        continue;
                    }
                    grid.set(at + IVec3::new(i, j, k), paint);
                }
            }
        }
    }
}

/// What lives there has come over the stones: on their tops, more in some places.
fn overgrow(grid: &mut Grid, paints: &Paints, seed: u64) {
    let tops: Vec<IVec3> = grid
        .voxels()
        .filter(|(p, v)| {
            paints.stone.contains(v) && grid.get(*p + IVec3::Y) == AIR && {
                let at = p.as_dvec3() / 9.0;
                noise(seed ^ 0x9055, at.to_array()) > 0.02
            }
        })
        .map(|(p, _)| p)
        .collect();
    for p in tops {
        grid.set(p, paints.moss);
        // Hanging down its side here and there.
        if crate::voxel::hash(p, 41).is_multiple_of(4) {
            for k in 1..=(crate::voxel::hash(p, 43) % 4) as i32 {
                let below = p - IVec3::Y * k;
                if paints.stone.contains(&grid.get(below)) {
                    grid.set(below, paints.moss);
                }
            }
        }
    }
}

/// The thread of light over a ruin: brightest at its foot, gone at its top.
fn thread() -> Mesh {
    const HIGH: f32 = 420.0;
    let mut soup = crate::flora::Soup::default();
    let half = 0.45;
    let steps = 8;
    for side in 0..4 {
        let turn = Quat::from_rotation_y(side as f32 * PI / 2.0);
        for k in 0..steps {
            let (a, b) = (k as f32 / steps as f32, (k + 1) as f32 / steps as f32);
            for (x, s) in [(-half, a), (half, a), (half, b), (-half, b)] {
                let light = (1.0 - s).powi(2) * 0.5;
                soup.positions
                    .push((turn * Vec3::new(x, s * HIGH, half)).to_array());
                soup.normals.push((turn * Vec3::Z).to_array());
                soup.colors.push([light, light, light, 1.0]);
            }
        }
    }
    soup.mesh()
}

/// The ruins near the player are there, built in the background; those far are dropped.
#[allow(clippy::too_many_arguments)]
fn settle(
    mut commands: Commands,
    session: Res<Session>,
    time: Res<Time>,
    cosmos: Res<Cosmos>,
    mut ruins: ResMut<Ruins>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    flown: Query<&Ship, With<Helmed>>,
    walkers: Query<&Footing, With<Player>>,
    cameras: Query<&GlobalTransform, With<MainCamera>>,
    roots: Query<&GlobalTransform>,
) {
    let ruins = &mut *ruins;
    let frame = crate::caves::ground_frame(&flown, &walkers);
    let world = frame.and_then(|frame| {
        let Frame::Ground { body, .. } = frame else {
            return None;
        };
        let (system, _, terrain) = cosmos.nav.body(body)?;
        (system == cosmos.shown && ruins::has_ruins(&terrain)).then_some((body, frame, terrain))
    });
    // (What a system holds goes when another is shown, and this with it: come there from another
    // system at once, they are to be laid again.)
    let gone = ruins.root.is_some_and(|root| !roots.contains(root));
    if gone || ruins.site.as_ref().map(|s| s.frame) != world.map(|w| w.1) {
        if let Some(root) = ruins.root.take() {
            commands.entity(root).try_despawn();
        }
        ruins.built.clear();
        ruins.building.clear();
        ruins.lights.clear();
        ruins.nearest = None;
        ruins.looked = None;
        ruins.light = None;
        ruins.site = world.map(|(_, frame, terrain)| Site::new(terrain, frame));
    }
    let (Some((body, frame, terrain)), Some(site)) = (world, ruins.site.as_ref()) else {
        return;
    };
    let root = *ruins.root.get_or_insert_with(|| {
        let (at, turn) = cosmos.nav.frame_at(frame, session.universe_time(&time));
        commands
            .spawn((
                InGame,
                SystemThing,
                Rails::Frame(frame),
                WorldPos(dvec(at)),
                Transform::from_rotation(dquat(turn)),
                Visibility::default(),
            ))
            .id()
    });
    let done: Vec<Frame> = (ruins.building.iter())
        .filter_map(|(ruin, task)| task.is_finished().then_some(*ruin))
        .collect();
    for of in done {
        let Some(task) = ruins.building.remove(&of) else {
            continue;
        };
        let (ruin, grid, heart) = block_on(task);
        let Some((at, turn)) = site.seen_from_here(of) else {
            continue;
        };
        let glow = (grid.paints_of(Finish::Glow).first()).map_or(Color::WHITE, |v| {
            let [r, g, b, _] = grid.color(*v);
            Color::linear_rgb(r, g, b)
        });
        let entity = commands
            .spawn((
                RuinBody { ruin, heart },
                VoxelBody::new(grid),
                Transform::from_translation(Vec3::from_array(at))
                    .with_rotation(Quat::from_array(turn).normalize()),
                Visibility::default(),
                ChildOf(root),
            ))
            .with_child((
                crate::lamps::Lamp::lit(140_000.0),
                PointLight {
                    color: glow,
                    intensity: 0.0,
                    range: 26.0,
                    shadow_maps_enabled: false,
                    ..default()
                },
                Transform::from_translation(heart + Vec3::Y * 4.4),
            ))
            .id();
        ruins.built.insert(of, entity);
    }
    // (Where they are does not change: looked at now and then.)
    let now = time.elapsed_secs_f64();
    if ruins.looked.is_some_and(|at| now - at < 0.7) {
        return;
    }
    let (Ok(camera), Ok(place)) = (cameras.single(), roots.get(root)) else {
        return;
    };
    let here = place
        .affine()
        .inverse()
        .transform_point3(camera.translation());
    if !here.is_finite() || here.length() > 20_000.0 {
        return;
    }
    let Frame::Ground { face, cell, .. } = site.frame_under(here.x, here.z) else {
        return;
    };
    ruins.looked = Some(now);
    let n = Terrain::columns(terrain.deepest());
    let across = |k: u32| (f64::from(k) + 0.5) / f64::from(n) * 2.0 - 1.0;
    let dir = face_direction(face, across(cell[0]), across(cell[1]));
    let away = |ruin: &Ruin| {
        let off = [0, 1, 2].map(|k| ruin.dir[k] - dir[k]);
        mmo_protocol::orbit::length(off) * terrain.radius
    };
    let seen = ruins::ruins_near(&terrain, body, dir, SEEN);
    let (mesh, matter) = ruins.light.get_or_insert_with(|| {
        let mut grid = Grid::new(STONE);
        let glyph = paints(&terrain, &mut grid).glyph;
        let [r, g, b, _] = grid.color(glyph);
        (
            meshes.add(thread()),
            materials.add(StandardMaterial {
                base_color: Color::linear_rgb(r * 0.5, g * 0.5, b * 0.5),
                unlit: true,
                alpha_mode: AlphaMode::Add,
                ..default()
            }),
        )
    });
    ruins.lights.retain(|of, entity| {
        let keep = seen.iter().any(|r| r.frame == *of);
        if !keep {
            commands.entity(*entity).try_despawn();
        }
        keep
    });
    ruins.built.retain(|of, entity| {
        let keep = seen.iter().any(|r| r.frame == *of && away(r) < FAR);
        if !keep {
            commands.entity(*entity).try_despawn();
        }
        keep
    });
    ruins
        .building
        .retain(|of, _| seen.iter().any(|r| r.frame == *of && away(r) < FAR));
    ruins.nearest = None;
    for ruin in seen {
        let Some((at, turn)) = site.seen_from_here(ruin.frame) else {
            continue;
        };
        let at = Vec3::from_array(at);
        let far = at.distance(here);
        if ruins.nearest.is_none_or(|(.., d)| far < d) {
            ruins.nearest = Some((ruin.work, at, far));
        }
        ruins.lights.entry(ruin.frame).or_insert_with(|| {
            // (Over the highest of its stones.)
            let high = heart(ruin.work, &Draw::of(ruin.seed)).0;
            commands
                .spawn((
                    Mesh3d(mesh.clone()),
                    MeshMaterial3d(matter.clone()),
                    Transform::from_translation(at + Vec3::Y * high)
                        .with_rotation(Quat::from_array(turn).normalize()),
                    NotShadowCaster,
                    ChildOf(root),
                ))
                .id()
        });
        if away(&ruin) < NEAR
            && !ruins.built.contains_key(&ruin.frame)
            && !ruins.building.contains_key(&ruin.frame)
        {
            ruins.building.insert(
                ruin.frame,
                AsyncComputeTaskPool::get().spawn(async move {
                    let (grid, heart) = build(&terrain, &ruin);
                    (ruin, grid, heart)
                }),
            );
        }
    }
}

/// What is written there: bits of one story, in no order.
const STORY: [(&str, &str); 14] = [
    (
        "We counted the hours of this sun until there was no one left to count.",
        "Nous avons compté les heures de ce soleil jusqu'à ce que plus personne ne compte.",
    ),
    (
        "The seeds came first. We only followed them.",
        "Les graines sont venues les premières. Nous n'avons fait que les suivre.",
    ),
    (
        "Do not light it again. It answers.",
        "Ne la rallumez pas. Elle répond.",
    ),
    (
        "Here the water sang. We built it a road.",
        "Ici l'eau chantait. Nous lui avons bâti une route.",
    ),
    (
        "One of us stayed, so that the stone would have a face.",
        "L'un de nous est resté, pour que la pierre ait un visage.",
    ),
    (
        "The sky will tear. We have seen the edge, and it is slow.",
        "Le ciel se déchirera. Nous en avons vu le bord, et il est lent.",
    ),
    (
        "To whoever comes: the roof was blue.",
        "À qui viendra : le toit était bleu.",
    ),
    (
        "Nine gates, and none of them led home.",
        "Neuf portes, et aucune ne menait chez nous.",
    ),
    (
        "We taught the forest our names. Listen to it at night.",
        "Nous avons appris nos noms à la forêt. Écoutez-la la nuit.",
    ),
    (
        "This tower turns with the world. Only the world has stopped.",
        "Cette tour tourne avec le monde. C'est le monde qui s'est arrêté.",
    ),
    (
        "We did not fall. We finished.",
        "Nous ne sommes pas tombés. Nous avons terminé.",
    ),
    (
        "Leave a stone when you go. There is room.",
        "Laissez une pierre en partant. Il y a de la place.",
    ),
    (
        "What floats here is not held. It is waiting.",
        "Ce qui flotte ici n'est pas tenu. Il attend.",
    ),
    (
        "Between two stars there is a third, and it looked back.",
        "Entre deux étoiles il y en a une troisième, et elle nous a regardés.",
    ),
];

#[derive(Component)]
struct Words;
#[derive(Component)]
struct Saying;

fn spawn_words(mut commands: Commands) {
    commands.spawn((
        InGame,
        Words,
        Visibility::Hidden,
        Pickable::IGNORE,
        Node {
            position_type: PositionType::Absolute,
            width: Val::Percent(100.0),
            top: Val::Percent(68.0),
            justify_content: JustifyContent::Center,
            ..default()
        },
        children![(
            Node {
                max_width: Val::Px(520.0),
                ..ui::panel(UiRect::axes(Val::Px(18.0), Val::Px(10.0)))
            },
            ui::paper(BRIGHT),
            children![(Saying, ui::label("", 15.0, 500, BRIGHT))],
        )],
    ));
}

/// Its name as one comes to it, its inscription at its heart.
fn read(
    mut ruins: ResMut<Ruins>,
    toasts: Option<ResMut<Toasts>>,
    players: Query<&GlobalTransform, With<Player>>,
    flown: Query<(), With<Helmed>>,
    bodies: Query<(&RuinBody, &GlobalTransform)>,
    mut words: Query<&mut Visibility, With<Words>>,
    mut sayings: Query<&mut Text, With<Saying>>,
) {
    let mut said = None;
    if let (Ok(player), true) = (players.single(), flown.is_empty()) {
        for (body, at) in &bodies {
            let off = at.affine().inverse().transform_point3(player.translation());
            if !off.is_finite() || off.xz().length() > REACH as f32 + 25.0 || off.y.abs() > 80.0 {
                continue;
            }
            if ruins.met.insert(body.ruin.frame)
                && let Some(mut toasts) = toasts
            {
                toasts.say(Toast {
                    icon: Icon::Compass,
                    kicker: t("ANCIENT WORK", "OUVRAGE ANCIEN"),
                    title: body.ruin.work.name(french()).into(),
                    color: BRIGHT,
                });
            }
            if off.distance(body.heart) < READ {
                let k = (body.ruin.seed >> 7) as usize % STORY.len();
                said = Some(t(STORY[k].0, STORY[k].1));
            }
            break;
        }
    }
    for mut seen in &mut words {
        seen.set_if_neq(ui::shown(said.is_some()));
    }
    if let Some(said) = said {
        for mut text in &mut sayings {
            ui::set_text(&mut text, format!("« {said} »"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mmo_protocol::nav::Nav;
    use mmo_protocol::ruins::WORKS;

    /// Each work stands, has its light, room to stand at its heart, and is not too heavy.
    #[test]
    fn every_work_stands_and_can_be_come_to() {
        let nav = Nav::new();
        let id = (nav.beacons.iter())
            .position(|b| b.en == "Teegarden's Star b")
            .unwrap() as u32;
        let (_, _, terrain) = nav.body(id).unwrap();
        let ruin = (0..400)
            .find_map(|k| {
                let a = f64::from(k) * 2.399_963;
                let y = (f64::from(k) / 400.0 - 0.5) * 1.2;
                let r = (1.0 - y * y).sqrt();
                let dir = [r * a.cos(), y, r * a.sin()];
                ruins::ruins_near(&terrain, id, dir, 2_000.0).pop()
            })
            .expect("a ruin");
        for work in WORKS {
            let (grid, heart) = build(&terrain, &Ruin { work, ..ruin });
            let count = grid.voxels().count();
            println!("{work:?}: {count} stones");
            assert!((2_500..400_000).contains(&count), "{work:?}: {count}");
            let glow = grid.paints_of(Finish::Glow)[0];
            assert!(grid.voxels().any(|(_, v)| v == glow), "{work:?}");
            // Someone beside the stand has room about them.
            let free = (0..12).any(|k| {
                let a = k as f32 * TAU / 12.0;
                let feet = heart + Vec3::new(a.cos() * 3.1, 0.55, a.sin() * 3.1);
                !grid.solid_in(
                    feet + Vec3::new(-0.35, 0.1, -0.35),
                    feet + Vec3::new(0.35, 1.8, 0.35),
                )
            });
            assert!(free, "{work:?}");
        }
    }

    /// The way up the tower goes all the way: each step no higher than one can climb.
    #[test]
    fn the_turning_tower_is_climbed() {
        let draw = Draw::of(5);
        let mut feet = 0.5;
        let mut a: f32 = 0.0;
        for _ in 0..4_000 {
            a += 0.02;
            let (x, z) = (a.cos() * 3.0, a.sin() * 3.0);
            // The highest floor within a step.
            let next = (0..24)
                .map(|k| feet + 0.6 - k as f32 * 0.05)
                .find(|y| part_of(Work::Spire, Vec3::new(x, *y, z), &draw).is_some());
            if let Some(y) = next {
                feet = y;
            }
        }
        assert!(feet > 24.0, "{feet}");
    }
}
