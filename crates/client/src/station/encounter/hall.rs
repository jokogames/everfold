//! The arrivals hall, a piece at a time: a nave the shape of a leaf, of ivory ceramic ribs and warm
//! wood, open at its front on the night; stone inlaid with brass round a pool, where an old tree
//! grows and the worlds of the solar system turn round it; gardens along the walls, and the
//! pennant of each world.
//!
//! Its outline, its floors and what stops a body are the protocol's ([`encounter`]): what is drawn
//! here follows them. Places are metres from the hall's middle.

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use bevy::prelude::*;
use mmo_protocol::encounter::{
    self, BACK, BED, BENCH, BENCH_HALF, BENCH_TOP, BENCHES, DAIS, FRONT, GARDEN, GARDEN_TOP,
    GARDEN_WIDTH, ISLAND, ISLAND_TOP, LAMP_HEIGHT, LAMPS, PARAPET, PARAPET_TOP, POOL, RIM, RIM_TOP,
    RISE, STAIRS, STEPS, TREAD, WATER, half_width, height,
};
use mmo_protocol::procgen::Rng;

use super::clay::{Clay, Tone, bow};
use crate::voxel::Finish;

/// What a piece is made of: a mesh for each finish.
pub type Made = Vec<(Finish, Clay)>;

/// The pieces, in the order they are made: each short enough to be made within a frame.
pub const PIECES: [(&str, fn() -> Made); 12] = [
    ("floor", floor),
    ("stairs", stairs),
    ("vault", vault),
    ("ribs", ribs),
    ("window", window),
    ("pool", pool),
    ("tree", tree),
    ("gardens", gardens),
    ("plants", plants),
    ("lamps", lamps),
    ("landing", landing),
    ("outside", outside),
];

const fn tone(r: f32, g: f32, b: f32) -> Tone {
    [r, g, b, 1.0]
}

const IVORY: Tone = tone(0.74, 0.68, 0.58);
const SAND: Tone = tone(0.5, 0.43, 0.33);
const SLATE: Tone = tone(0.075, 0.12, 0.13);
const WOOD: Tone = tone(0.27, 0.125, 0.05);
const DARK_WOOD: Tone = tone(0.13, 0.06, 0.03);
const BRASS: Tone = tone(0.78, 0.5, 0.19);
const SOIL: Tone = tone(0.05, 0.03, 0.02);
const BARK: Tone = tone(0.16, 0.1, 0.065);
const WARM: Tone = tone(0.75, 0.47, 0.2);
const LANTERN: Tone = tone(0.95, 0.66, 0.34);
const GLASS: Tone = [0.45, 0.65, 0.8, 0.035];

/// The worlds that send people here, from the Sun: their colour, how large their ball is, how far
/// it turns round the tree, how many times a minute.
pub const WORLDS: [(Tone, f32, f32, f32); 8] = [
    (tone(0.45, 0.38, 0.32), 0.16, 6.2, 1.6),
    (tone(0.85, 0.62, 0.3), 0.26, 7.2, 1.1),
    (tone(0.08, 0.27, 0.62), 0.28, 8.2, 0.85),
    (tone(0.62, 0.2, 0.08), 0.2, 9.2, 0.62),
    (tone(0.68, 0.47, 0.3), 0.7, 10.6, 0.4),
    (tone(0.8, 0.65, 0.4), 0.58, 12.2, 0.3),
    (tone(0.35, 0.68, 0.7), 0.4, 13.5, 0.22),
    (tone(0.1, 0.2, 0.65), 0.38, 14.6, 0.17),
];
/// How high they turn, over the pool.
pub const ORRERY: f32 = 13.0;

fn mixed(a: Tone, b: Tone, k: f32) -> Tone {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * k)
}

fn lit(a: Tone, k: f32) -> Tone {
    [a[0] * k, a[1] * k, a[2] * k, a[3]]
}

fn pool_at(r: f32, a: f32, y: f32) -> Vec3 {
    Vec3::new(POOL[0] + a.cos() * r, y, POOL[1] + a.sin() * r)
}

/// How much of the hall's light comes to a point that looks one way: less in the corners, by what
/// stands close before it.
pub fn light(p: Vec3, n: Vec3) -> f32 {
    let room = |q: Vec3| {
        // (By the walls too, where nobody can stand.)
        let z = q.z.clamp(FRONT + 1.3, BACK - 0.7);
        let most = half_width(z) - 0.7;
        let floor = encounter::ground(q.x.clamp(-most, most), z).unwrap_or(0.0);
        let wall = half_width(q.z) - q.x.abs();
        (q.y - floor).min(wall).max(0.0)
    };
    let mut hidden = 0.0;
    for (far, weight) in [(0.15, 0.3), (0.45, 0.3), (1.1, 0.25), (2.4, 0.15)] {
        hidden += weight * ((far - room(p + n * far)) / far).clamp(0.0, 1.0);
    }
    1.0 - 0.62 * hidden
}

/// Those that have something in them, darkened in their corners when they are to be.
fn made(parts: impl IntoIterator<Item = (Finish, Clay)>) -> Made {
    parts
        .into_iter()
        .filter(|(_, clay)| !clay.is_empty())
        .map(|(finish, mut clay)| {
            if !matches!(finish, Finish::Glow | Finish::Glass) {
                clay.shade(light);
            }
            (finish, clay)
        })
        .collect()
}

/// How far the floor goes from the pool that way.
fn to_the_wall(a: f32) -> f32 {
    let (s, c) = a.sin_cos();
    let inside = |r: f32| {
        let (x, z) = (POOL[0] + c * r, POOL[1] + s * r);
        (FRONT..BACK).contains(&z) && x.abs() <= half_width(z)
    };
    // (The outline has no hollow: one is inside, then out.)
    let (mut near, mut far) = (RIM, 60.0);
    for _ in 0..12 {
        let r = (near + far) / 2.0;
        if inside(r) {
            near = r;
        } else {
            far = r;
        }
    }
    // (Under the walls' foot: no slit.)
    far + 0.1
}

