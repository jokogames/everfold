//! `--capture <file.png>`: connects, waits a moment in the game, saves a screenshot and quits.
//! For checking what the game looks like without anyone at the keyboard. `--scenario` sets the
//! scene:
//!
//! - `arrival`: the picture at 1.6 s, with the objective's message and the journal's notice.
//! - `port`: the player further in the hangar, looking along the ships.
//! - `resume`: nothing done: wherever the player of that name was left.
//! - `sky`: the view tilted up, at the night sky over the deck.
//! - `journal`: the journal open; `places`: the navigation open, on foot.
//! - `build`: build mode, the Compas over the promenade, a small column of gold set before it.
//! - `small`: build mode at the finest, before two globes of the same size: in cells, and in voxels
//!   four times smaller.
//! - `logic`: build mode, before a row of logic voxels linked together and a door, its activator
//!   turned on (all taken away again on the server just before the picture).
//!   `logic-near`: close by, a second row over it left unlinked, the lasers firing up.
//! - `laser`: a ship in the hangar before a pulling laser (`laser-push`: a pushing one); how far
//!   it went is printed.
//! - `drone`: a mining drone set in the hangar and turned on, followed on its round: a picture at
//!   each step (`<file>-<step>.png`), the last once it is back and unloaded; what of the station
//!   it went through is printed.
//! - `ship`: a small ship started with the Compas on the first pad and built voxel by voxel, then
//!   seen from the deck.
//! - `launch`: the player runs the guided way to their shuttle and takes its controls: the
//!   picture as it leaves the hangar by itself.
//! - `mine`: the same, then the shuttle carried to the asteroid's face (here only), its laser on.
//! - `trip`: nothing but a right click on the first bookmark: the autopilot takes the player from
//!   where they stand to the ground there. A picture at each step (`<file>-<step>.png`), the last
//!   once the autopilot is off.
//!   `trip:<beacon>` goes to another place (`trip:0` home, from a world's ground), by its number
//!   or a part of its English name.
//!   `trip:andromeda0` and on: the places of Andromeda the navigation proposes;
//!   `trip:galaxy5818`, the one of a near galaxy, by its number.
//! - `platform` (`--name Special`): Special's platform: a picture (`<file>-<step>.png`) from where
//!   one arrives, from over it, and at each experiment, its activators turned.
//! - `views:<file>`: one picture (`<file>-<name>.png`) from each view a file lists (see `views`).
//! - `war:<beacon>`: to a front (`fronts::FRONTS`), enlisted on its first side, then into the battle:
//!   whom the weapons are for is flown to and shot at for `MMO_FIGHT` seconds (60); told each second.
//! - `from:x,y,z,yaw,pitch`: the station seen from a point outside.
//! - `ground`: for a player left on a world, a run of some 60 m over it.
//! - `board`: the player walks (runs) the guided way from the arrival point to the ship; how long
//!   it took and whether the quest was done are printed. The picture is taken at the ship.
//!
//! `--watch <file.png>`, with any of them: every frame is compared with the ones before and after
//! it; what shows, or is gone, for one frame only (a blink, a flash) is printed, and the frame
//! saved as `<file>-blink<n>.png`, the one before it as `<file>-blink<n>-before.png`.
//!
//! `MMO_EVERY=<seconds>` in the environment, with any of them: a picture (`<file>-<n>.png`) every
//! so often too, and with `MMO_PRESS=<seconds>:<key>,...`, keys pressed at those moments (F9 for a
//! right click in the middle of the view; `AIM=<yaw>/<pitch>`; `SPACE` and `LET`, the jump key held and let go; `PUT`, `TAKE` and `BACK`, to build, with `--touch`: no mouse to take).

use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured, save_to_disk};
use mmo_protocol::ClientMessage;
use mmo_protocol::modes::MODES;

use crate::journal::Journal;
use crate::player::{Autopilot, CameraRig, Player};
use crate::station::Deck;
use crate::travel::Phase;
use crate::{Screen, Session};

#[derive(Resource)]
pub struct Capture(pub Option<String>);

#[derive(Resource)]
pub struct CaptureScenario {
    pub name: Option<String>,
    pub step: u32,
}

type ShipsInScene<'w, 's> = Query<
    'w,
    's,
    (
        &'static crate::ship::Ship,
        &'static mut crate::voxel::VoxelBody,
        &'static Transform,
    ),
    (Without<Player>, Without<crate::station::Insides>),
>;

/// What a scenario needs of the ships: the connection, the controls.
#[derive(bevy::ecs::system::SystemParam)]
struct Pilot<'w> {
    connection: Option<Res<'w, crate::net::Connection>>,
    helm: Option<ResMut<'w, crate::ship::Helm>>,
    travel: Option<ResMut<'w, crate::travel::Autopilot>>,
    cosmos: Res<'w, crate::space::Cosmos>,
    panel: ResMut<'w, crate::travel::NavPanel>,
    passage: Res<'w, crate::travel::Passage>,
}

/// Where a travel scenario goes: the beacon, by its English name.
fn destination(scenario: &str) -> &str {
    match scenario {
        s if s.starts_with("cloud:") => &s[6..],
        s if s.starts_with("war:") => &s[4..],
        "warp" | "portal" | "stop" | "stopped" => "Jupiter's portal",
        "saturn" | "suit-saturn" => "Saturn",
        "leap" => "Sirius",
        _ => "Proxima Centauri",
    }
}

/// What to open over the picture (`--show`): `settings:<page>`, `materials:<family>` (build mode,
/// the catalogue open), `nav:<tab>[,<beacon>]` (0 the system, 1 the bookmarks, 2 the
/// stars, 3 the players, 4 the war; the beacon picked, else the first bookmark; `MMO_WHO` a player's card), `menu:x,y` or
/// `infos:x,y` (a right click there), `pause` (the menu of Escape), `market:<0 or 1>` (the
/// trading post within reach; 1 the auctions), `workshop` (where tools are bettered), `scan` (a pulse of
/// the scanner).
#[derive(Resource)]
pub struct Show(pub Option<String>);

/// Where to save the frames that blink (`--watch`).
#[derive(Resource)]
pub struct Watch(pub Option<String>);

/// A frame seen by the watch: when, a pixel in sixteen of it, their brightness, and the picture.
struct Seen {
    at: f64,
    light: Vec<u8>,
    image: Image,
}

#[derive(Resource, Default)]
struct Frames {
    last: std::collections::VecDeque<Seen>,
    /// The mean brightness when it was last printed.
    told: f32,
    blinks: usize,
}

/// `war:<beacon>`: once there, flies and shoots as a player would, with the same controls.
#[allow(clippy::too_many_arguments)]
fn fight(
    time: Res<Time>,
    mut scenario: ResMut<CaptureScenario>,
    connection: Option<Res<crate::net::Connection>>,
    cosmos: Res<crate::space::Cosmos>,
    war: Res<crate::war::War>,
    helm: Option<Res<crate::ship::Helm>>,
    mut input: ResMut<crate::ship::HelmInput>,
    mut buttons: ResMut<ButtonInput<MouseButton>>,
    mut mouse: ResMut<crate::player::Mouse>,
    flown: Query<(&crate::ship::Ship, &Transform), With<crate::ship::Helmed>>,
    others: Query<(&crate::ship::Ship, &Transform), Without<crate::ship::Helmed>>,
    (mut since, mut told): (Local<Option<f64>>, Local<f64>),
) {
    use mmo_protocol::fronts;
    if scenario.step != 7
        || !scenario
            .name
            .as_deref()
            .is_some_and(|n| n.starts_with("war:"))
    {
        return;
    }
    let now = time.elapsed_secs_f64();
    let (Ok((ship, at)), Some(helm)) = (flown.single(), helm) else {
        return;
    };
    if since.is_none()
        && let Some(front) = fronts::at(&cosmos.nav, ship.frame)
        && let Some(connection) = &connection
    {
        let side = Some(fronts::FRONTS[front].sides[0]);
        println!("fight: on front {front}, for {side:?}");
        connection.send(ClientMessage::Enlist { side });
    }
    let t = now - *since.get_or_insert(now);
    (mouse.taken, mouse.kept) = (true, true);
    let foe = others
        .iter()
        .filter(|(s, _)| {
            s.frame == ship.frame && !s.wrecked && crate::war::is_foe(s, &war.service, &cosmos)
        })
        .min_by(|a, b| {
            let far = |p: &Transform| p.translation.distance(at.translation);
            far(a.1).total_cmp(&far(b.1))
        });
    let place = foe.map_or(Vec3::from_array(fronts::MIDDLE), |f| f.1.translation);
    let far = place.distance(at.translation);
    let to = war.lead.filter(|_| far < 1_500.0).unwrap_or(place) - at.translation;
    let way = (at.rotation.inverse() * to).normalize_or(Vec3::NEG_Z);
    let behind = if way.z > 0.0 { 1.0 } else { 0.0 };
    let turn = Vec3::new(way.y * 2.5, -way.x * 2.5 - behind * way.x.signum(), 0.0);
    let ahead = if far > 220.0 { -1.0 } else { 0.4 };
    let hurry = far > 1_800.0 && way.z < -0.9;
    input.0 = Some((Vec3::new(0.0, 0.0, ahead), turn, hurry));
    let mut hold = |button, on: bool| {
        if on {
            buttons.press(button);
        } else {
            buttons.release(button);
        }
    };
    let bears = war.target.is_some() && way.z < -0.985 && far < 1_400.0;
    hold(MouseButton::Left, bears);
    hold(MouseButton::Right, war.lock >= 1.0);
    if now - *told > 1.0 {
        *told = now;
        let own = war.known.get(&ship.id).map(|k| k.now);
        let its = foe.and_then(|f| war.known.get(&f.0.id)).map(|k| k.now);
        println!(
            "fight: {t:.0} s, {far:.0} m, {:.0} m/s, {:.2} off, armed {}, target {}, lock {:.1}, \
             merit {}; own {own:.0?}; its {its:.0?}; {:.0} frames a second",
            helm.velocity.length(),
            way.z,
            helm.armed,
            war.target.is_some(),
            war.lock,
            war.service.merit,
            1.0 / time.delta_secs().max(1e-3),
        );
    }
    let long = std::env::var("MMO_FIGHT").ok().and_then(|v| v.parse().ok());
    if t > long.unwrap_or(60.0) {
        input.0 = None;
        scenario.step = 9;
    }
}

/// A pixel changed by so much, and back within so much, blinks; so many of them (a share of the
/// picture) make a blink worth telling.
const BLINK: u8 = 26;
const BACK: u8 = 9;
const BLINKING: f32 = 0.002;

fn watch_frames(
    mut commands: Commands,
    watched: Res<Watch>,
    time: Res<Time>,
    arrived: Res<crate::loading::Arrived>,
) {
    let at = time.elapsed_secs_f64() - arrived.0;
    if watched.0.is_none() || at < 1.0 {
        return;
    }
    commands.spawn(Screenshot::primary_window()).observe(
        move |shot: On<ScreenshotCaptured>, watched: Res<Watch>, mut frames: ResMut<Frames>| {
            let image = &shot.image;
            let Some(data) = &image.data else {
                return;
            };
            let light: Vec<u8> = data
                .chunks_exact(image.width() as usize * 4)
                .step_by(4)
                .flat_map(|line| line.as_chunks::<16>().0)
                .map(|p| ((u16::from(p[0]) + u16::from(p[1]) + u16::from(p[2])) / 3) as u8)
                .collect();
            let mean = light.iter().map(|v| f32::from(*v)).sum::<f32>() / light.len() as f32;
            if (mean - frames.told).abs() > 12.0 {
                println!("watch: at {at:.2} s, the picture's brightness is {mean:.0}");
                frames.told = mean;
            }
            frames.last.push_back(Seen {
                at,
                light,
                image: image.clone(),
            });
            if frames.last.len() < 3 {
                return;
            }
            let [before, now, after] = [0, 1, 2].map(|k| &frames.last[k]);
            let blinking = (before.light.iter().zip(&now.light).zip(&after.light))
                .filter(|((a, b), c)| a.abs_diff(**b) > BLINK && a.abs_diff(**c) < BACK)
                .count();
            let share = blinking as f32 / now.light.len() as f32;
            if share > BLINKING {
                println!(
                    "watch: a blink at {:.2} s, {:.1} % of the picture",
                    now.at,
                    share * 100.0
                );
                if frames.blinks < 12
                    && let Some(path) = &watched.0
                {
                    for (seen, what) in [(before, "-before"), (now, "")] {
                        let name = format!("-blink{}{what}.png", frames.blinks);
                        if let Ok(picture) = seen.image.clone().try_into_dynamic() {
                            picture.to_rgb8().save(path.replace(".png", &name)).ok();
                        }
                    }
                }
                frames.blinks += 1;
            }
            frames.last.pop_front();
        },
    );
}

pub struct CapturePlugin;

impl Plugin for CapturePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Frames>().add_systems(
            Update,
            watch_frames.run_if(in_state(Screen::Playing).and_then(crate::loading::loaded)),
        );
        app.add_systems(
            Update,
            (
                scenario,
                (trip, join),
                spacewalk,
                drone,
                fight.before(crate::space::Step::Physics),
                (platform, views).before(crate::space::Step::Physics),
                build_house,
                open_over,
                dig,
                bore,
                capture,
            )
                .run_if(in_state(Screen::Playing).and_then(crate::loading::loaded)),
        )
        .add_systems(
            // (Before all that listens to the keys.)
            PreUpdate,
            series.after(bevy::input::InputSystems).run_if(
                in_state(Screen::Menu)
                    .or_else(in_state(Screen::Playing).and_then(crate::loading::loaded)),
            ),
        )
        .add_systems(
            PreUpdate,
            point_at
                .after(bevy::ui::UiSystems::Focus)
                .after(crate::touch::Fingers),
        )
        .add_systems(
            PostUpdate,
            (watch, watch_drone)
                .after(crate::player::follow_camera)
                .before(TransformSystems::Propagate)
                .run_if(in_state(Screen::Playing)),
        );
    }
}

