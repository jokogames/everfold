//! What nears the speed of light, as physics has it. In ultra-boost a ship crosses a system in
//! some tens of seconds: of its own time. Its speed never reaches that of light; it is time that
//! goes slower aboard than outside, the more so the nearer it comes (that is how the light years
//! of a second-long trip add up). So what the ship covers in a second of its own is w = γv, and
//! its true speed v = w/√(1 + w²/c²), always under c.
//!
//! And the sky changes, as it would: aberration gathers the stars ahead (at 99 % of light, half the
//! sky in the eight degrees before the nose), and their light is bluer and brighter there, redder
//! and fainter aside, until it goes out.

use bevy::math::DVec3;
use bevy::prelude::*;
use mmo_protocol::nav::Way;

use crate::ship::{Helmed, Ship};
use crate::space::Cosmos;
use crate::{Screen, Session};

pub const LIGHT: f64 = 299_792_458.0;

/// The sky is drawn as at this share of light's speed at most: nearer still, all of it would be
/// one blinding point.
const MOST: f32 = 0.99;

pub struct RelativityPlugin;

impl Plugin for RelativityPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Rush>().add_systems(
            PostUpdate,
            rush.before(crate::space::place_around_origin)
                .run_if(in_state(Screen::Playing)),
        );
    }
}

/// How the ship one flies goes, for all that light changes with it.
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct Rush {
    /// Which way, and the share of light's speed the sky is drawn at.
    pub way: Vec3,
    pub beta: f32,
    /// What it covers in a second of its own time, metres.
    pub covers: f64,
    /// The time gone outside since the ultra-boost began, seconds, and when that was.
    pub outside: f64,
    began: Option<f64>,
}

/// The true speed of what covers so many metres in a second of its own time.
pub fn speed(covers: f64) -> f64 {
    covers / (1.0 + (covers / LIGHT).powi(2)).sqrt()
}

/// How many seconds go by outside in one of its own.
pub fn stretch(covers: f64) -> f64 {
    (1.0 + (covers / LIGHT).powi(2)).sqrt()
}

impl Rush {
    fn gamma(&self) -> f32 {
        1.0 / (1.0 - self.beta * self.beta).sqrt()
    }

    /// Where something is seen that is that way when one is at rest; and how much its light is
    /// shifted (over 1 to the blue).
    pub fn seen(&self, way: Vec3) -> (Vec3, f32) {
        if self.beta < 1e-4 {
            return (way, 1.0);
        }
        let mu = way.dot(self.way);
        let shift = self.gamma() * (1.0 + self.beta * mu);
        let ahead = (mu + self.beta) / (1.0 + self.beta * mu);
        let aside = (way - self.way * mu) / shift;
        ((self.way * ahead + aside).normalize_or(way), shift)
    }

    /// Which way something truly is that one sees that way.
    pub fn truly(&self, way: Vec3) -> Vec3 {
        Rush {
            beta: self.beta,
            way: -self.way,
            ..default()
        }
        .seen(way)
        .0
    }

    /// Where a body is drawn, from where it is about the ship: that way, and so far that it is as
    /// wide as it looks.
    pub fn placed(&self, at: Vec3, radius: f32) -> Vec3 {
        let far = at.length();
        // (What goes along with the ship stays put.)
        if self.beta < 1e-4 || far < 2_000.0 {
            return at;
        }
        let (way, shift) = self.seen(at / far);
        way * (far * shift).max(radius * 1.2)
    }

    /// For the shaders: the way times the share of light's speed.
    pub fn uniform(&self) -> Vec4 {
        (self.way * self.beta).extend(0.0)
    }
}

fn rush(
    time: Res<Time>,
    session: Res<Session>,
    cosmos: Res<Cosmos>,
    flown: Query<&Ship, With<Helmed>>,
    mut rush: ResMut<Rush>,
) {
    let warp = (flown.single().ok())
        .and_then(|ship| ship.warp)
        .filter(|w| w.way == Way::Boost);
    let Some(warp) = warp else {
        if rush.began.is_some() {
            *rush = Rush::default();
        }
        return;
    };
    let now = session.universe_time(&time);
    let at = |t: f64| DVec3::from_array(cosmos.nav.warp_position(&warp, t).0);
    // (The planets go round meanwhile: their way is not the ship's, but it is nothing.)
    let moved = (at(now + 0.05) - at(now - 0.05)) * 10.0;
    if rush.began != Some(warp.start) {
        *rush = Rush {
            began: Some(warp.start),
            ..default()
        };
    }
    rush.covers = moved.length();
    rush.way = moved.normalize_or(rush.way.as_dvec3()).as_vec3();
    rush.beta = ((speed(rush.covers) / LIGHT) as f32).min(MOST);
    rush.outside += f64::from(time.delta_secs()) * stretch(rush.covers);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(beta: f32) -> Rush {
        Rush {
            way: Vec3::NEG_Z,
            beta,
            ..default()
        }
    }

    #[test]
    fn nothing_goes_faster_than_light() {
        for covers in [10.0, 1.0e6, LIGHT, LIGHT * 40.0, LIGHT * 3_000.0] {
            assert!(speed(covers) < LIGHT, "{covers}");
        }
        assert!((speed(1_000.0) - 1_000.0).abs() < 1e-3);
        assert!((speed(LIGHT) / LIGHT - 0.5f64.sqrt()).abs() < 1e-9);
        // So much covered in its own time is so much of the time outside.
        let covers = LIGHT * 100.0;
        assert!((speed(covers) * stretch(covers) - covers).abs() < 1.0);
    }

    #[test]
    fn the_sky_gathers_ahead_and_comes_back() {
        let rush = at(0.99);
        // What was right aside is eight degrees off the nose.
        let (seen, shift) = rush.seen(Vec3::X);
        assert!((seen.angle_between(Vec3::NEG_Z).to_degrees() - 8.1).abs() < 0.1);
        assert!((shift - 7.09).abs() < 0.02);
        assert!(rush.seen(Vec3::NEG_Z).1 > 14.0 && rush.seen(Vec3::Z).1 < 0.072);
        for way in [
            Vec3::X,
            Vec3::new(0.3, -0.5, 0.8),
            Vec3::new(0.1, 0.9, -0.2),
        ] {
            let way = way.normalize();
            let back = rush.truly(rush.seen(way).0);
            assert!(back.distance(way) < 1e-3, "{way} {back}");
        }
        assert_eq!(at(0.0).seen(Vec3::Y), (Vec3::Y, 1.0));
        // One's own ship is not moved.
        assert_eq!(rush.placed(Vec3::Y * 30.0, 0.0), Vec3::Y * 30.0);
    }
}
