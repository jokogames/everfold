//! What is heard of the place one is in: its own loops (see `synth/nature.rs`), each coming and
//! going at its own pace, with quiet between; and now and then a call, a rumble, a stone that
//! rolls, by chance. By day and by night, in a wood, by the sea, under the ground, near the old
//! stones, aboard the station: never the same mix.

use super::*;
use crate::daylight::Daylight;
use crate::flora::Place;
use mmo_protocol::flora::Life;
use mmo_protocol::procgen::Rng;

/// The loops of places.
pub const HERE: [Sound; 14] = [
    Breeze, Leaves, Insects, Surf, Drips, Hollow, Glass, Spores, Ice, Embers, Stones, Halls,
    Breath, Night,
];

/// What a place has, to be heard.
#[derive(Clone, Copy, Debug, Default)]
pub struct Around {
    pub life: Option<Life>,
    pub lush: f32,
    pub shore: f32,
    /// 0 at night, 1 by day.
    pub day: f32,
    /// How much air there is to carry sound, 0 to 1.
    pub air: f32,
    /// How deep under the ground, 0 to 1.
    pub under: f32,
    /// How near an ancient work, 0 to 1.
    pub old: f32,
    pub ground: bool,
    pub aboard: bool,
    /// Alone in one's suit, in the void.
    pub alone: bool,
}

/// How loud each loop is there.
pub fn mix(a: &Around) -> [(Sound, f32); HERE.len()] {
    let is = |some: &[Life]| a.life.is_some_and(|l| some.contains(&l));
    let open = a.air * (1.0 - a.under);
    let on = |yes: bool| if yes { 1.0 } else { 0.0 };
    let world = on(a.ground);
    let wood = a.lush.powf(0.7) * open * world;
    let night = 1.0 - a.day;
    use Life::*;
    let leafy = on(is(&[Lush, Savanna, Dark, Glow, Thorn]));
    let buzzing = on(is(&[Lush, Savanna, Glow]));
    HERE.map(|sound| {
        let loud = match sound {
            // (The user heard too much of the wind: a breath, more on what is bare.)
            Breeze => 0.085 * world * open * (1.0 - 0.6 * a.lush),
            Leaves => 0.17 * wood * leafy,
            Insects => 0.13 * wood * buzzing * (0.35 + 0.65 * night),
            Surf => 0.32 * a.shore.powi(2) * open * world,
            Drips => 0.24 * a.under * world,
            Hollow => 0.17 * a.under * world,
            Glass => 0.15 * wood * on(is(&[Crystal, Frost])),
            Spores => 0.2 * wood * on(is(&[Fungal, Dark])),
            Ice => 0.17 * open * world * on(is(&[Frost])),
            Embers => 0.2 * open * world * on(is(&[Ember])),
            Stones => 0.24 * a.old.powi(2) * world,
            Halls => 0.17 * on(a.aboard),
            Breath => 0.1 * on(a.alone || (a.ground && a.air < 0.1)),
            Night => 0.1 * night * open * world,
            _ => 0.0,
        };
        (sound, loud)
    })
}

/// Comes and goes, slowly, each sound at its own pace: from nearly nothing to all of it.
fn breathes(k: usize, t: f64) -> f32 {
    let own = 37.0 + 11.3 * k as f64;
    let turn = |wave: f64, from: f64| ((t / wave + from) * std::f64::consts::TAU).sin();
    let sum = turn(own, k as f64 * 0.37) + 0.7 * turn(own * 2.63, k as f64 * 0.71);
    (0.62 + 0.38 * (sum / 1.3)).clamp(0.12, 1.0) as f32
}

/// The next thing to happen, and what draws it.
pub struct Chance {
    next: f64,
    rng: Rng,
}

impl Default for Chance {
    fn default() -> Self {
        Chance {
            next: 0.0,
            rng: Rng::new(0x0DD5),
        }
    }
}

/// What may be heard once there: a sound, how loud and how fast, and how long to the next.
fn once(a: &Around, seed: u64, rng: &mut Rng) -> (Option<(Sound, f32, f32)>, f64) {
    let near = rng.range(0.25, 1.0).powi(2);
    if a.aboard {
        let wait = rng.range(18.0, 50.0).into();
        return (
            Some((Clank, 0.05 + 0.13 * near, rng.range(0.7, 1.25))),
            wait,
        );
    }
    if !a.ground || a.air < 0.1 {
        return (None, 10.0);
    }
    if a.under > 0.4 {
        let sound = if rng.unit() < 0.7 { Pebbles } else { Rumble };
        let wait = rng.range(9.0, 34.0).into();
        return (Some((sound, 0.1 + 0.2 * near, rng.range(0.6, 1.0))), wait);
    }
    // Four of the throats there are, each at the world's own pitch; some only at night.
    let mut world = Rng::new(seed ^ 0xCA11);
    let voices: [(u8, f32); 4] = std::array::from_fn(|_| {
        let voice = (world.next_u64() % u64::from(synth::nature::CALLS)) as u8;
        (voice, world.range(0.6, 1.45))
    });
    let lives = if a.life.is_some() { a.lush } else { 0.0 };
    let draw = rng.unit();
    if draw < 0.12 + 0.7 * lives {
        let half = usize::from(a.day < 0.4) * 2;
        let (voice, pitch) = voices[half + (rng.next_u64() % 2) as usize];
        let sound = Call(voice);
        let pitch = pitch * rng.range(0.92, 1.09);
        let wait = f64::from(rng.range(3.0, 16.0) / (0.35 + lives));
        // (On a bare world, nothing is there to call.)
        let what = (lives > 0.05).then_some((sound, 0.05 + 0.24 * near, pitch));
        return (what, wait);
    }
    let sound = if draw < 0.92 { Pebbles } else { Rumble };
    let wait = rng.range(14.0, 45.0).into();
    (Some((sound, 0.05 + 0.13 * near, rng.range(0.7, 1.1))), wait)
}