/// A flat ring of stones round the pool, cut where the walls are.
fn stones(
    clay: &mut Clay,
    (from, to): (f32, f32),
    sectors: usize,
    y: f32,
    tone: impl Fn(usize) -> Tone,
) {
    const EACH: usize = 3;
    for k in 0..sectors {
        let ends: Vec<f32> = (0..=EACH)
            .map(|i| (k as f32 + i as f32 / EACH as f32) / sectors as f32 * TAU)
            .collect();
        let walls: Vec<f32> = ends.iter().map(|a| to_the_wall(*a)).collect();
        if walls.iter().all(|w| *w <= from) {
            continue;
        }
        let stone = tone(k);
        clay.sheet(
            (EACH, 1),
            |u, v| {
                let i = (u * EACH as f32).round() as usize;
                let r = if v < 0.5 { from } else { to };
                pool_at(r.min(walls[i]), ends[i], y)
            },
            |_, _, _| Vec3::Y,
            |_, _| stone,
        );
    }
}

fn floor() -> Made {
    let (mut stone, mut brass, mut under) = (Clay::default(), Clay::default(), Clay::default());
    // Rings of stone between threads of brass, wider and wider.
    let mut from = RIM;
    let mut ring = 0;
    while from < 58.0 {
        let to = from + 1.5 + ring as f32 * 0.09;
        let sectors = 24 + ring * 3;
        let base = match ring % 5 {
            1 => SLATE,
            3 => mixed(SAND, IVORY, 0.35),
            _ => SAND,
        };
        // Rays of dark stone run out from the pool to the walls.
        stones(&mut stone, (from, to), sectors, 0.0, |k| {
            let ray = (k * 12) % sectors < 12 && ring % 5 != 1;
            let base = if ray { mixed(base, SLATE, 0.45) } else { base };
            lit(base, 0.86 + 0.28 * rng_at(ring, k))
        });
        if ring % 5 < 2 {
            stones(&mut brass, (to, to + 0.09), 48, 0.0, |_| BRASS);
            from = to + 0.09;
        } else {
            from = to;
        }
        ring += 1;
    }
    // The dais before the window, two long steps, their edges a line of light.
    let mut glow = Clay::default();
    for (i, edge) in DAIS.iter().enumerate() {
        let y = (i + 1) as f32 * RISE;
        let tread = if i == 0 { DAIS[1] } else { FRONT };
        stone.sheet(
            (24, 8),
            |u, v| {
                let z = edge + (tread - edge) * v;
                Vec3::new((u * 2.0 - 1.0) * (half_width(z) + 0.1), y, z)
            },
            |_, _, _| Vec3::Y,
            |_, _| if i == 0 { IVORY } else { WOOD },
        );
        riser(
            &mut stone,
            &mut glow,
            24,
            y,
            |u| Vec3::new((u * 2.0 - 1.0) * half_width(*edge), 0.0, *edge),
            Vec3::Z,
        );
    }
    // The hull under it all: it keeps the Sun, always below, from lighting the hall through its
    // floor.
    under.sheet(
        (12, 12),
        |u, v| Vec3::new((u * 2.0 - 1.0) * 42.0, -2.5, 46.0 - v * 104.0),
        |_, _, _| Vec3::NEG_Y,
        |_, _| lit(IVORY, 0.5),
    );
    made([
        (Finish::Polished, stone),
        (Finish::Metal, brass),
        (Finish::Matte, under),
        (Finish::Glow, glow),
    ])
}

/// Chance, always the same for a stone.
fn rng_at(ring: usize, k: usize) -> f32 {
    Rng::new((ring * 4_099 + k * 17) as u64).unit()
}

/// The front of a step whose top is at `y`, and the thread of light under its edge.
fn riser(
    stone: &mut Clay,
    glow: &mut Clay,
    faces: usize,
    y: f32,
    foot: impl Fn(f32) -> Vec3,
    toward: Vec3,
) {
    stone.sheet(
        (faces, 1),
        |u, v| foot(u).with_y(y - RISE + RISE * v),
        |_, _, _| toward,
        |_, _| mixed(IVORY, SAND, 0.5),
    );
    glow.sheet(
        (faces, 1),
        |u, v| foot(u).with_y(y - 0.035 + 0.02 * v) + toward * 0.004,
        |_, _, _| toward,
        |_, _| lit(WARM, 0.8),
    );
}

fn stairs() -> Made {
    let (mut stone, mut glow, mut wood) = (Clay::default(), Clay::default(), Clay::default());
    // From one parapet to the other, round the pool.
    let start = |r: f32| ((PARAPET.0 + 0.4 - POOL[1]) / r).min(1.0).asin();
    let at = |r: f32, u: f32, y: f32| {
        let a = start(r) + (PI - 2.0 * start(r)) * u;
        pool_at(r.min(to_the_wall(a)), a, y)
    };
    const FACES: usize = 48;
    for k in 0..STEPS {
        let y = (k + 1) as f32 * RISE;
        let r = STAIRS + k as f32 * TREAD;
        let last = k + 1 == STEPS;
        let to = if last { 46.0 } else { r + TREAD };
        let clay = if last { &mut wood } else { &mut stone };
        let across = if last { 12 } else { 1 };
        clay.sheet(
            (FACES, across),
            |u, v| at(r + (to - r) * v, u, y),
            |_, _, _| Vec3::Y,
            |u, v| {
                if last {
                    lit(
                        WOOD,
                        0.8 + 0.4 * rng_at((v * 12.0) as usize, (u * 48.0) as usize),
                    )
                } else {
                    IVORY
                }
            },
        );
        // (Each looks at the pool.)
        stone.sheet(
            (FACES, 1),
            |u, v| at(r, u, y - RISE + RISE * v),
            |_, _, p| Vec3::new(POOL[0] - p.x, 0.0, POOL[1] - p.z),
            |_, _| mixed(IVORY, SAND, 0.5),
        );
        glow.sheet(
            (FACES, 1),
            |u, v| at(r - 0.004, u, y - 0.035 + 0.02 * v),
            |_, _, p| Vec3::new(POOL[0] - p.x, 0.0, POOL[1] - p.z),
            |_, _| lit(WARM, 0.8),
        );
    }
    // The parapets, a wave of ivory each, coming down from the wall.
    let middle = (PARAPET.0 + PARAPET.1) / 2.0;
    let half = (PARAPET.1 - PARAPET.0) / 2.0;
    let inner = (STAIRS * STAIRS - (middle - POOL[1]).powi(2))
        .max(0.0)
        .sqrt();
    for side in [1.0, -1.0] {
        let way: Vec<Vec3> = (0..=10)
            .map(|k| {
                let x = inner - 0.35 + (half_width(middle) + 0.5 - inner) * k as f32 / 10.0;
                Vec3::new(side * x, PARAPET_TOP / 2.0, middle)
            })
            .collect();
        stone.beam(
            &way,
            |_| Vec3::Y,
            |_| Vec2::new(half, PARAPET_TOP / 2.0),
            |_| IVORY,
        );
        // Its end, round.
        let end = Vec3::new(side * (inner - 0.35), 0.0, middle);
        let outline = [
            Vec2::new(half, 0.0),
            Vec2::new(half, PARAPET_TOP * 0.85),
            Vec2::new(half * 0.7, PARAPET_TOP),
            Vec2::new(0.0, PARAPET_TOP),
        ];
        stone.turned(end, &outline, 20, false, IVORY);
    }
    made([
        (Finish::Polished, stone),
        (Finish::Matte, wood),
        (Finish::Glow, glow),
    ])
}

