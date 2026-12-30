//! The new Everlasting Encounter, in free shapes and no longer in voxels: its first place, the hall
//! one arrives in, on trial. It floats apart from the old station, which stays the one everybody
//! lives in until the user has judged this one; only the player named [`crate::ENCOUNTER`] starts
//! here.
//!
//! What holds a body up and what stops it is written here as formulas, not as triangles: a few
//! hundred bytes the game, the server and the bots can all ask, whatever the shapes drawn over them.
//!
//! Local places are metres from [`AT`]: x to the right, z toward the back, the great window at the
//! front (-z), the hall's floor at y = 0.

use std::sync::OnceLock;

/// Where it is, in the station's frame: over the old one, off the deck's grid, and near enough for
/// single precision to hold a quarter of a millimetre.
pub const AT: [f32; 3] = [0.0, 3_000.0, 1_500.0];

/// The hall's ends.
pub const BACK: f32 = 34.0;
pub const FRONT: f32 = -46.0;
/// The middle of the pool, which all is laid out round (x, z).
pub const POOL: [f32; 2] = [0.0, -10.0];
/// From the pool's middle: the island, the water's edge, the rim's.
pub const ISLAND: f32 = 3.2;
pub const WATER: f32 = 9.0;
pub const RIM: f32 = 10.2;
/// The tops of the island and of the rim, and the pool's bed.
pub const ISLAND_TOP: f32 = 0.35;
pub const RIM_TOP: f32 = 0.38;
pub const BED: f32 = -0.15;
/// The stairs up to the landing one arrives on: from this far of the pool's middle, how deep and
/// how high each step is, how many.
pub const STAIRS: f32 = 27.0;
pub const TREAD: f32 = 0.5;
pub const RISE: f32 = 0.16;
pub const STEPS: i32 = 10;
/// The walls that end the stairs on either side (z), and their top.
pub const PARAPET: (f32, f32) = (7.0, 8.2);
pub const PARAPET_TOP: f32 = 2.3;
/// The gardens along the walls: how wide, from and to which z, how high.
pub const GARDEN_WIDTH: f32 = 5.5;
pub const GARDEN: (f32, f32) = (-30.0, 4.0);
pub const GARDEN_TOP: f32 = 0.7;
/// The dais before the window: its two steps' edges (z).
pub const DAIS: [f32; 2] = [-36.0, -36.5];
/// The benches round the pool: from and to how far of its middle, how high; how many, and the half
/// of the angle each takes.
pub const BENCH: (f32, f32) = (14.2, 14.8);
pub const BENCH_TOP: f32 = 0.45;
pub const BENCHES: usize = 6;
pub const BENCH_HALF: f32 = 0.33;
/// The lamps round it.
pub const LAMPS: usize = 10;
pub const LAMPS_FROM: f32 = 19.0;
pub const LAMP_HEIGHT: f32 = 5.4;

/// The lift back to the rest of the station, and where one arrives, before it, looking at the hall.
const LIFT: [f32; 3] = [0.0, STEPS as f32 * RISE, 31.6];
const ARRIVAL: [f32; 3] = [0.0, STEPS as f32 * RISE, 28.0];
/// Both look toward the window.
pub const HEADING: f32 = 0.0;

fn placed([x, y, z]: [f32; 3]) -> [f32; 3] {
    [AT[0] + x, AT[1] + y, AT[2] + z]
}

pub fn lift() -> [f32; 3] {
    placed(LIFT)
}

/// Where one steps out of the lift.
pub fn exit() -> [f32; 3] {
    placed([LIFT[0], LIFT[1] + 0.05, LIFT[2] - 2.6])
}

pub fn arrival() -> [f32; 3] {
    placed(ARRIVAL)
}

/// A place of the station's frame, from the hall's middle.
pub fn local(p: [f32; 3]) -> [f32; 3] {
    [p[0] - AT[0], p[1] - AT[1], p[2] - AT[2]]
}

/// Whether a place (station's frame) is in the hall.
pub fn within(p: [f32; 3]) -> bool {
    let [x, y, z] = local(p);
    x.abs() < 30.0 && (-3.0..32.0).contains(&y) && (FRONT - 1.0..BACK + 1.0).contains(&z)
}

/// How far along the hall a z is: 0 at the back, 1 at the window.
pub fn along(z: f32) -> f32 {
    ((BACK - z) / (BACK - FRONT)).clamp(0.0, 1.0)
}

/// Half the hall's width there: a leaf's outline.
pub fn half_width(z: f32) -> f32 {
    9.0 + 17.0 * (std::f32::consts::PI * (0.12 + 0.73 * along(z))).sin()
}

/// How high its vault is there.
pub fn height(z: f32) -> f32 {
    let k = (along(z) * 1.25).min(1.0);
    11.0 + 15.0 * k * k * (3.0 - 2.0 * k)
}

/// The vault over a z, from one wall (`turn` 0) over the top (a quarter of a turn) to the other (a
/// half): nearly upright where people walk, round above.
pub fn vault(z: f32, turn: f32) -> [f32; 3] {
    let (s, c) = turn.sin_cos();
    [
        half_width(z) * c.signum() * c.abs().powf(0.8),
        height(z) * s.max(0.0).powf(0.8),
        z,
    ]
}

