//! The game, whatever starts it: the desktop program, the browser (`main.rs`), the Android app
//! (`android/`).

mod asteroid;
mod astro;
mod atmosphere;
mod avatar;
mod blocks;
mod brush;
#[cfg(not(target_arch = "wasm32"))]
mod capture;
mod caves;
mod cockpit;
mod compas;
mod contact;
mod context;
mod daylight;
mod device;
mod dig;
mod entry;
mod fauna;
mod flora;
mod gas;
mod ghost;
mod givers;
mod graphics;
mod hud;
mod human;
mod inventory;
mod join;
mod journal;
mod lamps;
mod landmark;
mod lang;
mod laser;
mod lens;
mod loading;
mod logic;
mod market;
mod memory;
mod menu;
mod names;
mod net;
mod others;
mod pause;
mod people;
mod phone;
mod pilot;
mod places;
mod player;
mod portrait;
mod powers;
mod relativity;
mod ruins;
mod settings;
mod ship;
mod sights;
mod sky;
mod sound;
mod space;
mod station;
mod suit;
mod system;
mod terrain;
mod tips;
mod touch;
mod town;
mod trail;
mod travel;
mod typing;
mod ui;
#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
mod update;
mod voxel;
mod war;
mod way;
#[cfg(any(target_arch = "wasm32", test))]
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
mod web;
#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
mod window_icon;
mod workshop;
mod worlds;
mod yard;

use bevy::prelude::*;
use mmo_protocol::Welcome;

/// Where the installed game looks for its galaxy unless `--server host:port` (or a ws:// or
/// wss:// address) says otherwise: the one on jokogames.com.
#[cfg(not(target_arch = "wasm32"))]
const DEFAULT_SERVER: &str = "wss://jokogames.com/everfold/play/ws";
/// A page served from a development machine looks for the local server.
#[cfg(target_arch = "wasm32")]
const DEFAULT_SERVER: &str = "127.0.0.1:7777";

#[derive(States, Default, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Screen {
    #[default]
    Menu,
    /// Welcomed: the loading screen, drawn before the world is built behind it.
    Loading,
    Playing,
}

/// The server address the game connects to (`--server host:port`). `--connect` presses EMBARQUER
/// at once, for testing.
#[derive(Resource)]
pub struct ServerAddress(pub String);

/// What the server said when the player came in, and when (by the game's clock).
#[derive(Resource)]
pub struct Session {
    pub name: String,
    pub welcome: Welcome,
    pub started: f64,
}

/// Everything that belongs to a session, removed when it ends.
#[derive(Component)]
pub struct InGame;

/// Where a page finds its server: beside itself, `wss://<host>/<its directory>/ws`, which the web
/// server carries to the game server; on a development machine (`localhost`, `127.0.0.1`), the
/// local server's plain `ws://`. `?server=` in the page's address overrides both.
#[cfg(target_arch = "wasm32")]
fn page_server() -> String {
    let Some(location) = web_sys::window().map(|w| w.location()) else {
        return DEFAULT_SERVER.to_string();
    };
    if let Ok(search) = location.search()
        && let Ok(params) = web_sys::UrlSearchParams::new_with_str(&search)
        && let Some(server) = params.get("server")
    {
        return server;
    }
    let host = location.host().unwrap_or_default();
    let hostname = location.hostname().unwrap_or_default();
    if hostname == "localhost" || hostname == "127.0.0.1" || hostname.is_empty() {
        return DEFAULT_SERVER.to_string();
    }
    let path = location.pathname().unwrap_or_default();
    let directory = path.rsplit_once('/').map_or("", |(before, _)| before);
    let secure = location.protocol().is_ok_and(|p| p == "https:");
    format!(
        "{}://{host}{directory}/ws",
        if secure { "wss" } else { "ws" }
    )
}

