//! The game played alone (`--features solo`): the galaxy is in the game itself, kept in the
//! browser, and lives between two frames. Nothing goes over the network.

use std::path::Path;
use std::sync::Mutex;

use bevy::platform::time::Instant;
use bevy::prelude::*;
use mmo_protocol::ClientMessage;
use mmo_server::solo::Solo;

use super::NetEvent;
use crate::Screen;
use crate::hud::{Toast, Toasts};
use crate::lang::t;
use crate::ui::{Icon, WARM};

/// Where the galaxy is kept: in the page's storage, in a browser.
const KEPT_IN: &str = if cfg!(target_arch = "wasm32") {
    "project-mmo"
} else {
    "data"
};

/// Bots that live there, on a computer and on a phone: a server has 72, but it has nothing to draw.
const BOTS: usize = 12;
const BOTS_PHONE: usize = 5;

enum Galaxy {
    /// Not made yet, for so many frames: the menu first shows that one is boarding.
    Asked {
        name: String,
        frames: u32,
    },
    There(Box<Solo>),
    Gone,
}

/// The galaxy, while someone plays.
#[derive(Resource)]
pub struct Connection {
    galaxy: Mutex<Galaxy>,
    since: Instant,
}

impl Connection {
    pub fn open(_address: String, name: String) -> Self {
        Self {
            galaxy: Mutex::new(Galaxy::Asked { name, frames: 3 }),
            since: Instant::now(),
        }
    }

    pub fn send(&self, message: ClientMessage) {
        if let Galaxy::There(solo) = &mut *self.galaxy.lock().expect("never poisoned") {
            solo.say(message);
        }
    }

    /// Lets the galaxy live until now, and gives everything that was said since the last call.
    pub fn drain(&self) -> Vec<NetEvent> {
        let now = self.since.elapsed().as_secs_f64();
        let mut galaxy = self.galaxy.lock().expect("never poisoned");
        match &mut *galaxy {
            Galaxy::There(solo) => {
                solo.live(now);
                solo.heard().into_iter().map(NetEvent::Message).collect()
            }
            Galaxy::Asked { frames, .. } if *frames > 0 => {
                *frames -= 1;
                Vec::new()
            }
            Galaxy::Asked { name, .. } => {
                let bots = if crate::touch::a_phone() {
                    BOTS_PHONE
                } else {
                    BOTS
                };
                match Solo::begin(Path::new(KEPT_IN), name, bots, now) {
                    Ok(solo) => {
                        *galaxy = Galaxy::There(Box::new(solo));
                        Vec::new()
                    }
                    Err(error) => {
                        *galaxy = Galaxy::Gone;
                        vec![NetEvent::Lost(format!(
                            "{} {error:#}",
                            t(
                                "The galaxy could not be opened:",
                                "La galaxie n'a pas pu être ouverte :"
                            )
                        ))]
                    }
                }
            }
            Galaxy::Gone => Vec::new(),
        }
    }

    fn unkept(&self) -> Option<String> {
        match &*self.galaxy.lock().expect("never poisoned") {
            Galaxy::There(solo) => solo.unkept().map(str::to_string),
            _ => None,
        }
    }
}

pub struct SoloPlugin;

impl Plugin for SoloPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, warn_of_unkept.run_if(in_state(Screen::Playing)));
    }
}

/// Says it once, when the browser would not keep the game.
fn warn_of_unkept(
    connection: Option<Res<Connection>>,
    mut toasts: ResMut<Toasts>,
    mut said: Local<bool>,
) {
    let Some(why) = connection.and_then(|c| c.unkept()) else {
        *said = false;
        return;
    };
    if !std::mem::replace(&mut *said, true) {
        warn!("the galaxy is not kept: {why}");
        toasts.say(Toast {
            icon: Icon::Info,
            kicker: t("NOT KEPT", "NON GARDÉE"),
            title: t(
                "This browser is not keeping your game: it will be lost when the page closes.",
                "Ce navigateur ne garde pas votre partie : elle sera perdue en fermant la page.",
            )
            .into(),
            color: WARM,
        });
    }
}
