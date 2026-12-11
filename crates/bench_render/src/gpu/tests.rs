use super::*;
const ALL: RenderPasses = RenderPasses { color: true, depth: true, segmentation: true, normals: true };
const COLOR: RenderPasses = RenderPasses { color: true, depth: false, segmentation: false, normals: false };
use crate::scene::Node;
use bench_config::definition::{
    BackgroundKind, BrownConrady, CameraDefinition, ColorSpace, Lens, SensorEffect, Shape,
};
use glam::DAffine3;

#[test]
#[ignore = "requires Mesa lavapipe Vulkan"]
fn camera_lavapipe_aligns_real_color_depth_segmentation_and_normals() {
    let renderer = Renderer::new("software").unwrap();
    println!(
        "{}",
        serde_json::json!({
            "type": "result", "adapter": renderer.adapter.name,
            "backend": "Vulkan", "software": true, "driver": renderer.adapter.driver_info,
        })
    );
    let definition: CameraDefinition = serde_json::from_str(
        r#"{
        "camera_id":"test", "attached_to":"frame", "width":37, "height":29,
        "fov_deg":70.0, "offset":{"translation":[0.0,0.0,20.0]}
    }"#,
    )
    .unwrap();
    let camera = Camera::from_mount(&definition, DAffine3::IDENTITY, None).unwrap();
    let scene = Scene {
        nodes: vec![Node {
            id: "machine/cube".into(),
            label: 0x10001,
            shape: Shape::Box { size: [10.0; 3] },
            color: [1.0, 0.1, 0.1, 1.0],
            transform: DAffine3::IDENTITY.to_cols_array(),
        }],
        light_direction: [0.0, 0.0, -1.0],
        part_transform: DAffine3::IDENTITY.to_cols_array(),
        meshes: std::collections::BTreeMap::default(),
    };
    let images = renderer.render(&scene, &camera, None, 0, ALL).unwrap();
    let color = renderer.render(&scene, &camera, None, 0, COLOR).unwrap();
    assert_eq!(color.color, images.color);
    assert!(color.labels.is_empty() && color.depth_mm.is_empty() && color.normals.is_empty());
    let without_normals = RenderPasses { normals: false, ..ALL };
    let batch = renderer.render(&scene, &camera, None, 0, without_normals).unwrap();
    assert_eq!(batch.color, images.color);
    assert_eq!(batch.depth_mm, images.depth_mm);
    assert_eq!(batch.labels, images.labels);
    assert!(batch.normals.is_empty());
    let centre = 14 * 37 + 18;
    assert_eq!(images.labels[centre], 0x10001);
    assert!((images.depth_mm[centre] - 15.0).abs() < 0.01);
    assert_eq!(&images.normals[4 * centre..][..4], &[128, 128, 0, 255]);
    assert!(images.color[4 * centre] > images.color[4 * centre + 1]);
    assert_eq!(images.labels[0], 0);
    assert!(images.depth_mm[0].is_infinite());
    assert_eq!(&images.normals[..4], &[0; 4]);
    let jpeg = images.encode("render.jpg", 85, [1.0, 5000.0]).unwrap();
    assert_eq!(&jpeg[..2], &[0xff, 0xd8]);
    let png = images.encode("render.png", 85, [1.0, 5000.0]).unwrap();
    assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");

    renderer.device.destroy();
    let _ = renderer.device.poll(wgpu::Maintain::Wait);
    assert!(renderer.device_lost());
    assert!(matches!(
        renderer.render(&scene, &camera, None, 0, ALL),
        Err(reason) if reason == "Vulkan camera device lost"
    ));
}

