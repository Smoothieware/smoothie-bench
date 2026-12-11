struct LensParameters {
    // fx, fy, cx, cy at the output resolution (before any overscan or supersampling).
    calibration: vec4<f32>,
    // skew, source x offset, source y offset, supersample factor.
    mapping: vec4<f32>,
    // Brown–Conrady k1, k2, k3, p1.
    coefficients: vec4<f32>,
    // p2, output height, background kind (gradient=1), has distortion.
    settings: vec4<f32>,
    background: vec4<f32>,
}

@group(0) @binding(0) var<uniform> lens: LensParameters;
@group(0) @binding(1) var color: texture_2d<f32>;
@group(0) @binding(2) var depth_mm: texture_2d<f32>;
@group(0) @binding(3) var labels: texture_2d<u32>;
@group(0) @binding(4) var normals: texture_2d<f32>;

struct Output {
    @location(0) color: vec4<f32>,
    @location(1) depth_mm: f32,
    @location(2) label: u32,
    @location(3) normal: vec4<f32>,
}

struct OpticalSample {
    color: vec4<f32>,
    nearest: vec2<i32>,
    valid: bool,
}

@vertex
fn vertex_main(@builtin(vertex_index) vertex: u32) -> @builtin(position) vec4<f32> {
    let points = array(vec2(-1.0, -1.0), vec2(3.0, -1.0), vec2(-1.0, 3.0));
    return vec4(points[vertex], 0.0, 1.0);
}

// Newton iteration on the positive-Jacobian central branch, matching the CPU reference.
fn inverse_lens(distorted: vec2<f32>) -> vec3<f32> {
    let k = lens.coefficients.xyz;
    let p1 = lens.coefficients.w;
    let p2 = lens.settings.x;
    var ray = distorted;
    for (var i = 0u; i < 8u; i += 1u) {
        let x = ray.x;
        let y = ray.y;
        let r2 = dot(ray, ray);
        let radial = 1.0 + r2 * (k.x + r2 * (k.y + r2 * k.z));
        let slope = k.x + r2 * (2.0 * k.y + 3.0 * r2 * k.z);
        let xx = radial + 2.0 * x * x * slope + 2.0 * p1 * y + 6.0 * p2 * x;
        let yy = radial + 2.0 * y * y * slope + 6.0 * p1 * y + 2.0 * p2 * x;
        let xy = 2.0 * x * y * slope + 2.0 * p1 * x + 2.0 * p2 * y;
        let det = xx * yy - xy * xy;
        if !(det > 1e-8) {
            return vec3(0.0);
        }
        let tangential = vec2(2.0 * p1 * x * y + p2 * (r2 + 2.0 * x * x),
                              p1 * (r2 + 2.0 * y * y) + 2.0 * p2 * x * y);
        let error = ray * radial + tangential - distorted;
        ray -= vec2(yy * error.x - xy * error.y, xx * error.y - xy * error.x) / det;
    }
    return vec3(ray, 1.0);
}

fn color_at(pixel: vec2<i32>, size: vec2<i32>) -> vec4<f32> {
    return textureLoad(color, clamp(pixel, vec2(0), size - vec2(1)), 0);
}

fn bilinear(pixel: vec2<f32>, size: vec2<i32>) -> vec4<f32> {
    let center = pixel - vec2(0.5);
    let base = vec2<i32>(floor(center));
    let offset = fract(center);
    let a = mix(color_at(base, size), color_at(base + vec2(1, 0), size), offset.x);
    let b = mix(color_at(base + vec2(0, 1), size), color_at(base + vec2(1, 1), size), offset.x);
    return mix(a, b, offset.y);
}

fn sample_lens(output: vec4<f32>) -> OpticalSample {
    var background = lens.background;
    if lens.settings.z == 1.0 {
        let y = output.y / lens.settings.y;
        background = vec4(mix(vec3(0.044, 0.054, 0.070), vec3(0.015, 0.020, 0.031), y), 1.0);
    }
    var ideal = output.xy;
    if lens.settings.w == 1.0 {
        let y = (output.y - lens.calibration.w) / lens.calibration.y;
        let x = (output.x - lens.calibration.z - lens.mapping.x * y) / lens.calibration.x;
        let ray = inverse_lens(vec2(x, y));
        if ray.z == 0.0 {
            return OpticalSample(background, vec2(0), false);
        }
        ideal = vec2(
            lens.calibration.x * ray.x + lens.mapping.x * ray.y + lens.calibration.z,
            lens.calibration.y * ray.y + lens.calibration.w);
    }
    let source = (ideal - lens.mapping.yz) * lens.mapping.w;
    let size = vec2<i32>(textureDimensions(color));
    if any(source < vec2(0.0)) || any(source >= vec2<f32>(size)) {
        return OpticalSample(background, vec2(0), false);
    }
    let nearest = vec2<i32>(floor(source));
    let sampled = bilinear(source, size);
    let alpha = sampled.a + background.a * (1.0 - sampled.a);
    let rgb = sampled.rgb + background.rgb * background.a * (1.0 - sampled.a);
    return OpticalSample(vec4(rgb / max(alpha, 1e-8), alpha), nearest, true);
}

@fragment
fn fragment_color(@builtin(position) output: vec4<f32>) -> @location(0) vec4<f32> {
    return sample_lens(output).color;
}

@fragment
fn fragment_main(@builtin(position) output: vec4<f32>) -> Output {
    let sampled = sample_lens(output);
    if !sampled.valid {
        return Output(sampled.color, 0.0, 0u, vec4(0.0));
    }
    return Output(
        sampled.color,
        textureLoad(depth_mm, sampled.nearest, 0).x,
        textureLoad(labels, sampled.nearest, 0).x,
        textureLoad(normals, sampled.nearest, 0),
    );
}