/// The middle of a bench's arc, radians round the pool (from +x toward +z). None is on the way
/// from the stairs to the window.
pub fn bench(i: usize) -> f32 {
    use std::f32::consts::{FRAC_PI_2, PI};
    let side = if i < BENCHES / 2 { 0.0 } else { PI };
    // Three on each side: ahead, abreast, behind.
    side + (i % (BENCHES / 2)) as f32 * FRAC_PI_2 * 0.56 - FRAC_PI_2 * 0.56
}

/// What stands upright and stops a body whatever its feet are on: its middle, its radius, its top.
pub fn posts() -> &'static [([f32; 2], f32, f32)] {
    static ALL: OnceLock<Vec<([f32; 2], f32, f32)>> = OnceLock::new();
    ALL.get_or_init(|| {
        let mut all: Vec<_> = (0..LAMPS).map(|i| (lamp(i), 0.22, LAMP_HEIGHT)).collect();
        // The great tree.
        all.push((POOL, 0.75, 8.0));
        // The lift's arch: its feet, and its veil.
        for x in [-1.55, 1.55] {
            all.push(([LIFT[0] + x, LIFT[2]], 0.3, 6.0));
        }
        all.push(([LIFT[0], LIFT[2] + 0.5], 1.2, 6.0));
        all
    })
}

/// Where a lamp stands (x, z).
pub fn lamp(i: usize) -> [f32; 2] {
    // Half a step off the axes.
    let a = (i as f32 + 0.5) / LAMPS as f32 * std::f32::consts::TAU + std::f32::consts::FRAC_PI_2;
    [
        POOL[0] + a.cos() * LAMPS_FROM,
        POOL[1] + a.sin() * LAMPS_FROM,
    ]
}

/// How high the floor is at a place of the hall; none past its walls.
pub fn ground(x: f32, z: f32) -> Option<f32> {
    if !(FRONT + 1.2..BACK - 0.6).contains(&z) || x.abs() > half_width(z) - 0.6 {
        return None;
    }
    let (dx, dz) = (x - POOL[0], z - POOL[1]);
    let r = dx.hypot(dz);
    if r < RIM {
        return Some(if r < ISLAND {
            ISLAND_TOP
        } else if r < WATER {
            BED
        } else {
            RIM_TOP
        });
    }
    if r >= STAIRS && z >= PARAPET.0 {
        if z < PARAPET.1 {
            return Some(PARAPET_TOP);
        }
        let step = ((r - STAIRS) / TREAD).floor() as i32 + 1;
        return Some(step.min(STEPS) as f32 * RISE);
    }
    if (GARDEN.0..GARDEN.1).contains(&z) && x.abs() > half_width(z) - GARDEN_WIDTH {
        return Some(GARDEN_TOP);
    }
    if (BENCH.0..BENCH.1).contains(&r) {
        let a = dz.atan2(dx);
        let sat = (0..BENCHES).any(|i| {
            let off = (a - bench(i) + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU);
            (off - std::f32::consts::PI).abs() < BENCH_HALF
        });
        if sat {
            return Some(BENCH_TOP);
        }
    }
    let dais = DAIS.iter().filter(|edge| z < **edge).count();
    Some(dais as f32 * RISE)
}

/// The places a body of that radius rests on, its middle first (local).
fn footprint(x: f32, z: f32, radius: f32) -> impl Iterator<Item = [f32; 2]> {
    (0..9).map(move |k| {
        if k == 0 {
            return [x, z];
        }
        let a = k as f32 * std::f32::consts::FRAC_PI_4;
        [x + a.cos() * radius, z + a.sin() * radius]
    })
}

/// The floor under a body at `p` (its feet, station's frame) between two heights of that frame, if
/// any: the highest it touches.
pub fn floor_under(p: [f32; 3], radius: f32, from: f32, down_to: f32) -> Option<f32> {
    let [x, _, z] = local(p);
    let top = footprint(x, z, radius)
        .filter_map(|[x, z]| ground(x, z))
        .reduce(f32::max)?
        + AT[1];
    (top <= from && top >= down_to).then_some(top)
}

/// Whether a body, its feet at `p` (station's frame), would be in a wall, a step or a thing.
pub fn blocked(p: [f32; 3], radius: f32) -> bool {
    let [x, y, z] = local(p);
    footprint(x, z, radius).any(|[x, z]| ground(x, z).is_none_or(|top| top > y + 0.02))
        || posts()
            .iter()
            .any(|(at, wide, top)| y < *top && (at[0] - x).hypot(at[1] - z) < wide + radius)
}

