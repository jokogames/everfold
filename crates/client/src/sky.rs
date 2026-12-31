//! The camera and what lies behind everything: the real sky, every catalogued star bright enough
//! seen from where the player is (`mmo_protocol::stars`), each placed where it truly lies, on a
//! sphere that travels with the camera so it never gets closer. No picture of the sky: the
//! stars are drawn again only when the player changes system, and cost one draw call.

use bevy::asset::{RenderAssetUsages, embedded_asset};
use bevy::camera::visibility::NoFrustumCulling;
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::light::cluster::ClusterConfig;
use bevy::math::DVec3;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::platform::time::Instant;
use bevy::post_process::bloom::Bloom;
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, Extent3d, TextureDimension, TextureFormat};
use bevy::shader::ShaderRef;
use bevy::tasks::{AsyncComputeTaskPool, Task, block_on, futures_lite::future};

use mmo_protocol::{afar, milkyway, nav, stars, universe};

use crate::Screen;

/// How far the sky is drawn: beyond every orbit of the system (a light-week and more), within the
/// camera's far plane. The projection is reversed and infinite, so depth stays precise however far
/// this is.
const STARS_RADIUS: f64 = 2.0e14;
/// The glow lies just behind the stars.
const GLOW_RADIUS: f32 = 2.2e14;
/// For what is seen through to be drawn from the farthest on, how much farther than anything else the
/// stars and galaxies are: they are round the camera, at no distance from it as Bevy counts.
const BEHIND_ALL: f32 = -1.0e17;
pub const FAR_PLANE: f32 = 1.0e16;
/// Clusters of the view in the browser. WebGL2 holds at most 16 384 light indices over all of
/// them; past that the rest go dark, in tiles and changing from frame to frame. Few clusters keep
/// every station light within it, whatever the view.
pub const WEB_CLUSTERS: u32 = 256;

pub struct SkyPlugin;

impl Plugin for SkyPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "stars.wgsl");
        embedded_asset!(app, "glow.wgsl");
        embedded_asset!(app, "galaxy.wgsl");
        app.add_plugins(MaterialPlugin::<StarsMaterial>::default())
            .add_plugins(MaterialPlugin::<GlowMaterial>::default())
            .add_plugins(MaterialPlugin::<GalaxyMaterial>::default());
        // The Sun's shadows only keep it from lighting the deck through the hull: coarse will do.
        app.insert_resource(bevy::light::DirectionalLightShadowMap { size: 1024 })
            .insert_resource(GlobalAmbientLight {
                color: Color::srgb(0.6, 0.7, 1.0),
                brightness: 160.0,
                ..default()
            })
            .init_resource::<SkySeen>()
            .init_resource::<SkyStars>()
            .init_resource::<SkyGlow>()
            .insert_resource(Eye(1.0))
            .init_resource::<FarGalaxies>()
            .add_systems(Startup, (spawn_camera, spawn_glow))
            .add_systems(
                Update,
                (draw_stars, (look_around, draw_faint).chain(), draw_galaxies),
            )
            .add_systems(Update, drift_in_menu.run_if(in_state(Screen::Menu)))
            .add_systems(
                Update,
                sky_light.run_if(
                    resource_changed::<crate::graphics::Graphics>
                        .or_else(resource_changed::<crate::relativity::Rush>)
                        .or_else(resource_changed::<Eye>),
                ),
            )
            .add_systems(
                PostUpdate,
                keep_sky_around_camera.before(TransformSystems::Propagate),
            );
    }
}

#[derive(Component)]
pub struct MainCamera;

#[derive(Component)]
struct Sky;

fn spawn_camera(mut commands: Commands) {
    commands.spawn((
        MainCamera,
        Camera3d::default(),
        Tonemapping::None,
        // Voxels need no smoothing of their edges: not drawing every pixel four times is worth more.
        Msaa::Off,
        Bloom {
            intensity: 0.1,
            ..Bloom::NATURAL
        },
        Projection::Perspective(PerspectiveProjection {
            fov: 60f32.to_radians(),
            near: 0.1,
            far: FAR_PLANE,
            ..default()
        }),
        Transform::from_xyz(0.0, 0.0, 0.0),
        clusters(),
    ));
}

/// How the view is cut for the lights: Bevy's default where lights are held in storage buffers,
/// [`WEB_CLUSTERS`] in the browser.
fn clusters() -> ClusterConfig {
    if cfg!(target_arch = "wasm32") {
        ClusterConfig::FixedZ {
            total: WEB_CLUSTERS,
            z_slices: 8,
            z_config: default(),
            dynamic_resizing: true,
        }
    } else {
        ClusterConfig::default()
    }
}

