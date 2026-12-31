//! What is heard: the music, what goes on without a break (engines, wind, the station's hum) and
//! what happens once (a step, a click, a landing). The sounds are made by `synth.rs` when the game
//! starts, one at a time in the background; each is heard once it is ready.
//!
//! Nothing else in the game calls for a sound: this listens to what the game shows, and follows. M
//! turns the music off, then everything, then all back on; the choice is kept. As long as nothing
//! is heard, the screen says so, and how to hear again.

mod places;
mod synth;

use std::collections::HashMap;

use bevy::audio::{AddAudioSource, AudioSink, AudioSinkPlayback, Volume};
use bevy::input::keyboard::Key;
use bevy::prelude::*;
use bevy::tasks::{AsyncComputeTaskPool, Task, block_on};
use mmo_protocol::nav::{AIR_TOP, Frame, Way};

use self::synth::Clip;
use crate::hud::{Toast, Toasts};
use crate::journal::Journal;
use crate::lang::t;
use crate::memory;
use crate::player::{Footing, Player};
use crate::ship::{Helm, Helmed, Ship};
use crate::space::Cosmos;
use crate::travel::{Autopilot, NavPanel};
use crate::ui::{ACCENT, Icon};
use crate::{InGame, Screen, Session};

pub struct SoundPlugin {
    /// Nothing is played, only told on the console: a test run makes no noise.
    pub silent: bool,
}

impl Plugin for SoundPlugin {
    fn build(&self, app: &mut App) {
        let kept = memory::sound().and_then(|s| s.parse().ok());
        app.add_audio_source::<Clip>()
            .insert_resource(Heard {
                silent: self.silent,
                choice: kept.unwrap_or_default(),
            })
            .init_resource::<Sounds>()
            .add_systems(Update, (make, choose, start_loops, clicks, tidy))
            .add_systems(
                Update,
                (steps, flight, places::ambience, events, fights)
                    .run_if(in_state(Screen::Playing).and_then(crate::loading::loaded)),
            )
            .add_systems(OnEnter(Screen::Playing), spawn_mute)
            .add_systems(
                Update,
                (
                    say_mute.run_if(in_state(Screen::Playing)),
                    warn_mute.run_if(resource_added::<crate::loading::Arrived>),
                ),
            )
            .add_systems(PostUpdate, level);
    }
}

/// What the player wants to hear.
#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub enum Choice {
    #[default]
    All,
    NoMusic,
    Nothing,
}

impl std::str::FromStr for Choice {
    type Err = ();

    fn from_str(s: &str) -> Result<Self, ()> {
        match s.trim() {
            "all" => Ok(Choice::All),
            "no-music" => Ok(Choice::NoMusic),
            "nothing" => Ok(Choice::Nothing),
            _ => Err(()),
        }
    }
}

#[derive(Resource, Default)]
pub struct Heard {
    silent: bool,
    choice: Choice,
}

impl Heard {
    pub fn choice(&self) -> Choice {
        self.choice
    }

    /// From now on, and in the next games.
    pub fn choose(&mut self, choice: Choice) {
        self.choice = choice;
        memory::keep_sound(match choice {
            Choice::All => "all",
            Choice::NoMusic => "no-music",
            Choice::Nothing => "nothing",
        });
    }

