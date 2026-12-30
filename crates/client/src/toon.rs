//! The drawn style, asked for in the graphics settings (`Param::Style`): the whole view, once drawn,
//! gone over by `toon.wgsl`, which puts its light in steps, its colours in pastel and ink along its
//! outlines. No model and no material knows of it. It needs how far each pixel is, which
//! [`bevy::core_pipeline::fullscreen_material`] does not give: hence a pass of its own.

use bevy::asset::{embedded_asset, load_embedded_asset};
use bevy::camera::Camera3dDepthTextureUsage;
use bevy::core_pipeline::fullscreen_material::fullscreen_material_system;
use bevy::core_pipeline::tonemapping::tonemapping;
use bevy::core_pipeline::{Core3d, Core3dSystems, FullscreenShader};
use bevy::prelude::*;
use bevy::render::extract_component::{
    ComponentUniforms, DynamicUniformIndex, ExtractComponent, ExtractComponentPlugin,
    UniformComponentPlugin,
};
use bevy::render::render_resource::binding_types::{texture_2d, uniform_buffer};
use bevy::render::render_resource::{
    BindGroupEntries, BindGroupLayoutDescriptor, BindGroupLayoutEntries, CachedRenderPipelineId,
    ColorTargetState, ColorWrites, FragmentState, Operations, PipelineCache,
    RenderPassColorAttachment, RenderPassDescriptor, RenderPipelineDescriptor, ShaderStages,
    ShaderType, SpecializedRenderPipeline, SpecializedRenderPipelines, TextureFormat,
    TextureSampleType, TextureUsages,
};
use bevy::render::renderer::{RenderContext, RenderDevice, ViewQuery};
use bevy::render::view::{ExtractedView, ViewDepthTexture, ViewTarget};
use bevy::render::{Render, RenderApp, RenderStartup, RenderSystems};

use crate::graphics::{Graphics, Param};
use crate::lens::Lens;
use crate::sky::MainCamera;

pub struct ToonPlugin;

impl Plugin for ToonPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "toon.wgsl");
        app.add_plugins((
            ExtractComponentPlugin::<Toon>::default(),
            UniformComponentPlugin::<Toon>::default(),
        ))
        .add_systems(Update, set);
        let Some(render) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        render
            .init_resource::<SpecializedRenderPipelines<Pipeline>>()
            .add_systems(RenderStartup, start)
            .add_systems(Render, prepare.in_set(RenderSystems::Prepare))
            .add_systems(
                Core3d,
                draw.in_set(Core3dSystems::PostProcess)
                    .after(tonemapping)
                    .before(fullscreen_material_system::<Lens>),
            );
    }
}

/// See `toon.wgsl`.
#[derive(Component, ExtractComponent, Clone, Copy, ShaderType, Default)]
pub struct Toon {
    how: Vec4,
}

impl Toon {
    fn on(&self) -> bool {
        self.how.w > 0.0
    }
}

#[allow(clippy::type_complexity)]
fn set(
    mut commands: Commands,
    graphics: Res<Graphics>,
    mut cameras: Query<
        (
            Entity,
            &Camera,
            &Projection,
            &mut Camera3d,
            Option<&mut Toon>,
        ),
        With<MainCamera>,
    >,
) {
    for (entity, camera, projection, mut view, toon) in &mut cameras {
        let Some(mut toon) = toon else {
            commands.entity(entity).insert(Toon::default());
            continue;
        };
        let style = graphics.get(Param::Style);
        // The depth is read only then.
        let mut usage = TextureUsages::RENDER_ATTACHMENT;
        if style > 0 {
            usage |= TextureUsages::TEXTURE_BINDING;
        }
        if view.depth_texture_usages.0 != usage.bits() {
            view.depth_texture_usages = Camera3dDepthTextureUsage::from(usage);
        }
        let high = camera
            .physical_viewport_size()
            .map_or(720.0, |s| s.y.max(1) as f32);
        let fov = match projection {
            Projection::Perspective(p) => p.fov,
            _ => 1.0,
        };
        toon.how = Vec4::new(
            2.0 * (fov * 0.5).tan() / high,
            graphics.pick(Param::Style, &[0.0, 0.0, 1.0]),
            (high / 720.0 * graphics.pick(Param::Ink, &[1.0, 2.0, 3.0, 4.5])).max(1.0),
            if style > 0 {
                (high / 800.0).round().max(1.0)
            } else {
                0.0
            },
        );
    }
}

