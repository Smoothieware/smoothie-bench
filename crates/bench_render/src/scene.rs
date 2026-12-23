//! Evaluate a published machine pose and collect the drawable definition geometry.
mod assemblies;
mod setters;

use crate::camera::Camera;
pub use bench_config::definition::CameraSceneNode as Node;
use bench_config::definition::{CameraDefinition, CameraMount, Shape, ToolKind, Transform, WorkholdingKind};
use bench_config::{MachineDefinition, ToolLibrary};
use bench_machine::solver::build_solver;
use bench_machine::tree::{build_tree, to_affine, transform_to_isometry, NamedFrameId};
use bench_types::snapshot::ToolView;
use bench_types::ToolId;
use bench_workpiece::mesh::MeshData;
use glam::{DAffine3, DQuat, DVec3};
use std::collections::BTreeMap;
use std::path::Path;

/// Drawables from one published machine pose.
#[derive(Debug)]
pub struct Scene {
    /// Machine and environment geometry, in segmentation order.
    pub nodes: Vec<Node>,
    /// Machine-frame lighting direction.
    pub light_direction: [f64; 3],
    /// Workpiece frame, column-major in millimetres.
    pub part_transform: [f64; 12],
    /// Authored mesh geometry for this render, indexed by definition path.
    pub meshes: BTreeMap<String, MeshData>,
}

impl Scene {
    /// Load each authored asset once per capture through the shared mesh library decoder.
    ///
    /// # Errors
    /// A named asset is missing or invalid, or the scene exceeds the rendering limit.
    pub fn load_meshes(&mut self, data_dir: &Path) -> Result<(), String> {
        let root = data_dir.join("meshes");
        let mut triangles = 0;
        for node in &self.nodes {
            triangles += match &node.shape {
                Shape::Box { .. } => 12,
                Shape::TrianglePrism { .. } => 8,
                Shape::Cylinder { .. } => 320,
                Shape::Sphere { .. } | Shape::Capsule { .. } => 1600,
                Shape::MeshFile { path, .. } => match self.meshes.entry(path.clone()) {
                    std::collections::btree_map::Entry::Occupied(entry) => entry.get().triangles.len(),
                    std::collections::btree_map::Entry::Vacant(entry) => {
                        let data = MeshData::from_library(&root, path)
                            .map_err(|error| format!("camera scene mesh {path:?}: {error}"))?;
                        let count = data.triangles.len();
                        entry.insert(data);
                        count
                    }
                },
            };
            if triangles > 1_000_000 {
                return Err("camera scene exceeds one million triangles".into());
            }
        }
        Ok(())
    }
}

/// Evaluate the machine tree without advancing the simulation.
pub fn resolve(
    definition: &MachineDefinition,
    joint_values: &[f64],
    camera: Option<&CameraDefinition>,
    camera_offset: Option<Transform>,
    tool: Option<(&ToolView, &ToolLibrary)>,
) -> Result<(Scene, Option<Camera>), String> {
    let solver = build_solver(definition).map_err(|error| error.to_string())?;
    let tree =
        build_tree(definition, &solver.describe().layout.outputs).map_err(|error| error.to_string())?;
    // No published values means the machine at rest, as for a template that has no session.
    let rest;
    let joint_values = if joint_values.is_empty() {
        rest = vec![0.0; tree.joints().len()];
        rest.as_slice()
    } else {
        joint_values
    };
    if joint_values.len() != tree.joints().len() || joint_values.iter().any(|value| !value.is_finite()) {
        return Err("published joint values do not match the machine definition".into());
    }
    let mut pose = tree.new_pose();
    tree.evaluate(joint_values, &mut pose);
    let resolve_link = |id: &str| {
        tree.link_index(id).map(|link| pose.link_affine(link)).ok_or_else(|| format!("unknown link {id}"))
    };
    let part = to_affine(&tree.part_frame(&pose));
    let camera = camera
        .map(|camera| {
            let mount = match &camera.mount {
                CameraMount::World { .. } | CameraMount::Orbit { .. } => DAffine3::IDENTITY,
                CameraMount::MachineFrame { .. } => resolve_link(definition.tree.root.as_str())?,
                CameraMount::ToolCarrier { .. } => {
                    pose.link_affine(tree.named_frame(NamedFrameId::TOOL_TIP).link)
                }
                CameraMount::PartFrame { .. } => part,
                CameraMount::Link { link, .. } => resolve_link(link.as_str())?,
            };
            Camera::from_mount(camera, mount, camera_offset)
        })
        .transpose()?;
    let mut nodes = Vec::new();
    for link in &definition.tree.links {
        let transform = resolve_link(link.link_id.as_str())?;
        setters::draw(&mut nodes, &link.attachments, &definition.probes, transform);
        for (index, visual) in link.visual.iter().enumerate() {
            nodes.push(Node {
                id: format!("machine/{}/{index}", link.link_id.as_str()),
                label: 1 << 16,
                shape: visual.shape.clone(),
                color: visual.color,
                transform: (transform * to_affine(&transform_to_isometry(&visual.offset))).to_cols_array(),
            });
        }
    }
    for holder in &definition.workholding {
        let transform = resolve_link(holder.attached_to.as_str())?;
        let is_bed = matches!(holder.kind, WorkholdingKind::Table | WorkholdingKind::VacuumBed);
        // The table's displayed geometry already lives on its link. Reusing the collision footprint
        // there can create coplanar faces or draw a collision-only shape above the real bed.
        if is_bed && {
            // Build the prefix once per holder instead of once per scanned node.
            let prefix = format!("machine/{}/", holder.attached_to.as_str());
            nodes.iter().any(|node| node.id.starts_with(&prefix))
        } {
            continue;
        }
        nodes.push(Node {
            id: format!("fixture/{}", holder.workholding_id),
            label: (if is_bed { 5 } else { 4 }) << 16,
            shape: holder.footprint.clone(),
            color: [0.26, 0.30, 0.35, 1.0],
            transform: transform.to_cols_array(),
        });
    }
    if let Some(shape) = &definition.environment.enclosure {
        add_enclosure(&mut nodes, shape);
    }
    if let Some((tool, library)) = tool {
        if !assemblies::draw(&mut nodes, definition, tool, library, part, resolve_link)? {
            add_tool(&mut nodes, tool, library, part);
        }
    }
    if definition.environment.floor {
        let below = nodes
            .iter()
            .map(|node| {
                let frame = DAffine3::from_cols_array(&node.transform);
                let half = match node.shape {
                    Shape::Box { size } => DVec3::from_array(size) * 0.5,
                    Shape::Cylinder { radius, height } => DVec3::new(radius, radius, height * 0.5),
                    Shape::Sphere { radius } => DVec3::splat(radius),
                    Shape::Capsule { radius, height } => DVec3::new(radius, radius, radius + height * 0.5),
                    Shape::TrianglePrism { side, height } => {
                        DVec3::new(side * 0.5, side / 3.0_f64.sqrt(), height * 0.5)
                    }
                    Shape::MeshFile { .. } => DVec3::ZERO,
                };
                let vertical_extent = frame.matrix3.transpose().z_axis.abs().dot(half);
                frame.translation.z - vertical_extent
            })
            .fold(part.translation.z, f64::min);
        nodes.push(Node {
            id: "environment/floor".into(),
            label: 5 << 16,
            shape: Shape::Box { size: [10_000.0, 10_000.0, 1.0] },
            color: [0.15, 0.18, 0.22, 1.0],
            transform: DAffine3::from_translation(DVec3::new(0.0, 0.0, below - 20.0)).to_cols_array(),
        });
    }
    nodes.sort_unstable_by(|a, b| a.id.cmp(&b.id));
    if nodes.len() > usize::from(u16::MAX) {
        return Err("too many renderable scene nodes".into());
    }
    let mut instances = [0; 6];
    for node in &mut nodes {
        let class = (node.label >> 16) as usize;
        instances[class] += 1;
        node.label |= instances[class];
    }
    let scene = Scene {
        nodes,
        light_direction: definition.environment.light_direction,
        part_transform: part.to_cols_array(),
        meshes: BTreeMap::new(),
    };
    Ok((scene, camera))
}