/// How many ribs hold the vault.
const RIBS: usize = 15;

fn rib_z(k: f32) -> f32 {
    BACK + (FRONT - BACK) * k / (RIBS - 1) as f32
}

/// The vault's turn from which it is of glass, over a z: none at the back, more and more toward the
/// window.
fn glazed(z: f32) -> f32 {
    let k = ((encounter::along(z) - 0.22) / 0.5).clamp(0.0, 1.0);
    FRAC_PI_2 - 1.02 * k * k * (3.0 - 2.0 * k)
}

fn inward(p: Vec3) -> Vec3 {
    Vec3::new(-p.x, height(p.z) * 0.35 - p.y, 0.0)
}

fn vault() -> Made {
    let (mut wall, mut wood, mut glass) = (Clay::default(), Clay::default(), Clay::default());
    // (A little outside the ribs' line: they stand out of it.)
    let at = |z: f32, turn: f32| Vec3::from(encounter::vault(z, turn));
    const LONG: usize = 70;
    // Ivory to a man's height and more, then wood up to the glass, or to the top.
    const WAINSCOT: f32 = 0.34;
    for side in [0.0, PI] {
        let turn = |k: f32| if side == 0.0 { k } else { PI - k };
        let z = |u: f32| BACK + (FRONT - BACK) * u;
        wall.sheet(
            (LONG, 10),
            |u, v| at(z(u), turn(WAINSCOT * v * v)),
            |_, _, p| inward(p),
            |_, v| mixed(IVORY, SAND, 0.25 * (1.0 - v)),
        );
        // Slats of wood, a shadow between each and the next.
        const SLATS: usize = 11;
        for k in 0..SLATS {
            let (a, b) = (k as f32 / SLATS as f32, (k as f32 + 0.86) / SLATS as f32);
            wood.sheet(
                (LONG, 2),
                |u, v| {
                    let z = z(u);
                    let top = glazed(z).max(WAINSCOT);
                    at(z, turn(WAINSCOT + (top - WAINSCOT) * (a + (b - a) * v)))
                },
                |_, _, p| inward(p),
                |u, _| lit(WOOD, 0.75 + 0.5 * rng_at(k, (u * 23.0) as usize)),
            );
        }
        // What is behind the slats.
        wood.sheet(
            (LONG, 12),
            |u, v| {
                let z = z(u);
                let top = glazed(z).max(WAINSCOT);
                let p = at(z, turn(WAINSCOT + (top - WAINSCOT) * v));
                Vec3::new(p.x * 1.006, p.y * 1.006, p.z)
            },
            |_, _, p| inward(p),
            |_, _| lit(DARK_WOOD, 0.5),
        );
        // The night above.
        glass.sheet(
            (LONG, 10),
            |u, v| {
                let z = z(u);
                let from = glazed(z);
                at(z, turn(from + (FRAC_PI_2 - from) * v))
            },
            |_, _, p| inward(p),
            |_, _| GLASS,
        );
    }
    made([
        (Finish::Polished, wall),
        (Finish::Matte, wood),
        (Finish::Glass, glass),
    ])
}

fn ribs() -> Made {
    let (mut ivory, mut glow, mut brass) = (Clay::default(), Clay::default(), Clay::default());
    const FACES: usize = 40;
    let arch = |z: f32, inset: f32| -> Vec<Vec3> {
        (0..=FACES)
            .map(|k| {
                let p = Vec3::from(encounter::vault(z, k as f32 / FACES as f32 * PI));
                p + inward(p).normalize() * inset
            })
            .collect()
    };
    for k in 0..RIBS {
        let z = rib_z(k as f32);
        // (The first and the last stand just within the ends.)
        let z = z.clamp(FRONT + 0.3, BACK - 0.3);
        // Wide at the foot, slender at the top.
        let slim = |v: f32| (v * PI).sin().max(0.0).sqrt();
        ivory.beam(
            &arch(z, 0.12),
            |v| inward(Vec3::from(encounter::vault(z, v * PI))),
            |v| Vec2::new(0.42 - 0.24 * slim(v), 0.4 - 0.2 * slim(v)),
            |v| mixed(IVORY, SAND, 0.2 * (1.0 - slim(v))),
        );
        // A thread of light along its inner edge.
        let thread = arch(z, 0.53);
        let thread: Vec<Vec3> = (thread.iter().enumerate())
            .map(|(i, p)| {
                let v = i as f32 / FACES as f32;
                *p - inward(*p).normalize() * 0.2 * slim(v)
            })
            .collect();
        glow.tube(&thread, 4, |_| 0.018, |_| lit(WARM, 0.9));
    }
    // The keel along the top, and two lines between it and the walls.
    for (turn, half) in [(FRAC_PI_2, 0.2), (1.02, 0.09), (PI - 1.02, 0.09)] {
        let way: Vec<Vec3> = (0..=60)
            .map(|k| {
                let z = BACK + (FRONT - BACK) * k as f32 / 60.0;
                Vec3::from(encounter::vault(z, turn))
            })
            .collect();
        brass.beam(
            &way,
            |_| Vec3::new(0.0, -1.0, 0.0),
            |_| Vec2::new(half, half * 1.3),
            |_| BRASS,
        );
    }
    made([
        (Finish::Polished, ivory),
        (Finish::Metal, brass),
        (Finish::Glow, glow),
    ])
}

