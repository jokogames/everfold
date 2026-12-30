//! No lamp comes on nor goes out at once: the light of the places one goes through changes slowly.
//! What is kindled ([`Lamp`]) gathers its light over [`TIME`], and loses it as slowly.

use bevy::prelude::*;

/// Seconds from dark to full, and back.
const TIME: f32 = 1.2;

pub struct LampsPlugin;

impl Plugin for LampsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, burn);
    }
}

/// On a [`PointLight`] made dark: how strong it is once lit, and whether it is to be.
#[derive(Component)]
pub struct Lamp {
    pub full: f32,
    pub on: bool,
}

impl Lamp {
    pub fn lit(full: f32) -> Self {
        Lamp { full, on: true }
    }

    pub fn out(full: f32) -> Self {
        Lamp { full, on: false }
    }

    /// Its strength after so many seconds.
    fn after(&self, now: f32, dt: f32) -> f32 {
        let step = self.full * dt / TIME;
        if self.on {
            (now + step).min(self.full)
        } else {
            (now - step).max(0.0)
        }
    }
}

fn burn(time: Res<Time>, mut lamps: Query<(&Lamp, &mut PointLight, &mut Visibility)>) {
    // (A long frame is no reason for a jump.)
    let dt = time.delta_secs().min(0.05);
    for (lamp, mut light, mut seen) in &mut lamps {
        let next = lamp.after(light.intensity, dt);
        if next != light.intensity {
            light.intensity = next;
        }
        // One that gives no light costs nothing.
        seen.set_if_neq(crate::ui::shown(next > 0.0));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lamp_is_never_lit_nor_out_at_once() {
        let mut lamp = Lamp::lit(1_000.0);
        let mut now = 0.0;
        let mut frames = 0;
        while now < lamp.full {
            let next = lamp.after(now, 0.016);
            assert!(next > now && next - now < 20.0);
            now = next;
            frames += 1;
        }
        assert!((70..80).contains(&frames), "{frames}");
        lamp.on = false;
        assert!(lamp.after(now, 0.016) > 980.0);
        assert_eq!(lamp.after(5.0, 0.016), 0.0);
    }
}