/// The stars' material: how bright the sky is drawn, and the magnitude at which a star is a
/// single faint pixel (see `stars.wgsl`).
#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
pub struct StarsMaterial {
    /// x: brightness, y: the magnitude of a one-pixel star.
    #[uniform(0)]
    light: Vec4,
    /// Which way the ship goes, as long as its share of light's speed ([`crate::relativity`]).
    #[uniform(1)]
    rush: Vec4,
}

impl Material for StarsMaterial {
    fn vertex_shader() -> ShaderRef {
        "embedded://mmo_client/stars.wgsl".into()
    }

    fn fragment_shader() -> ShaderRef {
        "embedded://mmo_client/stars.wgsl".into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Add
    }

    fn depth_bias(&self) -> f32 {
        BEHIND_ALL
    }

    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }
}

/// The glow's material: the map, and how bright it is drawn.
#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
pub struct GlowMaterial {
    #[texture(0)]
    #[sampler(1)]
    map: Handle<Image>,
    #[uniform(2)]
    light: Vec4,
    #[uniform(3)]
    rush: Vec4,
    /// From the game's frame to the galaxy's axes.
    #[uniform(4)]
    axes: Mat4,
}

impl Material for GlowMaterial {
    fn fragment_shader() -> ShaderRef {
        "embedded://mmo_client/glow.wgsl".into()
    }

    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }
}

/// The glow of the galaxy seen from the Sun, worked out by `mmo-starmap` from the model of
/// `mmo_protocol::milkyway` and its named clouds: the same from every system near the Sun.
const GLOW_MAP: &[u8] = include_bytes!("../assets/sky.jpg");
/// How bright the galaxy's middle is drawn.
const GLOW: f32 = 0.55;
/// Farther than this from the Sun, light years, the sky is another: its glow is worked out anew,
/// in the background, from there.
const ANOTHER_SKY: f64 = 40.0;
/// The size of a map worked out so.
const OWN_MAP: (usize, usize) = if cfg!(target_arch = "wasm32") {
    (512, 128)
} else {
    (1024, 256)
};

#[derive(Component)]
struct Glow;

/// A map of the sky's glow: square roots of its colours, as [`milkyway::encode_map`] makes them,
/// four bytes to a point.
#[derive(Clone)]
struct GlowMap {
    width: usize,
    height: usize,
    rgba: Vec<u8>,
}

impl GlowMap {
    /// The one the game ships, seen from the Sun.
    fn shipped() -> Self {
        use bevy::image::{CompressedImageFormats, ImageType};
        let picture = Image::from_buffer(
            GLOW_MAP,
            ImageType::Extension("jpg"),
            CompressedImageFormats::NONE,
            // (Square roots of light, not a picture's colours: read as they are.)
            false,
            ImageSampler::Default,
            RenderAssetUsages::MAIN_WORLD,
        )
        .expect("the shipped map is sound");
        GlowMap {
            width: picture.width() as usize,
            height: picture.height() as usize,
            rgba: picture.data.unwrap_or_default(),
        }
    }

    fn from_light(light: &[[f32; 3]], width: usize) -> Self {
        let rgba = milkyway::encode_map(light)
            .chunks(3)
            .flat_map(|c| [c[0], c[1], c[2], 255])
            .collect();
        GlowMap {
            width,
            height: light.len() / width,
            rgba,
        }
    }

    /// Each two by two points made one.
    fn halved(&self) -> Self {
        let (width, height) = (self.width / 2, self.height / 2);
        let at = |x: usize, y: usize, c: usize| u32::from(self.rgba[(y * self.width + x) * 4 + c]);
        let rgba = (0..height * width * 4)
            .map(|i| {
                let (x, y, c) = (i / 4 % width * 2, i / 4 / width * 2, i % 4);
                ((at(x, y, c) + at(x + 1, y, c) + at(x, y + 1, c) + at(x + 1, y + 1, c) + 2) / 4)
                    as u8
            })
            .collect();
        GlowMap {
            width,
            height,
            rgba,
        }
    }

    /// How bright it is there, from 0 to 1 (green light).
    fn light(&self, u: f64, v: f64) -> f32 {
        let x = ((u * self.width as f64) as usize).min(self.width - 1);
        let y = ((v * self.height as f64) as usize).min(self.height - 1);
        let root = f32::from(self.rgba[(y * self.width + x) * 4 + 1]) / 255.0;
        root * root * milkyway::MAP_MOST
    }