fn window() -> Made {
    let (mut ivory, mut brass, mut glass) = (Clay::default(), Clay::default(), Clay::default());
    let edge = |turn: f32| Vec3::from(encounter::vault(FRONT, turn));
    glass.sheet(
        (32, 6),
        |u, v| Vec3::new(0.0, 0.3, FRONT).lerp(edge(u * PI), v),
        |_, _, _| Vec3::Z,
        |_, _| GLASS,
    );
    // The veins of a leaf: one up the middle, others leaving it and bending toward the edge.
    let top = height(FRONT);
    let stalk = |k: f32| Vec3::new(0.0, 0.3 + (top - 0.3) * k, FRONT);
    let vein: Vec<Vec3> = (0..=24).map(|k| stalk(k as f32 / 24.0)).collect();
    ivory.tube(&vein, 10, |v| 0.34 * (1.0 - v) + 0.09, |_| IVORY);
    for k in 0..7 {
        let share = k as f32 / 7.0;
        let from = stalk(0.02 + share * 0.72);
        for side in [1.0, -1.0] {
            let turn = 0.12 + share * 1.25;
            let to = edge(if side > 0.0 { turn } else { PI - turn });
            let by = from.lerp(to, 0.55) - Vec3::Y * (1.6 - share);
            let way = bow(from, by, to, 18);
            ivory.tube(&way, 8, |v| 0.13 - 0.06 * v, |_| IVORY);
            // Finer ones off it.
            for j in 1..4 {
                let a = way[j * 4];
                let b = a + Vec3::new(side * 1.3, 2.4 + share, 0.0);
                brass.tube(
                    &bow(a, a.lerp(b, 0.5) + Vec3::X * side * 0.35, b, 8),
                    5,
                    |v| 0.045 * (1.0 - 0.7 * v),
                    |_| BRASS,
                );
            }
        }
    }
    // The rail along it.
    let z = FRONT + 1.2;
    let wide = half_width(z) - 0.7;
    let hand: Vec<Vec3> = (0..=24)
        .map(|k| Vec3::new((k as f32 / 12.0 - 1.0) * wide, 2.0 * RISE + 1.05, z))
        .collect();
    brass.tube(&hand, 8, |_| 0.045, |_| BRASS);
    for foot in hand.iter().step_by(2) {
        brass.tube(
            &bow(
                foot.with_y(2.0 * RISE),
                foot.with_y(0.8) + Vec3::NEG_Z * 0.18,
                *foot,
                6,
            ),
            6,
            |_| 0.022,
            |_| BRASS,
        );
    }
    made([
        (Finish::Polished, ivory),
        (Finish::Metal, brass),
        (Finish::Glass, glass),
    ])
}

fn pool() -> Made {
    let (mut stone, mut soil, mut wood) = (Clay::default(), Clay::default(), Clay::default());
    let (mut glow, mut water) = (Clay::default(), Clay::default());
    let foot = Vec3::new(POOL[0], 0.0, POOL[1]);
    let v = Vec2::new;
    stone.turned(
        foot,
        &[
            v(RIM, 0.0),
            v(RIM + 0.06, RIM_TOP - 0.07),
            v(RIM, RIM_TOP),
            v(WATER + 0.05, RIM_TOP),
            v(WATER, RIM_TOP - 0.05),
            v(WATER, BED),
        ],
        96,
        false,
        IVORY,
    );
    // The bed, a mosaic of blues darkening toward the middle.
    for ring in 0..6 {
        let from = ISLAND - 0.1 + ring as f32 * 1.0;
        for k in 0..36 {
            let a = |u: f32| (k as f32 + u) / 36.0 * TAU;
            let deep = mixed(
                tone(0.02, 0.09, 0.12),
                tone(0.05, 0.28, 0.3),
                ring as f32 / 5.0,
            );
            let deep = lit(deep, 0.7 + 0.6 * rng_at(ring + 100, k));
            stone.sheet(
                (2, 1),
                |u, v| pool_at(from + v, a(u), BED),
                |_, _, _| Vec3::Y,
                |_, _| deep,
            );
        }
    }
    // The light under the rim's lip.
    glow.turned(
        foot,
        &[v(WATER - 0.01, 0.1), v(WATER - 0.02, 0.06)],
        96,
        false,
        lit(tone(0.3, 0.85, 0.8), 0.6),
    );
    water.sheet(
        (96, 6),
        |u, v| pool_at(ISLAND - 0.1 + (WATER - ISLAND + 0.1) * v, u * TAU, 0.02),
        |_, _, _| Vec3::Y,
        |_, v| [0.03, 0.2, 0.24, 0.42 - 0.15 * v],
    );
    // The island: stone round soil.
    stone.turned(
        foot,
        &[
            v(ISLAND, BED),
            v(ISLAND, ISLAND_TOP - 0.05),
            v(ISLAND - 0.06, ISLAND_TOP),
            v(ISLAND - 0.4, ISLAND_TOP),
        ],
        64,
        false,
        IVORY,
    );
    soil.turned(
        foot,
        &[
            v(ISLAND - 0.38, ISLAND_TOP - 0.02),
            v(0.0, ISLAND_TOP + 0.12),
        ],
        48,
        false,
        SOIL,
    );
    // The benches round it: a seat of wood on a wave of stone.
    for i in 0..BENCHES {
        let middle = (BENCH.0 + BENCH.1) / 2.0;
        let arc = |shrink: f32, y: f32| -> Vec<Vec3> {
            (0..=16)
                .map(|k| {
                    let a = encounter::bench(i) + (k as f32 / 8.0 - 1.0) * BENCH_HALF * shrink;
                    pool_at(middle, a, y)
                })
                .collect()
        };
        wood.beam(
            &arc(1.0, BENCH_TOP - 0.045),
            |_| Vec3::Y,
            |_| Vec2::new((BENCH.1 - BENCH.0) / 2.0, 0.045),
            |v| lit(WOOD, 1.0 + 0.2 * (v * 40.0).sin()),
        );
        stone.beam(
            &arc(0.9, BENCH_TOP / 2.0 - 0.045),
            |_| Vec3::Y,
            |v| Vec2::new(0.16 + 0.05 * (v * TAU * 2.0).cos(), BENCH_TOP / 2.0 - 0.045),
            |_| IVORY,
        );
    }
    made([
        (Finish::Polished, stone),
        (Finish::Matte, soil),
        (Finish::Matte, wood),
        (Finish::Glow, glow),
        (Finish::Glass, water),
    ])
}

