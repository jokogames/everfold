//! The light in the geodes: what lines them glows a little, in its own colour, once their rock is
//! drawn. Only the nearest are lit.

use bevy::prelude::*;
use mmo_protocol::minerals::Mineral;
use mmo_protocol::nav::{conjugate, rotate};
use mmo_protocol::orbit;

use super::{Digs, Plotted};
use crate::Screen;
use crate::player::Player;

pub struct CrystalsPlugin;

impl Plugin for CrystalsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, glow.run_if(in_state(Screen::Playing)));
    }
}

/// So many are lit at most, and no farther than this, metres.
const MOST: usize = 3;
const FAR: f32 = 34.0;

/// The light of the geode whose middle is there.
#[derive(Component)]
struct Glow(Vec3);

/// The colour a mineral gives to light.
pub fn tint(mineral: Mineral) -> Color {
    let [r, g, b] = mineral.look().color;
    let most = r.max(g).max(b).max(0.05);
    // (Never quite one colour: the rock round it is still seen as rock.)
    let [r, g, b] = [r, g, b].map(|c| 0.25 + 0.75 * c / most);
    Color::linear_rgb(r, g, b)
}

fn glow(
    mut commands: Commands,
    time: Res<Time>,
    digs: Res<Digs>,
    players: Query<&Transform, With<Player>>,
    lit: Query<(Entity, &Glow)>,
    mut next: Local<f32>,
) {
    // (Nothing here is in a hurry.)
    *next -= time.delta_secs();
    if *next > 0.0 {
        return;
    }
    *next = 0.4;
    let mut wanted: Vec<(f32, Vec3, f32, Mineral)> = Vec::new();
    if let (Some(world), Ok(player)) = (&digs.world, players.single()) {
        for plot in digs.plots.values() {
            let Plotted::There(plot) = plot else {
                continue;
            };
            for geode in plot.dug.rock.geodes().iter().filter(|_| plot.ready) {
                let out = plot.dug.rock.from_centre(geode.at);
                let at = rotate(conjugate(world.turn), orbit::sub(out, world.foot));
                let at = Vec3::from_array(at.map(|v| v as f32));
                let far = at.distance(player.translation);
                if far < FAR {
                    wanted.push((far, at, geode.wide as f32, geode.mineral));
                }
            }
        }
    }
    wanted.sort_by(|a, b| a.0.total_cmp(&b.0));
    wanted.truncate(MOST);
    let mut there = Vec::new();
    for (entity, glow) in &lit {
        if wanted.iter().any(|w| w.1.distance(glow.0) < 0.5) {
            there.push(glow.0);
        } else {
            commands.entity(entity).try_despawn();
        }
    }
    let Some(root) = digs.root() else {
        return;
    };
    for (_, at, wide, mineral) in wanted {
        if there.iter().any(|t| t.distance(at) < 0.5) {
            continue;
        }
        commands.spawn((
            ChildOf(root),
            Glow(at),
            PointLight {
                color: tint(mineral),
                intensity: 5_000.0 * wide * wide,
                range: wide * 2.2,
                radius: wide * 0.2,
                shadow_maps_enabled: false,
                ..default()
            },
            Transform::from_translation(at),
        ));
    }
}