    fn image(self) -> Image {
        let mut map = Image::new(
            Extent3d {
                width: self.width as u32,
                height: self.height as u32,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            self.rgba,
            TextureFormat::Rgba8Unorm,
            RenderAssetUsages::RENDER_WORLD,
        );
        // Round the sky the map wraps.
        map.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
            address_mode_u: ImageAddressMode::Repeat,
            mag_filter: ImageFilterMode::Linear,
            min_filter: ImageFilterMode::Linear,
            ..default()
        });
        map
    }
}

/// A map being worked out for where one is, a few rows at a time where nothing runs beside the game.
struct Making {
    viewer: [f64; 3],
    /// Points across: a coarse map first, shown while the fine one is made.
    width: usize,
    light: Vec<[f32; 3]>,
    task: Option<Task<Vec<[f32; 3]>>>,
}

impl Making {
    fn start(viewer: [f64; 3], width: usize) -> Self {
        let height = width * OWN_MAP.1 / OWN_MAP.0;
        let row = move |j: usize, light: &mut Vec<[f32; 3]>| {
            afar::sky_row(viewer, width, height, j, light);
        };
        Making {
            viewer,
            width,
            light: Vec::new(),
            task: in_rows(height, row),
        }
    }
}

/// So many rows worked out beside the game, where it can be: a row at a time, for others to have
/// their turn between, and for it to stop when nobody wants it any more.
fn in_rows(
    rows: usize,
    row: impl Fn(usize, &mut Vec<[f32; 3]>) + Send + 'static,
) -> Option<Task<Vec<[f32; 3]>>> {
    (!cfg!(target_arch = "wasm32")).then(|| {
        AsyncComputeTaskPool::get().spawn(async move {
            let mut light = Vec::new();
            for j in 0..rows {
                row(j, &mut light);
                future::yield_now().await;
            }
            light
        })
    })
}

/// How much of the sky's light the eye lets through where one is ([`afar::eye`]).
#[derive(Resource, PartialEq)]
struct Eye(f32);

/// The map drawn now, and the one being made.
#[derive(Resource, Default)]
struct SkyGlow {
    /// From where it is seen (light years from the Sun), and how finely it is drawn.
    of: Option<([f64; 3], usize)>,
    making: Option<Making>,
    /// It changed: the faint stars are to be placed again.
    faint: Option<([f64; 3], GlowMap)>,
}

/// From the game's frame to the axes the map seen from there is drawn along, as the shader wants it.
fn map_axes(viewer: [f64; 3]) -> Mat4 {
    let axes = afar::sky_axes(viewer);
    let column = |k: usize| Vec4::new(axes[0][k] as f32, axes[1][k] as f32, axes[2][k] as f32, 0.0);
    Mat4::from_cols(column(0), column(1), column(2), Vec4::W)
}

/// The Milky Way's diffuse light, on a sphere behind the stars.
fn spawn_glow(
    mut commands: Commands,
    graphics: Res<crate::graphics::Graphics>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<GlowMaterial>>,
) {
    // Seen from the inside: the sphere is turned inside out.
    let sphere = Sphere::new(GLOW_RADIUS)
        .mesh()
        .uv(64, 32)
        .with_inverted_winding()
        .expect("an indexed triangle list");
    // (Black until `look_around` gives it its map.)
    let dark = GlowMap {
        width: 1,
        height: 1,
        rgba: vec![0, 0, 0, 255],
    };
    commands.spawn((
        Sky,
        Glow,
        Mesh3d(meshes.add(sphere)),
        MeshMaterial3d(materials.add(GlowMaterial {
            map: images.add(dark.image()),
            light: Vec4::new(GLOW * graphics.sky(), 0.0, 0.0, 0.0),
            rush: Vec4::ZERO,
            axes: map_axes([0.0; 3]),
        })),
        NoFrustumCulling,
        bevy::light::NotShadowCaster,
        Transform::default(),
    ));
}