/// A branch and all it bears.
fn grow(
    (wood, leaves): (&mut Clay, &mut Clay),
    from: Vec3,
    way: Vec3,
    (long, thick): (f32, f32),
    left: usize,
    greens: [Tone; 2],
    rng: &mut Rng,
) {
    let to = from + way * long;
    let aside = Vec3::new(
        rng.range(-1.0, 1.0),
        rng.range(-0.2, 0.6),
        rng.range(-1.0, 1.0),
    );
    let by = from.lerp(to, 0.5) + aside * long * 0.18;
    let line = bow(from, by, to, if left > 2 { 6 } else { 3 });
    let sides = (3 + left).min(9);
    wood.tube(
        &line,
        sides,
        |v| thick * (1.0 - 0.38 * v),
        |v| lit(BARK, 0.85 + 0.3 * (v * 9.0).sin().abs()),
    );
    if left == 0 {
        for _ in 0..13 {
            let stalk = line[1].lerp(to, rng.unit() * 1.3)
                + Vec3::new(
                    rng.range(-0.5, 0.5),
                    rng.range(-0.3, 0.4),
                    rng.range(-0.5, 0.5),
                );
            let turn = rng.range(0.0, TAU);
            let lean = Vec3::new(turn.cos(), rng.range(-0.55, 0.35), turn.sin());
            let long = rng.range(0.28, 0.5);
            let green = lit(
                mixed(greens[0], greens[1], rng.unit()),
                rng.range(0.75, 1.3),
            );
            leaves.leaf(stalk, stalk + lean * long, long * 0.6, Vec3::Y, green);
        }
        return;
    }
    let turn = rng.range(0.0, TAU);
    let forks = if left > 3 { 4 } else { 3 };
    for k in 0..forks {
        let a = turn + (k as f32 + rng.range(-0.25, 0.25)) / forks as f32 * TAU;
        let across = way.any_orthonormal_vector();
        let across = Quat::from_axis_angle(way, a) * across;
        let spread = rng.range(0.5, 0.95);
        // Toward the light, a little.
        let next = (way + across * spread + Vec3::Y * 0.12).normalize_or(Vec3::Y);
        grow(
            (&mut *wood, &mut *leaves),
            to - way * (0.1 * long * k as f32 / forks as f32),
            next,
            (long * rng.range(0.66, 0.8), thick * 0.58),
            left - 1,
            greens,
            rng,
        );
    }
}

fn tree() -> Made {
    let (mut wood, mut leaves) = (Clay::default(), Clay::default());
    let mut rng = Rng::new(0x7EEE);
    let foot = Vec3::new(POOL[0], ISLAND_TOP, POOL[1]);
    let greens = [tone(0.07, 0.24, 0.1), tone(0.42, 0.4, 0.09)];
    grow(
        (&mut wood, &mut leaves),
        foot,
        Vec3::new(0.06, 1.0, 0.04).normalize(),
        (3.6, 0.55),
        4,
        greens,
        &mut rng,
    );
    // Its roots, over the soil.
    for k in 0..7 {
        let a = (k as f32 + rng.range(-0.3, 0.3)) / 7.0 * TAU;
        let out = Vec3::new(a.cos(), 0.0, a.sin());
        let far = rng.range(1.5, 2.4);
        wood.tube(
            &bow(
                foot + Vec3::Y * 0.9,
                foot + out * 0.7 + Vec3::Y * 0.2,
                foot + out * far - Vec3::Y * 0.05,
                8,
            ),
            7,
            |v| 0.3 * (1.0 - 0.8 * v),
            |_| BARK,
        );
    }
    made([(Finish::Matte, wood), (Finish::Matte, leaves)])
}

/// A garden's edge along a wall, at a share of its length.
fn bed(side: f32, share: f32, inset: f32, y: f32) -> Vec3 {
    let z = GARDEN.0 + (GARDEN.1 - GARDEN.0) * share;
    Vec3::new(side * (half_width(z) - inset), y, z)
}

fn gardens() -> Made {
    let (mut stone, mut soil, mut glow) = (Clay::default(), Clay::default(), Clay::default());
    const LONG: usize = 36;
    for side in [1.0, -1.0] {
        let inside = Vec3::X * -side;
        // Its wall, leaning a little, its edge, its soil in soft waves.
        stone.sheet(
            (LONG, 1),
            |u, v| bed(side, u, GARDEN_WIDTH - 0.08 * v, GARDEN_TOP * v),
            |_, _, _| inside,
            |_, _| IVORY,
        );
        stone.sheet(
            (LONG, 1),
            |u, v| bed(side, u, GARDEN_WIDTH - 0.08 - 0.3 * v, GARDEN_TOP),
            |_, _, _| Vec3::Y,
            |_, _| IVORY,
        );
        glow.sheet(
            (LONG, 1),
            |u, v| bed(side, u, GARDEN_WIDTH + 0.01, 0.05 + 0.025 * v),
            |_, _, _| inside,
            |_, _| lit(WARM, 0.7),
        );
        soil.sheet(
            (LONG, 8),
            |u, v| {
                let wave = 0.14 * (u * 21.0).sin() * (v * PI).sin() + 0.3 * v * v;
                let inset = (GARDEN_WIDTH - 0.36) * (1.0 - v);
                bed(side, u, inset, GARDEN_TOP - 0.06 + wave)
            },
            |_, _, _| Vec3::Y,
            |_, _| SOIL,
        );
        for (share, looks) in [(0.0, Vec3::NEG_Z), (1.0, Vec3::Z)] {
            stone.sheet(
                (8, 1),
                |u, v| bed(side, share, GARDEN_WIDTH * (1.0 - u), GARDEN_TOP * v),
                |_, _, _| looks,
                |_, _| IVORY,
            );
        }
    }
    made([
        (Finish::Polished, stone),
        (Finish::Matte, soil),
        (Finish::Glow, glow),
    ])
}

