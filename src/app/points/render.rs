use std::{
    borrow::Cow,
    ops::{Deref, DerefMut},
};

use bevy::{
    core_pipeline::core_2d::graph::{Core2d, Node2d},
    ecs::query::QueryItem,
    prelude::*,
    render::{
        Render, RenderApp, RenderStartup, RenderSystems,
        extract_resource::{ExtractResource, ExtractResourcePlugin},
        render_graph::{
            NodeRunError, RenderGraphContext, RenderGraphExt, RenderLabel, ViewNode, ViewNodeRunner,
        },
        render_resource::{binding_types::uniform_buffer, *},
        renderer::{RenderContext, RenderDevice, RenderQueue},
        view::{ViewTarget, ViewUniform, ViewUniformOffset, ViewUniforms},
    },
};
use bytemuck::{Pod, Zeroable};

pub struct PointRenderPlugin;

impl Plugin for PointRenderPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<PointInstances>()
            .init_resource::<PointsUniform>()
            .add_plugins(ExtractResourcePlugin::<PointInstances>::default())
            .add_plugins(ExtractResourcePlugin::<PointsUniform>::default());

        let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
            return;
        };

        render_app
            .add_systems(RenderStartup, init_points_pipeline)
            .add_systems(
                Render,
                prepare_gpu_points.in_set(RenderSystems::PrepareResources),
            )
            .add_render_graph_node::<ViewNodeRunner<PointsRenderNode>>(Core2d, PointsLabel)
            .add_render_graph_edge(Core2d, Node2d::MainTransparentPass, PointsLabel);
    }
}
#[derive(Resource, Clone, Default)]
pub struct PointInstances {
    points: Vec<PointInstance>,
    dirty: bool,
}
impl PointInstances {
    pub fn new(points: impl Iterator<Item = PointInstance>) -> Self {
        Self {
            points: points.collect(),
            dirty: true,
        }
    }
}
impl Deref for PointInstances {
    type Target = Vec<PointInstance>;
    fn deref(&self) -> &Self::Target {
        &self.points
    }
}
impl DerefMut for PointInstances {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.dirty = true;
        &mut self.points
    }
}

impl ExtractResource for PointInstances {
    type Source = PointInstances;
    fn extract_resource(source: &Self::Source) -> Self {
        source.clone()
    }
}

#[derive(Resource, Clone)]
pub struct PointsUniform {
    pub size: f32,
}

impl Default for PointsUniform {
    fn default() -> Self {
        Self { size: 1.0 }
    }
}

impl ExtractResource for PointsUniform {
    type Source = PointsUniform;
    fn extract_resource(source: &Self::Source) -> Self {
        source.clone()
    }
}

#[derive(Clone, Copy, Pod, Zeroable, Debug, ShaderType)]
#[repr(C)]
struct GpuPointsUniformData {
    pub size: f32,
    pub _padding: [f32; 3],
}

#[derive(Clone, Copy, Pod, Zeroable, Debug)]
#[repr(C)]
pub struct PointInstance {
    pub color: LinearRgba,
    pub position: Vec2,
    pub scale: f32,
    _padding: f32,
}
impl PointInstance {
    pub fn new(position: Vec2, color: impl Into<Color>) -> Self {
        Self {
            position,
            color: color.into().into(),
            scale: 1.0,
            _padding: 0.0,
        }
    }
}

#[derive(Debug, Hash, PartialEq, Eq, Clone, RenderLabel)]
struct PointsLabel;

#[derive(Resource)]
struct PointPipelineRes {
    pipeline_id: CachedRenderPipelineId,
    view_layout: BindGroupLayoutDescriptor,
    instance_layout: BindGroupLayoutDescriptor,
    uniform_layout: BindGroupLayoutDescriptor,
}

#[derive(Resource)]
struct GpuPoints {
    instance_buffer: Buffer,
    instance_bind_group: BindGroup,
    instance_count: u32,
}

#[derive(Resource)]
struct GpuPointsUniform {
    buffer: Buffer,
    bind_group: BindGroup,
}