// A configured box describes the enclosure envelope. Draw its supports so an overview camera can see
// the machine inside it. Solid custom geometry remains a separate scene object.
fn add_enclosure(nodes: &mut Vec<Node>, shape: &Shape) {
    let mut add = |name: String, shape: Shape, position: DVec3| {
        nodes.push(Node {
            id: format!("environment/enclosure/{name}"),
            label: 1 << 16,
            shape,
            color: [0.20, 0.24, 0.29, 1.0],
            transform: DAffine3::from_translation(position).to_cols_array(),
        });
    };
    let Shape::Box { size } = shape else {
        add("body".into(), shape.clone(), DVec3::ZERO);
        return;
    };
    let envelope = DVec3::from_array(*size);
    let beam_width = (envelope.min_element() / 50.0).clamp(1.0, 25.0);
    for axis in 0..3 {
        for (corner, (first, second)) in
            [(-1.0, -1.0), (-1.0, 1.0), (1.0, -1.0), (1.0, 1.0)].into_iter().enumerate()
        {
            let mut beam = DVec3::splat(beam_width);
            beam[axis] = envelope[axis];
            let mut position = DVec3::ZERO;
            position[(axis + 1) % 3] = first * envelope[(axis + 1) % 3] / 2.0;
            position[(axis + 2) % 3] = second * envelope[(axis + 2) % 3] / 2.0;
            add(format!("{axis}-{corner}"), Shape::Box { size: beam.to_array() }, position);
        }
    }
}

fn add_tool(nodes: &mut Vec<Node>, view: &ToolView, library: &ToolLibrary, part: DAffine3) {
    let Some(id) = &view.active_tool else { return };
    let tip = DVec3::from_array(view.tip_mm);
    let Some(direction) = part.transform_vector3(DVec3::from_array(view.axis)).try_normalize() else {
        return;
    };
    add_cutter(nodes, id, id, library, tip, direction);
}

fn add_cutter(nodes: &mut Vec<Node>, id: &str, identity: &str, library: &ToolLibrary, tip: DVec3, direction: DVec3) {
    let Some(tool) = library.get(&ToolId::new(id)) else { return };
    let radius = tool.diameter_mm / 2.0;
    let rotation = DQuat::from_rotation_arc(DVec3::Z, direction);
    let mut add = |name, shape, axial| {
        nodes.push(Node {
            id: format!("tool/{identity}/{name}"),
            label: 2 << 16,
            shape,
            color: [0.50, 0.53, 0.57, 1.0],
            transform: DAffine3::from_rotation_translation(rotation, tip - direction * axial).to_cols_array(),
        });
    };
    let front = if tool.kind == ToolKind::BallEndmill {
        add("ball", Shape::Sphere { radius }, radius);
        radius
    } else {
        0.0
    };
    let cutting = tool.flute_length_mm.max(front).min(tool.length_mm);
    if cutting > front {
        add("cutter", Shape::Cylinder { radius, height: cutting - front }, f64::midpoint(front, cutting));
    }
    if tool.length_mm > cutting {
        let shank_radius = tool.shank_diameter_mm.map_or(radius, |diameter| diameter / 2.0);
        add(
            "shank",
            Shape::Cylinder { radius: shank_radius, height: tool.length_mm - cutting },
            f64::midpoint(tool.length_mm, cutting),
        );
    }
}
