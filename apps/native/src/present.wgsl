@group(0) @binding(0) var frame: texture_2d<f32>;
@group(0) @binding(1) var linear_sampler: sampler;
@group(0) @binding(2) var<uniform> crop: vec2<f32>;

struct Vertex {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@vertex fn vs(@builtin(vertex_index) i: u32) -> Vertex {
    let uv = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return Vertex(vec4<f32>(uv * vec2<f32>(2, -2) + vec2<f32>(-1, 1), 0, 1),
                  (uv - 0.5) * crop + 0.5);
}

@fragment fn fs(v: Vertex) -> @location(0) vec4<f32> {
    return textureSample(frame, linear_sampler, v.uv);
}
