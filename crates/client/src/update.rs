//! Updates of an installed game (Windows, Linux, macOS): the installers are made with Velopack, and
//! so are the updates. Each GitHub release carries the packages and one feed per platform
//! (`releases.<channel>.json`). The game updates itself as it starts: before the menu it looks
//! there, downloads a newer version if there is one, its progress shown, and starts again in it.
//! Escape (or the button) goes on to the game at once: the download then ends behind it, and
//! Velopack puts the version in place at the next start. With no answer within [`PATIENCE`], as
//! without a network, the game goes on.
//!
//! A game that was not installed (the plain executable, `cargo run`) has nothing to update and
//! looks for nothing. The browser game is always the deployed one.

use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex, OnceLock};

use bevy::prelude::*;
use velopack::sources::{FileSource, GithubSource};
use velopack::{UpdateCheck, UpdateManager, VelopackApp, VelopackAsset};

use crate::Screen;
use crate::lang::t;
use crate::menu::Held;
use crate::ui::{self, ACCENT, BRIGHT, SOFT};

const REPOSITORY: &str = "https://github.com/jokogames/everfold";
/// The environment variable holding a folder to update from instead of the releases, to try an
/// update without publishing one: the packages and their feed.
const UPDATES_FOLDER: &str = "MMO_UPDATES";
/// How long the game waits to hear whether there is a newer version, seconds.
const PATIENCE: f32 = 4.0;

/// Whether this run was started by the updater, having just put a version in place: it does not do
/// so again by itself, so a version that would not go in cannot restart the game for ever.
static JUST_UPDATED: OnceLock<bool> = OnceLock::new();

/// Velopack's own moments, before anything else: when the installer, the updater or the
/// uninstaller runs the game with its own arguments, it does what they ask and exits; on a normal
/// start it puts in place an update downloaded the time before. First thing `main` does.
pub fn on_launch() {
    // (Velopack takes the variable away.)
    let _ = JUST_UPDATED.set(std::env::var_os("VELOPACK_RESTART").is_some());
    VelopackApp::build().run();
}

/// How far the look for an update has come, written by its thread.
#[derive(Clone, Default)]
enum Look {
    /// Not an installed game, up to date, or it failed: nothing to wait for.
    #[default]
    Over,
    Asking,
    /// The version on its way, and how much of it is here, in hundredths.
    Downloading(String, i16),
    /// Downloaded.
    Ready(Box<VelopackAsset>),
}

#[derive(Resource, Clone, Default)]
struct Found(Arc<Mutex<Look>>);

impl Found {
    fn look(&self) -> Look {
        self.0.lock().map_or(Look::Over, |look| look.clone())
    }

    fn set(&self, look: Look) {
        if let Ok(mut slot) = self.0.lock() {
            *slot = look;
        }
    }
}

/// `shown`: a download that far along, for a picture of it; nothing is looked for.
pub struct UpdatePlugin {
    pub shown: Option<i16>,
}

impl Plugin for UpdatePlugin {
    fn build(&self, app: &mut App) {
        let found = Found::default();
        if let Some(percent) = self.shown {
            found.set(Look::Downloading("9.9.9".into(), percent));
        } else {
            let told = found.clone();
            let spawned = std::thread::Builder::new()
                .name("update".into())
                .spawn(move || told.set(newer(&told).map_or(Look::Over, Look::Ready)));
            if let Err(error) = spawned {
                warn!("could not start looking for an update: {error}");
            }
        }
        app.insert_resource(found)
            .init_resource::<Skipped>()
            .add_systems(Update, update_first.run_if(in_state(Screen::Menu)))
            .add_systems(OnExit(Screen::Menu), leave);
    }
}

fn manager() -> Result<UpdateManager, velopack::Error> {
    match std::env::var_os(UPDATES_FOLDER) {
        Some(folder) => UpdateManager::new(FileSource::new(folder), None, None),
        None => UpdateManager::new(GithubSource::new(REPOSITORY, None, false), None, None),
    }
}

/// The newer version there is, downloaded.
fn newer(found: &Found) -> Option<Box<VelopackAsset>> {
    let manager = match manager() {
        Ok(manager) => manager,
        // Not installed: nothing to update.
        Err(error) => {
            debug!("not looking for updates: {error}");
            return None;
        }
    };
    found.set(Look::Asking);
    let update = match manager.check_for_updates() {
        Ok(UpdateCheck::UpdateAvailable(update)) => update,
        Ok(_) => {
            info!("up to date ({})", manager.get_current_version_as_string());
            return None;
        }
        Err(error) => {
            warn!("could not look for an update: {error}");
            return None;
        }
    };
    let version = update.TargetFullRelease.Version.clone();
    found.set(Look::Downloading(version.clone(), 0));
    let (sender, percents) = channel();
    let (told, name) = (found.clone(), version.clone());
    // (It ends once the download lets go of the other end.)
    let telling = std::thread::spawn(move || {
        for percent in percents {
            told.set(Look::Downloading(name.clone(), percent));
        }
    });
    let downloaded = manager.download_updates(&update, Some(sender));
    telling.join().ok();
    if let Err(error) = downloaded {
        warn!("could not download version {version}: {error}");
        return None;
    }
    info!("version {version} is ready");
    Some(Box::new(update.TargetFullRelease))
}

/// The player goes on without waiting.
#[derive(Resource, Default)]
struct Skipped(bool);

#[derive(Component)]
struct Curtain;
#[derive(Component)]
struct Said;
#[derive(Component)]
struct Bar;
#[derive(Component)]
struct PlayNow;

/// What is asked of the player meanwhile.
enum Wait {
    No,
    For(String, i16),
    Restart(Box<VelopackAsset>),
}