#[test]
#[ignore = "requires Mesa lavapipe Vulkan"]
fn camera_lavapipe_projects_twenty_five_points_within_half_a_pixel() {
    use glam::DVec3;
    let renderer = Renderer::new("software").unwrap();
    let mut definition: CameraDefinition = serde_json::from_str(
        r#"{
        "camera_id":"test", "attached_to":"frame", "width":200, "height":160, "fov_deg":70.0
    }"#,
    )
    .unwrap();
    let mut scene = Scene {
        nodes: Vec::new(),
        light_direction: [0.0, 0.0, -1.0],
        part_transform: DAffine3::IDENTITY.to_cols_array(),
        meshes: std::collections::BTreeMap::default(),
    };
    let mut expected = Vec::new();
    for row in -2..=2 {
        for col in -2..=2 {
            let z = 90.0 + f64::from(row + col + 4) * 2.0;
            let x = f64::from(col) * z * 0.145 + z * 0.003;
            let y = f64::from(row) * z * 0.116 - z * 0.007;
            let label = 0x10001 + expected.len() as u32;
            expected.push((label, glam::DVec2::new(x / z, y / z)));
            scene.nodes.push(Node {
                id: format!("target/{row}/{col}"),
                label,
                shape: Shape::Sphere { radius: 3.4 },
                color: [0.8, 0.2, 0.1, 1.0],
                transform: DAffine3::from_translation(DVec3::new(x, -y, -z)).to_cols_array(),
            });
        }
    }
    for distortion in [
        None,
        Some(BrownConrady::default()),
        Some(BrownConrady { k1: -0.17, k2: 0.065, k3: -0.014, p1: 0.002, p2: -0.001 }),
    ] {
        let Lens::Pinhole { distortion: configured, .. } = &mut definition.lens else { unreachable!() };
        *configured = distortion;
        let camera = Camera::from_mount(&definition, DAffine3::IDENTITY, None).unwrap();
        let image = renderer.render(&scene, &camera, None, 0, ALL).unwrap();
        assert_eq!(renderer.render(&scene, &camera, None, 0, COLOR).unwrap().color, image.color);
        if distortion == Some(BrownConrady::default()) {
            let ideal = {
                let mut camera = camera.clone();
                camera.distortion = None;
                renderer.render(&scene, &camera, None, 0, ALL).unwrap()
            };
            assert_eq!(image.color, ideal.color);
            assert_eq!(image.labels, ideal.labels);
            assert_eq!(image.depth_mm, ideal.depth_mm);
        }
        for (index, label) in image.labels.iter().enumerate() {
            assert_eq!(image.depth_mm[index].is_finite(), *label != 0);
        }
        for &(label, ideal) in &expected {
            let ray = distortion.map_or(ideal, |d| crate::optics::distort(ideal, d));
            let pixel = camera.ray_pixel(ray);
            let (mut sum_x, mut sum_y, mut count) = (0.0, 0.0, 0.0);
            for (index, &id) in image.labels.iter().enumerate().filter(|(_, id)| **id == label) {
                assert_eq!(id, label);
                sum_x += (index % 200) as f64 + 0.5;
                sum_y += (index / 200) as f64 + 0.5;
                count += 1.0;
            }
            assert!(count > 10.0, "point {label} was not rasterized");
            let difference = (sum_x / count - pixel.x).hypot(sum_y / count - pixel.y);
            assert!(difference < 0.5, "point {label} differs by {difference} pixels at {pixel:?}");
        }
    }
}

#[test]
#[ignore = "requires Mesa lavapipe Vulkan"]
fn camera_lavapipe_noise_is_seeded_and_has_the_calibrated_variance() {
    let renderer = Renderer::new("software").unwrap();
    let mut definition: CameraDefinition = serde_json::from_str(
        r#"{"camera_id":"noise_test", "attached_to":"frame", "width":1000, "height":1000, "fov_deg":70.0}"#,
    )
    .unwrap();
    definition.image.background = BackgroundKind::Solid { rgb: [0.5; 3] };
    definition.image.color_space = ColorSpace::Linear;
    let scene = Scene {
        nodes: Vec::new(),
        light_direction: [0.0, 0.0, -1.0],
        part_transform: DAffine3::IDENTITY.to_cols_array(),
        meshes: std::collections::BTreeMap::default(),
    };
    let make = |definition: &CameraDefinition, time| {
        let camera = Camera::from_mount(definition, DAffine3::IDENTITY, None).unwrap();
        renderer.render(&scene, &camera, None, time, ALL).unwrap()
    };
    let plain = make(&definition, 103);
    definition.effects = vec![SensorEffect::Noise { seed: 11, shot: 0.0, read: 0.01 }];
    let first = make(&definition, 103);
    let same = make(&definition, 103);
    let later = make(&definition, (1u64 << 32) + 103);
    assert_eq!(first.color, same.color);
    assert_ne!(first.color, later.color);
    assert_eq!(first.labels, plain.labels);
    assert_eq!(first.depth_mm, plain.depth_mm);
    let baseline = f64::from(plain.color[0]) / 255.0;
    let (sum, squares) = first.color.chunks_exact(4).fold((0.0, 0.0), |(sum, squares), pixel| {
        let noise = f64::from(pixel[0]) / 255.0 - baseline;
        (sum + noise, squares + noise * noise)
    });
    let mean = sum / 1e6;
    let deviation = (squares / 1e6 - mean * mean).sqrt();
    assert!(mean.abs() < 1e-4, "read noise shifted the mean by {mean}");
    assert!((deviation - 0.01).abs() < 0.0002, "read noise deviation was {deviation}");
}

