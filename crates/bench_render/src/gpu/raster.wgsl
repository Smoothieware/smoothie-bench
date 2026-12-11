struct LocalLight {
    position_intensity: vec4<f32>,
    direction_outer_cos: vec4<f32>,
}

struct Lighting {
    shadow_clip_from_camera: mat4x4<f32>,
    mode: vec4<f32>,
    key_intensity: vec4<f32>,
    fill_intensity: vec4<f32>,
    lights: array<LocalLight, 16>,
}

@group(0) @binding(0) var<uniform> lighting: Lighting;
@group(0) @binding(1) var shadow_depth: texture_depth_2d;
@group(0) @binding(2) var shadow_compare: sampler_comparison;

struct VertexOutput {
    @builtin(position) clip: vec4<f32>,
    @location(0) position_camera: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec4<f32>,
    @location(3) finish: vec2<f32>,
    @location(4) @interpolate(flat) label: u32,
}

struct FragmentOutput {
    @location(0) color: vec4<f32>,
    @location(1) depth_mm: f32,
    @location(2) label: u32,
    @location(3) normal: vec4<f32>,
}

struct FragmentColorDepthLabels {
    @location(0) color: vec4<f32>,
    @location(1) depth_mm: f32,
    @location(2) label: u32,
}

@vertex
fn vertex_main(
    @location(0) clip: vec4<f32>,
    @location(1) position_camera: vec3<f32>,
    @location(2) normal: vec3<f32>,
    @location(3) color: vec4<f32>,
    @location(4) finish: vec2<f32>,
    @location(5) label: u32,
) -> VertexOutput {
    return VertexOutput(clip, position_camera, normal, color, finish, label);
}

fn key_visibility(position_camera: vec3<f32>, normal: vec3<f32>) -> f32 {
    if lighting.mode.z == 0.0 { return 1.0; }
    let shadow = lighting.shadow_clip_from_camera * vec4(position_camera + normal * 0.06, 1.0);
    let uv = shadow.xy * vec2(0.5, -0.5) + vec2(0.5);
    if any(uv <= vec2(0.0)) || any(uv >= vec2(1.0)) || shadow.z <= 0.0 || shadow.z >= 1.0 {
        return 1.0;
    }
    let texel = 1.0 / vec2<f32>(textureDimensions(shadow_depth));
    var total = 0.0;
    for (var y = -1; y <= 1; y += 1) {
        for (var x = -1; x <= 1; x += 1) {
            let at = uv + texel * vec2(f32(x), f32(y));
            total += textureSampleCompareLevel(shadow_depth, shadow_compare, at, shadow.z - 0.00005);
        }
    }
    return total / 9.0;
}

fn ggx(albedo: vec3<f32>, finish: vec2<f32>, n: vec3<f32>, v: vec3<f32>, l: vec3<f32>) -> vec3<f32> {
    let n_dot_l = max(dot(n, l), 0.0);
    if n_dot_l == 0.0 { return vec3(0.0); }
    let n_dot_v = max(dot(n, v), 0.0001);
    let sum = v + l;
    let h = sum / max(length(sum), 0.0001);
    let n_dot_h = max(dot(n, h), 0.0);
    let v_dot_h = max(dot(v, h), 0.0);
    let a2 = pow(finish.y, 4.0);
    let ggx_denominator = n_dot_h * n_dot_h * (a2 - 1.0) + 1.0;
    let d = a2 / (3.14159265359 * ggx_denominator * ggx_denominator);
    let g1 = n_dot_l * sqrt((1.0 - a2) * n_dot_v * n_dot_v + a2);
    let g2 = n_dot_v * sqrt((1.0 - a2) * n_dot_l * n_dot_l + a2);
    let visibility = 0.5 / max(g1 + g2, 0.0001);
    let f0 = mix(vec3(0.04), albedo, finish.x);
    let fresnel = f0 + (1.0 - f0) * pow(1.0 - v_dot_h, 5.0);
    return d * visibility * fresnel * n_dot_l;
}

fn shade(vertex: VertexOutput, normal: vec3<f32>) -> vec4<f32> {
    let albedo = vertex.color.rgb;
    let diffuse = albedo * (1.0 - vertex.finish.x);
    let position_camera = vertex.position_camera;
    var toward_view = vec3(0.0, 0.0, -1.0);
    if lighting.mode.w == 0.0 { toward_view = normalize(-position_camera); }
    var radiance = lighting.mode.x * albedo;
    if lighting.key_intensity.w > 0.0 {
        let key = lighting.key_intensity.xyz;
        radiance += lighting.key_intensity.w * key_visibility(position_camera, normal)
            * (max(dot(normal, key), 0.0) * diffuse + ggx(albedo, vertex.finish, normal, toward_view, key));
    }
    radiance += lighting.fill_intensity.w * max(dot(normal, lighting.fill_intensity.xyz), 0.0) * diffuse;
    for (var i = 0u; i < u32(lighting.mode.y); i += 1u) {
        let light = lighting.lights[i];
        let displacement = light.position_intensity.xyz - position_camera;
        let distance_squared = dot(displacement, displacement);
        let direction = displacement * inverseSqrt(max(distance_squared, 0.0001));
        var attenuation = light.position_intensity.w / (1.0 + distance_squared * 0.0001);
        let outer = light.direction_outer_cos.w;
        if outer > -1.0 {
            let alignment = dot(light.direction_outer_cos.xyz, -direction);
            attenuation *= smoothstep(outer, (1.0 + outer) * 0.5, alignment);
        }
        radiance += attenuation * (max(dot(normal, direction), 0.0) * diffuse
            + ggx(albedo, vertex.finish, normal, toward_view, direction));
    }
    return vec4(clamp(radiance, vec3(0.0), vec3(1.0)) * vertex.color.a, vertex.color.a);
}

@fragment
fn fragment_main(vertex: VertexOutput) -> FragmentOutput {
    let n = normalize(vertex.normal);
    return FragmentOutput(
        shade(vertex, n),
        vertex.position_camera.z,
        vertex.label,
        vec4(n, 1.0),
    );
}

@fragment
fn fragment_color(vertex: VertexOutput) -> @location(0) vec4<f32> {
    return shade(vertex, normalize(vertex.normal));
}

@fragment
fn fragment_color_depth_labels(vertex: VertexOutput) -> FragmentColorDepthLabels {
    return FragmentColorDepthLabels(shade(vertex, normalize(vertex.normal)), vertex.position_camera.z, vertex.label);
}