/// Gives the sky the glow of where one is: the shipped map near the Sun, elsewhere one worked out
/// from the same model, clouds and all, without holding a frame.
fn look_around(
    cosmos: Res<crate::space::Cosmos>,
    graphics: Res<crate::graphics::Graphics>,
    mut sky: ResMut<SkyGlow>,
    mut pupil: ResMut<Eye>,
    glows: Query<&MeshMaterial3d<GlowMaterial>, With<Glow>>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<GlowMaterial>>,
) {
    let at = nav::catalog_position(cosmos.shown);
    let near = at.iter().map(|c| c * c).sum::<f64>().sqrt() < ANOTHER_SKY;
    let viewer = if near { [0.0; 3] } else { at };
    let detail = graphics.sky_detail();
    if sky.of == Some((viewer, detail)) {
        sky.making = None;
        return;
    }
    let mut whole = true;
    let mut eye = 1.0;
    let map = if near {
        sky.making = None;
        let mut map = GlowMap::shipped();
        for _ in detail..2 {
            map = map.halved();
        }
        map
    } else {
        if sky.making.as_ref().is_none_or(|m| m.viewer != viewer) {
            sky.making = Some(Making::start(viewer, OWN_MAP.0 / 4));
        }
        let Some(making) = &mut sky.making else {
            return;
        };
        let width = making.width;
        let height = width * OWN_MAP.1 / OWN_MAP.0;
        match &mut making.task {
            Some(task) => match block_on(future::poll_once(task)) {
                Some(light) => making.light = light,
                None => return,
            },
            None => {
                let row = making.light.len() / width;
                afar::sky_row(viewer, width, height, row, &mut making.light);
            }
        }
        if making.light.len() < width * height {
            return;
        }
        eye = afar::eye(afar::mean(viewer, &making.light, width));
        // (Asked once: which galaxy a place is in takes a while to find, and there are 262,144 points.)
        let by_latitude = afar::by_latitude(viewer);
        for c in &mut making.light {
            *c = c.map(|c| c * eye);
            if by_latitude {
                afar::soften(c);
            }
        }
        let map = GlowMap::from_light(&making.light, width);
        whole = width == OWN_MAP.0;
        sky.making = (!whole).then(|| Making::start(viewer, OWN_MAP.0));
        map
    };
    if whole {
        sky.of = Some((viewer, detail));
    }
    pupil.set_if_neq(Eye(eye));
    for glow in &glows {
        if let Some(mut material) = materials.get_mut(&glow.0) {
            material.map = images.add(map.clone().image());
            material.axes = map_axes(viewer);
            material.light.y = f32::from(afar::by_latitude(viewer));
        }
    }
    if whole {
        sky.faint = Some((viewer, map));
    }
}

/// The stars too faint for the catalogue the game carries, as many as the settings ask for.
#[derive(Component)]
struct FaintStars;

/// Places the faint stars again when the sky's glow has changed.
fn draw_faint(
    mut commands: Commands,
    graphics: Res<crate::graphics::Graphics>,
    eye: Res<Eye>,
    mut sky: ResMut<SkyGlow>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StarsMaterial>>,
    old: Query<Entity, With<FaintStars>>,
) {
    let Some((viewer, map)) = sky.faint.take() else {
        return;
    };
    for entity in &old {
        commands.entity(entity).despawn();
    }
    let count = graphics.faint_stars();
    if count == 0 {
        return;
    }
    // (Placed along the Milky Way's axes: turned to those of the galaxy one is in.)
    let turn = map_axes(viewer).transpose() * map_axes([0.0; 3]);
    let turn = Mat3::from_mat4(turn).as_dmat3();
    let by_latitude = afar::by_latitude(viewer);
    let seen = |u: f64, v: f64| {
        if !by_latitude {
            return map.light(u, v);
        }
        let up = milkyway::map_direction(u, v)[2].clamp(-1.0, 1.0);
        map.light(
            u,
            afar::latitude_row(up.asin() / std::f64::consts::FRAC_PI_2),
        )
    };
    let mut squares = Squares::default();
    for star in milkyway::faint_stars(count, FAINTEST as f32, seen) {
        let color = stars::bv_color(f64::from(star.bv));
        squares.add(
            turn * DVec3::from_array(star.direction),
            color,
            star.magnitude,
        );
    }
    commands.spawn((
        Sky,
        FaintStars,
        Mesh3d(meshes.add(squares.mesh())),
        MeshMaterial3d(materials.add(StarsMaterial {
            light: Vec4::new(graphics.sky() * eye.0, PIXEL_MAGNITUDE, 0.0, 0.0),
            rush: Vec4::ZERO,
        })),
        NoFrustumCulling,
        bevy::light::NotShadowCaster,
        Transform::default(),
    ));
}

/// The material of a galaxy seen from afar: its picture, and how bright it is drawn.
#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
pub struct GalaxyMaterial {
    #[texture(0)]
    #[sampler(1)]
    picture: Handle<Image>,
    #[uniform(2)]
    light: Vec4,
    #[uniform(3)]
    rush: Vec4,
}

impl Material for GalaxyMaterial {
    fn vertex_shader() -> ShaderRef {
        "embedded://mmo_client/galaxy.wgsl".into()
    }

    fn fragment_shader() -> ShaderRef {
        "embedded://mmo_client/galaxy.wgsl".into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Add
    }

    fn depth_bias(&self) -> f32 {
        BEHIND_ALL
    }

    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }
}