/// `dig:<pick|laser|look|tunnel|down|here|beam|watch>[:<seconds>]`: by the nearest lode (a named player already on its world),
/// digging into it for so long, the hole then looked at; or its mound only seen. `tunnel` walks on
/// into what it digs, `down` digs at its own feet: where one stands is printed.
#[allow(clippy::too_many_arguments)]
fn dig(
    time: Res<Time>,
    mut wanted: ResMut<CaptureScenario>,
    digs: Res<crate::dig::Digs>,
    rig: Option<ResMut<CameraRig>>,
    mut kit: ResMut<crate::dig::tool::Kit>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut players: Query<(&mut Player, &mut Transform)>,
    others: Query<&GlobalTransform, With<crate::others::Other>>,
    places: Query<&GlobalTransform, Without<crate::others::Other>>,
    mut began: Local<f64>,
) {
    use mmo_protocol::dig::Tool;
    let Some(asked) = wanted.name.clone().filter(|n| n.starts_with("dig:")) else {
        return;
    };
    let mut parts = asked.split(':').skip(1);
    let what = parts.next().unwrap_or("look");
    let long: f64 = parts.next().and_then(|v| v.parse().ok()).unwrap_or(9.0);
    let (Some(mut rig), Some(site), Ok((mut player, mut at))) =
        (rig, digs.site(), players.single_mut())
    else {
        return;
    };
    let now = time.elapsed_secs_f64();
    let here = at.translation;
    match wanted.step {
        0 => {
            let Some((lode, middle)) = digs
                .lodes
                .iter()
                .filter_map(|l| Some((l, Vec3::from_array(site.seen_from_here(l.frame)?.0))))
                .min_by(|a, b| a.1.distance(here).total_cmp(&b.1.distance(here)))
            else {
                return;
            };
            if what == "watch" {
                (*began, wanted.step) = (now + 3.0, 1);
                return;
            }
            if matches!(what, "here" | "beam") {
                let tool = if what == "here" {
                    Tool::Pick
                } else {
                    Tool::Laser
                };
                kit.tool = Some(tool);
                *began = now + 3.0;
                wanted.step = 1;
                return;
            }
            let off = if what == "look" { 6.5 } else { 1.2 };
            let stand = middle + Vec3::Z * (lode.wide as f32 + off);
            at.translation = stand.with_y(site.height(stand.x, stand.z));
            player.velocity = Vec3::ZERO;
            rig.distance = 0.0;
            rig.yaw = 0.0;
            rig.pitch = if what == "look" { -0.12 } else { -0.35 };
            println!("dig: {:?}", lode.minerals);
            kit.tool = match what {
                "pick" => Some(Tool::Pick),
                "laser" | "tunnel" | "down" => Some(Tool::Laser),
                _ => None,
            };
            *began = now + 5.0;
            wanted.step = 1;
        }
        // Digging, the view going round over a hole as wide as one's shoulders, and on into it.
        1 if now > *began => {
            let t = (now - *began) as f32;
            if f64::from(t) > long {
                kit.alone = false;
                keys.release(KeyCode::KeyW);
                rig.yaw = 0.0;
                rig.pitch = -0.3;
                wanted.step = 2;
                println!("dig: done, at {here:?}");
                return;
            }
            if what == "watch" {
                // At whoever is nearest, if anyone.
                let Some(Ok(root)) = digs.root().map(|e| places.get(e)) else {
                    return;
                };
                let back = root.affine().inverse();
                let off = (others.iter())
                    .map(|o| back.transform_point3(o.translation()) - here)
                    .min_by(|a, b| a.length().total_cmp(&b.length()));
                if let Some(off) = off {
                    rig.yaw = (-off.x).atan2(-off.z);
                    rig.pitch = (off.y - 0.4).atan2(off.xz().length());
                }
                return;
            }
            kit.alone = what != "look";
            let round = t * 2.3;
            if matches!(what, "here" | "beam") {
                // Straight on, then overhead.
                rig.pitch = if t < 14.0 { -0.05 } else { 0.95 };
                rig.pitch += (round * 0.73).cos() * 0.12;
                return;
            }
            rig.yaw = round.sin() * 0.3;
            rig.pitch = -0.3 + (round * 0.73).cos() * 0.32;
            match what {
                "tunnel" => {
                    rig.pitch = -0.2 + (round * 1.9).cos() * 0.5;
                    keys.press(KeyCode::KeyW);
                }
                "down" => {
                    rig.yaw = round * 1.3;
                    rig.pitch = -1.25 + (round * 0.4).cos() * 0.2;
                }
                _ => {}
            }
            if t % 2.0 < time.delta_secs() {
                println!("dig: at {here:.2?}");
            }
        }
        _ => {}
    }
}

/// `bore:<seconds>`: at the controls of a ship by an asteroid or a comet, flown down to its nearest
/// lode, dug for so long.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn bore(
    time: Res<Time>,
    mut wanted: ResMut<CaptureScenario>,
    digs: Res<crate::dig::Digs>,
    helm: Option<ResMut<crate::ship::Helm>>,
    mut input: ResMut<crate::ship::HelmInput>,
    session: Res<crate::Session>,
    cosmos: Res<crate::space::Cosmos>,
    ships: Query<(&crate::ship::Ship, &Transform, &GlobalTransform), With<crate::ship::Helmed>>,
    placed: Query<&GlobalTransform>,
    mut began: Local<Option<f64>>,
    mut told: Local<f64>,
) {
    let Some(asked) = wanted.name.as_deref().and_then(|n| n.strip_prefix("bore:")) else {
        return;
    };
    let long: f64 = asked.parse().unwrap_or(8.0);
    let (Some(mut helm), Ok((ship, at, global))) = (helm, ships.single()) else {
        return;
    };
    if wanted.step > 0 {
        return;
    }
    let now = time.elapsed_secs_f64();
    let universe = session.universe_time(&time);
    let over = crate::dig::bore::over(&cosmos, ship.frame, at.translation, universe, 1.0e6);
    let Some(over) = over else {
        return;
    };
    // The way to the lode once its ground is known, else to the body's middle.
    let lode = digs.site().zip(digs.root()).and_then(|(site, root)| {
        let root = placed.get(root).ok()?;
        digs.lodes
            .iter()
            .filter_map(|l| {
                let at = Vec3::from_array(site.seen_from_here(l.frame)?.0);
                Some(root.transform_point(at) - global.translation())
            })
            .min_by(|a, b| a.length().total_cmp(&b.length()))
    });
    let parent = at.rotation * global.rotation().inverse();
    let (way, left) = match lode {
        Some(to) => (parent * to, to.length()),
        None => {
            let (origin, turn) = cosmos.nav.frame_at(ship.frame, universe);
            let middle = cosmos.system().planet_state(over.planet, universe).position;
            let turn = bevy::math::DQuat::from_array(turn).inverse();
            let from = crate::space::dvec(middle) - crate::space::dvec(origin);
            let to = (turn * from).as_vec3() - at.translation;
            (to, over.high() as f32)
        }
    };
    let up = way.any_orthonormal_vector();
    let looking = Transform::from_translation(at.translation).looking_to(way, up);
    helm.teleport = Some(looking);
    let near = lode.is_some() && left < 75.0;
    let push = if near {
        0.0
    } else {
        -(left / 400.0).clamp(0.2, 1.0)
    };
    input.0 = Some((Vec3::new(0.0, 0.0, push), Vec3::ZERO, left > 3_000.0));
    if now - *told > 4.0 {
        *told = now;
        println!(
            "bore: {:.0} m high, {left:.0} m left, lode {}",
            over.high(),
            lode.is_some()
        );
    }
    if near {
        let began = *began.get_or_insert(now);
        helm.fire = now - began > 3.0;
        if now - began > 3.0 + long {
            println!("bore: done");
            wanted.step = 9;
        }
    }
}

/// `MMO_TIP`: whatever has a tooltip whose title starts with this is pointed at, as by a mouse.
fn point_at(
    mut tips: Query<(&crate::tips::Tip, &InheritedVisibility, &mut Interaction)>,
    mut wanted: Local<Option<String>>,
) {
    let wanted = wanted.get_or_insert_with(|| std::env::var("MMO_TIP").unwrap_or_default());
    if wanted.is_empty() {
        return;
    }
    let found = (tips.iter_mut())
        .find(|(tip, seen, _)| seen.get() && tip.title().starts_with(wanted.as_str()));
    if let Some((.., mut interaction)) = found {
        interaction.set_if_neq(Interaction::Hovered);
    }
}

/// A picture every so often, and keys pressed at given moments (see above).
#[allow(clippy::too_many_arguments)]
fn series(
    time: Res<Time>,
    wanted: Res<Capture>,
    windows: Query<&Window>,
    windows_of: Query<(Entity, &Window)>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut context: ResMut<crate::context::Context>,
    mut commands: Commands,
    mut focus: ResMut<bevy::input_focus::InputFocus>,
    mut typed: MessageWriter<bevy::input::keyboard::KeyboardInput>,
    fields: Query<(Entity, &InheritedVisibility), With<crate::typing::Field>>,
    whales: Query<(&crate::sights::Relic, &GlobalTransform)>,
    cameras: Query<(&Camera, &GlobalTransform), With<crate::sky::MainCamera>>,
    mut wheel: MessageWriter<bevy::input::mouse::MouseWheel>,
    (mut buttons, mut mouse, mut rig): (
        ResMut<ButtonInput<MouseButton>>,
        ResMut<crate::player::Mouse>,
        Option<ResMut<CameraRig>>,
    ),
    (mut since, mut taken, mut pressed): (Local<Option<f64>>, Local<u32>, Local<usize>),
) {
    let now = time.elapsed_secs_f64();
    // (As if the window had the mouse: PUT and TAKE do nothing without it.)
    if std::env::var_os("MMO_HOLD").is_some() && !mouse.kept {
        (mouse.taken, mouse.kept) = (true, true);
    }
    let t = now - *since.get_or_insert(now);
    if let Some(every) = std::env::var("MMO_EVERY")
        .ok()
        .and_then(|v| v.parse::<f64>().ok())
        && let Some(path) = &wanted.0
        && t > every * f64::from(*taken + 1)
    {
        *taken += 1;
        commands
            .spawn(Screenshot::primary_window())
            .observe(save_to_disk(
                path.replace(".png", &format!("-{:02}.png", *taken)),
            ));
    }
    let Ok(list) = std::env::var("MMO_PRESS") else {
        return;
    };
    let next = list
        .split(',')
        .nth(*pressed)
        .and_then(|p| p.split_once(':'));
    if let Some((at, key)) = next
        && at.parse::<f64>().is_ok_and(|at| t > at)
    {
        *pressed += 1;
        println!("press: {key} at {t:.1} s");
        match key {
            "X" => keys.press(KeyCode::KeyX),
            "R" => {
                // (Let go of first: it is pressed twice.)
                keys.release(KeyCode::KeyR);
                keys.press(KeyCode::KeyR);
            }
            "E" | "V" => {
                let key = if key == "E" {
                    KeyCode::KeyE
                } else {
                    KeyCode::KeyV
                };
                keys.release(key);
                keys.press(key);
            }
            "K" => {
                keys.release(KeyCode::KeyK);
                keys.press(KeyCode::KeyK);
            }
            "G" => keys.press(KeyCode::KeyG),
            "B" => keys.press(KeyCode::KeyB),
            "C" => keys.press(KeyCode::KeyC),
            "L" => {
                keys.release(KeyCode::KeyL);
                keys.press(KeyCode::KeyL);
            }
            "U" => {
                keys.release(KeyCode::KeyU);
                keys.press(KeyCode::KeyU);
            }
            "LET" => keys.release(KeyCode::Space),
            // Three notches of the wheel.
            "IN" | "OUT" => {
                let Ok((window, _)) = windows_of.single() else {
                    return;
                };
                wheel.write(bevy::input::mouse::MouseWheel {
                    unit: bevy::input::mouse::MouseScrollUnit::Line,
                    x: 0.0,
                    y: if key == "IN" { 3.0 } else { -3.0 },
                    window,
                    phase: bevy::input::touch::TouchPhase::Moved,
                });
            }
            "P" => {
                keys.release(KeyCode::KeyP);
                keys.press(KeyCode::KeyP);
            }
            "W" => keys.press(KeyCode::KeyW),
            "-W" => keys.release(KeyCode::KeyW),
            // (Pressed anew: these may be asked for several times.)
            "Y" | "N" | "T" => {
                let key = match key {
                    "Y" => KeyCode::KeyY,
                    "N" => KeyCode::KeyN,
                    _ => KeyCode::KeyT,
                };
                keys.release(key);
                keys.press(key);
            }
            "J" => keys.press(KeyCode::KeyJ),
            "H" => keys.press(KeyCode::KeyH),
            "SPACE" => keys.press(KeyCode::Space),
            "F9" => context.asked = windows.single().ok().map(|w| w.size() * 0.5),
            // A right click on the nearest leviathan in view.
            "WHALE" => {
                let Ok((camera, eye)) = cameras.single() else {
                    return;
                };
                let seen = whales
                    .iter()
                    .filter(|(relic, _)| relic.whale.is_some())
                    .filter_map(|(_, at)| {
                        let at = at.translation();
                        let on = camera.world_to_viewport(eye, at).ok()?;
                        Some((eye.translation().distance(at), on))
                    })
                    .filter(|(_, on)| {
                        let size = windows.single().map_or(Vec2::ZERO, Window::size);
                        on.cmpgt(Vec2::ZERO).all() && on.cmplt(size).all()
                    })
                    .min_by(|a, b| a.0.total_cmp(&b.0));
                println!("whale: {seen:?}");
                context.asked = seen.map(|(_, on)| on);
            }
            // The first field in view: written in, then Ctrl+A, all as from a keyboard.
            "FIELD" => {
                if let Some((field, _)) = fields.iter().find(|(_, seen)| seen.get()) {
                    focus.set(field, bevy::input_focus::FocusCause::Pressed);
                }
            }
            "WRITE" | "CTRLA" => {
                use bevy::input::keyboard::{Key, KeyboardInput};
                let Ok((window, _)) = windows_of.single() else {
                    return;
                };
                let mut stroke = |code: KeyCode, key: Key, text: Option<&str>| {
                    typed.write(KeyboardInput {
                        key_code: code,
                        logical_key: key,
                        state: bevy::input::ButtonState::Pressed,
                        text: text.map(Into::into),
                        repeat: false,
                        window,
                    });
                };
                if key == "CTRLA" {
                    stroke(KeyCode::ControlLeft, Key::Control, None);
                    stroke(KeyCode::KeyQ, Key::Character("a".into()), Some("a"));
                } else {
                    for letter in ["s", "a", "t", "u", "r"] {
                        stroke(KeyCode::KeyA, Key::Character(letter.into()), Some(letter));
                    }
                }
            }
            // What one builds with.
            "PUT" | "TAKE" => {
                let button = if key == "PUT" {
                    MouseButton::Right
                } else {
                    MouseButton::Left
                };
                buttons.release(button);
                buttons.press(button);
            }
            "BACK" => {
                keys.release(KeyCode::Backspace);
                keys.press(KeyCode::Backspace);
            }
            // The look, yaw then pitch, radians.
            look if look.starts_with("AIM=") => {
                if let Some((yaw, pitch)) = look[4..].split_once('/')
                    && let (Ok(yaw), Ok(pitch)) = (yaw.parse(), pitch.parse())
                    && let Some(rig) = &mut rig
                {
                    (rig.yaw, rig.pitch) = (yaw, pitch);
                }
            }
            "GO" => context.pick(false),
            "FOLLOW" => context.pick(true),
            _ => {}
        }
    }
}

