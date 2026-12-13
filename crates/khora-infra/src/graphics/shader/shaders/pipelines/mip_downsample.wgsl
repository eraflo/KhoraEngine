// One level of a texture's mip chain, drawn from the level above it.
//
// A full-screen triangle covers the level written; each fragment reads the
// source texels it covers with `textureLoad` (exact texels, no sampler) and
// sums them with the weights of an exact box filter, per axis:
// - a source of size 1: one tap;
// - an even size: two taps of 1/2;
// - an odd size 2n+1 (the level is n wide): three taps of (n-p)/(2n+1),
//   n/(2n+1) and (p+1)/(2n+1), so each source texel counts for its share.
// A texture read as sRGB decodes on load and encodes on write: the colour
// form is filtered in linear light, the data forms on their raw values.

struct VsOut {
    @builtin(position) clip: vec4<f32>,
};

@group(0) @binding(0) var source: texture_2d<f32>;

@vertex
fn vs_main(@builtin(vertex_index) idx: u32) -> VsOut {
    let uv = vec2<f32>(f32((idx << 1u) & 2u), f32(idx & 2u));
    var out: VsOut;
    out.clip = vec4<f32>(uv * 2.0 - 1.0, 0.0, 1.0);
    return out;
}

// The first source texel and the three weights of the level's texel `p` on an
// axis whose source is `size` texels long.
struct Axis {
    first: i32,
    w0: f32,
    w1: f32,
    w2: f32,
};

fn axis(p: u32, size: u32) -> Axis {
    var a: Axis;
    if size <= 1u {
        a.first = 0;
        a.w0 = 1.0;
        a.w1 = 0.0;
        a.w2 = 0.0;
    } else if (size & 1u) == 0u {
        a.first = i32(2u * p);
        a.w0 = 0.5;
        a.w1 = 0.5;
        a.w2 = 0.0;
    } else {
        let n = f32(size / 2u);
        let s = f32(size);
        a.first = i32(2u * p);
        a.w0 = (n - f32(p)) / s;
        a.w1 = n / s;
        a.w2 = (f32(p) + 1.0) / s;
    }
    return a;
}

// The source texel at `(x, y)`, clamped inside the source.
fn texel(x: i32, y: i32, last: vec2<i32>) -> vec4<f32> {
    return textureLoad(source, clamp(vec2<i32>(x, y), vec2<i32>(0), last), 0);
}

// The weighted sum of the source texels the level's texel `p` covers, each
// passed through `decode` first (the identity, or a normal's decoding).
fn box_sum(p: vec2<u32>, normal: bool) -> vec4<f32> {
    let size = textureDimensions(source);
    let last = vec2<i32>(size) - vec2<i32>(1);
    let ax = axis(p.x, size.x);
    let ay = axis(p.y, size.y);
    let wx = array<f32, 3>(ax.w0, ax.w1, ax.w2);
    let wy = array<f32, 3>(ay.w0, ay.w1, ay.w2);
    var sum = vec4<f32>(0.0);
    for (var j = 0; j < 3; j++) {
        if wy[j] == 0.0 {
            continue;
        }
        for (var i = 0; i < 3; i++) {
            if wx[i] == 0.0 {
                continue;
            }
            var t = texel(ax.first + i, ay.first + j, last);
            if normal {
                t = vec4<f32>(t.xyz * 2.0 - 1.0, t.w);
            }
            sum += t * (wx[i] * wy[j]);
        }
    }
    return sum;
}

@fragment
fn fs_mip(in: VsOut) -> @location(0) vec4<f32> {
    return box_sum(vec2<u32>(in.clip.xy), false);
}

// A normal map's level: the normals are decoded, summed, renormalised and
// encoded again; alpha is averaged.
@fragment
fn fs_mip_normal(in: VsOut) -> @location(0) vec4<f32> {
    let sum = box_sum(vec2<u32>(in.clip.xy), true);
    let len = length(sum.xyz);
    var n = vec3<f32>(0.0, 0.0, 1.0);
    if len > 1e-6 {
        n = sum.xyz / len;
    }
    return vec4<f32>(n * 0.5 + 0.5, sum.w);
}