/// The points across a galaxy's picture.
const PORTRAIT: usize = if cfg!(target_arch = "wasm32") {
    128
} else {
    256
};
/// The points across the picture of one that looks so wide (half its square, against its distance):
/// about two for a point of the screen, none wasted on the small ones.
fn points(half: f64) -> usize {
    ((half / 0.000_3) as usize)
        .next_power_of_two()
        .clamp(32, PORTRAIT)
}
/// Farther than this from where they were drawn, light years, galaxies are drawn anew.
const ANOTHER_VIEW: f64 = 2_000.0;

/// A galaxy's picture being drawn: what is seen, the light worked out so far, and the task at it.
type Drawing = (afar::Portrait, Vec<[f32; 3]>, Option<Task<Vec<[f32; 3]>>>);

/// The galaxies seen whole, from where they were drawn, and those still to draw.
#[derive(Resource, Default)]
struct FarGalaxies {
    from: Option<[f64; 3]>,
    making: Vec<Drawing>,
}

/// A galaxy drawn on the sky.
#[derive(Component)]
struct FarGalaxy;

/// The other galaxies on the sky, each a picture worked out from its shape and seen from where one
/// is, in the background.
#[allow(clippy::too_many_arguments)]
fn draw_galaxies(
    mut commands: Commands,
    cosmos: Res<crate::space::Cosmos>,
    graphics: Res<crate::graphics::Graphics>,
    eye: Res<Eye>,
    mut far: ResMut<FarGalaxies>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<GalaxyMaterial>>,
    old: Query<Entity, With<FarGalaxy>>,
) {
    let viewer = nav::catalog_position(cosmos.shown);
    let moved =
        |from: [f64; 3]| DVec3::from_array(from).distance(DVec3::from_array(viewer)) > ANOTHER_VIEW;
    if far.from.is_none_or(moved) {
        far.from = Some(viewer);
        for entity in &old {
            commands.entity(entity).despawn();
        }
        far.making = afar::portraits(viewer)
            .into_iter()
            .map(|portrait| {
                let size = points(portrait.half);
                let task = in_rows(size, move |j, light| portrait.row(size, j, light));
                (portrait, Vec::new(), task)
            })
            .collect();
    }
    let Some((portrait, light, task)) = far.making.last_mut() else {
        return;
    };
    let size = points(portrait.half);
    match task {
        Some(task) => match block_on(future::poll_once(task)) {
            Some(done) => *light = done,
            None => return,
        },
        None => portrait.row(size, light.len() / size, light),
    }
    if light.len() < size * size {
        return;
    }
    let picture = GlowMap::from_light(light, size).image();
    let [way, right, up] = [portrait.way, portrait.right, portrait.up].map(DVec3::from_array);
    let half = portrait.half;
    let corners = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)];
    let places: Vec<[f32; 3]> = corners
        .iter()
        .map(|(x, y)| {
            let to = way + right * (x * half) + up * (y * half);
            (to.normalize() * STARS_RADIUS).as_vec3().to_array()
        })
        .collect();
    let within: Vec<[f32; 2]> = corners
        .iter()
        .map(|(x, y)| [(*x as f32 + 1.0) * 0.5, (1.0 - *y as f32) * 0.5])
        .collect();
    let square = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, places)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, within)
    .with_inserted_indices(Indices::U32(vec![0, 1, 2, 0, 2, 3]));
    commands.spawn((
        Sky,
        FarGalaxy,
        Mesh3d(meshes.add(square)),
        MeshMaterial3d(materials.add(GalaxyMaterial {
            picture: images.add(picture),
            light: Vec4::splat(GLOW * graphics.sky() * eye.0),
            rush: Vec4::ZERO,
        })),
        NoFrustumCulling,
        bevy::light::NotShadowCaster,
        Transform::default(),
    ));
    far.making.pop();
}

/// The squares stars are drawn on: four corners each, all at the star's place on the sky, its
/// colour and apparent magnitude in their colour.
#[derive(Default)]
struct Squares {
    positions: Vec<[f32; 3]>,
    corners: Vec<[f32; 2]>,
    colors: Vec<[f32; 4]>,
    indices: Vec<u32>,
}

impl Squares {
    fn add(&mut self, way: DVec3, c: [f32; 3], magnitude: f32) {
        let at = (way * STARS_RADIUS).as_vec3().to_array();
        let first = self.positions.len() as u32;
        for corner in [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]] {
            self.positions.push(at);
            self.corners.push(corner);
            self.colors.push([c[0], c[1], c[2], magnitude]);
        }
        self.indices
            .extend([first, first + 1, first + 2, first, first + 2, first + 3]);
    }

    fn mesh(self) -> Mesh {
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::RENDER_WORLD,
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, self.corners)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, self.colors)
        .with_inserted_indices(Indices::U32(self.indices))
    }
}