fn plants() -> Made {
    let (mut wood, mut leaves, mut petals) = (Clay::default(), Clay::default(), Clay::default());
    let mut rng = Rng::new(0x6A2D);
    let greens = [tone(0.03, 0.16, 0.07), tone(0.2, 0.36, 0.1)];
    for side in [1.0, -1.0] {
        // Ferns and tall grass.
        for _ in 0..58 {
            let inset = rng.range(0.7, GARDEN_WIDTH - 0.7);
            let foot = bed(side, rng.range(0.02, 0.98), inset, GARDEN_TOP - 0.05);
            let tall = rng.range(0.35, 1.15);
            let green = mixed(greens[0], greens[1], rng.unit());
            let blades = 9;
            let turn = rng.range(0.0, TAU);
            for k in 0..blades {
                let a = turn + k as f32 / blades as f32 * TAU;
                let out = Vec3::new(a.cos(), 0.0, a.sin()) * tall * rng.range(0.35, 0.75);
                let top = foot + out * 0.6 + Vec3::Y * tall * rng.range(0.7, 1.0);
                let tip = foot + out * 1.35 + Vec3::Y * tall * 0.55;
                let green = lit(green, rng.range(0.8, 1.25));
                leaves.leaf(foot, top, tall * 0.13, out, green);
                leaves.leaf(top, tip, tall * 0.11, Vec3::Y, green);
            }
            if rng.unit() < 0.3 {
                let hue = *rng.pick(&[
                    tone(0.85, 0.75, 0.6),
                    tone(0.8, 0.3, 0.16),
                    tone(0.42, 0.3, 0.75),
                ]);
                for _ in 0..5 {
                    let at = foot
                        + Vec3::new(
                            rng.range(-0.3, 0.3),
                            tall * rng.range(0.9, 1.25),
                            rng.range(-0.3, 0.3),
                        );
                    petals.ball(at, Vec3::new(0.06, 0.045, 0.06), 6, hue);
                }
            }
        }
        // Young trees between the ribs.
        for k in 0..4 {
            let share = (k as f32 + 0.5) / 4.0 + rng.range(-0.05, 0.05);
            let foot = bed(side, share, rng.range(2.2, 3.4), GARDEN_TOP - 0.05);
            grow(
                (&mut wood, &mut leaves),
                foot,
                Vec3::new(-side * 0.12, 1.0, rng.range(-0.1, 0.1)).normalize(),
                (rng.range(1.5, 2.1), 0.11),
                2,
                greens,
                &mut rng,
            );
        }
        // Creepers up the ribs that stand in the garden.
        for k in 0..RIBS {
            let z = rib_z(k as f32);
            if !(GARDEN.0..GARDEN.1).contains(&z) {
                continue;
            }
            let reach = rng.range(0.35, 0.8);
            for _ in 0..70 {
                let turn = 0.02 + reach * rng.unit().powi(2);
                let turn = if side > 0.0 { turn } else { PI - turn };
                let p = Vec3::from(encounter::vault(z, turn));
                let inside = inward(p).normalize();
                let at = p + inside * 0.5 + Vec3::Z * rng.range(-0.42, 0.42);
                let lean = inside * 0.5 + Vec3::new(0.0, -0.9, rng.range(-0.7, 0.7));
                let long = rng.range(0.16, 0.32);
                let green = lit(mixed(greens[0], greens[1], rng.unit()), rng.range(0.7, 1.2));
                leaves.leaf(at, at + lean * long, long * 0.8, inside, green);
            }
        }
    }
    made([
        (Finish::Matte, wood),
        (Finish::Matte, leaves),
        (Finish::Matte, petals),
    ])
}

fn lamps() -> Made {
    let (mut brass, mut glow, mut cloth) = (Clay::default(), Clay::default(), Clay::default());
    for i in 0..LAMPS {
        let [x, z] = encounter::lamp(i);
        let foot = Vec3::new(x, 0.0, z);
        brass.turned(
            foot,
            &[
                Vec2::new(0.22, 0.0),
                Vec2::new(0.2, 0.06),
                Vec2::new(0.07, 0.35),
                Vec2::new(0.045, 1.2),
                Vec2::new(0.04, LAMP_HEIGHT - 0.7),
            ],
            14,
            true,
            BRASS,
        );
        // A flower of light: its heart, and the petals that hold it.
        let heart = foot + Vec3::Y * (LAMP_HEIGHT - 0.3);
        glow.ball(heart, Vec3::new(0.2, 0.32, 0.2), 14, LANTERN);
        for k in 0..6 {
            let a = k as f32 / 6.0 * TAU;
            let out = Vec3::new(a.cos(), 0.0, a.sin());
            let base = heart - Vec3::Y * 0.42;
            brass.tube(
                &bow(
                    base,
                    base + out * 0.62 + Vec3::Y * 0.2,
                    heart + out * 0.16 + Vec3::Y * 0.52,
                    8,
                ),
                5,
                |v| 0.03 * (1.0 - 0.7 * v),
                |_| BRASS,
            );
        }
    }
    // The pennants of the worlds, hung from the ribs, four to a side.
    for (i, (hue, ..)) in WORLDS.iter().enumerate() {
        let side = if i % 2 == 0 { 1.0 } else { -1.0 };
        let z = rib_z(4.0 + (i / 2) as f32 * 2.0);
        // Where the vault leans in, over the gardens' edge.
        let top = Vec3::from(encounter::vault(
            z,
            if side > 0.0 { 0.75 } else { PI - 0.75 },
        ));
        let top = top + inward(top).normalize() * 0.9;
        let (long, wide) = (5.2, 1.3);
        let at = |u: f32, v: f32| {
            // It narrows to a point, and hangs in slow folds.
            let half = wide * 0.5 * (1.0 - (v - 0.8).max(0.0) * 4.6);
            let fold = 0.09 * (v * 5.0 + u * 3.0 + i as f32).sin() * v;
            top + Vec3::new(fold, -long * v, (u * 2.0 - 1.0) * half)
        };
        cloth.cloth((8, 20), at, Vec3::X * side, |u, v| {
            let edge = (u - 0.5).abs() > 0.4;
            if edge || (0.3..0.36).contains(&v) {
                BRASS
            } else {
                lit(*hue, 0.75)
            }
        });
        let bar: Vec<Vec3> = [-0.75, 0.0, 0.75].map(|k| top + Vec3::Z * k).into();
        brass.tube(&bar, 6, |_| 0.035, |_| BRASS);
    }
    made([
        (Finish::Metal, brass),
        (Finish::Glow, glow),
        (Finish::Matte, cloth),
    ])
}