fn wait(look: Look, waited: f32, skipped: bool) -> Wait {
    match look {
        _ if skipped => Wait::No,
        Look::Asking if waited < PATIENCE => Wait::For(
            t(
                "Looking for a newer version",
                "Recherche d'une version plus récente",
            )
            .into(),
            0,
        ),
        Look::Asking | Look::Over => Wait::No,
        Look::Downloading(version, percent) => Wait::For(
            format!(
                "{} {version}  ·  {percent} %",
                t("Updating to", "Mise à jour vers")
            ),
            percent,
        ),
        Look::Ready(update) => Wait::Restart(update),
    }
}

/// Before the menu: a newer version looked for, downloaded, and the game started again in it.
#[allow(clippy::too_many_arguments)]
fn update_first(
    mut commands: Commands,
    found: Res<Found>,
    keys: Res<ButtonInput<KeyCode>>,
    time: Res<Time<Real>>,
    mut held: ResMut<Held>,
    mut skipped: ResMut<Skipped>,
    mut waited: Local<f32>,
    curtains: Query<Entity, With<Curtain>>,
    pressed: Query<&Interaction, With<PlayNow>>,
    mut said: Query<&mut Text, With<Said>>,
    mut bars: Query<&mut Node, With<Bar>>,
) {
    skipped.0 |= JUST_UPDATED.get().copied().unwrap_or(false)
        || (held.0 && keys.just_pressed(KeyCode::Escape))
        || pressed.iter().any(|p| *p == Interaction::Pressed);
    let look = found.look();
    if matches!(look, Look::Asking) {
        *waited += time.delta_secs();
    }
    let (words, percent) = match wait(look, *waited, skipped.0) {
        Wait::For(words, percent) => (words, percent),
        Wait::No => {
            held.0 = false;
            for curtain in &curtains {
                commands.entity(curtain).despawn();
            }
            return;
        }
        Wait::Restart(update) => {
            // (Tried once: were it to fail, the game goes on.)
            skipped.0 = true;
            restart_into(&update);
            return;
        }
    };
    held.0 = true;
    if curtains.is_empty() {
        draw_curtain(&mut commands);
    }
    for mut text in &mut said {
        ui::set_text(&mut text, &words);
    }
    for mut bar in &mut bars {
        bar.width = Val::Percent(f32::from(percent.clamp(0, 100)));
    }
}

fn draw_curtain(commands: &mut Commands) {
    commands
        .spawn((
            Curtain,
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                row_gap: Val::Px(16.0),
                ..default()
            },
            crate::loading::sky(),
            GlobalZIndex(30),
            bevy::ui::FocusPolicy::Block,
        ))
        .with_children(|root| {
            root.spawn(crate::menu::poster(t(
                "The game brings itself up to date.",
                "Le jeu se met à jour.",
            )));
            root.spawn((Said, ui::label("", 15.0, 500, BRIGHT)));
            root.spawn((
                Node {
                    width: Val::Px(360.0),
                    max_width: Val::Vw(80.0),
                    height: Val::Px(4.0),
                    border_radius: BorderRadius::MAX,
                    ..default()
                },
                BackgroundColor(ui::REST),
            ))
            .with_children(|track| {
                track.spawn((
                    Bar,
                    Node {
                        width: Val::Percent(0.0),
                        height: Val::Percent(100.0),
                        border_radius: BorderRadius::MAX,
                        ..default()
                    },
                    BackgroundColor(ACCENT),
                ));
            });
            root.spawn((
                PlayNow,
                Button,
                Node {
                    column_gap: Val::Px(8.0),
                    align_items: AlignItems::Center,
                    padding: UiRect::axes(Val::Px(14.0), Val::Px(8.0)),
                    border_radius: ui::corners(12.0),
                    ..default()
                },
                BackgroundColor(ui::QUIET),
            ))
            .with_children(|button| {
                button.spawn(ui::key(t("Esc", "Échap")));
                button.spawn(ui::label(
                    t("Play now", "Jouer tout de suite"),
                    14.0,
                    500,
                    SOFT,
                ));
            });
        });
}

/// (On the way to the game by any other way: the version is put in place at the next start.)
fn leave(
    mut commands: Commands,
    mut held: ResMut<Held>,
    mut skipped: ResMut<Skipped>,
    curtains: Query<Entity, With<Curtain>>,
) {
    (held.0, skipped.0) = (false, true);
    for curtain in &curtains {
        commands.entity(curtain).despawn();
    }
}

/// Hands over to Velopack, which closes the game, puts the new version in place and starts it with
/// the same arguments.
fn restart_into(update: &VelopackAsset) {
    let handed = manager().and_then(|manager| {
        manager.apply_updates_and_restart_with_args(update, std::env::args_os().skip(1))
    });
    if let Err(error) = handed {
        warn!("could not restart into version {}: {error}", update.Version);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_waits_for_an_answer_not_for_ever() {
        let waits = |look, waited, skipped| matches!(wait(look, waited, skipped), Wait::For(..));
        assert!(waits(Look::Asking, 0.0, false));
        assert!(!waits(Look::Asking, PATIENCE, false), "no network");
        assert!(!waits(Look::Over, 0.0, false), "not installed");
        assert!(waits(Look::Downloading("1.2.3".into(), 40), 60.0, false));
        assert!(!waits(Look::Downloading("1.2.3".into(), 40), 0.0, true));
        let ready = || Look::Ready(Box::default());
        assert!(matches!(wait(ready(), 0.0, false), Wait::Restart(_)));
        assert!(matches!(wait(ready(), 0.0, true), Wait::No), "once");
    }
}