/// `base`: the view before the nearest base.
/// `cave`, `cave-out`: in the nearest cave's great hall, or over its hill.
/// `wild:<size>[:<plan>]`: on the ground of a world, the view beside its nearest creature of that
/// size (0 to 2), of that plan if given (`flyer`, `crab`...), the one looked at first kept.
#[allow(clippy::too_many_arguments)]
fn watch(
    scenario: Res<CaptureScenario>,
    caves: Query<(&GlobalTransform, &crate::caves::CaveBody)>,
    known: Res<crate::caves::Caves>,
    creatures: Query<(Entity, &crate::fauna::Creature, &GlobalTransform)>,
    fauna: Res<crate::fauna::Fauna>,
    bases: Query<(&crate::ship::Ship, &GlobalTransform)>,
    mut cameras: Query<&mut Transform, With<crate::sky::MainCamera>>,
    mut kept: Local<Option<Entity>>,
) {
    // In the nearest cave's great hall, or over the cave.
    if let (Some(view @ ("cave" | "cave-out")), Ok(mut camera)) =
        (scenario.name.as_deref(), cameras.single_mut())
    {
        let from = camera.translation;
        // (Not before it is placed: a new body is at the origin for a frame.)
        if let Some((at, cave)) = caves
            .iter()
            .filter(|(at, _)| at.translation() != Vec3::ZERO)
            .min_by(|a, b| {
                a.0.translation()
                    .distance(from)
                    .total_cmp(&b.0.translation().distance(from))
            })
        {
            let (up, right) = (*at.up(), *at.right());
            let middle = at.translation();
            *camera = if view == "cave" {
                let hall = at.transform_point(cave.hall());
                Transform::from_translation(hall + up * 1.7 + right * 4.0)
                    .looking_at(hall + up * 1.2 - right * 6.0, up)
            } else {
                Transform::from_translation(middle + up * 45.0 + *at.back() * 75.0)
                    .looking_at(middle + up * 8.0, up)
            };
        } else if let Some(there) = known.nearest {
            // Over to it, for it to be built.
            *camera = Transform::from_translation(there + (from - there).normalize() * 60.0)
                .looking_at(there, Vec3::Y);
        }
        return;
    }
    if let Some(name) = scenario.name.as_deref()
        && name.starts_with("base")
        && let Ok(mut camera) = cameras.single_mut()
        && let Some((_, at)) = bases
            .iter()
            .filter(|(s, _)| s.base.is_some())
            .min_by(|a, b| {
                let far = |at: &GlobalTransform| at.translation().distance(camera.translation);
                far(a.1).total_cmp(&far(b.1))
            })
    {
        let (up, back) = (*at.up(), *at.back());
        // `base:<metres>`: the whole of a large one, from so far.
        let far = name[4..].trim_start_matches(':').parse::<f32>();
        let scale = far.map_or(1.0, |far| far / 14.0);
        let eye = at.translation() + (up * 4.5 + back * 12.0 + *at.right() * 6.0) * scale;
        let aim = at.translation() + up * 1.5 * scale.powf(1.15);
        *camera = Transform::from_translation(eye).looking_at(aim, up);
        return;
    }
    let wild = scenario
        .name
        .as_deref()
        .and_then(|s| s.strip_prefix("wild:"));
    let (size, plan) = wild.map_or((None, None), |s| match s.split_once(':') {
        Some((size, plan)) => (size.parse::<usize>().ok(), Some(plan.to_lowercase())),
        None => (s.parse::<usize>().ok(), None),
    });
    let (Some(size), Ok(mut camera)) = (size, cameras.single_mut()) else {
        return;
    };
    let from = camera.translation;
    let of = kept.and_then(|e| creatures.get(e).ok()).or_else(|| {
        creatures
            .iter()
            .filter(|(_, c, _)| c.class == size)
            .filter(|(_, c, _)| {
                plan.as_ref().is_none_or(|plan| {
                    fauna
                        .species(c)
                        .is_some_and(|s| format!("{:?}", s.plan).to_lowercase() == *plan)
                })
            })
            .min_by(|a, b| {
                let far = |at: &GlobalTransform| at.translation().distance(from);
                far(a.2).total_cmp(&far(b.2))
            })
    });
    let Some((entity, creature, at)) = of else {
        return;
    };
    let Some(species) = fauna.species(creature) else {
        return;
    };
    if *kept != Some(entity) {
        println!(
            "wild: {:?} {} {:.1} m long, {:.1} m high, {:.0} m off, of {}",
            species.plan,
            species.name,
            species.long,
            species.tall,
            at.translation().distance(from),
            creatures.iter().count(),
        );
        *kept = Some(entity);
    }
    let far = species.long.max(species.tall);
    let up = *at.up();
    let eye = at.translation()
        + at.rotation() * Vec3::new(0.75, 0.0, -1.0).normalize() * far * 1.5
        + up * far * 0.55;
    *camera = Transform::from_translation(eye)
        .looking_at(at.translation() + up * species.tall * 0.45, up);
}

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn open_over(
    time: Res<Time>,
    arrived: Res<crate::loading::Arrived>,
    scenario: Res<CaptureScenario>,
    mut show: ResMut<Show>,
    mut settings: ResMut<crate::settings::Settings>,
    mut context: ResMut<crate::context::Context>,
    mut pause: ResMut<crate::pause::Pause>,
    mut counter: ResMut<crate::market::Counter>,
    (mut tools, mut scanner): (
        ResMut<crate::dig::workshop::Tools>,
        ResMut<crate::dig::scanner::Scanner>,
    ),
    (compas, mut belt, players, mut places): (
        Option<ResMut<crate::compas::Compas>>,
        ResMut<crate::inventory::Belt>,
        Query<&Transform, With<crate::player::Player>>,
        ResMut<crate::travel::NavPanel>,
    ),
) {
    let elapsed = time.elapsed_secs_f64() - arrived.0;
    if elapsed < 9.0 || (after(&scenario) > 20.0 && scenario.step < 4) {
        return;
    }
    let Some(what) = show.0.clone() else {
        return;
    };
    let (what, rest) = what.split_once(':').unwrap_or((&what, ""));
    let numbers: Vec<f32> = rest.split(',').filter_map(|n| n.parse().ok()).collect();
    match (what, numbers.as_slice()) {
        ("settings", page) => {
            let page = page.first().map_or(0, |p| *p as usize).min(3);
            settings.tab = crate::graphics::TABS[page].0;
            settings.open = true;
        }
        ("pause", _) => pause.open = true,
        ("workshop", _) => tools.open = true,
        ("scan", _) => scanner.asked = true,
        ("market", tab) => {
            if !counter.show(tab.first() == Some(&1.0)) {
                return;
            }
        }
        ("infos", _) if context.open.is_some() => {
            if let Some(open) = &mut context.open {
                println!("menu: {} / {}", open.kind, open.title);
                open.unfold();
            }
        }
        ("materials", group) => {
            // The Compas out, over the player's head, and its catalogue open.
            if let (Some(mut compas), Ok(body)) = (compas, players.single()) {
                compas.fly_out(body.translation + Vec3::new(0.0, 2.5, 3.0));
            }
            belt.open = true;
            belt.show_group(group.first().map(|g| *g as usize));
        }
        ("nav", view) => {
            use crate::places::View;
            places.view = match view.first().map_or(0, |v| *v as usize) {
                1 => View::Kept,
                2 => View::Stars,
                3 => View::People,
                4 => View::War,
                _ => View::Here,
            };
            places.open = true;
            places.picked = view
                .get(1)
                .map(|b| *b as u32)
                .or(places.bookmarks.first().copied());
            places.person = std::env::var("MMO_WHO").ok();
        }
        ("menu" | "infos", [x, y]) => {
            context.asked = Some(Vec2::new(*x, *y));
            if what == "infos" {
                return;
            }
        }
        _ => {}
    }
    show.0 = None;
}

/// Seconds after arrival (the loading screen gone) when the picture is taken.
fn after(scenario: &CaptureScenario) -> f64 {
    match scenario.name.as_deref() {
        Some("board" | "hands") => 30.0,
        Some("launch" | "mine" | "suit") => 120.0,
        Some(
            "warp" | "portal" | "saturn" | "proxima" | "proxima-end" | "leap" | "return" | "panel"
            | "tunnel" | "stop" | "stopped" | "suit-saturn",
        ) => 600.0,
        Some(s) if s.starts_with("trip") || s.starts_with("found") || s.starts_with("join:") => {
            900.0
        }
        Some("ground") => 14.0,
        Some(s) if s.starts_with("dig:") => {
            let long = s.split(':').nth(2).and_then(|v| v.parse::<f64>().ok());
            12.0 + long.unwrap_or(9.0)
        }
        Some(s) if s.starts_with("cloud:") || s.starts_with("war:") => 600.0,
        Some(s) if s.starts_with("bore:") => 170.0,
        Some("drone" | "platform") => 240.0,
        Some(s) if s.starts_with("views:") => 900.0,
        Some("cave" | "cave-out") => 30.0,
        Some("arrival") => 1.6,
        _ => 14.0,
    }
}

fn capture(
    mut commands: Commands,
    mut wanted: ResMut<Capture>,
    scenario: Res<CaptureScenario>,
    time: Res<Time>,
    arrived: Res<crate::loading::Arrived>,
    mut frames: Local<std::collections::VecDeque<f64>>,
) {
    let elapsed = time.elapsed_secs_f64() - arrived.0;
    frames.push_back(elapsed);
    while frames.front().is_some_and(|t| elapsed - t > 2.0) {
        frames.pop_front();
    }
    let done =
        (scenario.name.as_deref() == Some("board") && scenario.step >= 3) || scenario.step >= 9;
    if elapsed < after(&scenario) && !done {
        return;
    }
    let Some(path) = wanted.0.take() else {
        return;
    };
    println!(
        "capture: {:.0} frames a second over the last two, the last {:.0} ms",
        frames.len() as f64 / 2.0,
        time.delta_secs() * 1000.0
    );
    commands
        .spawn(Screenshot::primary_window())
        .observe(save_to_disk(path))
        .observe(
            |_: On<ScreenshotCaptured>, mut exit: MessageWriter<AppExit>| {
                exit.write(AppExit::Success);
            },
        );
}