pub fn main() {
    #[cfg(target_arch = "wasm32")]
    {
        web::start_once();
        web::reserve_memory();
    }
    #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
    update::on_launch();
    #[cfg(not(target_arch = "wasm32"))]
    let mut server = DEFAULT_SERVER.to_string();
    #[cfg(target_arch = "wasm32")]
    let mut server = page_server();
    let mut auto_connect = false;
    let mut name = None;
    let mut capture = None;
    let mut scenario = None;
    let mut graphics = None;
    let mut show = None;
    let mut watch = None;
    // As on a phone (`--touch`), its screen so many points wide and high (`--size 844x390`).
    let mut touch = false;
    let mut size = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--server"
            && let Some(value) = args.next()
        {
            server = value;
        }
        if arg == "--capture"
            && let Some(value) = args.next()
        {
            capture = Some(value);
        }
        if arg == "--scenario"
            && let Some(value) = args.next()
        {
            scenario = Some(value);
        }
        if arg == "--show"
            && let Some(value) = args.next()
        {
            show = Some(value);
        }
        if arg == "--watch"
            && let Some(value) = args.next()
        {
            watch = Some(value);
        }
        if arg == "--graphics"
            && let Some(value) = args.next()
        {
            graphics = Some(value);
        }
        if arg == "--name"
            && let Some(value) = args.next()
        {
            name = Some(value);
        }
        if arg == "--touch" {
            touch = true;
        }
        if arg == "--size"
            && let Some((wide, high)) = args.next().and_then(|s| {
                s.split_once('x')
                    .map(|(a, b)| (a.to_string(), b.to_string()))
            })
            && let (Ok(wide), Ok(high)) = (wide.parse::<u32>(), high.parse::<u32>())
        {
            size = Some((wide, high));
        }
        if arg == "--connect" {
            auto_connect = true;
        }
    }

    let mut window = Window {
        title: format!("Everfold v{}", env!("CARGO_PKG_VERSION")),
        // In the browser: the canvas fills the page.
        fit_canvas_to_parent: true,
        ..default()
    };
    if let Some((wide, high)) = size {
        window.resolution =
            bevy::window::WindowResolution::new(wide * 2, high * 2).with_scale_factor_override(2.0);
    }
    // A capture runs out of sight: off every screen and without taking the focus, so it never
    // pops up over what the player is doing. Not minimized: a minimized window draws nothing.
    if capture.is_some() {
        memory::turn_off();
        window.focused = false;
        window.position = bevy::window::WindowPosition::At(IVec2::new(-20_000, -20_000));
        // Unthrottled, so the frame rate it reports is what the machine can draw.
        window.present_mode = bevy::window::PresentMode::AutoNoVsync;
    }

    // Nor is it heard.
    let silent = capture.is_some();
    let auto_connect = auto_connect || capture.is_some();
    let mut app = App::new();
    #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
    app.add_plugins(window_icon::WindowIconPlugin);
    app.add_plugins(
        DefaultPlugins
            .set(WindowPlugin {
                primary_window: Some(window),
                ..default()
            })
            // Every asset is inside the binary: nothing to ask the web server for, not even a
            // `.meta` beside it.
            .set(AssetPlugin {
                meta_check: bevy::asset::AssetMetaCheck::Never,
                ..default()
            }),
    );
    // The meshes' buffers grow by being copied into larger ones: up to 512 MB each, as Bevy has them, a
    // copy asks for more than a card of 4 GB has left once the station is there, and the game closes.
    if let Some(render_app) = app.get_sub_app_mut(bevy::render::RenderApp) {
        render_app.insert_resource(bevy::render::mesh::allocator::MeshAllocatorSettings {
            slab_allocator_settings: bevy::render::slab_allocator::SlabAllocatorSettings {
                max_slab_size: 96 << 20,
                large_threshold: 48 << 20,
                ..default()
            },
            ..default()
        });
    }
    // A capture is a test run: it looks for no update (but may be a picture of one).
    #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
    let (look_for_updates, shown) = (
        capture.is_none() || std::env::var_os("MMO_UPDATES").is_some(),
        std::env::var("MMO_UPDATE")
            .ok()
            .and_then(|p| p.parse().ok()),
    );
    // Out of focus winit would slow a capture down to a few frames a second.
    #[cfg(not(target_arch = "wasm32"))]
    if capture.is_some() {
        app.insert_resource(bevy::winit::WinitSettings {
            focused_mode: bevy::winit::UpdateMode::Continuous,
            unfocused_mode: bevy::winit::UpdateMode::Continuous,
        });
    }
    #[cfg(not(target_arch = "wasm32"))]
    app.insert_resource(capture::Capture(capture))
        .insert_resource(capture::Show(show))
        .insert_resource(capture::Watch(watch))
        .insert_resource(capture::CaptureScenario {
            name: scenario,
            step: 0,
        })
        .add_plugins(capture::CapturePlugin);
    #[cfg(target_arch = "wasm32")]
    let _ = (capture, scenario, show, watch);
    if let Some(name) = name {
        app.insert_resource(menu::LastName(name));
    }
    app.add_plugins(touch::TouchPlugin { given: touch });
    app.insert_resource(ClearColor(Color::BLACK))
        .insert_resource(ServerAddress(server))
        .insert_resource(menu::AutoConnect(auto_connect))
        .add_systems(Startup, (use_full_font, version))
        .init_state::<Screen>()
        .add_plugins((
            sky::SkyPlugin,
            menu::MenuPlugin,
            loading::LoadingPlugin,
            system::SystemPlugin,
            station::StationPlugin,
            player::PlayerPlugin,
            journal::JournalPlugin,
            hud::HudPlugin,
            space::SpacePlugin,
            terrain::TerrainPlugin,
            (
                atmosphere::AtmospherePlugin,
                astro::AstroPlugin,
                gas::GasPlugin,
            ),
            voxel::VoxelPlugin,
            compas::CompasPlugin,
            (others::OthersPlugin, people::PeoplePlugin, join::JoinPlugin),
            ship::ShipPlugin,
        ))
        .add_plugins(asteroid::AsteroidPlugin)
        .add_plugins((
            graphics::GraphicsPlugin {
                given: graphics,
                capture: silent,
            },
            settings::SettingsPlugin,
            (lens::LensPlugin, lamps::LampsPlugin),
            context::ContextPlugin,
            (
                fauna::FaunaPlugin,
                flora::FloraPlugin,
                ruins::RuinsPlugin,
                daylight::DaylightPlugin,
            ),
            entry::EntryPlugin,
            (logic::LogicPlugin, laser::LaserPlugin, worlds::WorldsPlugin),
        ))
        .add_plugins((travel::TravelPlugin, pilot::PilotPlugin))
        .add_plugins((war::WarPlugin, workshop::WorkshopPlugin))
        .add_plugins(sound::SoundPlugin { silent })
        .add_plugins((
            ui::UiPlugin,
            cockpit::CockpitPlugin,
            trail::TrailPlugin,
            (
                names::NamesPlugin,
                landmark::LandmarkPlugin,
                relativity::RelativityPlugin,
            ),
            inventory::InventoryPlugin,
            (caves::CavesPlugin, dig::DigPlugin),
            typing::TypingPlugin,
            (pause::PausePlugin, sights::SightsPlugin, yard::YardPlugin),
            (
                contact::ContactPlugin,
                town::TownPlugin,
                powers::PowersPlugin,
                ghost::GhostPlugin,
                market::MarketPlugin,
                suit::SuitPlugin,
                givers::GiversPlugin,
                tips::TipsPlugin,
            ),
        ))
        .add_systems(OnExit(Screen::Playing), end_session);
    #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
    if look_for_updates || shown.is_some() {
        app.add_plugins(update::UpdatePlugin {
            shown: shown.filter(|_| !look_for_updates),
        });
    }
    #[cfg(target_arch = "wasm32")]
    app.add_plugins(web::WebPlugin);
    #[cfg(feature = "solo")]
    app.add_plugins(net::SoloPlugin);
    app.run();
}

fn end_session(mut commands: Commands, entities: Query<Entity, With<InGame>>) {
    for entity in &entities {
        commands.entity(entity).despawn();
    }
    commands.remove_resource::<Session>();
}

/// The version, faint in the bottom left corner of every screen.
fn version(mut commands: Commands) {
    commands.spawn((
        Pickable::IGNORE,
        GlobalZIndex(2),
        ui::floating(
            concat!("v", env!("CARGO_PKG_VERSION")),
            10.5,
            500,
            ui::SOFT.with_alpha(0.6),
        ),
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(13.0),
            bottom: Val::Px(4.0),
            ..default()
        },
    ));
}

/// The font every text uses: Saira, in all its weights, which has the accents and signs French
/// needs (the built-in one has ASCII only). Its licence is beside it in `assets/`.
fn use_full_font(mut fonts: ResMut<Assets<Font>>) {
    let font = Font::from_bytes(include_bytes!("../assets/Saira.ttf").to_vec());
    fonts.insert(AssetId::default(), font).ok();
}
