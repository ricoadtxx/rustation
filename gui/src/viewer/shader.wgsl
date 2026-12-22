struct U {
    mvp: mat4x4<f32>,
    // Viewport in physical pixels.
    viewport: vec2<f32>,
    // Quad side in physical pixels.
    size: f32,
    mode: u32,
    lo: f32,
    span: f32,
    grey: vec2<f32>,
    // Segments to draw, one bit per segment index.
    shown: array<vec4<u32>, 2>,
    ramp: array<vec4<f32>, 10>,
    classes: array<vec4<f32>, 8>,
}
@group(0) @binding(0) var<uniform> u: U;

struct Out { @builtin(position) pos: vec4<f32>, @location(0) color: vec3<f32> }

fn unit(v: f32) -> f32 {
    return clamp((v - u.lo) / u.span, 0.0, 1.0);
}

fn ramp(t: f32) -> vec3<f32> {
    let x = t * 9.0;
    let i = min(u32(x), 8u);
    return mix(u.ramp[i].rgb, u.ramp[i + 1u].rgb, x - f32(i));
}

// `mode` follows the order of `ColorMode`.
fn color(z: f32, attr: u32, rgba: vec4<f32>) -> vec3<f32> {
    switch u.mode {
        case 1u: { return vec3(mix(u.grey.x, u.grey.y, unit(f32(attr & 0xffffu)))); }
        case 2u: { return u.classes[(attr >> 28u) & 7u].rgb; }
        case 3u: { return u.classes[(((attr >> 24u) & 15u) + 7u) % 8u].rgb; }
        case 4u: { return rgba.rgb; }
        default: { return ramp(unit(z)); }
    }
}

// Points of a hidden segment go behind the far plane, so they are clipped.
fn place(p: vec3<f32>, attr: u32) -> vec4<f32> {
    let segment = (attr >> 16u) & 0xffu;
    if (u.shown[segment >> 7u][(segment >> 5u) & 3u] & (1u << (segment & 31u))) == 0u {
        return vec4(0.0, 0.0, 2.0, 1.0);
    }
    return u.mvp * vec4(p, 1.0);
}

@vertex fn vs_point(@location(0) p: vec3<f32>, @location(1) attr: u32, @location(2) rgba: vec4<f32>) -> Out {
    return Out(place(p, attr), color(p.z, attr, rgba));
}

@vertex fn vs_quad(
    @location(0) p: vec3<f32>,
    @location(1) attr: u32,
    @location(2) rgba: vec4<f32>,
    @builtin(vertex_index) i: u32,
) -> Out {
    var c = place(p, attr);
    let corner = vec2(f32(i & 1u), f32(i >> 1u)) * 2.0 - 1.0;
    c = vec4(c.xy + corner * u.size / u.viewport * c.w, c.zw);
    return Out(c, color(p.z, attr, rgba));
}

@fragment fn fs(i: Out) -> @location(0) vec4<f32> { return vec4(i.color, 1.0); }