/// Out of the ship and back, a picture at each step: `suit` just out of the hangar, `suit-saturn`
/// over its rings. With `MMO_PILOT` set, the autopilot brings the player back: off to Saturn, asked
/// for while afloat.
#[allow(clippy::too_many_arguments)]
fn spacewalk(
    mut commands: Commands,
    time: Res<Time>,
    wanted: Res<Capture>,
    mut scenario: ResMut<CaptureScenario>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut rig: ResMut<crate::player::CameraRig>,
    mut suit: ResMut<crate::suit::Suit>,
    mut helm: Option<ResMut<crate::ship::Helm>>,
    (cosmos, mut travel): (Res<crate::space::Cosmos>, ResMut<crate::travel::Autopilot>),
    players: Query<&Transform, With<Player>>,
    // Since when it lasts, and how many of its steps are done.
    mut walk: Local<(f64, usize)>,
) {
    let ready = matches!(
        (scenario.name.as_deref(), scenario.step),
        (Some("suit"), 2) | (Some("suit-saturn"), 4)
    );
    let (Some(helm), true) = (helm.as_mut(), ready) else {
        return;
    };
    let now = time.elapsed_secs_f64();
    let t = now - walk.0;
    if walk.0 == 0.0 {
        if helm.ship.is_some() && helm.launching() == 0 {
            println!("suit: asked to step out");
            keys.release(KeyCode::KeyF);
            keys.press(KeyCode::KeyF);
            *walk = (now, 0);
        }
        return;
    }
    if walk.1 == 0 {
        if suit.on {
            println!("suit: out after {t:.1} s");
            *walk = (now, 1);
        } else if t > 30.0 {
            println!("suit: still aboard after 30 s");
            scenario.step = 9;
        }
        return;
    }
    // (Seen from ahead: the body alone is turned.)
    if (6.0..8.0).contains(&t) {
        suit.body = suit.look * Quat::from_rotation_y(2.7);
    }
    let steps = [
        (1.5, "out"),
        (2.0, "OUT"),
        (5.0, "behind"),
        (7.8, "front"),
        (9.0, "PUSH"),
        (10.5, "thrust"),
        (13.0, "REST"),
        (15.0, "away"),
        (15.5, "BACK"),
        (17.0, "back"),
    ];
    if let Some((at, step)) = steps.get(walk.1 - 1) {
        if t < *at {
            return;
        }
        walk.1 += 1;
        println!(
            "suit: {step} at {t:.1} s, {:.1} m/s, {:?} from the ship, at {:?}",
            suit.velocity.length(),
            suit.away,
            players.single().map(|at| at.translation)
        );
        match *step {
            "OUT" => rig.distance = 3.4,
            "PUSH" => keys.press(KeyCode::KeyS),
            "REST" => keys.release(KeyCode::KeyS),
            "BACK" if std::env::var("MMO_PILOT").is_ok() => {
                let named = |b: &mmo_protocol::nav::Beacon| b.name(false) == "Saturn";
                if let Some(to) = cosmos.nav.beacons.iter().position(named) {
                    let from = mmo_protocol::nav::Frame::Station;
                    travel.engage_on_foot(&cosmos, to as u32, from, now);
                }
            }
            "BACK" => {
                keys.release(KeyCode::KeyE);
                keys.press(KeyCode::KeyE);
            }
            step => {
                if let Some(path) = &wanted.0 {
                    commands
                        .spawn(Screenshot::primary_window())
                        .observe(save_to_disk(path.replace(".png", &format!("-{step}.png"))));
                }
            }
        }
    } else if helm.ship.is_some() || t > 60.0 {
        // (With the autopilot, a while longer: it must fly on.)
        if travel.engaged() && t < 40.0 {
            return;
        }
        let aboard = helm.ship.is_some();
        println!("suit: aboard again: {aboard}, after {:.1} s", t - 15.5);
        println!("suit: autopilot: {:?}", travel.doing());
        scenario.step = 9;
    }
}

/// `andromeda0` and on: the places of Andromeda the navigation proposes, as beacons; `galaxy5818`:
/// the one of a near galaxy, by its number; `horizon0` to 2: those beyond all catalogues.
fn landfall(cosmos: &crate::space::Cosmos, name: &str) -> Option<u32> {
    if let Some(id) = name.strip_prefix("galaxy") {
        let galaxy = mmo_protocol::universe::Galaxy::Listed(id.parse().ok()?);
        let system = mmo_protocol::universe::landfall(galaxy)?;
        return cosmos.nav.star_beacon(system);
    }
    if let Some(k) = name.strip_prefix("horizon") {
        let place = mmo_protocol::universe::horizons().get(k.parse::<usize>().ok()?)?;
        return cosmos.nav.star_beacon(place.system);
    }
    let k: usize = name.strip_prefix("andromeda")?.parse().ok()?;
    let landfall = mmo_protocol::universe::landfalls().get(k)?;
    cosmos.nav.star_beacon(landfall.system)
}

/// The whole trip to the first bookmark, the autopilot alone at work.
#[allow(clippy::too_many_arguments)]
fn trip(
    mut commands: Commands,
    time: Res<Time>,
    arrived: Res<crate::loading::Arrived>,
    session: Res<Session>,
    cosmos: Res<crate::space::Cosmos>,
    wanted: Res<Capture>,
    passage: Res<crate::travel::Passage>,
    panel: Res<crate::travel::NavPanel>,
    mut scenario: ResMut<CaptureScenario>,
    mut travel: ResMut<crate::travel::Autopilot>,
    players: Query<(&crate::player::Footing, &Transform), With<Player>>,
    flown: Query<(&crate::ship::Ship, &Transform), With<crate::ship::Helmed>>,
    mut taken: Local<Vec<String>>,
    mut since: Local<f64>,
) {
    let Some(to) = scenario
        .name
        .as_deref()
        .and_then(|s| s.strip_prefix("trip").or(s.strip_prefix("found")))
    else {
        return;
    };
    let to = to.strip_prefix(':').and_then(|to| {
        to.parse().ok().or_else(|| {
            let named = |b: &mmo_protocol::nav::Beacon| b.name(false).contains(to);
            let at = cosmos.nav.beacons.iter().position(named);
            at.map(|id| id as u32).or_else(|| landfall(&cosmos, to))
        })
    });
    if scenario.step >= 8 {
        return;
    }
    let now = time.elapsed_secs_f64();
    let elapsed = now - arrived.0;
    let (Ok((footing, at)), Some(&to)) =
        (players.single(), to.as_ref().or(panel.bookmarks.first()))
    else {
        return;
    };
    if scenario.step == 0 {
        if elapsed > 2.0 {
            println!("travel: off to {to} from {:?}", at.translation);
            if let Ok((ship, at)) = flown.single() {
                travel.engage(&cosmos, to, ship.frame, at.translation, now);
            } else {
                travel.engage_on_foot(&cosmos, to, footing.frame, now);
            }
            scenario.step = 1;
        }
        return;
    }
    let universe = session.universe_time(&time);
    let warp = flown.single().ok().and_then(|(s, _)| s.warp);
    let high = warp.and_then(|w| cosmos.nav.altitude(&w, universe));
    let step = match (&travel.phase, high) {
        (_, Some(high)) => [
            4_000_000.0,
            600_000.0,
            90_000.0,
            50_000.0,
            12_000.0,
            1_500.0,
            120.0,
            15.0,
        ]
        .iter()
        .rposition(|h| high < *h)
        .map(|k| format!("down{k}")),
        (Phase::Walking, _) => Some(format!("walk{}", ((elapsed - 2.0) / 8.0) as u32)),
        (Phase::Warping, _) => warp
            .filter(|w| universe > w.start + w.duration * 0.93)
            .map(|w| format!("boost{}", w.to)),
        _ if passage.in_tunnel(now - 1.2) => Some("tunnel".into()),
        // Going round a wonder: every 9 seconds, five times.
        (Phase::Contemplate, _) => {
            if *since == 0.0 {
                *since = now;
            }
            let k = ((now - *since) / 9.0) as u32;
            if k > 4 {
                scenario.step = 9;
            }
            Some(format!("round{k}"))
        }
        (Phase::Idle, _) => {
            if *since == 0.0 {
                println!(
                    "travel: autopilot off after {:.1} s, the player at {:?} in {:?}",
                    elapsed - 2.0,
                    at.translation,
                    footing.frame
                );
                *since = now;
            }
            // (Time to build, with `found`.)
            let built = scenario
                .name
                .as_deref()
                .is_some_and(|s| s.starts_with("found"));
            let wait = if built { 14.0 } else { 2.0 };
            if now - *since > wait + 4.0 {
                scenario.step = 9;
            }
            (now - *since > wait).then(|| "there".into())
        }
        _ => None,
    };
    if let (Some(step), Some(path)) = (step, &wanted.0)
        && !taken.contains(&step)
    {
        println!("travel: {step} at {:.1} s", elapsed - 2.0);
        let path = path.replace(".png", &format!("-{step}.png"));
        commands
            .spawn(Screenshot::primary_window())
            .observe(save_to_disk(path));
        taken.push(step);
    }
}

/// `join:<name>`: to another player (an example of the bots, `someone`, has some stand there), a
/// picture of the way every 15 seconds and one beside them. `MMO_STOP=<seconds>` stops it by X.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn join(
    mut commands: Commands,
    time: Res<Time>,
    arrived: Res<crate::loading::Arrived>,
    people: Res<crate::people::People>,
    wanted: Res<Capture>,
    mut join: ResMut<crate::join::Join>,
    mut scenario: ResMut<CaptureScenario>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    travel: Res<crate::travel::Autopilot>,
    players: Query<(&crate::player::Footing, &Transform), With<Player>>,
    flown: Query<(&crate::ship::Ship, &Transform), With<crate::ship::Helmed>>,
    (mut told, mut taken, mut over): (Local<f64>, Local<u32>, Local<Option<f64>>),
) {
    let Some(name) = scenario
        .name
        .as_deref()
        .and_then(|s| s.strip_prefix("join:"))
    else {
        return;
    };
    let t = time.elapsed_secs_f64() - arrived.0;
    let them = people.there(name);
    let mut picture = |what: String| {
        if let Some(path) = &wanted.0 {
            commands
                .spawn(Screenshot::primary_window())
                .observe(save_to_disk(path.replace(".png", &format!("-{what}.png"))));
        }
    };
    if scenario.step == 0 {
        if t > 3.0 && them.is_some() {
            println!("join: off to {name}, at {them:?}");
            join.start(name);
            scenario.step = 1;
        } else if t > 40.0 {
            println!("join: {name} is not there");
            scenario.step = 9;
        }
        return;
    }
    if scenario.step != 1 {
        return;
    }
    let stop = std::env::var("MMO_STOP")
        .ok()
        .and_then(|s| s.parse::<f64>().ok());
    if over.is_none() && stop.is_some_and(|stop| t > stop) {
        println!("join: X at {t:.1} s");
        keys.press(KeyCode::KeyX);
    }
    if t - *told > 3.0 || (join.to().is_none() && over.is_none()) {
        *told = t;
        let (frame, at) = match (flown.single(), players.single()) {
            (Ok((ship, at)), _) => (ship.frame, at.translation),
            (_, Ok((footing, at))) => (footing.frame, at.translation),
            _ => return,
        };
        println!(
            "join: {t:.1} s, {:?} {:?}, one is at {at:.1?} in {frame:?}, they {:.0?} m away, {:?}",
            join.plan(),
            travel.phase,
            them.and_then(|p| p.far),
            travel.notice
        );
    }
    if t > 15.0 * f64::from(*taken + 1) {
        *taken += 1;
        picture(format!("way{:02}", *taken));
    }
    if join.to().is_none() {
        let since = *over.get_or_insert(t);
        if t - since > 1.5 {
            println!("join: over at {since:.1} s");
            scenario.step = 9;
        }
    }
}

/// A picture of the platform: its name, where the view is (on foot, or flying with the Compas),
/// its yaw and pitch, the activators turned before it (of the platform, by their cells), and how
/// long after it is taken, seconds.
type PlatformView = (&'static str, bool, [f32; 5], &'static [[i32; 3]], f64);

const PLATFORM: [PlatformView; 17] = [
    ("arrival", false, [0.0, 0.0, 28.5, 0.0, -0.12], &[], 5.0),
    ("over", true, [44.0, 30.0, 52.0, 0.7, -0.42], &[], 3.0),
    (
        "gates",
        false,
        [-24.0, 0.0, 11.5, 0.0, -0.1],
        &[[-102, 4, 41]],
        2.0,
    ),
    (
        "counter",
        false,
        [-8.0, 0.0, 11.5, 0.0, -0.1],
        &[[-32, 4, 41]],
        9.0,
    ),
    (
        "digits",
        false,
        [8.0, 0.0, 11.5, 0.0, -0.1],
        &[[32, 4, 41]],
        5.5,
    ),
    ("traffic", false, [24.0, 0.0, 11.5, 0.0, -0.05], &[], 3.0),
    ("door", false, [-24.0, 0.0, -4.0, 0.0, -0.1], &[], 11.0),
    (
        "safe",
        false,
        [-8.0, 0.0, -4.5, 0.0, -0.1],
        &[[-41, 4, -23], [-29, 4, -23], [-23, 4, -23]],
        3.0,
    ),
    (
        "alight",
        false,
        [8.0, 0.0, -5.0, 0.0, -0.1],
        &[
            [21, 2, -36],
            [27, 2, -36],
            [24, 5, -36],
            [21, 8, -36],
            [27, 8, -36],
        ],
        3.0,
    ),
    (
        "crane",
        false,
        [24.0, 0.0, -3.0, 0.0, 0.1],
        &[[96, 4, -20]],
        6.0,
    ),
    ("pong", true, [-20.0, 4.0, -12.0, 0.0, -0.3], &[], 3.0),
    (
        "organ",
        true,
        [5.0, 7.0, -10.0, 0.0, -0.4],
        &[[20, 4, -96]],
        6.0,
    ),
    ("top", false, [24.5, 0.0, -20.0, 0.0, -0.1], &[], 4.0),
    ("shuttle", true, [6.0, 13.0, -14.0, 0.2, -0.2], &[], 4.0),
    // The computer, running; its memory; what is behind its wall.
    (
        "computer",
        false,
        [0.0, 0.0, 47.0, std::f32::consts::PI, 0.06],
        &[mmo_protocol::computer::RUN],
        25.0,
    ),
    (
        "memory",
        false,
        [6.5, 0.0, 58.0, -std::f32::consts::FRAC_PI_2, 0.12],
        &[],
        3.0,
    ),
    (
        "racks",
        false,
        [0.0, 0.0, 67.0, std::f32::consts::PI, 0.12],
        &[],
        3.0,
    ),
];

