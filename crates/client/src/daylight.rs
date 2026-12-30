//! The hour it is where the player stands: how high the star is over the ground, and what the air
//! makes of its light. High, it is white and the shadows are short and crisp; low, it is warm and
//! grazing; gone, what is left is a dim blue light from the whole sky, enough to play by. All of
//! it goes slowly from one to the other: no jump of light, from one place to the next.

use bevy::prelude::*;
use mmo_protocol::nav::{Body, Frame};

use crate::player::{Footing, Player};
use crate::ship::{Helmed, Ship};
use crate::space::{Cosmos, dquat, dvec};
use crate::{Screen, Session};

pub struct DaylightPlugin;

impl Plugin for DaylightPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Daylight>().add_systems(
            Update,
            look_up
                .in_set(crate::space::Step::Late)
                .run_if(in_state(Screen::Playing)),
        );
    }
}

#[derive(Resource, Clone, Copy, Debug)]
pub struct Daylight {
    /// Whether one is on a world's ground.
    pub ground: bool,
    /// The sine of the star's height over the ground (1 overhead, 0 at the horizon).
    pub high: f32,
    /// The colour of the air, and how thick it is; none on a comet, but for a little gas.
    pub air: Vec3,
    pub thick: f32,
    /// Straight up from the ground, in the axes of the system.
    pub up: Vec3,
    /// The light now comes from the whole sky rather than from the star: set by what drives the
    /// light, once it has gone out (`graphics.rs`).
    pub by_sky: bool,
}

impl Default for Daylight {
    fn default() -> Self {
        Daylight {
            ground: false,
            high: 1.0,
            air: Vec3::ONE,
            thick: 0.0,
            up: Vec3::Y,
            by_sky: false,
        }
    }
}

fn band(x: f32, low: f32, high: f32) -> f32 {
    let t = ((x - low) / (high - low)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl Daylight {
    /// How much of the day there is: 0 at night, 1 with the star well up.
    pub fn day(&self) -> f32 {
        if self.ground {
            band(self.high, -0.14, 0.2)
        } else {
            1.0
        }
    }

    /// Whether the star has set, and the sky alone lights.
    pub fn night(&self) -> bool {
        self.ground && self.high < -0.09
    }

    /// How much of the star's light comes down to the ground (or of the sky's, at night).
    pub fn direct(&self) -> f32 {
        if !self.ground {
            return 1.0;
        }
        if self.night() {
            return 0.075 * band(-self.high, 0.09, 0.24);
        }
        // Without air, it is full as soon as it is up.
        let clear = band(self.high, -0.015, 0.03);
        let hazy = band(self.high, -0.08, 0.3) * 0.82 + band(self.high, 0.25, 0.8) * 0.18;
        clear + (hazy - clear) * (self.thick * 1.6).min(1.0)
    }

    /// The colour of that light, against the star's own.
    pub fn tone(&self) -> Vec3 {
        if !self.ground {
            return Vec3::ONE;
        }
        if self.night() {
            return Vec3::new(0.55, 0.68, 1.0);
        }
        // Low, it loses what the air scatters: warm under a blue sky, cold under a red one.
        let low = (1.0 - band(self.high, 0.0, 0.42)) * (self.thick * 1.3).min(1.0);
        let lost = self.air / self.air.max_element().max(0.01);
        let left = Vec3::ONE - lost * 0.88 * low;
        let left = left / left.max_element().max(0.05);
        // (And whatever the air, an evening is a little golden.)
        left * Vec3::ONE.lerp(Vec3::new(1.0, 0.78, 0.52), low * 0.6)
    }

    /// The light that comes from all around on the ground, against what it is by day, and its
    /// colour: the sky's by day, blue at night.
    pub fn around(&self) -> (f32, Vec3) {
        let day = self.day();
        let sky = Vec3::ONE.lerp(self.air / self.air.max_element().max(0.01), 0.34);
        let night = Vec3::new(0.5, 0.62, 1.0);
        // At dusk, a little of the glow on the horizon.
        let dusk = band(self.high, -0.2, 0.0) * (1.0 - band(self.high, 0.05, 0.35));
        let warm = Vec3::new(1.0, 0.74, 0.68);
        let color = night
            .lerp(sky, day)
            .lerp(warm, dusk * 0.6 * self.thick.min(1.0));
        (0.52 + 0.48 * day, color)
    }
}

fn look_up(
    time: Res<Time>,
    session: Res<Session>,
    cosmos: Res<Cosmos>,
    mut day: ResMut<Daylight>,
    flown: Query<&Ship, With<Helmed>>,
    walkers: Query<&Footing, With<Player>>,
    star: Query<&crate::space::WorldPos, With<crate::system::LightFrom>>,
) {
    let frame = match flown.single() {
        Ok(ship) if ship.warp.is_some() => None,
        Ok(ship) => Some(ship.frame),
        Err(_) => walkers.single().ok().map(|f| f.frame),
    };
    let site = match frame {
        Some(frame @ Frame::Ground { body, .. }) => cosmos.nav.body(body).map(|b| (frame, b)),
        _ => None,
    };
    let (Some((frame, (system, body, terrain))), Ok(star)) = (site, star.single()) else {
        day.ground = false;
        return;
    };
    let (at, turn) = cosmos.nav.frame_at(frame, session.universe_time(&time));
    let up = dquat(turn) * Vec3::Y;
    let to_star = (star.0 - dvec(at)).as_vec3().normalize_or(up);
    day.ground = true;
    day.up = up;
    day.high = to_star.dot(up);
    let system = cosmos.nav.system(system);
    let air = match body {
        Body::Planet(i) => crate::atmosphere::air_of(&system.planets[i]),
        // (Of the moons, none has air here.)
        Body::Moon(_) => None,
    };
    (day.air, day.thick) = match air {
        Some((color, thick, _)) if !terrain.small => (Vec3::from_array(color), thick),
        _ => (Vec3::ONE, 0.0),
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(high: f32) -> Daylight {
        Daylight {
            ground: true,
            high,
            air: Vec3::new(0.28, 0.55, 1.0),
            thick: 1.3,
            ..default()
        }
    }

    /// From noon to midnight, no jump: neither in the light nor in its colour.
    #[test]
    fn dusk_comes_slowly() {
        let mut last = at(1.0);
        for k in 1..=2_000 {
            let now = at(1.0 - k as f32 * 0.001);
            assert!((now.direct() - last.direct()).abs() < 0.02, "{}", now.high);
            let (a, b) = (now.around(), last.around());
            assert!((a.0 - b.0).abs() < 0.02 && a.1.distance(b.1) < 0.03);
            // (Its colour may change at once when there is none of it.)
            if now.direct() > 0.01 {
                assert!(now.tone().distance(last.tone()) < 0.03, "{}", now.high);
            }
            last = now;
        }
        assert!(at(1.0).direct() > 0.98 && at(-0.09).direct() < 0.01);
        assert!(at(-1.0).around().0 > 0.45, "one can still play at night");
        // Low under a blue sky, it is warm.
        let low = at(0.1).tone();
        assert!(low.x > low.z * 1.5, "{low}");
    }
}