/// Whether nothing is at a point (station's frame): for the view behind the player.
pub fn open(p: [f32; 3]) -> bool {
    let [x, y, z] = local(p);
    // Where the vault is at that height.
    let share = (y / height(z)).clamp(0.0, 1.0);
    let side = (1.0 - share.powf(2.5)).max(0.0).powf(0.4);
    ground(x, z).is_some_and(|top| y > top + 0.15)
        && y < height(z) - 0.5
        && x.abs() < half_width(z) * side - 0.4
        && !posts()
            .iter()
            .any(|(at, wide, top)| y < *top && (at[0] - x).hypot(at[1] - z) < wide + 0.15)
}

#[cfg(test)]
mod tests {
    use super::*;

    const BODY: f32 = 0.35;
    /// What one climbs on the way (`player::STEP`).
    const STEP: f32 = 0.55;

    /// Walks straight from a place to another as the game does; where one ends.
    fn walk(from: [f32; 3], to: [f32; 2]) -> [f32; 3] {
        let mut at = from;
        for _ in 0..4_000 {
            let (dx, dz) = (to[0] - at[0], to[1] - at[2]);
            let far = dx.hypot(dz);
            if far < 0.1 {
                break;
            }
            let k = 0.05 / far;
            let next = [at[0] + dx * k, at[1], at[2] + dz * k];
            let next = if blocked(next, BODY) {
                let up = floor_under(next, BODY, next[1] + STEP, next[1] + 0.01);
                match up.map(|y| [next[0], y, next[2]]) {
                    Some(up) if !blocked(up, BODY) => up,
                    _ => break,
                }
            } else {
                next
            };
            let floor = floor_under(next, BODY, next[1] + 0.01, next[1] - 3.0);
            at = [next[0], floor.expect("a floor everywhere"), next[2]];
        }
        at
    }

    fn placed_xz([x, z]: [f32; 2]) -> [f32; 2] {
        [AT[0] + x, AT[2] + z]
    }

    #[test]
    fn it_is_apart_from_the_old_station() {
        assert!(!crate::deck::deck().on_grid(AT[0], AT[2]));
        for p in [arrival(), exit(), lift()] {
            assert!(within(p));
            assert!(crate::city::inside(p).is_none());
        }
        assert!(!within(crate::rules::ARRIVAL));
    }

    #[test]
    fn one_arrives_on_ones_feet_and_the_lift_is_at_hand() {
        for p in [arrival(), exit()] {
            assert!(!blocked(p, BODY), "{p:?}");
            assert!(floor_under(p, BODY, p[1] + 0.01, p[1] - 0.1).is_some());
        }
        let near = crate::city::lift_near(exit());
        assert_eq!(
            near.map(|(stop, _)| stop),
            Some(crate::city::Stop::Encounter)
        );
    }

    /// Down the stairs, round the pool, up to the window; and back.
    #[test]
    fn one_walks_from_the_lift_to_the_window_and_back() {
        let way = [
            [0.0, 10.0],
            [12.0, 4.0],
            [12.4, -10.0],
            [10.0, -22.0],
            [1.5, -26.0],
            [0.0, -43.0],
        ];
        let mut at = arrival();
        for stop in way {
            let to = placed_xz(stop);
            at = walk(at, to);
            assert!(
                (at[0] - to[0]).hypot(at[2] - to[1]) < 0.2,
                "{stop:?}: {at:?}"
            );
        }
        assert!((at[1] - AT[1] - 2.0 * RISE).abs() < 1e-2);
        for stop in way.iter().rev().skip(1).chain([&[0.0, 28.0]]) {
            let to = placed_xz(*stop);
            at = walk(at, to);
            assert!(
                (at[0] - to[0]).hypot(at[2] - to[1]) < 0.2,
                "{stop:?}: {at:?}"
            );
        }
        assert!((at[1] - arrival()[1]).abs() < 1e-2);
    }

    /// One may wade in the pool, and gets out of it.
    #[test]
    fn one_wades_and_gets_out() {
        let mut at = [AT[0], AT[1], AT[2] + 4.0];
        at = walk(at, placed_xz([5.0, -10.0]));
        assert!((at[1] - AT[1] - BED).abs() < 1e-2, "{at:?}");
        at = walk(at, placed_xz([0.0, 4.0]));
        assert!((at[1] - AT[1]).abs() < 1e-2, "{at:?}");
    }

    #[test]
    fn nobody_leaves_through_a_wall() {
        for k in 0..32 {
            let a = k as f32 / 32.0 * std::f32::consts::TAU;
            let start = [AT[0], AT[1], AT[2] + 4.0];
            let end = walk(
                start,
                [start[0] + a.cos() * 90.0, start[2] + a.sin() * 90.0],
            );
            assert!(within(end));
            let [x, _, z] = local(end);
            assert!(ground(x, z).is_some(), "{end:?}");
        }
    }

    #[test]
    fn lamps_and_benches_leave_the_axes_free() {
        for i in 0..LAMPS {
            let [x, z] = lamp(i);
            assert!((x - POOL[0]).abs() > 1.0 || z < FRONT, "{i}");
            assert!(ground(x, z).is_some_and(|y| y < 0.01), "lamp {i}: {x} {z}");
        }
        for z in [3.0, 4.5] {
            assert_eq!(ground(0.0, z), Some(0.0));
        }
    }
}