#[derive(Resource)]
struct Pipeline {
    layout: BindGroupLayoutDescriptor,
    fullscreen: FullscreenShader,
    shader: Handle<Shader>,
}

#[derive(Component)]
struct Prepared(CachedRenderPipelineId);

fn start(mut commands: Commands, fullscreen: Res<FullscreenShader>, assets: Res<AssetServer>) {
    commands.insert_resource(Pipeline {
        layout: BindGroupLayoutDescriptor::new(
            "toon_layout",
            &BindGroupLayoutEntries::sequential(
                ShaderStages::FRAGMENT,
                (
                    texture_2d(TextureSampleType::Float { filterable: false }),
                    texture_2d(TextureSampleType::Float { filterable: false }),
                    uniform_buffer::<Toon>(true),
                ),
            ),
        ),
        fullscreen: fullscreen.clone(),
        shader: load_embedded_asset!(assets.as_ref(), "toon.wgsl"),
    });
}

impl SpecializedRenderPipeline for Pipeline {
    type Key = TextureFormat;

    fn specialize(&self, format: TextureFormat) -> RenderPipelineDescriptor {
        RenderPipelineDescriptor {
            label: Some("toon".into()),
            layout: vec![self.layout.clone()],
            vertex: self.fullscreen.to_vertex_state(),
            fragment: Some(FragmentState {
                shader: self.shader.clone(),
                targets: vec![Some(ColorTargetState {
                    format,
                    blend: None,
                    write_mask: ColorWrites::ALL,
                })],
                ..default()
            }),
            ..default()
        }
    }
}

fn prepare(
    mut commands: Commands,
    cache: Res<PipelineCache>,
    pipeline: Res<Pipeline>,
    mut made: ResMut<SpecializedRenderPipelines<Pipeline>>,
    views: Query<(Entity, &ExtractedView, &Toon)>,
) {
    for (entity, view, toon) in &views {
        if toon.on() {
            let id = made.specialize(&cache, &pipeline, view.target_format);
            commands.entity(entity).insert(Prepared(id));
        }
    }
}

fn draw(
    view: ViewQuery<(
        &ViewTarget,
        &ViewDepthTexture,
        &Toon,
        &DynamicUniformIndex<Toon>,
        &Prepared,
    )>,
    pipeline: Res<Pipeline>,
    cache: Res<PipelineCache>,
    uniforms: Res<ComponentUniforms<Toon>>,
    device: Res<RenderDevice>,
    mut ctx: RenderContext,
) {
    let (target, depth, toon, index, prepared) = view.into_inner();
    // (For a frame after a change of settings, the depth may still be one that cannot be read.)
    let read = depth.texture.sample_count() == 1
        && depth
            .texture
            .usage()
            .contains(TextureUsages::TEXTURE_BINDING);
    let (true, true, Some(ready), Some(uniform)) = (
        toon.on(),
        read,
        cache.get_render_pipeline(prepared.0),
        uniforms.uniforms().binding(),
    ) else {
        return;
    };
    let post = target.post_process_write();
    let group = device.create_bind_group(
        "toon_bind_group",
        &cache.get_bind_group_layout(&pipeline.layout),
        &BindGroupEntries::sequential((post.source, depth.view(), uniform)),
    );
    let mut pass = ctx
        .command_encoder()
        .begin_render_pass(&RenderPassDescriptor {
            label: Some("toon"),
            color_attachments: &[Some(RenderPassColorAttachment {
                view: post.destination,
                depth_slice: None,
                resolve_target: None,
                ops: Operations::default(),
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
    pass.set_pipeline(ready);
    pass.set_bind_group(0, &group, &[index.index()]);
    pass.draw(0..3, 0..1);
}