/// How loud the place is, and what happens in it.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn ambience(
    mut player: Speaker,
    time: Res<Time>,
    (place, day, ruins, descent, suit): (
        Res<Place>,
        Res<Daylight>,
        Res<crate::ruins::Ruins>,
        Res<crate::dig::descent::Descent>,
        Res<crate::suit::Suit>,
    ),
    cosmos: Res<Cosmos>,
    flown: Query<&Ship, With<Helmed>>,
    walkers: Query<(&Footing, &Transform), With<Player>>,
    mut chance: Local<Chance>,
) {
    let now = time.elapsed_secs_f64();
    let flying = flown.single().ok();
    let feet = walkers.single().ok();
    let frame = match flying {
        Some(ship) => ship.warp.is_none().then_some(ship.frame),
        None => feet.map(|(f, _)| f.frame),
    };
    let world = match frame {
        Some(Frame::Ground { body, .. }) => cosmos.nav.body(body),
        _ => None,
    };
    let old = match (feet, ruins.nearest) {
        (Some((_, at)), Some((_, ruin, _))) => {
            (1.0 - at.translation.distance(ruin) / 90.0).clamp(0.0, 1.0)
        }
        _ => 0.0,
    };
    let around = Around {
        life: place.life,
        lush: place.lush,
        shore: place.shore,
        day: day.day(),
        air: if day.ground {
            (day.thick * 2.0).min(1.0)
        } else {
            0.0
        },
        under: ((descent.depth - 1.0) / 5.0).clamp(0.0, 1.0),
        old,
        ground: world.is_some(),
        aboard: flying.is_none() && !suit.on && frame.is_some_and(|f| f == Frame::Station),
        alone: suit.on,
    };
    // Through the hull, hardly anything.
    let hull = if flying.is_some() { 0.22 } else { 1.0 };
    for (k, (sound, loud)) in mix(&around).into_iter().enumerate() {
        let loud = loud * hull * breathes(k, now);
        player
            .sounds
            .wanted
            .insert(sound, (if loud < 0.004 { 0.0 } else { loud }, 1.0));
    }
    if chance.next == 0.0 {
        chance.next = now + 6.0;
    }
    if now >= chance.next {
        let seed = world.map_or(0, |(_, _, t)| mmo_protocol::flora::seed_of(&t));
        let (what, wait) = once(&around, seed, &mut chance.rng);
        chance.next = now + wait;
        if let Some((sound, loud, pitch)) = what.filter(|_| flying.is_none()) {
            player.play_at(sound, loud, pitch);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mmo_protocol::flora::LIVES;

    fn on(life: Option<Life>) -> Around {
        Around {
            life,
            lush: if life.is_some() { 0.8 } else { 0.0 },
            day: 1.0,
            air: 1.0,
            ground: true,
            ..default()
        }
    }

    fn heard(a: &Around) -> Vec<Sound> {
        (mix(a).into_iter())
            .filter(|(_, l)| *l > 0.02)
            .map(|(s, _)| s)
            .collect()
    }

    /// Places do not sound alike, and the wind never leads where something lives.
    #[test]
    fn each_place_has_its_own_sounds() {
        for life in LIVES {
            let all = mix(&on(Some(life)));
            let wind = all.iter().find(|(s, _)| *s == Breeze).unwrap().1;
            let most = all.iter().map(|(_, l)| *l).fold(0.0, f32::max);
            assert!(most > wind * 1.5, "{life:?}: {all:?}");
        }
        let day = on(Some(Life::Lush));
        let night = Around { day: 0.0, ..day };
        let cave = Around { under: 1.0, ..day };
        let shore = Around { shore: 1.0, ..day };
        assert_ne!(heard(&day), heard(&night));
        assert!(heard(&cave) == [Drips, Hollow], "{:?}", heard(&cave));
        assert!(heard(&shore).contains(&Surf));
        let aboard = Around {
            aboard: true,
            ..default()
        };
        assert_eq!(heard(&aboard), [Halls]);
    }

    /// In ten minutes on a living world, many things call; each world has its own voices.
    #[test]
    fn things_happen_by_chance() {
        let calls = |seed: u64| {
            let mut rng = Rng::new(3);
            let (mut t, mut all) = (0.0, Vec::new());
            while t < 600.0 {
                let (what, wait) = once(&on(Some(Life::Lush)), seed, &mut rng);
                all.extend(what.map(|w| w.0));
                t += wait;
            }
            all
        };
        let (a, b) = (calls(1), calls(2));
        assert!((20..200).contains(&a.len()), "{}", a.len());
        assert_ne!(a, b);
    }
}