/// The back of the hall and the lift's arch.
fn landing() -> Made {
    let (mut ivory, mut wood, mut glow) = (Clay::default(), Clay::default(), Clay::default());
    let mut brass = Clay::default();
    let edge = |turn: f32| Vec3::from(encounter::vault(BACK, turn));
    // Wood in rays round the arch.
    let heart = Vec3::new(0.0, 3.4, BACK);
    const RAYS: usize = 44;
    for k in 0..RAYS {
        let a = |u: f32| (k as f32 + u) / RAYS as f32 * PI;
        wood.sheet(
            (2, 4),
            |u, v| heart.lerp(edge(a(u)), v),
            |_, _, _| Vec3::NEG_Z,
            |_, v| lit(WOOD, (0.7 + 0.5 * rng_at(200, k)) * (1.1 - 0.3 * v)),
        );
    }
    // (And below: the wall down to the floor, behind the arch.)
    wood.sheet(
        (2, 2),
        |u, v| {
            let wide = half_width(BACK);
            Vec3::new((u * 2.0 - 1.0) * wide, 3.5 * v, BACK - 0.02)
        },
        |_, _, _| Vec3::NEG_Z,
        |_, _| lit(DARK_WOOD, 0.9),
    );
    // The arch: two tall leaves of ivory that meet, and a veil of light between.
    let foot = Vec3::from(encounter::local(encounter::lift()));
    let arch = |k: f32, grow: f32| {
        let a = k * PI;
        foot + Vec3::new(
            (1.55 + grow) * a.cos().signum() * a.cos().abs().powf(0.7),
            (4.4 + grow) * a.sin().max(0.0).powf(0.85),
            0.0,
        )
    };
    let way: Vec<Vec3> = (0..=36).map(|k| arch(k as f32 / 36.0, 0.0)).collect();
    ivory.beam(
        &way,
        |_| Vec3::NEG_Z,
        |v| Vec2::new(0.16 + 0.12 * (1.0 - (v * PI).sin()), 0.32),
        |_| IVORY,
    );
    let line: Vec<Vec3> = (0..=36)
        .map(|k| arch(k as f32 / 36.0, 0.42) + Vec3::NEG_Z * 0.1)
        .collect();
    brass.tube(&line, 6, |_| 0.035, |_| BRASS);
    glow.sheet(
        (24, 8),
        |u, v| {
            let top = arch(u, -0.1);
            let base = Vec3::new(top.x, foot.y + 0.01, foot.z);
            base.lerp(top, v) + Vec3::Z * 0.12
        },
        |_, _, _| Vec3::NEG_Z,
        |u, v| {
            let heart = (u * PI).sin();
            lit(tone(0.75, 0.6, 0.42), 0.18 + 0.4 * heart * (1.0 - v * 0.7))
        },
    );
    // A band of brass where the wood meets the wainscot's height.
    let band: Vec<Vec3> = (0..=16)
        .map(|k| {
            let x = (k as f32 / 8.0 - 1.0) * half_width(BACK);
            Vec3::new(x, 3.5, BACK - 0.06)
        })
        .collect();
    brass.tube(&band, 6, |_| 0.05, |_| BRASS);
    made([
        (Finish::Polished, ivory),
        (Finish::Matte, wood),
        (Finish::Metal, brass),
        (Finish::Glow, glow),
    ])
}