fn init_points_pipeline(
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    pipeline_cache: Res<PipelineCache>,
) {
    let view_layout = BindGroupLayoutDescriptor::new(
        "points_view_layout",
        &BindGroupLayoutEntries::single(ShaderStages::VERTEX, uniform_buffer::<ViewUniform>(true)),
    );

    let instance_layout = BindGroupLayoutDescriptor::new(
        "points_instance_layout",
        &BindGroupLayoutEntries::single(
            ShaderStages::VERTEX,
            BindingType::Buffer {
                ty: BufferBindingType::Storage { read_only: true },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
        ),
    );

    let uniform_layout = BindGroupLayoutDescriptor::new(
        "points_uniform_layout",
        &BindGroupLayoutEntries::single(
            ShaderStages::VERTEX,
            uniform_buffer::<GpuPointsUniformData>(false),
        ),
    );

    let shader = asset_server.load("points.wgsl");

    let pipeline_id = pipeline_cache.queue_render_pipeline(RenderPipelineDescriptor {
        label: Some("instanced_points_pipeline".into()),
        layout: vec![
            view_layout.clone(),
            instance_layout.clone(),
            uniform_layout.clone(),
        ],
        push_constant_ranges: vec![],
        vertex: VertexState {
            shader: shader.clone(),
            shader_defs: vec![],
            entry_point: Cow::Borrowed("vertex").into(),
            buffers: vec![],
        },
        primitive: PrimitiveState {
            topology: PrimitiveTopology::TriangleStrip,
            front_face: FrontFace::Ccw,
            cull_mode: None,
            ..default()
        },
        depth_stencil: None,
        multisample: MultisampleState {
            alpha_to_coverage_enabled: false,
            count: 4,
            mask: !0,
        },
        fragment: Some(FragmentState {
            shader,
            shader_defs: vec![],
            entry_point: Cow::Borrowed("fragment").into(),
            targets: vec![Some(ColorTargetState {
                format: TextureFormat::bevy_default(),
                blend: Some(BlendState::ALPHA_BLENDING),
                write_mask: ColorWrites::ALL,
            })],
        }),
        zero_initialize_workgroup_memory: false,
    });

    commands.insert_resource(PointPipelineRes {
        pipeline_id,
        view_layout,
        instance_layout,
        uniform_layout,
    });
}

#[allow(clippy::too_many_arguments)]
fn prepare_gpu_points(
    mut commands: Commands,
    point_instances: Res<PointInstances>,
    point_uniform: Res<PointsUniform>,
    mut gpu_points: Option<ResMut<GpuPoints>>,
    mut gpu_uniform: Option<ResMut<GpuPointsUniform>>,
    pipeline_res: Res<PointPipelineRes>,
    pipeline_cache: Res<PipelineCache>,
    render_device: Res<RenderDevice>,
    render_queue: Res<RenderQueue>,
) {
    let uniform_data = GpuPointsUniformData {
        size: point_uniform.size,
        _padding: [0.0; 3],
    };
    let uniform_bytes: &[u8] = bytemuck::bytes_of(&uniform_data);

    match gpu_uniform {
        None => {
            let buffer = render_device.create_buffer_with_data(&BufferInitDescriptor {
                label: Some("point_uniform_buffer"),
                contents: uniform_bytes,
                usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            });
            let bind_group = render_device.create_bind_group(
                "points_uniform_bind_group",
                &pipeline_cache.get_bind_group_layout(&pipeline_res.uniform_layout),
                &BindGroupEntries::single(buffer.as_entire_binding()),
            );
            commands.insert_resource(GpuPointsUniform { buffer, bind_group });
        }
        Some(ref mut gpu) => {
            render_queue.write_buffer(&gpu.buffer, 0, uniform_bytes);
        }
    }

    if !point_instances.dirty {
        return;
    }

    let instances = &point_instances.points;
    if instances.is_empty() {
        return;
    }

    let data: &[u8] = bytemuck::cast_slice(instances);
    let byte_size = data.len() as u64;

    let needs_realloc = gpu_points
        .as_ref()
        .is_none_or(|g| g.instance_buffer.size() < byte_size);

    if needs_realloc {
        let instance_buffer = render_device.create_buffer_with_data(&BufferInitDescriptor {
            label: Some("point_instance_buffer"),
            contents: data,
            usage: BufferUsages::STORAGE | BufferUsages::COPY_DST,
        });

        let instance_bind_group = render_device.create_bind_group(
            "points_instance_bind_group",
            &pipeline_cache.get_bind_group_layout(&pipeline_res.instance_layout),
            &BindGroupEntries::single(instance_buffer.as_entire_binding()),
        );

        commands.insert_resource(GpuPoints {
            instance_buffer,
            instance_bind_group,
            instance_count: instances.len() as u32,
        });
    } else if let Some(ref mut gpu) = gpu_points {
        render_queue.write_buffer(&gpu.instance_buffer, 0, data);
        gpu.instance_count = instances.len() as u32;
    }
}

#[derive(Default)]
struct PointsRenderNode;

impl ViewNode for PointsRenderNode {
    type ViewQuery = (&'static ViewTarget, &'static ViewUniformOffset);

    fn run(
        &self,
        _graph: &mut RenderGraphContext,
        render_context: &mut RenderContext,
        (view_target, view_uniform_offset): QueryItem<Self::ViewQuery>,
        world: &World,
    ) -> Result<(), NodeRunError> {
        let pipeline_res = world.resource::<PointPipelineRes>();
        let Some(gpu) = world.get_resource::<GpuPoints>() else {
            return Ok(());
        };
        let Some(gpu_uniform) = world.get_resource::<GpuPointsUniform>() else {
            return Ok(());
        };
        let view_uniforms = world.resource::<ViewUniforms>();
        let Some(view_binding) = view_uniforms.uniforms.binding() else {
            return Ok(());
        };
        let pipeline_cache = world.resource::<PipelineCache>();
        let Some(pipeline) = pipeline_cache.get_render_pipeline(pipeline_res.pipeline_id) else {
            return Ok(());
        };

        let view_bind_group = world.resource::<RenderDevice>().create_bind_group(
            "points_view_bind_group",
            &pipeline_cache.get_bind_group_layout(&pipeline_res.view_layout),
            &BindGroupEntries::single(view_binding),
        );

        let color_attachment = view_target.get_color_attachment();
        let mut pass = render_context.begin_tracked_render_pass(RenderPassDescriptor {
            label: Some("instanced_points_pass"),
            color_attachments: &[Some(color_attachment)],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });

        pass.set_render_pipeline(pipeline);

        pass.set_bind_group(0, &view_bind_group, &[view_uniform_offset.offset]);
        pass.set_bind_group(1, &gpu.instance_bind_group, &[]);
        pass.set_bind_group(2, &gpu_uniform.bind_group, &[]);

        pass.draw(0..4, 0..gpu.instance_count);

        Ok(())
    }
}