    /// Whether the music (or the rest) is turned off, whatever its volume.
    pub fn off(&self, music: bool) -> bool {
        match self.choice {
            Choice::All => false,
            Choice::NoMusic => music,
            Choice::Nothing => true,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Sound {
    StepDeck(u8),
    StepGround(u8),
    Landing,
    /// A pick on rock.
    Strike(u8),
    /// Gas out of its pocket, rock cracking, rock falling, a blow to the suit.
    Burst,
    Crack,
    Fall,
    Alarm,
    /// A pulse sent through the rock.
    Ping,
    // A fight: guns, a beam, a missile leaving, what a shield and a hull take, a ship's end, a
    // missile's eye on its target.
    Gun,
    Beam,
    Missile,
    OnShield,
    OnHull,
    Blast,
    Locked,
    Click,
    Open,
    Close,
    Chime,
    AutopilotOn,
    AutopilotOff,
    PowerUp,
    PowerDown,
    Touchdown,
    Leap,
    FallBack,
    // Without a break, as loud as the moment asks.
    Engine,
    Fire,
    Rush,
    Wind,
    Station,
    Laser,
    Chords,
    Bells,
    Line,
    // Of the places (see `places.rs`): made only once they are asked for.
    Breeze,
    Leaves,
    Insects,
    Surf,
    Drips,
    Hollow,
    Glass,
    Spores,
    Ice,
    Embers,
    Stones,
    Halls,
    Breath,
    Night,
    Call(u8),
    Rumble,
    Pebbles,
    Clank,
}

use Sound::*;

/// In the order they are made: what is heard first, first.
const ALL: [Sound; 42] = [
    Click,
    Chords,
    StepDeck(0),
    StepDeck(1),
    StepDeck(2),
    Station,
    Open,
    Close,
    Landing,
    AutopilotOn,
    AutopilotOff,
    Chime,
    PowerUp,
    PowerDown,
    Engine,
    Fire,
    Bells,
    Leap,
    Rush,
    FallBack,
    Wind,
    Touchdown,
    StepGround(0),
    StepGround(1),
    StepGround(2),
    Strike(0),
    Strike(1),
    Strike(2),
    Crack,
    Fall,
    Burst,
    Alarm,
    Ping,
    Laser,
    Gun,
    OnShield,
    OnHull,
    Beam,
    Missile,
    Locked,
    Blast,
    Line,
];

const LOOPS: [Sound; 9] = [
    Engine, Fire, Rush, Wind, Station, Laser, Chords, Bells, Line,
];

impl Sound {
    fn make(self) -> Clip {
        match self {
            StepDeck(k) => synth::step_deck(k.into()),
            StepGround(k) => synth::step_ground(k.into()),
            Strike(k) => synth::strike(k.into()),
            Burst => synth::burst(),
            Crack => synth::crack(),
            Fall => synth::fall(),
            Alarm => synth::alarm(),
            Ping => synth::ping(),
            Gun => synth::gun(),
            Beam => synth::beam(),
            Missile => synth::missile(),
            OnShield => synth::on_shield(),
            OnHull => synth::on_hull(),
            Blast => synth::blast(),
            Locked => synth::locked(),
            Landing => synth::landing(),
            Click => synth::click(),
            Open => synth::panel(true),
            Close => synth::panel(false),
            Chime => synth::chime(),
            AutopilotOn => synth::autopilot(true),
            AutopilotOff => synth::autopilot(false),
            PowerUp => synth::power(true),
            PowerDown => synth::power(false),
            Touchdown => synth::touchdown(),
            Leap => synth::leap(),
            FallBack => synth::fall_back(),
            Engine => synth::engine(),
            Fire => synth::fire(),
            Rush => synth::rush(),
            Wind => synth::wind(),
            Station => synth::station(),
            Laser => synth::laser(),
            Chords => synth::chords(),
            Bells => synth::bells(),
            Line => synth::line(),
            Breeze => synth::nature::breeze(),
            Leaves => synth::nature::leaves(),
            Insects => synth::nature::insects(),
            Surf => synth::nature::surf(),
            Drips => synth::nature::drips(),
            Hollow => synth::nature::hollow(),
            Glass => synth::nature::glass(),
            Spores => synth::nature::spores(),
            Ice => synth::nature::ice(),
            Embers => synth::nature::embers(),
            Stones => synth::nature::stones(),
            Halls => synth::nature::halls(),
            Breath => synth::nature::breath(),
            Night => synth::nature::night(),
            Call(k) => synth::nature::call(k),
            Rumble => synth::nature::rumble(),
            Pebbles => synth::nature::pebbles(),
            Clank => synth::nature::clank(),
        }
    }

    fn music(self) -> bool {
        matches!(self, Chords | Bells | Line)
    }
}

#[derive(Resource, Default)]
struct Sounds {
    ready: HashMap<Sound, Handle<Clip>>,
    making: Option<(Sound, Task<Clip>)>,
    /// How loud each loop is wanted now, and how fast it plays.
    wanted: HashMap<Sound, (f32, f32)>,
    /// Asked for once, and not made yet.
    asked: Vec<Sound>,
}

/// One sound at a time, in the background.
fn make(mut sounds: ResMut<Sounds>, mut clips: ResMut<Assets<Clip>>) {
    if let Some((name, task)) = &mut sounds.making {
        if !task.is_finished() {
            return;
        }
        let name = *name;
        let clip = clips.add(block_on(task));
        sounds.ready.insert(name, clip);
        sounds.making = None;
    }
    // What is always needed, then what the place asks for.
    let wanted = |n: &Sound| sounds.wanted.get(n).is_some_and(|(loud, _)| *loud > 0.0);
    let next = (ALL.iter())
        .chain(places::HERE.iter().filter(|n| wanted(n)))
        .chain(&sounds.asked)
        .find(|n| !sounds.ready.contains_key(n))
        .copied();
    if let Some(next) = next {
        let task = AsyncComputeTaskPool::get().spawn(async move { next.make() });
        sounds.making = Some((next, task));
    }
}

/// A sound heard once, since when.
#[derive(Component)]
struct Once(f64);

/// One that goes on, and how loud it is now.
#[derive(Component)]
struct Loop(Sound, f32);

/// What plays a sound once.
#[derive(bevy::ecs::system::SystemParam)]
struct Speaker<'w, 's> {
    commands: Commands<'w, 's>,
    sounds: ResMut<'w, Sounds>,
    heard: Res<'w, Heard>,
    graphics: Res<'w, crate::graphics::Graphics>,
    time: Res<'w, Time>,
}

impl Speaker<'_, '_> {
    fn play(&mut self, name: Sound, loud: f32) {
        self.play_at(name, loud, 1.0);
    }

    /// At another pitch than its own.
    fn play_at(&mut self, name: Sound, loud: f32, pitch: f32) {
        if self.heard.silent {
            println!("sound: {name:?} at {loud:.2}");
            return;
        }
        let loud = loud * self.graphics.loudness(false);
        if self.heard.choice == Choice::Nothing || loud == 0.0 {
            return;
        }
        let clip = self.sounds.ready.get(&name).cloned();
        if clip.is_none() && !ALL.contains(&name) && !self.sounds.asked.contains(&name) {
            // (Not heard this time.)
            self.sounds.asked.push(name);
        }
        if let Some(clip) = clip {
            self.commands.spawn((
                Once(self.time.elapsed_secs_f64()),
                AudioPlayer(clip),
                PlaybackSettings::DESPAWN
                    .with_volume(Volume::Linear(loud))
                    .with_speed(pitch),
            ));
        }
    }
}

/// Where there is nothing to play on, what should have been heard is let go of.
fn tidy(
    mut commands: Commands,
    time: Res<Time>,
    waiting: Query<(Entity, &Once), Without<AudioSink>>,
) {
    let now = time.elapsed_secs_f64();
    for (entity, once) in &waiting {
        if now - once.0 > 2.0 {
            commands.entity(entity).despawn();
        }
    }
}

fn start_loops(
    mut commands: Commands,
    sounds: Res<Sounds>,
    heard: Res<Heard>,
    playing: Query<&Loop>,
) {
    if heard.silent {
        return;
    }
    for name in LOOPS.into_iter().chain(places::HERE) {
        if let Some(clip) = sounds.ready.get(&name)
            && !playing.iter().any(|l| l.0 == name)
        {
            // (The clip itself goes round: it is played once, without an end.)
            commands.spawn((
                Loop(name, 0.0),
                AudioPlayer(clip.clone()),
                PlaybackSettings::ONCE.with_volume(Volume::Linear(0.0)),
            ));
        }
    }
}

/// The loops come and go, never at once.
fn level(
    time: Res<Time>,
    sounds: Res<Sounds>,
    heard: Res<Heard>,
    graphics: Res<crate::graphics::Graphics>,
    mut playing: Query<(&mut Loop, &mut AudioSink)>,
) {
    for (mut playing, mut sink) in &mut playing {
        let (loud, speed) = sounds.wanted.get(&playing.0).copied().unwrap_or((0.0, 1.0));
        let loud = if heard.off(playing.0.music()) {
            0.0
        } else {
            loud * graphics.loudness(playing.0.music())
        };
        let pace = if playing.0.music() { 0.6 } else { 3.0 };
        let k = 1.0 - (-pace * time.delta_secs()).exp();
        playing.1 += (loud - playing.1) * k;
        // What is not heard costs nothing.
        if playing.1 < 0.002 && loud == 0.0 {
            if !sink.is_paused() {
                sink.pause();
            }
            continue;
        }
        if sink.is_paused() {
            sink.play();
        }
        sink.set_volume(Volume::Linear(playing.1));
        sink.set_speed(speed);
    }
}

/// Beside the version: that nothing is heard, a choice kept from one game to the next.
#[derive(Component)]
struct Mute;
/// What it says, and the key that changes it.
#[derive(Component)]
struct MuteWords;
#[derive(Component)]
struct MuteKey;

const INK: Color = Color::srgb(0.12, 0.08, 0.05);

fn spawn_mute(mut commands: Commands) {
    commands.spawn((
        InGame,
        Mute,
        Visibility::Hidden,
        Pickable::IGNORE,
        // (Dark on light, unlike all the rest: it is not to be missed.)
        BackgroundColor(crate::ui::WARM),
        Node {
            position_type: PositionType::Absolute,
            left: crate::ui::by(104.0, 74.0),
            bottom: Val::Px(6.0),
            align_items: AlignItems::Center,
            column_gap: Val::Px(8.0),
            padding: UiRect::axes(Val::Px(12.0), Val::Px(4.0)),
            border_radius: crate::ui::corners(9.0),
            ..default()
        },
        children![
            (MuteWords, crate::ui::label("", 16.0, 700, INK)),
            (
                MuteKey,
                crate::ui::Cap(false),
                Node {
                    padding: UiRect::horizontal(Val::Px(7.0)),
                    border_radius: crate::ui::corners(5.0),
                    ..default()
                },
                BackgroundColor(INK),
                children![crate::ui::label("", 14.0, 700, crate::ui::WARM)],
            ),
        ],
    ));
}

/// Why nothing at all is heard, when that is so, and the key to press about it.
fn nothing_heard(
    heard: &Heard,
    graphics: &crate::graphics::Graphics,
) -> Option<(&'static str, &'static str)> {
    if heard.choice == Choice::Nothing {
        Some((t("Sound off", "Son coupé"), "M"))
    } else if [false, true].map(|music| graphics.loudness(music)) == [0.0; 2] {
        Some((t("Volume at zero", "Volume à zéro"), "O"))
    } else {
        None
    }
}

/// Said on arrival too: the choice was made in another game, and is easily forgotten.
fn warn_mute(
    heard: Res<Heard>,
    graphics: Res<crate::graphics::Graphics>,
    toasts: Option<ResMut<Toasts>>,
) {
    if let (Some((words, key)), Some(mut toasts)) = (nothing_heard(&heard, &graphics), toasts) {
        toasts.say(Toast {
            icon: Icon::Keys,
            kicker: t("SOUND", "SON"),
            // (No keys on a phone: the settings, there.)
            title: match key {
                _ if crate::touch::on() => words.into(),
                "M" => t(
                    "Sound off: press M to hear again",
                    "Son coupé : appuyez sur M pour le remettre",
                )
                .into(),
                _ => t(
                    "Volume at zero: press O for the settings",
                    "Volume à zéro : appuyez sur O pour les paramètres",
                )
                .into(),
            },
            color: crate::ui::WARM,
        });
    }
}

fn say_mute(
    heard: Res<Heard>,
    graphics: Res<crate::graphics::Graphics>,
    mut signs: Query<&mut Visibility, With<Mute>>,
    words: Query<Entity, With<MuteWords>>,
    keys: Query<&Children, With<MuteKey>>,
    mut texts: Query<&mut Text>,
) {
    let why = nothing_heard(&heard, &graphics);
    for mut seen in &mut signs {
        seen.set_if_neq(crate::ui::shown(why.is_some()));
    }
    let Some((said, key)) = why else {
        return;
    };
    let caps = keys.iter().flat_map(|c| c.iter()).map(|e| (e, key));
    for (entity, text) in words.iter().map(|e| (e, said)).chain(caps) {
        if let Ok(mut old) = texts.get_mut(entity) {
            crate::ui::set_text(&mut old, text);
        }
    }
}

/// M, as it is written on the keyboard.
fn choose(
    keys: Res<ButtonInput<Key>>,
    typing: Res<crate::typing::Typing>,
    screen: Res<State<Screen>>,
    mut heard: ResMut<Heard>,
    mut sounds: ResMut<Sounds>,
    toasts: Option<ResMut<Toasts>>,
) {
    // The music is there in the menu already.
    for (name, loud) in [(Chords, 0.3), (Bells, 0.13), (Line, 0.09)] {
        sounds.wanted.entry(name).or_insert((loud, 1.0));
    }
    if *screen.get() != Screen::Playing {
        for name in LOOPS.iter().chain(&places::HERE).filter(|n| !n.music()) {
            sounds.wanted.remove(name);
        }
        return;
    }
    let pressed = |m: &str| keys.just_pressed(Key::Character(m.into()));
    // (An m typed in a search is only a letter.)
    if typing.0.is_some() || !pressed("m") && !pressed("M") {
        return;
    }
    let (choice, said) = match heard.choice {
        Choice::All => (Choice::NoMusic, t("Music off", "Musique coupée")),
        Choice::NoMusic => (Choice::Nothing, t("All sound off", "Tout le son est coupé")),
        Choice::Nothing => (
            Choice::All,
            t("Sound and music on", "Son et musique activés"),
        ),
    };
    heard.choose(choice);
    if let Some(mut toasts) = toasts {
        toasts.say(Toast {
            icon: Icon::Keys,
            kicker: t("SOUND", "SON"),
            title: said.into(),
            color: ACCENT,
        });
    }
}

/// Whatever is pressed.
fn clicks(mut player: Speaker, pressed: Query<&Interaction, Changed<Interaction>>) {
    if pressed.iter().any(|i| *i == Interaction::Pressed) {
        player.play(Click, 0.35);
    }
}

/// The player's own feet: a step every so many metres, on metal or on the ground.
fn steps(
    mut player: Speaker,
    time: Res<Time>,
    players: Query<(&Player, &Footing)>,
    helm: Option<Res<Helm>>,
    mut gone: Local<(f32, u8)>,
    mut fall: Local<f32>,
) {
    let Ok((body, footing)) = players.single() else {
        return;
    };
    if helm.is_some_and(|h| h.ship.is_some()) {
        *fall = 0.0;
        return;
    }
    let outside = !footing.frame.has_deck();
    if body.grounded && *fall < -3.0 {
        player.play(Landing, (-*fall / 14.0).clamp(0.2, 0.7));
        gone.0 = 0.0;
    }
    *fall = if body.grounded { 0.0 } else { body.velocity.y };
    let speed = body.velocity.xz().length();
    if !body.grounded || speed < 0.5 {
        return;
    }
    gone.0 += speed * time.delta_secs();
    // Longer strides at a run.
    let stride = 0.9 + speed * 0.17;
    if gone.0 > stride {
        gone.0 = 0.0;
        gone.1 = (gone.1 + 1) % 3;
        let loud = 0.14 + (speed * 0.02).min(0.14);
        let step = if outside {
            StepGround(gone.1)
        } else {
            StepDeck(gone.1)
        };
        player.play(step, loud);
    }
}

/// The ship flown, the air outside, the station: how loud each is now. And the music, which leaves
/// more room where there is more to hear.
#[allow(clippy::too_many_arguments)]
fn flight(
    time: Res<Time>,
    session: Res<Session>,
    cosmos: Res<Cosmos>,
    (helm, kit): (Res<Helm>, Res<crate::dig::tool::Kit>),
    suit: Res<crate::suit::Suit>,
    flown: Query<&Ship, With<Helmed>>,
    players: Query<&Footing, With<Player>>,
    mut sounds: ResMut<Sounds>,
) {
    let mut want = |name: Sound, loud: f32, speed: f32| {
        sounds.wanted.insert(name, (loud, speed));
    };
    let universe = session.universe_time(&time);
    let ship = flown.single().ok();
    let warp = ship.and_then(|s| s.warp);
    let grounded = |f: Frame| matches!(f, Frame::Ground { .. });
    let landed = ship.is_some_and(|s| s.warp.is_none() && grounded(s.frame));
    let on_world = landed || (ship.is_none() && players.iter().any(|f| grounded(f.frame)));
    let aboard = ship.is_none() && !on_world && !suit.on;

    let speed = helm.velocity.length();
    let cruise = (speed / mmo_protocol::rules::CRUISE_SPEED).min(1.0);
    let fast = ((speed - mmo_protocol::rules::CRUISE_SPEED)
        / (mmo_protocol::rules::MAX_SHIP_SPEED - mmo_protocol::rules::CRUISE_SPEED))
        .clamp(0.0, 1.0);
    // Down through the air, or up: the nearer the ground, the thicker it is.
    let airless = |site| match site {
        Frame::Ground { body, .. } => (cosmos.nav.body(body)).is_some_and(|(_, _, t)| t.small),
        _ => false,
    };
    let air = warp
        .filter(|w| !matches!(w.way, Way::Land { site } | Way::Climb { site } if airless(site)))
        .and_then(|w| cosmos.nav.altitude(&w, universe))
        .map_or(0.0, |high| {
            let depth = (1.0 - high / AIR_TOP).clamp(0.0, 1.0) as f32;
            depth * depth * (0.35 + 0.65 * ((high as f32) / 3_000.0).clamp(0.0, 1.0))
        });
    let boosted = warp.is_some_and(|w| w.way == Way::Boost);
    let on_rails = warp.is_some() && !boosted;
    match ship {
        None => {
            want(Engine, 0.0, 1.0);
            // The suit's thrusters, heard through it: small ones.
            want(Fire, 0.12 * suit.thrust, 1.6);
        }
        Some(_) if landed => {
            want(Engine, 0.1, 0.8);
            want(Fire, 0.0, 1.0);
        }
        Some(_) if on_rails => {
            want(Engine, 0.34, 1.1);
            want(Fire, 0.1 + 0.3 * air, 0.9);
        }
        Some(_) => {
            want(
                Engine,
                0.16 + 0.2 * cruise,
                0.85 + 0.3 * cruise + 0.35 * fast,
            );
            want(Fire, 0.04 * cruise + 0.3 * fast, 0.9 + 0.3 * fast);
        }
    }
    // (A portal's passage makes no sound: the user's wish.)
    let rushing = boosted;
    want(Rush, if rushing { 0.5 } else { 0.0 }, 1.0);
    // (On the ground, what is heard is the place's: see `places.rs`.)
    let wind = if on_world { 0.0 } else { 0.75 * air };
    // (Gas rushing into the scoop, by how thick it is.)
    let scoop = helm.scooping.map_or(0.0, |(_, rate)| 0.2 + 0.1 * rate);
    let wind = wind.max(scoop);
    want(Wind, wind, 1.0 + 0.5 * air);
    want(Station, if aboard { 0.14 } else { 0.0 }, 1.0);
    let burns = kit.at_it && kit.tool == Some(mmo_protocol::dig::Tool::Laser);
    let loud = match (helm.mining, burns) {
        (true, _) => 0.3,
        (_, true) => 0.2,
        _ => 0.0,
    };
    want(Laser, loud, if burns { 1.35 } else { 1.0 });
    let room = if rushing || on_rails { 0.65 } else { 1.0 };
    want(Chords, 0.3 * room, 1.0);
    // On a world, the bells are nearly alone.
    want(Bells, if on_world { 0.2 } else { 0.13 * room }, 1.0);
    want(Line, if aboard { 0.05 } else { 0.1 * room }, 1.0);
}

/// A fight: what the war counted since the last frame, each once however many there were.
fn fights(
    mut player: Speaker,
    time: Res<Time>,
    war: Res<crate::war::War>,
    mut before: Local<Option<[u32; 8]>>,
    mut quiet: Local<[f64; 8]>,
) {
    let was = before.replace(war.heard);
    let Some(was) = was else {
        return;
    };
    let now = time.elapsed_secs_f64();
    // (In the order of `Heard`; and seconds before the same is heard again.)
    let told = [
        (Gun, 0.32, 0.05),
        (Beam, 0.22, 0.1),
        (Missile, 0.5, 0.1),
        (OnShield, 0.35, 0.07),
        (OnHull, 0.5, 0.07),
        (Blast, 0.8, 0.12),
        (Locked, 0.35, 0.3),
        (Gun, 0.07, 0.13),
    ];
    for (k, (sound, loud, pause)) in told.into_iter().enumerate() {
        if war.heard[k] > was[k] && now >= quiet[k] {
            quiet[k] = now + pause;
            player.play(sound, loud);
        }
    }
}

/// What was so at the last frame.
#[derive(Default)]
struct Before {
    panels: [bool; 3],
    done: Option<f64>,
    engaged: bool,
    flying: bool,
    warp: Option<Way>,
    hold: u32,
    struck: u32,
    below: [u32; 4],
    failing: bool,
    pings: u32,
    bettered: u32,
    started: bool,
}

/// What happens once.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn events(
    mut player: Speaker,
    journal: Option<Res<Journal>>,
    panel: Res<NavPanel>,
    autopilot: Res<Autopilot>,
    (helm, kit, descent, scanner, tools): (
        Res<Helm>,
        Res<crate::dig::tool::Kit>,
        Res<crate::dig::descent::Descent>,
        Res<crate::dig::scanner::Scanner>,
        Res<crate::dig::workshop::Tools>,
    ),
    flown: Query<&Ship, With<Helmed>>,
    mut before: Local<Before>,
) {
    let ship = flown.single().ok();
    let is = Before {
        panels: [
            panel.open,
            journal.as_ref().is_some_and(|j| j.open),
            tools.open,
        ],
        done: journal.and_then(|j| j.done_at),
        engaged: autopilot.engaged(),
        flying: helm.ship.is_some(),
        warp: ship.and_then(|s| s.warp).map(|w| w.way),
        hold: ship.map_or(0, |s| s.hold),
        struck: kit.given,
        below: descent.heard,
        failing: descent.failing(),
        pings: scanner.sent,
        bettered: tools.bettered,
        started: true,
    };
    let was = std::mem::replace(&mut *before, is);
    let is = &*before;
    if !was.started {
        return;
    }
    for (was, is) in was.panels.into_iter().zip(is.panels) {
        if was != is {
            player.play(if is { Open } else { Close }, 0.4);
        }
    }
    if is.done != was.done && is.done.is_some() {
        player.play(Chime, 0.6);
    }
    if is.engaged != was.engaged {
        let arrived = !is.engaged && autopilot.notice.is_some() && !is.flying;
        player.play(
            match (is.engaged, arrived) {
                (true, _) => AutopilotOn,
                (false, true) => Chime,
                (false, false) => AutopilotOff,
            },
            0.4,
        );
    }
    if is.flying != was.flying {
        player.play(if is.flying { PowerUp } else { PowerDown }, 0.5);
    }
    if is.warp != was.warp {
        match (was.warp, is.warp) {
            (_, Some(Way::Boost)) => player.play(Leap, 0.75),
            (_, Some(Way::Climb { .. })) => player.play(PowerUp, 0.7),
            (Some(Way::Boost), None) => player.play(FallBack, 0.6),
            (Some(Way::Land { .. }), None) => player.play(Touchdown, 0.8),
            _ => {}
        }
    }
    if is.struck != was.struck && kit.tool == Some(mmo_protocol::dig::Tool::Pick) {
        player.play(Strike((is.struck % 3) as u8), 0.5);
    }
    for (k, (sound, loud)) in [(Burst, 0.8), (Crack, 0.7), (Fall, 0.8), (Alarm, 0.4)]
        .into_iter()
        .enumerate()
    {
        if is.below[k] > was.below[k] {
            player.play(sound, loud);
        }
    }
    if is.pings > was.pings {
        player.play(Ping, 0.5);
    }
    if is.bettered > was.bettered {
        player.play(Chime, 0.6);
    }
    if is.failing && !was.failing {
        player.play(Alarm, 0.5);
    }
    // The hold unloaded.
    if was.hold > 0 && is.hold == 0 && is.flying && was.flying {
        player.play(Chime, 0.5);
    }
}

#[cfg(test)]
mod tests {
    use bevy::state::app::StatesPlugin;

    use super::*;

    #[test]
    fn an_m_typed_in_a_search_leaves_the_sound_alone() {
        memory::turn_off();
        let mut app = App::new();
        app.add_plugins(StatesPlugin)
            .insert_state(Screen::Playing)
            .insert_resource(Heard {
                silent: true,
                choice: Choice::All,
            })
            .init_resource::<Sounds>()
            .init_resource::<ButtonInput<Key>>()
            .init_resource::<crate::typing::Typing>()
            .add_systems(Update, choose);
        let field = app.world_mut().spawn_empty().id();
        app.world_mut()
            .resource_mut::<ButtonInput<Key>>()
            .press(Key::Character("m".into()));
        app.world_mut().resource_mut::<crate::typing::Typing>().0 = Some(field);
        app.update();
        assert!(app.world().resource::<Heard>().choice == Choice::All);
        // The same key, with no field open, is the game's.
        app.world_mut().resource_mut::<crate::typing::Typing>().0 = None;
        app.update();
        assert!(app.world().resource::<Heard>().choice == Choice::NoMusic);
        // The sign on screen, off then on.
        app.init_resource::<crate::graphics::Graphics>();
        app.world_mut().run_system_cached(spawn_mute).unwrap();
        app.world_mut()
            .resource_mut::<Heard>()
            .choose(Choice::Nothing);
        app.world_mut().run_system_cached(say_mute).unwrap();
        let mut signs = app.world_mut().query_filtered::<&Visibility, With<Mute>>();
        assert!(signs.iter(app.world()).all(|v| *v == Visibility::Inherited));
        let mut texts = app.world_mut().query::<&Text>();
        assert!(texts.iter(app.world()).any(|text| text.0 == "M"));
    }
}
