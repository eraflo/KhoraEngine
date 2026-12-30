// Test shader, not an engine pipeline: lights texel `n` of row `n` in its
// `n`-th channel alone (red, green, blue, alpha) and leaves every other texel
// at zero, so `graphics/wgpu/offscreen/tests.rs` reads where each one lands.
//
// It is no module the pipeline system registers, so the shader hot reload
// never hands this file over.

@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let corner = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4<f32>(corner * 2.0 - 1.0, 0.0, 1.0);
}

@fragment
fn fs_main(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let texel = vec2<u32>(position.xy);
    let channels = vec4<u32>(0u, 1u, 2u, 3u);
    let lit = texel.x == texel.y;
    return select(vec4<f32>(0.0), vec4<f32>(1.0), (channels == vec4<u32>(texel.x)) & vec4<bool>(lit));
}