#[test]
#[ignore = "requires Mesa lavapipe Vulkan"]
fn camera_lavapipe_renders_shadows_local_lights_and_multisample_color() {
    use bench_config::definition::{CameraLight, CameraMount, LightingOverride};
    use glam::{DQuat, DVec3};
    let renderer = Renderer::new("software").unwrap();
    let mut definition: CameraDefinition = serde_json::from_str(
        r#"{
            "id":"top",
            "mount":{"kind":"world","position_mm":[0,0,100],"look_at_mm":[0,0,0],"up":[0,1,0]},
            "lens":{"kind":"orthographic","width_mm":100},
            "image":{"width":128,"height":128}
        }"#,
    )
    .unwrap();
    let scene = Scene {
        nodes: vec![
            Node {
                id: "machine/bed".into(),
                label: 0x10001,
                shape: Shape::Box { size: [100.0, 100.0, 2.0] },
                color: [0.35, 0.35, 0.35, 1.0],
                transform: DAffine3::from_translation(DVec3::new(0.0, 0.0, -1.0)).to_cols_array(),
            },
            Node {
                id: "fixture/block".into(),
                label: 0x40001,
                shape: Shape::Box { size: [14.0, 18.0, 20.0] },
                color: [0.8, 0.2, 0.15, 1.0],
                transform: DAffine3::from_rotation_translation(
                    DQuat::from_rotation_z(0.23),
                    DVec3::new(0.0, 0.0, 10.0),
                )
                .to_cols_array(),
            },
        ],
        light_direction: [1.0, 0.0, -1.0],
        part_transform: DAffine3::IDENTITY.to_cols_array(),
        meshes: std::collections::BTreeMap::default(),
    };
    let make = |definition: &CameraDefinition| {
        let camera = Camera::from_mount(definition, DAffine3::IDENTITY, None).unwrap();
        renderer.render(&scene, &camera, None, 0, ALL).unwrap()
    };
    let key = make(&definition);
    let shadowed = 64 * 128 + 86;
    let exposed = 64 * 128 + 41;
    assert_eq!(key.labels[shadowed], 0x10001);
    assert_eq!(key.labels[exposed], 0x10001);
    assert!(
        u16::from(key.color[4 * shadowed]) + 30 < u16::from(key.color[4 * exposed]),
        "shadow is not visible on the bed"
    );
    let top = Camera::from_mount(&definition, DAffine3::IDENTITY, None).unwrap();
    let cached_serial =
        || renderer.draw.borrow_mut().get(&renderer.device, &scene, &top, None).unwrap().serial;
    let serial = cached_serial();
    let mut alternate = definition.clone();
    alternate.id.0 = "alternate".into();
    if let CameraMount::World { position_mm, look_at_mm, .. } = &mut alternate.mount {
        position_mm[0] = 50.0;
        look_at_mm[0] = 15.0;
    }
    assert_ne!(make(&alternate).labels, key.labels);
    assert_eq!(cached_serial(), serial);
    assert_eq!(make(&definition).color, key.color, "returning to a cached camera restores its shadow map");

    definition.lighting = LightingOverride::Camera {
        ambient: 0.05,
        lights: vec![CameraLight::Spot {
            position_mm: [20.0, 0.0, 45.0],
            direction: [0.0, 0.0, -1.0],
            angle_deg: 15.0,
            intensity: 1.6,
        }],
    };
    let spot = make(&definition);
    assert_eq!(spot.labels, key.labels);
    assert_eq!(spot.depth_mm, key.depth_mm);
    assert!(
        u16::from(spot.color[4 * shadowed]) > u16::from(spot.color[4 * exposed]) + 30,
        "spot light did not illuminate its cone"
    );
    if renderer.msaa.iter().any(|(count, _)| *count == 4) {
        definition.image.msaa = 4;
        let sampled = make(&definition);
        assert_eq!(sampled.labels, spot.labels);
        assert_eq!(sampled.depth_mm, spot.depth_mm);
        assert_ne!(sampled.color, spot.color);
    }
}
