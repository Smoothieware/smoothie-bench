@group(0) @binding(0) var<uniform> light_clip_from_camera: mat4x4<f32>;

@vertex
fn vertex_main(@location(1) position_camera: vec3<f32>) -> @builtin(position) vec4<f32> {
    return light_clip_from_camera * vec4(position_camera, 1.0);
}