/// `platform`: from one view to the next.
#[allow(clippy::too_many_arguments)]
fn platform(
    mut commands: Commands,
    time: Res<Time>,
    arrived: Res<crate::loading::Arrived>,
    wanted: Res<Capture>,
    connection: Option<Res<crate::net::Connection>>,
    mut scenario: ResMut<CaptureScenario>,
    (rig, compas): (
        Option<ResMut<CameraRig>>,
        Option<ResMut<crate::compas::Compas>>,
    ),
    (mut runner, helm, mut keys): (
        ResMut<Autopilot>,
        Res<crate::ship::Helm>,
        ResMut<ButtonInput<KeyCode>>,
    ),
    mut players: Query<(&mut Player, &mut Transform, &crate::player::Footing)>,
    ships: Query<&crate::ship::Ship>,
    mut at: Local<(usize, f64, bool)>,
) {
    if scenario.name.as_deref() != Some("platform") || scenario.step >= 9 {
        return;
    }
    let now = time.elapsed_secs_f64();
    let (Some(mut rig), Some(mut compas), Ok((mut player, mut body, footing))) =
        (rig, compas, players.single_mut())
    else {
        return;
    };
    if now - arrived.0 < 2.0 {
        return;
    }
    let Some((name, flying, [x, y, z, yaw, pitch], pressed, wait)) = PLATFORM.get(at.0) else {
        // Through the door on foot, then into the ship and out of it again.
        let door = mmo_protocol::platform::EXPERIMENTS[4]
            .at
            .map(|c| c as f32 * 0.25);
        let since = now - at.1;
        let stage = at.0 - PLATFORM.len();
        let next = match stage {
            0 => {
                compas.active = false;
                body.translation = Vec3::new(door[0], 0.0, door[1] + 4.0);
                true
            }
            1 if since > 9.0 => {
                runner.0 = Some(Vec3::new(door[0], 0.0, door[1] - 5.0));
                true
            }
            2 if since > 3.0 => {
                println!("platform: through the door, at {:?}", body.translation);
                runner.0 = None;
                let dock = mmo_protocol::platform::DOCK;
                body.translation = Vec3::from_array(mmo_protocol::rules::boarding_spot(dock));
                true
            }
            // (Told again while it moves: the server takes so long a step only after a while.)
            3 if since < 10.0 => {
                body.translation.x += 0.004 * (since * 3.0).sin() as f32;
                false
            }
            3 => {
                keys.press(KeyCode::KeyF);
                true
            }
            4 if since > 2.0 => {
                println!("platform: at the controls: {}", helm.ship.is_some());
                keys.release(KeyCode::KeyF);
                true
            }
            5 if since > 0.5 => {
                keys.press(KeyCode::KeyF);
                true
            }
            6 if since > 2.0 => {
                println!(
                    "platform: out again: {}, at {:?} in {:?}",
                    helm.ship.is_none(),
                    body.translation,
                    footing.frame
                );
                scenario.step = 9;
                true
            }
            _ => false,
        };
        if next {
            *at = (at.0 + 1, now, false);
        }
        return;
    };
    if !at.2 {
        *at = (at.0, now, true);
        compas.active = false;
        if *flying {
            compas.fly_out(Vec3::new(*x, *y, *z));
        } else {
            body.translation = Vec3::new(*x, *y, *z);
            player.velocity = Vec3::ZERO;
            player.heading = *yaw;
        }
        (rig.yaw, rig.pitch, rig.distance) = (*yaw, *pitch, 4.5);
        let platform = ships
            .iter()
            .find(|s| s.base.is_some() && s.frame == mmo_protocol::nav::Frame::platform());
        if let (Some(connection), Some(platform)) = (&connection, platform) {
            for cell in *pressed {
                connection.send(mmo_protocol::ClientMessage::Press {
                    ship: Some(platform.id),
                    at: (*cell).into(),
                });
            }
        }
    } else if now - at.1 > *wait {
        println!("platform: {name}, at {:?}", body.translation);
        if let Some(path) = &wanted.0 {
            commands
                .spawn(Screenshot::primary_window())
                .observe(save_to_disk(path.replace(".png", &format!("-{name}.png"))));
        }
        *at = (at.0 + 1, now, false);
    }
}

/// A place on a world's ground to look at, for `views`: `<world>:<what>`, the world by its English
/// name (`_` for a space), and `day`, `dusk`, `night` (where it is thick, at that hour) or an
/// ancient work (`Dome`, `Spire`...), by day.
fn spot(
    cosmos: &crate::space::Cosmos,
    said: &str,
    t: f64,
) -> Option<(mmo_protocol::nav::Site, mmo_protocol::nav::Frame)> {
    use mmo_protocol::nav::{Site, rotate};
    use mmo_protocol::{flora, orbit, ruins};
    let (world, what) = said.rsplit_once(':')?;
    let world = world.replace('_', " ");
    let id = cosmos.nav.beacons.iter().position(|b| b.en == world)? as u32;
    let (system, body, terrain) = cosmos.nav.body(id)?;
    let life = terrain.life?;
    let middle = cosmos.nav.body_position(system, body, t);
    let work = ruins::WORKS.iter().find(|w| format!("{w:?}") == what);
    let high = match what {
        "dusk" => 0.12,
        "night" => -0.6,
        _ => 0.75,
    };
    (0..1_000)
        .filter_map(|k| {
            // All over the world, evenly.
            let y = (f64::from(k) + 0.5) / 500.0 - 1.0;
            let (a, r) = (f64::from(k) * 2.399_963, (1.0 - y * y).sqrt());
            let dir = [r * a.cos(), y, r * a.sin()];
            let frame = match work {
                Some(work) => {
                    ruins::ruins_near(&terrain, id, dir, 2_000.0)
                        .into_iter()
                        .find(|r| r.work == *work)?
                        .frame
                }
                None => {
                    let rock = terrain.elevation(dir);
                    let lush = flora::climate(&terrain, life, dir, rock, 1.0).lush;
                    (lush > 0.6).then(|| cosmos.nav.landing_at(id, dir, &[]))??
                }
            };
            let (_, turn) = cosmos.nav.frame_at(frame, t);
            let up = rotate(turn, [0.0, 1.0, 0.0]);
            let to_star = orbit::scale(middle, -1.0 / orbit::length(middle));
            Some(((orbit::dot(up, to_star) - high).abs(), frame))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, frame)| (Site::new(terrain, frame), frame))
}

/// `views:<file>`: from one view to the next, as the file says, a line each: a name, `walk`,
/// `fly` (the Compas) or `ghost:<beacon>` (a spectator, from that beacon, by its number or its
/// English name, `_` for a space; `ghost:town`, from the middle of the party city), x, y, z, yaw,
/// pitch, and how long to wait before its picture, seconds. (`gaze:<beacon>` is the same, but looks
/// along x, y, z whatever turns there, its yaw and pitch meaning nothing.) `mode:<0 to 2>` asks for that mode, its
/// numbers but the last meaning nothing. `land:<world>:<what>` is a spectator on a world's ground
/// (see [`spot`]), y over the ground there.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
pub fn views(
    mut commands: Commands,
    time: Res<Time>,
    arrived: Res<crate::loading::Arrived>,
    wanted: Res<Capture>,
    mut scenario: ResMut<CaptureScenario>,
    (rig, compas, mut ghost, mut cosmos): (
        Option<ResMut<CameraRig>>,
        Option<ResMut<crate::compas::Compas>>,
        ResMut<crate::ghost::Ghost>,
        ResMut<crate::space::Cosmos>,
    ),
    (connection, session): (Option<Res<crate::net::Connection>>, Res<Session>),
    mut players: Query<(&mut Player, &mut Transform)>,
    camera: Query<&GlobalTransform, With<crate::sky::MainCamera>>,
    mut frames: Local<u32>,
    mut at: Local<(usize, f64, bool)>,
    mut list: Local<Option<Vec<(String, String, [f32; 6])>>>,
) {
    let Some(file) = scenario
        .name
        .as_deref()
        .and_then(|s| s.strip_prefix("views:"))
    else {
        return;
    };
    let (Some(mut rig), Some(mut compas), Ok((mut player, mut body))) =
        (rig, compas, players.single_mut())
    else {
        return;
    };
    let list = list.get_or_insert_with(|| {
        let text = std::fs::read_to_string(file).unwrap_or_default();
        text.lines()
            .filter_map(|line| {
                let mut words = line.split_whitespace();
                let (name, how) = (words.next()?, words.next()?);
                let numbers: Vec<f32> = words.filter_map(|w| w.parse().ok()).collect();
                Some((name.into(), how.into(), numbers.try_into().ok()?))
            })
            .collect()
    });
    let now = time.elapsed_secs_f64();
    if now - arrived.0 < 2.0 || scenario.step >= 9 {
        return;
    }
    let Some((name, how, [x, y, z, yaw, pitch, wait])) = list.get(at.0) else {
        if now - at.1 > 1.0 {
            scenario.step = 9;
        }
        return;
    };
    if at.2
        && how.starts_with("gaze:")
        && let Ok(camera) = camera.single()
    {
        // What the view hangs in may turn: found from how the camera was last.
        let look = rig.tilt * Quat::from_rotation_y(rig.yaw) * Quat::from_rotation_x(rig.pitch);
        let hangs = camera.rotation() * look.inverse();
        let way = hangs.inverse() * Vec3::new(*x, *y, *z).normalize_or(Vec3::X);
        rig.tilt = Quat::IDENTITY;
        (rig.yaw, rig.pitch) = ((-way.x).atan2(-way.z), way.y.clamp(-1.0, 1.0).asin());
    }
    // Another way of playing asked for, and nothing else.
    if let Some(mode) = how.strip_prefix("mode:")
        && !at.2
    {
        let mode = mode.parse().ok().and_then(|m: usize| MODES.get(m).copied());
        if let (Some(mode), Some(connection)) = (mode, &connection) {
            connection.send(ClientMessage::Mode { mode });
        }
        *at = (at.0, now, true);
        return;
    }
    *frames += 1;
    if !at.2 {
        *at = (at.0, now, true);
        *frames = 0;
        if compas.active {
            compas.active = false;
        }
        let host = how.strip_prefix("ghost:");
        if let Some(said) = how.strip_prefix("land:") {
            if let Some((site, frame)) = spot(&cosmos, said, session.universe_time(&time)) {
                cosmos.shown = cosmos.nav.system_of(frame);
                ghost.put(frame, Vec3::new(*x, *y + site.height(*x, *z), *z));
                rig.tilt = Quat::IDENTITY;
            } else {
                println!("views: no such place, {said}");
            }
        } else if let Some(host) = host.or_else(|| how.strip_prefix("gaze:")) {
            let named = host.replace('_', " ");
            let id = host.parse().ok().or_else(|| {
                let at = cosmos.nav.beacons.iter().position(|b| b.en == named);
                at.map(|i| i as u32)
            });
            let id = id.or_else(|| landfall(&cosmos, host));
            let frame = if host == "town" {
                Some(mmo_protocol::town::placed().frame)
            } else {
                id.and_then(|id| cosmos.nav.beacon(id).map(|b| b.frame(id)))
            };
            if let Some(frame) = frame {
                cosmos.shown = cosmos.nav.system_of(frame);
                ghost.put(frame, Vec3::new(*x, *y, *z));
                rig.tilt = Quat::IDENTITY;
            }
        } else if how == "fly" {
            compas.fly_out(Vec3::new(*x, *y, *z));
        } else {
            body.translation = Vec3::new(*x, *y, *z);
            player.velocity = Vec3::ZERO;
            player.heading = *yaw;
        }
        (rig.yaw, rig.pitch) = (*yaw, *pitch);
    } else if now - at.1 > f64::from(*wait) {
        println!(
            "views: {name}, at {:?}, {:.0} frames a second",
            body.translation,
            f64::from(*frames) / (now - at.1)
        );
        if let Some(path) = &wanted.0 {
            commands
                .spawn(Screenshot::primary_window())
                .observe(save_to_disk(path.replace(".png", &format!("-{name}.png"))));
        }
        *at = (at.0 + 1, now, false);
    }
}