/// The magnitude of a star drawn as one faint pixel at the default brightness: about what an eye
/// sees on a dark night.
const PIXEL_MAGNITUDE: f32 = 6.5;
/// Stars fainter than this, seen from where the player is, are not drawn at all.
const FAINTEST: f64 = 8.5;

/// Where the sky is seen from, and the stars it leaves out (those the system draws itself).
#[derive(Resource, Default)]
pub struct SkySeen {
    from: Option<usize>,
    /// The stars of another galaxy being looked for, from there.
    looking: Option<(usize, universe::Looking)>,
}

impl SkySeen {
    /// Whether its stars are still being looked for.
    pub fn unfinished(&self) -> bool {
        self.looking.is_some()
    }
}

/// The stars a click on the sky can pick: their way from the viewer (the game's frame, which is
/// the scene's), how bright they look, their catalogue id
/// or, in another galaxy, their beacon ([`universe::BEACONS`] and on); the viewer, light years from
/// the Sun.
#[derive(Resource, Default)]
pub struct SkyStars {
    pub viewer: [f64; 3],
    pub stars: Vec<(Vec3, f32, u32)>,
}

/// Fainter than this, a star is not picked by a click.
const PICKED: f64 = 7.0;

impl SkyStars {
    /// The star a look along `way` points at: the brightest near enough to it, within some
    /// pixels' worth (`around`, radians).
    pub fn at(&self, way: Vec3, around: f32) -> Option<u32> {
        let way = way.normalize_or_zero();
        self.stars
            .iter()
            .filter_map(|(dir, magnitude, id)| {
                let aside = dir.angle_between(way);
                // Bright stars are picked from a little further off.
                let reach = around * (1.0 + (PICKED as f32 - magnitude).max(0.0) * 0.3);
                (aside < reach).then_some((magnitude + aside / around, *id))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, id)| id)
    }
}

/// The sky from the shown system: every catalogued star bright enough from there, each a small
/// square on the sky's sphere that the shader turns into a point of its brightness and colour.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn draw_stars(
    mut commands: Commands,
    cosmos: Res<crate::space::Cosmos>,
    mut seen: ResMut<SkySeen>,
    mut pickable: ResMut<SkyStars>,
    graphics: Res<crate::graphics::Graphics>,
    eye: Res<Eye>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StarsMaterial>>,
    old: Query<Entity, With<CataloguedStars>>,
    loading: Option<Res<crate::loading::Loading>>,
) {
    let viewer = nav::catalog_position(cosmos.shown);
    if seen.from != Some(cosmos.shown) {
        seen.from = Some(cosmos.shown);
        seen.looking =
            made_sky(viewer).then(|| (cosmos.shown, universe::Looking::new(viewer, FAINTEST)));
        for entity in &old {
            commands.entity(entity).despawn();
        }
        // (None to pick until those of here are known.)
        pickable.stars.clear();
    } else if seen.looking.is_none() {
        return;
    }
    let mut made = None;
    if let Some((_, looking)) = &mut seen.looking {
        // (Seconds of work in a browser.)
        let (since, long) = (Instant::now(), crate::loading::a_piece(loading.is_some()));
        while !looking.go_on() {
            if since.elapsed() > long {
                return;
            }
        }
        made = Some(std::mem::take(&mut looking.seen));
        seen.looking = None;
    }
    let catalog = stars::Catalog::parse(stars::BRIGHT).expect("the shipped catalogue is sound");
    let left_out = &nav::drawn_stars(cosmos.shown);
    pickable.viewer = viewer;
    let mut squares = if let Some(made) = made {
        // Another galaxy: its stars are worked out from its shape, each at its address.
        let mut squares = Squares::default();
        let used = eye_used_to(made.iter().map(|s| s.magnitude));
        for star in made {
            let way = DVec3::from_array(star.way).normalize();
            squares.add(way, star.color, (star.magnitude + used) as f32);
            if star.magnitude <= PICKED
                && let Some(system) = universe::number(star.address)
            {
                let id = universe::first_beacon(system);
                pickable
                    .stars
                    .push((way.as_vec3(), star.magnitude as f32, id));
            }
        }
        squares
    } else {
        pickable.stars = catalog
            .stars()
            .filter(|s| !left_out.contains(&s.id))
            .filter_map(|s| {
                let magnitude = s.magnitude_from(viewer);
                let p = s.position_ly();
                let way = DVec3::new(p[0] - viewer[0], p[1] - viewer[1], p[2] - viewer[2]);
                (magnitude <= PICKED && way.length() > 1e-3)
                    .then(|| (way.normalize().as_vec3(), magnitude as f32, s.id))
            })
            .collect();
        star_squares(&catalog, viewer, left_out)
    };
    for (way, magnitude, color) in afar::specks(viewer, FAINTEST) {
        let way = DVec3::from_array(way);
        squares.add(way, stars::bv_color(color), magnitude as f32);
    }
    let mesh = squares.mesh();
    commands.spawn((
        Sky,
        CataloguedStars,
        Mesh3d(meshes.add(mesh)),
        MeshMaterial3d(materials.add(StarsMaterial {
            light: Vec4::new(graphics.sky() * eye.0, PIXEL_MAGNITUDE, 0.0, 0.0),
            rush: Vec4::ZERO,
        })),
        NoFrustumCulling,
        bevy::light::NotShadowCaster,
        Transform::default(),
    ));
}

