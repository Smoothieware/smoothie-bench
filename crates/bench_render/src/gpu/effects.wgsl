struct Effect {
    // exposure stops and gamma, blur sigma, or the two coefficients of noise.
    values: vec4<f32>,
    // effect kind and three words derived from the camera id, simulation time, and user seed.
    words: vec4<u32>,
}

@group(0) @binding(0) var<uniform> effect: Effect;
@group(0) @binding(1) var source: texture_2d<f32>;

@vertex
fn vertex_main(@builtin(vertex_index) vertex: u32) -> @builtin(position) vec4<f32> {
    let points = array(vec2(-1.0, -1.0), vec2(3.0, -1.0), vec2(-1.0, 3.0));
    return vec4(points[vertex], 0.0, 1.0);
}

fn sample_color(pixel: vec2<i32>) -> vec4<f32> {
    let size = vec2<i32>(textureDimensions(source));
    return textureLoad(source, clamp(pixel, vec2(0), size - vec2(1)), 0);
}

fn bilinear(pixel: vec2<f32>) -> vec4<f32> {
    let pos = pixel - vec2(0.5);
    let base = vec2<i32>(floor(pos));
    let delta = fract(pos);
    let a = mix(sample_color(base), sample_color(base + vec2(1, 0)), delta.x);
    let b = mix(sample_color(base + vec2(0, 1)), sample_color(base + vec2(1, 1)), delta.x);
    return mix(a, b, delta.y);
}

// A 32-bit PCG permutation produces counter-based noise without mutable frame state.
fn hash(value: u32) -> u32 {
    let state = value * 747796405u + 2891336453u;
    let word = ((state >> ((state >> 28u) + 4u)) ^ state) * 277803737u;
    return (word >> 22u) ^ word;
}

fn uniform(value: u32) -> f32 {
    // Use 23 high bits and the midpoint of each bin so log() never receives zero.
    return (f32(hash(value) >> 9u) + 0.5) * (1.0 / 8388608.0);
}

fn gaussian(seed: u32) -> vec2<f32> {
    let radius = sqrt(-2.0 * log(uniform(seed)));
    let angle = 6.28318530718 * uniform(seed ^ 0xb851a357u);
    return radius * vec2(cos(angle), sin(angle));
}

fn noise(pixel: vec2<i32>, signal: vec3<f32>) -> vec3<f32> {
    let counter = hash(u32(pixel.x) ^ hash(u32(pixel.y) + effect.words.y));
    let seed = hash(counter ^ effect.words.z) ^ effect.words.w;
    let red = gaussian(seed);
    let green = gaussian(seed ^ 0xa53c962du);
    let blue = gaussian(seed ^ 0x7d63a03fu);
    let shot = sqrt(effect.values.x * signal) * vec3(red.x, green.x, blue.x);
    let read = effect.values.y * vec3(red.y, green.y, blue.y);
    return clamp(signal + shot + read, vec3(0.0), vec3(1.0));
}

fn blur(pixel: vec2<i32>, axis: vec2<i32>) -> vec4<f32> {
    let sigma = effect.values.x;
    let radius = i32(ceil(3.0 * sigma));
    var total = vec4(0.0);
    var sum = 0.0;
    for (var i = -radius; i <= radius; i += 1) {
        let delta = f32(i) / sigma;
        let weight = exp(-0.5 * delta * delta);
        let sampled = sample_color(pixel + axis * i);
        total += vec4(sampled.rgb * sampled.a, sampled.a) * weight;
        sum += weight;
    }
    return vec4(total.rgb / max(total.a, 1e-8), total.a / sum);
}

@fragment
fn fragment_main(@builtin(position) output: vec4<f32>) -> @location(0) vec4<f32> {
    let pixel = vec2<i32>(output.xy);
    let original = sample_color(pixel);
    let radius = output.xy / vec2<f32>(textureDimensions(source)) * 2.0 - vec2(1.0);
    switch effect.words.x {
        case 1u: {
            let gain = exp2(effect.values.x);
            return vec4(pow(clamp(original.rgb * gain, vec3(0.0), vec3(1.0)), vec3(1.0 / effect.values.y)), original.a);
        }
        case 2u: { return blur(pixel, vec2(1, 0)); }
        case 3u: { return blur(pixel, vec2(0, 1)); }
        case 4u: { return vec4(noise(pixel, original.rgb), original.a); }
        case 5u: {
            return vec4(original.rgb * max(0.0, 1.0 - effect.values.x * dot(radius, radius) * 0.5), original.a);
        }
        case 6u: {
            let delta = radius * effect.values.x;
            let red = bilinear(output.xy + delta).r;
            let blue = bilinear(output.xy - delta).b;
            return vec4(red, original.g, blue, original.a);
        }
        default: { return original; }
    }
}