/// `drone`: a mining drone's round, by itself.
#[allow(clippy::too_many_arguments)]
fn drone(
    mut commands: Commands,
    time: Res<Time>,
    arrived: Res<crate::loading::Arrived>,
    session: Res<Session>,
    wanted: Res<Capture>,
    connection: Option<Res<crate::net::Connection>>,
    mut scenario: ResMut<CaptureScenario>,
    mut players: Query<&mut Transform, (With<Player>, Without<crate::ship::Ship>)>,
    ships: Query<(
        &crate::ship::Ship,
        &crate::voxel::VoxelBody,
        &Transform,
        &GlobalTransform,
    )>,
    solids: Query<(&crate::voxel::Solid, &GlobalTransform)>,
    insides: Query<(&crate::voxel::VoxelBody, &GlobalTransform), With<crate::station::Insides>>,
    mut taken: Local<Vec<&'static str>>,
    mut met: Local<Option<Vec3>>,
) {
    let elapsed = time.elapsed_secs_f64() - arrived.0;
    let (Some("drone"), Some(connection), Ok(mut body)) =
        (scenario.name.as_deref(), connection, players.single_mut())
    else {
        return;
    };
    let start = Vec3::new(14.0, mmo_protocol::drone::HEIGHT, -90.0);
    if scenario.step == 0 {
        body.translation = start.with_y(0.0) + Vec3::new(3.0, 0.0, 4.0);
        if elapsed > 1.0 {
            connection.send(mmo_protocol::ClientMessage::NewShip {
                place: crate::ship::place_of(&Transform::from_translation(start)),
                drone: true,
            });
            scenario.step = 1;
        }
        return;
    }
    let Some((ship, voxels, at, global)) = ships
        .iter()
        .find(|(s, ..)| !s.starter && s.owner == session.name)
    else {
        return;
    };
    if scenario.step == 1 && elapsed > 6.0 {
        connection.send(mmo_protocol::ClientMessage::Press {
            ship: Some(ship.id),
            at: mmo_protocol::drone::SWITCH.into(),
        });
        scenario.step = 2;
    }
    let p = at.translation;
    // What it goes through.
    let far = met.is_none_or(|m| m.distance(p) > 20.0);
    let through = |grid: &crate::voxel::Grid, theirs: &GlobalTransform| {
        let into = theirs.affine().inverse() * global.affine();
        voxels
            .grid
            .voxels()
            .any(|(c, _)| grid.at_point(into.transform_point3(voxels.grid.center(c))) != 0)
    };
    if far
        && (solids.iter().any(|(s, g)| through(&s.grid, g))
            || insides.iter().any(|(b, g)| through(&b.grid, g)))
    {
        println!("drone: through the station at {p}");
        *met = Some(p);
    }
    let out = p.z < -600.0;
    let been = |step: &str| taken.contains(&step);
    let step = if elapsed < 5.0 {
        None
    } else if !been("set") {
        Some("set")
    } else if !been("off") && p.z < -130.0 {
        Some("off")
    } else if !been("way") && out {
        Some("way")
    } else if !been("mine") && ship.hold > 30 {
        Some("mine")
    } else if !been("back") && been("mine") && p.z > -260.0 {
        Some("back")
    } else if !been("down") && been("back") && p.y < 5.0 {
        Some("down")
    } else if been("down") && ship.hold == 0 {
        scenario.step = 9;
        None
    } else {
        None
    };
    if let (Some(step), Some(path)) = (step, &wanted.0) {
        println!("drone: {step} at {:.1} s, {p}", elapsed);
        let path = path.replace(".png", &format!("-{step}.png"));
        commands
            .spawn(Screenshot::primary_window())
            .observe(save_to_disk(path));
        taken.push(step);
    }
}

/// The view on the drone.
fn watch_drone(
    scenario: Res<CaptureScenario>,
    session: Res<Session>,
    ships: Query<(&crate::ship::Ship, &GlobalTransform)>,
    mut cameras: Query<&mut Transform, With<crate::sky::MainCamera>>,
) {
    if scenario.name.as_deref() == Some("drone")
        && let Ok(mut camera) = cameras.single_mut()
        && let Some((_, at)) = ships
            .iter()
            .find(|(s, _)| !s.starter && s.owner == session.name)
    {
        let (_, turn, p) = at.to_scale_rotation_translation();
        let from = p + turn * Vec3::new(2.3, 2.4, 3.0);
        *camera = Transform::from_translation(from).looking_at(p, turn * Vec3::Y);
    }
}

/// `found:<beacon>`: there by the autopilot, then a house built on the ground, voxel by voxel, for
/// another player to find (`trip:<beacon>` with another name).
#[allow(clippy::too_many_arguments)]
fn build_house(
    scenario: Res<CaptureScenario>,
    session: Res<Session>,
    travel: Res<crate::travel::Autopilot>,
    connection: Option<Res<crate::net::Connection>>,
    underfoot: Res<crate::player::Underfoot>,
    mut players: Query<(&mut Player, &Transform)>,
    rig: Option<ResMut<CameraRig>>,
    mut ships: ShipsInScene,
    mut left: Local<Option<Vec<(IVec3, crate::voxel::Voxel)>>>,
    mut asked: Local<bool>,
) {
    let begun = scenario.step == 1 && !travel.engaged();
    if !begun
        || !scenario
            .name
            .as_deref()
            .is_some_and(|s| s.starts_with("found"))
    {
        return;
    }
    let (Some(site), Some(connection), Some(mut rig), Ok((mut player, at))) =
        (&underfoot.0, &connection, rig, players.single_mut())
    else {
        return;
    };
    if !std::mem::replace(&mut *asked, true) {
        let (x, z) = (at.translation.x, at.translation.z);
        // Beside the ship's player, away from where the ship stands.
        let out = Vec2::new(x, z).normalize_or(Vec2::X);
        let door = Vec2::new(x, z) + out * 9.0;
        player.heading = (-out.x).atan2(-out.y);
        (rig.yaw, rig.pitch) = (player.heading, -0.2);
        rig.distance = 7.0;
        connection.send(mmo_protocol::ClientMessage::Found {
            frame: site.frame_under(door.x, door.y),
            voxel: 1,
            height: 0.0,
        });
        return;
    }
    let Some((base, mut body, _)) = ships
        .iter_mut()
        .find(|(s, _, _)| s.base.is_some() && s.owner == session.name)
    else {
        return;
    };
    let left = left.get_or_insert_with(|| {
        println!("travel: a base begun, {} in {:?}", base.id, base.base);
        little_house(&body.grid)
    });
    for _ in 0..40 {
        let Some((at, voxel)) = left.pop() else {
            return;
        };
        body.set(at, voxel);
        connection.send(mmo_protocol::ClientMessage::Edit {
            edit: mmo_protocol::VoxelEdit {
                at: at.to_array(),
                voxel,
                ship: Some(base.id),
            },
        });
    }
}

/// A house on its foundations: walls, a doorway, panes, a lit edge round its roof.
fn little_house(grid: &crate::voxel::Grid) -> Vec<(IVec3, crate::voxel::Voxel)> {
    use crate::voxel::Finish;
    let pick = |finish: Finish, k: usize| grid.paints_of(finish).get(k).copied().unwrap_or(1);
    let (wall, beam) = (pick(Finish::Polished, 0), pick(Finish::Metal, 0));
    let (pane, light) = (pick(Finish::Glass, 0), pick(Finish::Glow, 0));
    let mut all = Vec::new();
    for x in -12..=12_i32 {
        for z in -12..=12_i32 {
            let edge = x.abs() == 12 || z.abs() == 12;
            let corner = x.abs() == 12 && z.abs() == 12;
            for y in -8..=13 {
                let voxel = match y {
                    _ if corner => beam,
                    ..=-1 if edge => beam,
                    0 => wall,
                    13 => wall,
                    12 if edge => light,
                    1..=11 if edge && z == 12 && x.abs() < 4 && y < 10 => continue,
                    4..=8 if edge => pane,
                    1..=11 if edge => wall,
                    _ => continue,
                };
                all.push((IVec3::new(x, y, z), voxel));
            }
        }
    }
    all
}

/// A small ship, as a player would set it voxel by voxel around its core: a fuselage tapering to
/// the nose (-z), swept wings, a canopy, engines glowing at the tail. Its voxels and paints.
pub fn little_ship(grid: &crate::voxel::Grid) -> Vec<(IVec3, crate::voxel::Voxel)> {
    use crate::voxel::Finish;
    let pick = |finish: Finish, k: usize| {
        let paints = grid.paints_of(finish);
        paints.get(k).or(paints.last()).copied().unwrap_or(1)
    };
    let (hull, trim, glass, light) = (
        pick(Finish::Polished, 0),
        pick(Finish::Metal, 0),
        pick(Finish::Glass, 0),
        pick(Finish::Glow, 0),
    );
    let mut voxels = Vec::new();
    for z in -14..=10 {
        // Wide at the back, a point at the nose.
        let t = (z + 14) as f32 / 24.0;
        let (w, h) = (1.0 + 3.0 * t.sqrt(), 0.8 + 1.8 * t.sqrt());
        for y in -3i32..=3 {
            for x in -4i32..=4 {
                let (fx, fy) = (x as f32 / w, y as f32 / h);
                if fx * fx + fy * fy > 1.0 || (x, y, z) == (0, 0, 0) {
                    continue;
                }
                let paint = if y >= 1 && (-8..=-2).contains(&z) {
                    glass
                } else if z == 10 && y.abs() <= 1 && x.abs() >= 1 {
                    light
                } else if y == 0 && x.abs() as f32 >= w - 1.0 {
                    trim
                } else {
                    hull
                };
                voxels.push((IVec3::new(x, y, z), paint));
            }
        }
    }
    // Swept wings, gilded at their tips.
    for z in 0..=9 {
        let span = 4 + (z * 4) / 3;
        for x in 4..=span {
            for side in [-1, 1] {
                let paint = if x >= span - 1 { trim } else { hull };
                voxels.push((IVec3::new(x * side, -1, z), paint));
            }
        }
    }
    // A fin.
    for z in 5..=10 {
        for y in 3..=(3 + (z - 5) / 2 + 1) {
            voxels.push((IVec3::new(0, y, z), trim));
        }
    }
    voxels
}