/// Whether the stars seen from there are none of the catalogue's.
fn made_sky(viewer: [f64; 3]) -> bool {
    universe::Galaxy::at(viewer) != Some(universe::Galaxy::MilkyWay)
}

/// The stars drawn one by one.
#[derive(Component)]
struct CataloguedStars;

/// How many magnitudes fainter the stars look to an eye used to so bright a sky: none but within a
/// great cluster, where thousands of them shine more than Venus and would all look alike.
fn eye_used_to(magnitudes: impl Iterator<Item = f64>) -> f64 {
    /// As bright as all the stars of a sky may be before the eye minds.
    const EASE: f64 = -7.5;
    let light: f64 = magnitudes.map(|m| 10f64.powf(-0.4 * m)).sum();
    let whole = -2.5 * light.max(1e-9).log10();
    0.75 * (EASE - whole).max(0.0)
}

/// The squares of the stars seen from `viewer` (light years from the Sun), but those `left_out`:
/// four corners each, all at the star's place on the sky, its colour and apparent magnitude in
/// their colour.
fn star_squares(catalog: &stars::Catalog, viewer: [f64; 3], left_out: &[u32]) -> Squares {
    let mut squares = Squares::default();
    for star in catalog.stars() {
        if left_out.contains(&star.id) {
            continue;
        }
        let magnitude = star.magnitude_from(viewer);
        if magnitude > FAINTEST {
            continue;
        }
        let p = star.position_ly();
        let way = DVec3::new(p[0] - viewer[0], p[1] - viewer[1], p[2] - viewer[2]);
        if way.length() < 1e-3 {
            continue;
        }
        squares.add(way.normalize(), star.color(), magnitude as f32);
    }
    squares
}

/// As bright as the player wants the sky, and as a ship near the speed of light sees it.
fn sky_light(
    graphics: Res<crate::graphics::Graphics>,
    rush: Res<crate::relativity::Rush>,
    eye: Res<Eye>,
    mut stars: ResMut<Assets<StarsMaterial>>,
    mut glow: ResMut<Assets<GlowMaterial>>,
    mut galaxies: ResMut<Assets<GalaxyMaterial>>,
) {
    // (The map already holds what the eye does to it.)
    let all: Vec<_> = galaxies.ids().collect();
    for id in all {
        if let Some(mut material) = galaxies.get_mut(id) {
            material.light = Vec4::splat(GLOW * graphics.sky() * eye.0);
            material.rush = rush.uniform();
        }
    }
    let all: Vec<_> = stars.ids().collect();
    for id in all {
        if let Some(mut material) = stars.get_mut(id) {
            material.light.x = graphics.sky() * eye.0;
            material.rush = rush.uniform();
        }
    }
    let all: Vec<_> = glow.ids().collect();
    for id in all {
        if let Some(mut material) = glow.get_mut(id) {
            material.light.x = GLOW * graphics.sky();
            material.rush = rush.uniform();
        }
    }
}

fn keep_sky_around_camera(
    camera: Query<&Transform, (With<MainCamera>, Without<Sky>)>,
    mut sky: Query<&mut Transform, With<Sky>>,
) {
    let Ok(camera) = camera.single() else {
        return;
    };
    for mut sky in &mut sky {
        sky.translation = camera.translation;
    }
}