/// What is seen of the station through the glass: two great blades of ivory rising on either side,
/// their edges lit, and far ahead the ring where people live, green within.
fn outside() -> Made {
    let (mut hull, mut glow, mut gold) = (Clay::default(), Clay::default(), Clay::default());
    for side in [1.0, -1.0] {
        for (k, (reach, rise, far)) in [(210.0, 250.0, -430.0), (330.0, 120.0, -620.0)]
            .into_iter()
            .enumerate()
        {
            let way = bow(
                Vec3::new(side * 40.0, -60.0, -20.0),
                Vec3::new(side * reach, -90.0, far * 0.45),
                Vec3::new(side * reach * 0.8, rise, far),
                40,
            );
            hull.beam(
                &way,
                |_| Vec3::new(-side, 0.6, 0.0),
                |v| Vec2::new(26.0, 7.0) * (1.0 - v).powf(0.6).max(0.02),
                |v| lit(IVORY, 0.55 + 0.25 * (v * 40.0).sin().abs()),
            );
            // Its windows: short dashes of light along it.
            let mut rng = Rng::new(k as u64 + 31);
            for pair in way.windows(2).take(36) {
                for _ in 0..5 {
                    let a = pair[0].lerp(pair[1], rng.unit());
                    let up = Vec3::new(-side * 7.4, 5.0, rng.range(-9.0, 9.0));
                    let dash = [a + up, a + up + (pair[1] - pair[0]) * 0.1];
                    glow.tube(&dash, 4, |_| 0.35, |_| lit(WARM, 0.8));
                }
            }
        }
    }
    // The ring, seen a little from below.
    let middle = Vec3::new(60.0, 330.0, -2_600.0);
    let tilt = Quat::from_euler(EulerRot::XYZ, 0.42, 0.3, 0.12);
    let ring =
        |r: f32, across: f32, a: f32| middle + tilt * Vec3::new(a.cos() * r, a.sin() * r, across);
    const RADIUS: f32 = 780.0;
    hull.sheet(
        (128, 10),
        |u, v| {
            let (s, c) = (v * TAU).sin_cos();
            ring(RADIUS + c * 46.0, s * 110.0, u * TAU)
        },
        |u, v, _| {
            let (s, c) = (v * TAU).sin_cos();
            ring(RADIUS + c, s, u * TAU) - ring(RADIUS, 0.0, u * TAU)
        },
        |u, _| lit(IVORY, 0.5 + 0.2 * (u * 128.0 * PI).cos().abs()),
    );
    // Its valleys, under their own daylight.
    for (across, wide) in [(-46.0, 34.0), (46.0, 34.0)] {
        glow.sheet(
            (128, 1),
            |u, v| ring(RADIUS - 47.0, across + (v - 0.5) * wide, u * TAU),
            |u, _, _| middle - ring(RADIUS, 0.0, u * TAU),
            |u, _| {
                let k = rng_at(300, (u * 128.0) as usize);
                lit(mixed(tone(0.12, 0.34, 0.14), tone(0.16, 0.3, 0.42), k), 0.7)
            },
        );
    }
    for k in 0..6 {
        let a = k as f32 / 6.0 * TAU;
        let spoke = [ring(30.0, 0.0, a), ring(RADIUS - 40.0, 0.0, a)];
        gold.tube(&spoke, 8, |_| 7.0, |_| BRASS);
    }
    let axle = [
        ring(0.0, -260.0, 0.0),
        ring(0.0, 0.0, 0.0),
        ring(0.0, 260.0, 0.0),
    ];
    hull.tube(
        &axle,
        16,
        |v| 60.0 * (1.0 - (v - 0.5).abs() * 1.6),
        |_| IVORY,
    );
    // (Not darkened as the hall's things are: nothing is round them.)
    vec![
        (Finish::Matte, hull),
        (Finish::Glow, glow),
        (Finish::Metal, gold),
    ]
}

/// A world and its thread of brass, turning round the tree.
pub fn world(i: usize) -> Made {
    let (hue, size, far, _) = WORLDS[i];
    let (mut brass, mut ball) = (Clay::default(), Clay::default());
    let ring: Vec<Vec3> = (0..=96)
        .map(|k| {
            let a = k as f32 / 96.0 * TAU;
            Vec3::new(a.cos() * far, 0.0, a.sin() * far)
        })
        .collect();
    brass.tube(&ring, 5, |_| 0.022, |_| BRASS);
    let at = Vec3::X * far;
    ball.ball(at, Vec3::splat(size), 20, hue);
    // Saturn's.
    if i == 5 {
        let tip = Quat::from_rotation_z(0.45);
        ball.cloth(
            (32, 1),
            |u, v| {
                let (s, c) = (u * TAU).sin_cos();
                at + tip * (Vec3::new(c, 0.0, s) * size * (1.35 + 0.75 * v))
            },
            tip * Vec3::Y,
            |_, v| lit(hue, 0.9 - 0.35 * v),
        );
    }
    vec![(Finish::Metal, brass), (Finish::Polished, ball)]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the whole hall may cost: a phone and a browser draw it all at once.
    const MOST: usize = 160_000;

    #[test]
    fn every_piece_is_whole_and_the_hall_is_light() {
        let mut all = 0;
        let worlds = (0..WORLDS.len()).map(|i| ("world", world(i)));
        for (name, parts) in PIECES
            .iter()
            .map(|(name, make)| (*name, make()))
            .chain(worlds)
        {
            assert!(!parts.is_empty(), "{name}");
            for (finish, clay) in &parts {
                clay.check(name);
                assert!(!clay.is_empty(), "{name} {finish:?}");
                all += clay.triangles();
            }
        }
        println!("{all} triangles");
        assert!(all < MOST, "{all}");
    }

    /// Each made within a frame or two of a browser, several times slower than this machine.
    #[test]
    #[ignore = "a measure, on a quiet machine and in release"]
    fn how_long_each_piece_takes() {
        for (name, make) in PIECES {
            let since = std::time::Instant::now();
            let n: usize = make().iter().map(|(_, clay)| clay.triangles()).sum();
            println!("{name}: {n} triangles, {:?}", since.elapsed());
        }
    }

    /// The hull under the floor reaches past the hall on every side: no Sun comes in by the edges.
    #[test]
    fn the_hull_keeps_the_sun_out() {
        let (_, hull) = floor()
            .into_iter()
            .find(|(finish, _)| *finish == Finish::Matte)
            .unwrap();
        let (lo, hi) = hull.bounds();
        assert!(lo.x < -30.0 && hi.x > 30.0 && lo.z < FRONT - 5.0 && hi.z > BACK + 5.0);
        assert!(hi.y < BED);
    }

    /// The floor drawn is where the protocol says one stands.
    #[test]
    fn stairs_are_drawn_where_one_climbs() {
        for k in 0..STEPS {
            let r = STAIRS + (k as f32 + 0.5) * TREAD;
            let top = encounter::ground(POOL[0], POOL[1] + r).unwrap();
            assert!((top - (k + 1) as f32 * RISE).abs() < 1e-5, "{k}: {top}");
        }
    }

    #[test]
    fn corners_are_darker_than_the_open_floor() {
        let open = light(Vec3::new(0.0, 0.0, 5.0), Vec3::Y);
        let wall = half_width(-34.0);
        let corner = light(Vec3::new(wall - 0.02, 0.0, -34.0), Vec3::Y);
        assert!(open > 0.95 && corner < open, "{open} {corner}");
    }
}