/// The way on foot from where the player stands to the hangar's entrance (none from the hangar).
fn to_entrance(deck: &Deck, from: Vec3) -> Vec<Vec3> {
    if mmo_protocol::rules::in_hangar(from.to_array()) {
        return Vec::new();
    }
    let entrance = mmo_protocol::rules::ENTRANCE;
    deck.walk([from.x, from.z], [entrance[0], entrance[2]])
        .into_iter()
        .map(|p| Vec3::new(p[0], 0.0, p[1]))
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn scenario(
    time: Res<Time>,
    arrived: Res<crate::loading::Arrived>,
    session: Res<Session>,
    mut wanted: ResMut<CaptureScenario>,
    deck: Res<Deck>,
    rig: Option<ResMut<CameraRig>>,
    autopilot: Option<ResMut<Autopilot>>,
    journal: Option<ResMut<Journal>>,
    mut players: Query<(&mut Player, &mut Transform)>,
    compas: Option<ResMut<crate::compas::Compas>>,
    mut insides: Query<&mut crate::voxel::VoxelBody, With<crate::station::Insides>>,
    mut ships: ShipsInScene,
    mut route: Local<Vec<Vec3>>,
    mut started: Local<f64>,
    mut pilot: Pilot,
) {
    let elapsed = time.elapsed_secs_f64() - arrived.0;
    let (Some(mut rig), Some(mut autopilot), Some(mut journal), Ok((mut player, mut transform))) =
        (rig, autopilot, journal, players.single_mut())
    else {
        return;
    };
    // `cloud:<name>`: to a nebula and into its gas, which the ship takes in.
    let cloud =
        (wanted.name.as_deref()).filter(|n| n.starts_with("cloud:") || n.starts_with("war:"));
    let fights = (wanted.name.as_deref()).is_some_and(|n| n.starts_with("war:"));
    let cloud = cloud.map(|n| destination(n).to_string());
    let name = match cloud {
        Some(_) => Some("proxima-end".to_string()),
        None => wanted.name.clone(),
    };
    match (name.as_deref(), wanted.step) {
        (Some("port"), 0) if elapsed > 1.0 => {
            transform.translation = Vec3::new(-20.0, 0.0, -100.0);
            player.heading = 0.0;
            rig.yaw = 0.25;
            rig.pitch = -0.12;
            rig.distance = 5.0;
            wanted.step = 1;
        }
        (Some(name), 0) if name.starts_with("from:") && elapsed > 1.0 => {
            let v: Vec<f32> = name[5..]
                .split(',')
                .filter_map(|n| n.parse().ok())
                .collect();
            if let (&[x, y, z, yaw, pitch], Some(mut compas)) = (v.as_slice(), compas) {
                compas.fly_out(Vec3::new(x, y, z));
                rig.yaw = yaw;
                rig.pitch = pitch;
            }
            wanted.step = 1;
        }
        (Some("ground"), 0) if elapsed > 2.0 => {
            let ahead = Quat::from_rotation_y(player.heading) * Vec3::NEG_Z;
            autopilot.0 = Some(transform.translation + ahead * 60.0);
            rig.yaw = player.heading + 0.5;
            rig.pitch = -0.15;
            println!("travel: from {:?}", transform.translation);
            wanted.step = 1;
        }
        (Some("ground"), 1) if elapsed > 13.0 => {
            println!("travel: to {:?}", transform.translation);
            wanted.step = 2;
        }
        (Some("sky"), 0) if elapsed > 1.0 => {
            transform.translation = Vec3::new(10.0, 0.0, -32.0);
            rig.pitch = 0.85;
            rig.distance = 3.0;
            wanted.step = 1;
        }
        (Some(name), 0) if name.starts_with("at:") && elapsed > 1.0 => {
            // `at:x,z,yaw,pitch,distance`: the player placed there, the view set so.
            let v: Vec<f32> = name[3..]
                .split(',')
                .filter_map(|n| n.parse().ok())
                .collect();
            if v.len() == 5 {
                transform.translation = Vec3::new(v[0], 0.0, v[1]);
                player.heading = v[2];
                rig.yaw = v[2];
                rig.pitch = v[3];
                rig.distance = v[4];
            }
            wanted.step = 1;
        }
        (Some("build"), 0) if elapsed > 1.0 => {
            if let (Some(mut compas), Ok(mut body)) = (compas, insides.single_mut()) {
                transform.translation = Vec3::new(6.0, 0.0, -36.0);
                compas.fly_out(Vec3::new(4.5, 2.2, -42.0));
                rig.yaw = 0.0;
                rig.pitch = -0.3;
                // A column of gold, voxel by voxel, as a player would set it.
                for y in 0..10 {
                    for x in 16..19 {
                        for z in -186..-183 {
                            body.set(IVec3::new(x, y, z), 7);
                        }
                    }
                }
            }
            wanted.step = 1;
        }
        (Some(name @ ("gates" | "gates-or" | "gates-switch" | "worlds" | "hands")), 0)
            if elapsed > 1.0 =>
        {
            // A board of small gates, line after line: a switch, and what it goes through.
            use mmo_protocol::logic::{Kind, Spot};
            use mmo_protocol::small::{Small, SmallEdit};
            if let (Some(mut compas), Ok(mut body), Some(connection)) =
                (compas, insides.single_mut(), &pilot.connection)
            {
                transform.translation = Vec3::new(9.0, 0.0, -36.0);
                compas.fly_out(Vec3::new(5.5, 1.55, -45.0));
                compas.set_grain(2);
                match name {
                    "gates-or" => compas.picked = Some(Kind::Or.paint()),
                    "gates-switch" => compas.picked = Some(Kind::Activator.paint()),
                    _ => {}
                }
                rig.yaw = 0.0;
                rig.pitch = -0.1;
                let spot = |x: u16, y: u16| Spot {
                    cell: [20 + i32::from(x / 4), 5 + i32::from(y / 4), -186],
                    small: Small {
                        grain: 2,
                        at: [x % 4, y % 4, 3],
                    },
                    port: 0,
                };
                let kinds = [
                    Kind::Activator,
                    Kind::Or,
                    Kind::Not,
                    Kind::And,
                    Kind::Xor,
                    Kind::Delay,
                    Kind::Pulse,
                    Kind::Or,
                ];
                for y in 0..8 {
                    for x in 0..16 {
                        let kind = kinds[usize::from(if x == 0 { 0 } else { 1 + (x + y) % 7 })];
                        let Spot { cell, small, .. } = spot(x, y);
                        body.carve(IVec3::from_array(cell), small, kind.paint());
                        connection.send(mmo_protocol::ClientMessage::Carve {
                            edit: SmallEdit {
                                at: cell,
                                small,
                                voxel: kind.paint(),
                                ship: None,
                            },
                        });
                    }
                    for x in 1..16 {
                        connection.send(mmo_protocol::ClientMessage::Link {
                            ship: None,
                            from: spot(x - 1, y),
                            to: spot(x, y),
                        });
                    }
                    if y % 2 == 0 {
                        connection.send(mmo_protocol::ClientMessage::Press {
                            ship: None,
                            at: spot(0, y),
                        });
                    }
                }
            }
            wanted.step = 1;
        }
        (Some("worlds"), 1) if elapsed > 3.0 => {
            // That board put in a block, and three galaxies.
            use mmo_protocol::ClientMessage;
            use mmo_protocol::world::GalaxyIn;
            if let Some(connection) = &pilot.connection {
                connection.send(ClientMessage::MakeWorld {
                    ship: None,
                    from: [20, 5, -186],
                    to: [23, 6, -186],
                    name: String::new(),
                });
                for (kind, seed) in [(1, 0), (2, 0), (0, 7)] {
                    let galaxy = GalaxyIn { kind, seed };
                    connection.send(ClientMessage::MakeGalaxy { galaxy });
                }
            }
            wanted.step = 2;
        }
        (Some("worlds"), 2) if elapsed > 4.5 => {
            // (On a new galaxy, they are the first.) Each in a cell, and the first one small too.
            use mmo_protocol::logic::Spot;
            use mmo_protocol::small::Small;
            if let Some(connection) = &pilot.connection {
                let whole = (1..=4u32).map(|id| (Spot::from([19 + id as i32, 8, -186]), id));
                let small = Small {
                    grain: 1,
                    at: [0; 3],
                };
                for (at, world) in whole.chain([(Spot::new([24, 6, -186], small), 1)]) {
                    connection.send(mmo_protocol::ClientMessage::PutWorld {
                        ship: None,
                        at,
                        world,
                    });
                }
            }
            wanted.step = 3;
        }
        (Some("small"), 0) if elapsed > 1.0 => {
            // Two globes of the same size, in cells and in voxels four times smaller; the second
            // told to the server, piece by piece, as a player would set it.
            use mmo_protocol::small::{Node, SPLIT, Small, SmallEdit};
            if let (Some(mut compas), Ok(mut body), Some(connection)) =
                (compas, insides.single_mut(), &pilot.connection)
            {
                transform.translation = Vec3::new(6.0, 0.0, -36.0);
                compas.fly_out(Vec3::new(5.9, 1.9, -42.6));
                compas.set_grain(2);
                rig.yaw = 0.0;
                rig.pitch = -0.22;
                let radius = 3.4;
                let mut told = 0;
                for i in 0..512 {
                    let from = IVec3::new(i % 8, i / 8 % 8, i / 64);
                    let inside = |p: Vec3| (p - 4.0).length() < radius;
                    if inside(from.as_vec3() + 0.5) {
                        body.set(IVec3::new(12, 0, -186) + from, 7);
                    }
                    let cell = IVec3::new(21, 0, -186) + from;
                    let mut node = Node::Full(0);
                    for k in 0..64u16 {
                        let small = Small {
                            grain: 2,
                            at: [k % 4, k / 4 % 4, k / 16],
                        };
                        let (corner, side) = small.corner();
                        let at = from.as_vec3() + Vec3::from_array(corner) + side / 2.0;
                        if inside(at) {
                            node.set(small, if at.y > 4.0 { 7 } else { 25 });
                        }
                    }
                    for (small, voxel) in node.leaves().into_iter().filter(|(_, v)| *v != 0) {
                        told += 1;
                        let at = cell.to_array();
                        connection.send(if small == Small::WHOLE {
                            body.set(cell, voxel);
                            mmo_protocol::ClientMessage::Edit {
                                edit: mmo_protocol::VoxelEdit {
                                    at,
                                    voxel,
                                    ship: None,
                                },
                            }
                        } else {
                            body.carve(cell, small, voxel);
                            mmo_protocol::ClientMessage::Carve {
                                edit: SmallEdit {
                                    at,
                                    small,
                                    voxel,
                                    ship: None,
                                },
                            }
                        });
                    }
                }
                let divided = body.grid.voxels().filter(|(_, v)| *v == SPLIT).count();
                println!("small: {told} pieces told, {divided} cells divided");
            }
            wanted.step = 1;
        }
        (Some(name @ ("laser" | "laser-push")), 0) if elapsed > 1.0 => {
            if let (Some(mut compas), Ok(mut body), Some(connection)) =
                (compas, insides.single_mut(), &pilot.connection)
            {
                use mmo_protocol::logic::{Kind, turned};
                let kind = if name == "laser" {
                    Kind::Pull
                } else {
                    Kind::Push
                };
                transform.translation = Vec3::new(6.0, 0.0, -86.0);
                compas.fly_out(Vec3::new(1.6, 4.3, -88.6));
                rig.yaw = -0.55;
                rig.pitch = -0.12;
                // On a stand, a NOT over it for its signal; down the esplanade, a ship.
                let (laser, gate) = ([12, 12, -376], [12, 13, -376]);
                let mut voxels: Vec<([i32; 3], u8)> = (0..12).map(|y| ([12, y, -376], 1)).collect();
                voxels.push((laser, turned(kind.paint(), [1, 0, 0])));
                voxels.push((gate, Kind::Not.paint()));
                for (at, voxel) in voxels {
                    body.set(IVec3::from_array(at), voxel);
                    connection.send(mmo_protocol::ClientMessage::Edit {
                        edit: mmo_protocol::VoxelEdit {
                            at,
                            voxel,
                            ship: None,
                        },
                    });
                }
                connection.send(mmo_protocol::ClientMessage::NewShip {
                    place: crate::ship::place_of(&Transform::from_xyz(
                        if name == "laser" { 90.0 } else { 14.0 },
                        3.1,
                        -93.9,
                    )),
                    drone: false,
                });
            }
            wanted.step = 1;
        }
        (Some("laser" | "laser-push"), 1) => {
            // The ship built, then watched.
            let Some((ship, mut body, _)) = ships
                .iter_mut()
                .find(|(s, _, _)| !s.starter && s.owner == session.name)
            else {
                return;
            };
            if *started == 0.0 {
                *started = elapsed;
                for (at, voxel) in little_ship(&body.grid) {
                    body.set(at, voxel);
                    if let Some(connection) = &pilot.connection {
                        connection.send(mmo_protocol::ClientMessage::Edit {
                            edit: mmo_protocol::VoxelEdit {
                                at: at.to_array(),
                                voxel,
                                ship: Some(ship.id),
                            },
                        });
                    }
                }
            }
            // Turned on a while before the picture, for the ship to be on its way.
            if elapsed > 8.5
                && let Some(connection) = &pilot.connection
            {
                connection.send(mmo_protocol::ClientMessage::Link {
                    ship: None,
                    from: [12, 13, -376].into(),
                    to: [12, 12, -376].into(),
                });
                wanted.step = 2;
            }
        }
        (Some("laser" | "laser-push"), 2) if elapsed > 13.8 => {
            for (ship, _, at) in &ships {
                if !ship.starter && ship.owner == session.name {
                    println!("laser: the ship is at {:?}", at.translation);
                }
            }
            wanted.step = 3;
        }
        (Some(name @ ("logic" | "logic-near")), 0) if elapsed > 1.0 => {
            if let (Some(mut compas), Ok(mut body), Some(connection)) =
                (compas, insides.single_mut(), &pilot.connection)
            {
                use mmo_protocol::logic::Kind;
                transform.translation = Vec3::new(14.0, 0.0, -34.0);
                compas.fly_out(Vec3::new(6.4, 2.3, -38.5));
                rig.yaw = 0.0;
                rig.pitch = -0.2;
                let z = -186;
                let near = name == "logic-near";
                let cell = |x: i32, y: i32| [if near { 12 + (x - 12) / 2 } else { x }, y, z];
                if near {
                    compas.fly_out(Vec3::new(5.2, 1.75, -44.6));
                    rig.pitch = -0.12;
                }
                let mut gates = vec![
                    (12, Kind::Activator),
                    (16, Kind::Pulse),
                    (20, Kind::Or),
                    (24, Kind::Not),
                    (28, Kind::And),
                    (32, Kind::Xor),
                ];
                if near {
                    gates.extend([(36, Kind::Pull), (40, Kind::Push)]);
                }
                let mut voxels: Vec<([i32; 3], u8)> = gates
                    .iter()
                    .map(|(x, k)| (cell(*x, 5), k.paint()))
                    .collect();
                if near {
                    // The same, unlinked; the lasers' lenses this way.
                    voxels.extend(gates.iter().map(|(x, k)| {
                        let paint = mmo_protocol::logic::turned(k.paint(), [0, 0, 1]);
                        (cell(*x, 7), paint)
                    }));
                }
                // Their stands, and a door of panels.
                for &(x, _) in &gates {
                    for y in 0..5 {
                        voxels.push((cell(x, y), 3));
                    }
                }
                let door: Vec<[i32; 3]> = (36..40)
                    .filter(|_| !near)
                    .flat_map(|x| (0..12).map(move |y| cell(x, y)))
                    .collect();
                voxels.extend(door.iter().map(|at| (*at, 1)));
                // Cleared first, with whatever links they had (from an earlier run).
                let cleared: Vec<_> = voxels.iter().map(|(at, _)| (*at, 0)).collect();
                for (at, voxel) in cleared.iter().chain(&voxels) {
                    body.set(IVec3::from_array(*at), *voxel);
                    connection.send(mmo_protocol::ClientMessage::Edit {
                        edit: mmo_protocol::VoxelEdit {
                            at: *at,
                            voxel: *voxel,
                            ship: None,
                        },
                    });
                }
                let (a, p, r, n, and, xor) = (
                    cell(12, 5),
                    cell(16, 5),
                    cell(20, 5),
                    cell(24, 5),
                    cell(28, 5),
                    cell(32, 5),
                );
                let mut links = vec![(a, r), (a, n), (a, and), (p, and), (a, xor), (p, xor)];
                links.extend(door.iter().map(|d| (r, *d)));
                if near {
                    links.extend([(a, cell(36, 5)), (a, cell(40, 5))]);
                }
                for (from, to) in links {
                    connection.send(mmo_protocol::ClientMessage::Link {
                        ship: None,
                        from: from.into(),
                        to: to.into(),
                    });
                }
                connection.send(mmo_protocol::ClientMessage::Press {
                    ship: None,
                    at: a.into(),
                });
                *route = voxels
                    .iter()
                    .map(|(at, _)| IVec3::from_array(*at).as_vec3())
                    .collect();
            }
            wanted.step = 1;
        }
        (Some("logic" | "logic-near"), 1) if elapsed > 13.0 => {
            // Taken away again on the server just before the picture (the game keeps them until
            // then), so that the promenade stays clear for everyone.
            if let Some(connection) = &pilot.connection {
                for at in route.drain(..) {
                    connection.send(mmo_protocol::ClientMessage::Edit {
                        edit: mmo_protocol::VoxelEdit {
                            at: at.as_ivec3().to_array(),
                            voxel: 0,
                            ship: None,
                        },
                    });
                }
            }
            wanted.step = 2;
        }
        (Some("ship"), 0) if elapsed > 1.0 => {
            // On the first pad, a step up off the deck: the ship rests on its lowest voxels.
            transform.translation = Vec3::new(10.0, 0.0, -141.0);
            player.heading = 0.5;
            rig.yaw = 0.45;
            rig.pitch = -0.3;
            rig.distance = 3.5;
            if let Some(connection) = &pilot.connection {
                connection.send(mmo_protocol::ClientMessage::NewShip {
                    place: crate::ship::place_of(&Transform::from_xyz(6.125, 0.875, -150.125)),
                    drone: false,
                });
            }
            wanted.step = 1;
        }
        (Some("ship"), 1) => {
            let Some((ship, mut body, _)) = ships
                .iter_mut()
                .find(|(s, _, _)| !s.starter && s.owner == session.name)
            else {
                return;
            };
            let id = ship.id;
            for (at, voxel) in little_ship(&body.grid) {
                body.set(at, voxel);
                if let Some(connection) = &pilot.connection {
                    connection.send(mmo_protocol::ClientMessage::Edit {
                        edit: mmo_protocol::VoxelEdit {
                            at: at.to_array(),
                            voxel,
                            ship: Some(id),
                        },
                    });
                }
            }
            *started = elapsed;
            wanted.step = 2;
        }
        (
            Some(
                "suit" | "launch" | "mine" | "warp" | "portal" | "saturn" | "proxima"
                | "proxima-end" | "leap" | "return" | "panel" | "tunnel" | "stop" | "stopped"
                | "suit-saturn",
            ),
            0,
        ) if elapsed > 1.0 => {
            // The guided way to the hangar, then its lanes to the pad, clear of the ships.
            let pad = session
                .welcome
                .ships
                .iter()
                .find(|s| s.starter && s.owner == session.name)
                .and_then(|s| s.home);
            *route = to_entrance(&deck, transform.translation);
            if let Some(pad) = pad {
                route.extend(
                    mmo_protocol::rules::walk_to_pad(pad)
                        .into_iter()
                        .map(Vec3::from_array),
                );
            }
            *started = elapsed;
            wanted.step = 1;
        }
        (
            Some(
                "suit" | "launch" | "mine" | "warp" | "portal" | "saturn" | "proxima"
                | "proxima-end" | "leap" | "return" | "panel" | "tunnel" | "stop" | "stopped"
                | "suit-saturn",
            ),
            1,
        ) => {
            // Running the guided way to the shuttle, then F.
            while let Some(next) = route.first().copied() {
                if transform.translation.with_y(0.0).distance(next) < 0.6 {
                    route.remove(0);
                } else {
                    break;
                }
            }
            autopilot.0 = route.first().copied();
            rig.yaw += (player.heading - rig.yaw) * 0.1;
            if route.is_empty() {
                autopilot.0 = None;
                let own = ships
                    .iter()
                    .find(|(s, _, _)| s.starter && s.owner == session.name)
                    .map(|(s, _, _)| s.id);
                if let (Some(id), Some(connection), Some(helm)) =
                    (own, &pilot.connection, pilot.helm.as_mut())
                {
                    println!("launch: at the shuttle after {:.1} s", elapsed - *started);
                    helm.ask(connection, id);
                }
                *started = elapsed;
                wanted.step = 2;
            } else if elapsed - *started > 60.0 {
                println!("launch: the shuttle was not reached in 60 s");
                wanted.step = 9;
            }
        }
        (
            Some(
                name @ ("warp" | "portal" | "saturn" | "proxima" | "proxima-end" | "leap"
                | "return" | "panel" | "tunnel" | "stop" | "stopped" | "suit-saturn"),
            ),
            2,
        ) => {
            let (Some(helm), Some(travel)) = (pilot.helm.as_mut(), pilot.travel.as_mut()) else {
                return;
            };
            let t = elapsed - *started;
            if helm.ship.is_none() || helm.launching() > 0 {
                if t > 40.0 {
                    println!("travel: not out of the hangar");
                    wanted.step = 9;
                }
                return;
            }
            let to = cloud.as_deref().unwrap_or(destination(name));
            let id = pilot.cosmos.nav.beacons.iter().position(|b| b.en == to);
            let flown = ships
                .iter()
                .find(|(s, _, _)| s.starter && s.owner == session.name);
            if let (Some(id), Some((ship, _, at))) = (id, flown) {
                if name == "panel" {
                    // The navigation list open, Proxima picked in it.
                    pilot.panel.open = true;
                    pilot.panel.picked = Some(id as u32);
                    *started = elapsed;
                    wanted.step = 4;
                    return;
                }
                println!("travel: autopilot to {to} after {t:.1} s");
                travel.engage(
                    &pilot.cosmos,
                    id as u32,
                    ship.frame,
                    at.translation,
                    elapsed,
                );
                *started = elapsed;
                wanted.step = 3;
            }
        }
        (
            Some(
                name @ ("warp" | "portal" | "saturn" | "proxima" | "proxima-end" | "leap"
                | "return" | "panel" | "tunnel" | "stop" | "stopped" | "suit-saturn"),
            ),
            3,
        ) => {
            let Some(travel) = pilot.travel.as_ref() else {
                return;
            };
            let t = elapsed - *started;
            let flown = ships
                .iter()
                .find(|(s, _, _)| s.starter && s.owner == session.name);
            let warping = flown.is_some_and(|(s, _, _)| s.warp.is_some());
            let phase = travel.phase.clone();
            let shown = pilot.cosmos.shown;
            let done = match name {
                // Well into the warp.
                "warp" => warping && t > 40.0,
                // Out of the warp, the ring ahead.
                "portal" => !travel.engaged() && t > 5.0,
                // Between the two portals.
                "tunnel" => pilot.passage.in_tunnel(time.elapsed_secs_f64() - 1.2),
                // Stopped in the middle of the way.
                "stop" | "stopped" => flown.is_some_and(|(s, _, _)| {
                    matches!(s.frame, mmo_protocol::nav::Frame::Open { .. })
                }),
                // Out of the portal, at Proxima.
                "proxima" => shown == mmo_protocol::nav::PROXIMA && !warping,
                // Out of the leap, the view clear again.
                "leap" => {
                    shown >= mmo_protocol::reach::FIRST
                        && !travel.engaged()
                        && !pilot.passage.holds(time.elapsed_secs_f64() - 3.0)
                }
                _ => !travel.engaged() && t > 5.0,
            };
            let universe = session.universe_time(&time);
            if name.starts_with("stop")
                && flown.is_some_and(|(s, _, _)| {
                    s.warp
                        .is_some_and(|w| universe > w.start + w.duration * 0.5)
                })
                && let Some(helm) = pilot.helm.as_mut()
            {
                helm.stop = true;
            }
            if done
                && name == "return"
                && shown == mmo_protocol::nav::PROXIMA
                && let (Some(travel), Some((ship, _, at))) = (pilot.travel.as_mut(), flown)
            {
                // There, and now back to the station.
                println!("travel: at Proxima after {t:.1} s, back to the station");
                travel.engage(&pilot.cosmos, 0, ship.frame, at.translation, elapsed);
                *started = elapsed;
                return;
            }
            if done {
                println!("travel: {name} after {t:.1} s ({phase:?})");
                *started = elapsed;
                wanted.step = if fights { 7 } else { 4 };
            } else if t > 240.0 {
                println!("travel: {name} not reached ({phase:?})");
                wanted.step = 9;
            }
        }
        (Some("warp" | "tunnel"), 4) => wanted.step = 9,
        (Some("stop"), 4) if elapsed - *started > 3.0 => {
            // Then on again from there, to the end.
            let flown = ships
                .iter()
                .find(|(s, _, _)| s.starter && s.owner == session.name);
            let id = pilot
                .cosmos
                .nav
                .beacons
                .iter()
                .position(|b| b.en == "Jupiter");
            if let (Some(travel), Some((ship, _, at)), Some(id)) =
                (pilot.travel.as_mut(), flown, id)
            {
                println!("travel: stopped at {:?}, on to Jupiter", ship.frame);
                travel.engage(
                    &pilot.cosmos,
                    id as u32,
                    ship.frame,
                    at.translation,
                    elapsed,
                );
                *started = elapsed;
                wanted.step = 5;
            }
        }
        (Some("stop"), 5) if elapsed - *started > 5.0 => {
            if pilot.travel.as_ref().is_some_and(|t| !t.engaged()) {
                println!("travel: at Jupiter after {:.1} s", elapsed - *started);
                wanted.step = 9;
            }
        }
        (Some("proxima-end"), 4) if cloud.is_some() && elapsed - *started > 3.0 => {
            // To the nearest thick gas, no faster than a ship flies: the server follows it.
            let Some((ship, _, at)) =
                (ships.iter()).find(|(s, _, _)| s.starter && s.owner == session.name)
            else {
                return;
            };
            if let (Some(banks), Some(helm)) = (
                mmo_protocol::gas::banks(&pilot.cosmos.nav, ship.frame),
                pilot.helm.as_mut(),
            ) {
                let thick = |p: &Vec3| banks.veil(p.to_array());
                let to = (0..60)
                    .flat_map(|far| (0..100).map(move |k| (far as f32 * 100.0, k as f32)))
                    .map(|(far, k)| {
                        let (turn, up) = (k * 2.4, 1.0 - (k + 0.5) / 50.0);
                        let flat = (1.0 - up * up).sqrt();
                        at.translation + Vec3::new(flat * turn.cos(), up, flat * turn.sin()) * far
                    })
                    .find(|p| thick(p) > 0.6)
                    .unwrap_or(at.translation);
                let way = to - at.translation;
                if way.length() > 5.0 {
                    let step = way.clamp_length_max(100.0 * time.delta_secs());
                    let next = at.translation + step;
                    helm.teleport =
                        Some(Transform::from_translation(next).looking_to(way, Vec3::Y));
                } else {
                    println!("cloud: {:.2} thick at {to:?}", thick(&to));
                    helm.fire = true;
                    *started = elapsed;
                    wanted.step = 5;
                }
            }
        }
        (Some("proxima-end"), 5) => {
            let hold = (ships.iter())
                .find(|(s, _, _)| s.starter && s.owner == session.name)
                .map_or(0, |(s, _, _)| s.hold);
            if hold >= 10 || elapsed - *started > 60.0 {
                println!(
                    "cloud: {hold} in the hold after {:.1} s",
                    elapsed - *started
                );
                wanted.step = 9;
            }
        }
        (
            Some(
                "portal" | "saturn" | "proxima" | "proxima-end" | "leap" | "return" | "stopped"
                | "panel",
            ),
            4,
        ) if elapsed - *started > 3.0 => {
            wanted.step = 9;
        }
        (Some(name @ ("launch" | "mine")), 2) => {
            let launch_only = name == "launch";
            let Some(helm) = pilot.helm.as_mut() else {
                return;
            };
            let t = elapsed - *started;
            if helm.ship.is_none() {
                if t > 8.0 {
                    println!("launch: the controls were not given");
                    wanted.step = 9;
                }
                return;
            }
            // The picture of the launch as it leaves by the mouth.
            if launch_only && helm.launching() <= 2 && t > 4.5 {
                println!("launch: leaving the hangar after {t:.1} s");
                wanted.step = 9;
            }
            if !launch_only && helm.launching() == 0 {
                // Carried to the asteroid's face (here only: the server keeps where it was).
                let rock = Vec3::from_array(mmo_protocol::rules::ASTEROID_CENTER);
                let spot = rock + Vec3::new(0.25, -0.55, 0.8).normalize() * 480.0;
                helm.teleport = Some(Transform::from_translation(spot).looking_at(rock, Vec3::Y));
                helm.fire = true;
                *started = elapsed;
                wanted.step = 3;
            }
        }
        (Some("mine"), 3) if elapsed - *started > 2.5 => {
            wanted.step = 9;
        }
        (Some("journal"), 0) if elapsed > 1.0 => {
            journal.open = true;
            wanted.step = 1;
        }
        (Some("places"), 0) if elapsed > 1.0 => {
            pilot.panel.open = true;
            pilot.panel.picked = Some(4);
            wanted.step = 1;
        }
        (Some("board"), 0) if elapsed > 1.0 => {
            let boarding = crate::journal::own_boarding_spot(&session);
            let pad = boarding - Vec3::X * 5.5;
            *route = to_entrance(&deck, transform.translation);
            route.extend(
                mmo_protocol::rules::walk_to_pad(pad.to_array())
                    .into_iter()
                    .map(Vec3::from_array),
            );
            *started = elapsed;
            wanted.step = 1;
        }
        (Some("board"), 1) => {
            // Along the guided way, one cell's centre after another.
            while let Some(next) = route.first().copied() {
                if transform.translation.with_y(0.0).distance(next) < 0.6 {
                    route.remove(0);
                } else {
                    break;
                }
            }
            autopilot.0 = route.first().copied();
            let heading = player.heading;
            rig.yaw += (heading - rig.yaw) * 0.1;
            // (The quest was given by nobody: that one is there is enough.)
            let foot = crate::journal::own_boarding_spot(&session);
            if transform.translation.distance(foot) < 3.0 {
                println!(
                    "board: there after {:.1} s of running, at {:.1} m from the ramp's foot",
                    elapsed - *started,
                    transform.translation.distance(foot)
                );
                autopilot.0 = None;
                wanted.step = 2;
            } else if elapsed - *started > 25.0 {
                println!("board: the ship was not reached in 25 s");
                autopilot.0 = None;
                wanted.step = 3;
            }
        }
        (Some("board"), 2) => wanted.step = 3,
        _ => {}
    }
}