/// Behind the menu, the camera turns slowly among the stars.
fn drift_in_menu(time: Res<Time>, mut camera: Query<&mut Transform, With<MainCamera>>) {
    let Ok(mut camera) = camera.single_mut() else {
        return;
    };
    let t = time.elapsed_secs() * 0.02;
    camera.translation = Vec3::ZERO;
    // Turning about a slanted axis, and slowly rolling: no horizon to settle on.
    let axis = Vec3::new(0.35, 1.0, 0.25).normalize();
    camera.rotation = Quat::from_axis_angle(axis, t) * Quat::from_rotation_z(t * 0.7);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sky_leaves_out_the_stars_the_system_draws() {
        let catalog = stars::Catalog::parse(stars::BRIGHT).unwrap();
        let count = |squares: &Squares| squares.positions.len() / 4;
        let all = star_squares(&catalog, [0.0; 3], &[]);
        assert_eq!(
            eye_used_to(
                catalog
                    .stars()
                    .map(|s| s.magnitude_from([0.0; 3]))
                    .filter(|m| *m > -5.0)
            ),
            0.0
        );
        assert!((1.0..5.0).contains(&eye_used_to([-2.0; 5_000].into_iter())));
        let without_sun = star_squares(&catalog, [0.0; 3], &nav::drawn_stars(nav::SOL));
        // The Sun is in the catalogue, at the viewer: never on the sky's sphere.
        assert_eq!(count(&all), count(&without_sun));
        let proxima = nav::catalog_position(nav::PROXIMA);
        let there = star_squares(&catalog, proxima, &nav::drawn_stars(nav::PROXIMA));
        let everything = star_squares(&catalog, proxima, &[stars::PROXIMA_CENTAURI]);
        assert_eq!(count(&there) + 3, count(&everything));
        // Thousands of stars, as on a dark night and a little more.
        assert!(count(&all) > 20_000, "{}", count(&all));
    }

    #[test]
    fn a_click_picks_the_brightest_star_it_points_at() {
        let sky = SkyStars {
            viewer: [0.0; 3],
            stars: vec![
                (Vec3::X, 5.0, 1),
                (Vec3::new(1.0, 0.003, 0.0).normalize(), 1.0, 2),
                (Vec3::Y, -1.0, 3),
            ],
        };
        assert_eq!(sky.at(Vec3::X, 0.002), Some(2));
        assert_eq!(sky.at(Vec3::new(1.0, -0.001, 0.0), 0.001), Some(1));
        assert_eq!(sky.at(Vec3::Z, 0.002), None);
    }

    #[test]
    fn the_glow_is_brightest_toward_the_galactic_centre() {
        let map = GlowMap::shipped();
        let (w, h) = (milkyway::MAP_WIDTH, milkyway::MAP_HEIGHT);
        assert_eq!((map.width, map.height, map.rgba.len()), (w, h, w * h * 4));
        // (Made small, for no single nebula to count.)
        let small = (0..6).fold(map, |m, _| m.halved());
        let place = |i: usize| {
            let u = ((i % small.width) as f64 + 0.5) / small.width as f64;
            let v = ((i / small.width) as f64 + 0.5) / small.height as f64;
            (u, v)
        };
        let brightest = (0..small.width * small.height)
            .max_by(|a, b| {
                let light = |i: &usize| small.light(place(*i).0, place(*i).1);
                light(a).total_cmp(&light(b))
            })
            .unwrap();
        let (u, v) = place(brightest);
        let (l, b) = milkyway::galactic_coordinates(milkyway::sky_map_direction(u, v));
        assert!((l < 20.0 || l > 340.0) && b.abs() < 10.0, "l {l} b {b}");
    }

    /// A map drawn along Andromeda's own axes, read the same way.
    #[test]
    fn the_shader_knows_another_galaxys_axes() {
        let shape = universe::Galaxy::Andromeda.shape().unwrap();
        let axes = map_axes(shape.centre);
        let up = DVec3::from_array(shape.axes[2]).as_vec3();
        assert!((axes * up.extend(0.0) - Vec4::Z).length() < 1e-5);
        assert!(made_sky(shape.centre) && !made_sky([0.0; 3]));
    }

    #[test]
    fn the_shader_knows_the_galaxys_axes() {
        let axes = map_axes([0.0; 3]);
        for (u, v) in [(0.5, 0.5), (0.2, 0.3), (0.9, 0.7)] {
            let d = DVec3::from_array(milkyway::sky_map_direction(u, v)).as_vec3();
            let g = (axes * d.extend(0.0)).truncate();
            // As `glow.wgsl` reads it.
            let crowd = milkyway::MAP_CROWD as f32;
            let back = 0.5 - 0.5 * g.z * (1.0 + crowd) / (g.z.abs() + crowd);
            let round = (g.y.atan2(g.x) / std::f32::consts::TAU + 0.5).fract();
            assert!((round - u as f32).abs() < 1e-4 && (back - v as f32).abs() < 1e-4);
        }
    }
}
