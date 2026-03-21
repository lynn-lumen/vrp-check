#import bevy_render::view::View

struct SquareInstance {
    color: vec4<f32>,
    position: vec2<f32>,
    scale: f32,
    _padding: f32,
}
struct SquareUniform { size: f32 }

@group(0) @binding(0) var<uniform> view: View;
@group(1) @binding(0) var<storage, read> instances: array<SquareInstance>;
@group(2) @binding(0) var<uniform> square: SquareUniform;

struct VertexOutput {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) uv: vec2<f32>,
}

fn quad_corner(i: u32) -> vec2<f32> {
    switch i {
        case 0u: { return vec2<f32>( 0.5, -0.5); }
        case 1u: { return vec2<f32>(-0.5, -0.5); }
        case 2u: { return vec2<f32>( 0.5,  0.5); }
        default: { return vec2<f32>(-0.5, 0.5); }
    }
}

@vertex
fn vertex(
    @builtin(vertex_index) vertex: u32,
    @builtin(instance_index) instance: u32,
) -> VertexOutput {
    let inst = instances[instance];

    let local_pos = quad_corner(vertex);
    let world_pos = vec4<f32>(inst.position + local_pos * square.size * inst.scale, 0.0, 1.0);

    var out: VertexOutput;
    out.clip_pos = view.clip_from_world * world_pos;
    out.color = inst.color;
    out.uv = local_pos;
    return out;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let alpha = select(0.0, 1.0, in.uv.x * in.uv.x + in.uv.y * in.uv.y <= 0.25);
    return in.color * vec4(vec3(1.0), alpha);
}
