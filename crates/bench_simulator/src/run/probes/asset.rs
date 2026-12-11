//! Load collision assets once per machine definition from the server's mesh library.
use bench_config::definition::{MachineDefinition, Shape};
use bench_types::{warning::PROBE_MESH_UNAVAILABLE, Warning, WarningSeverity};
use bench_workpiece::mesh::MeshData;
use bench_workpiece::triangle_mesh::TriangleMesh;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

#[derive(Default)]
pub(in crate::run) struct CollisionMeshes(BTreeMap<String, TriangleMesh>);

impl CollisionMeshes {
    pub(in crate::run) fn load(data_dir: &Path, machine: &MachineDefinition) -> (Self, Vec<Warning>) {
        let shapes = machine
            .tree
            .links
            .iter()
            .flat_map(|link| link.collision.iter().map(|item| &item.shape))
            .chain(machine.workholding.iter().map(|holder| &holder.footprint));
        let paths: BTreeSet<_> = shapes
            .filter_map(|shape| match shape {
                Shape::MeshFile { path, .. } => Some(path.as_str()),
                _ => None,
            })
            .collect();
        let root = data_dir.join("meshes");
        let mut meshes = BTreeMap::new();
        let mut warnings = Vec::new();
        for relative in paths {
            match load_mesh(&root, relative) {
                Ok(mesh) => {
                    meshes.insert(relative.to_owned(), mesh);
                }
                Err(reason) => warnings.push(Warning {
                    code: PROBE_MESH_UNAVAILABLE.into(),
                    severity: WarningSeverity::Caution,
                    subject: Some(relative.to_owned()),
                    message: format!("Probe collision mesh {relative:?} could not be loaded: {reason}"),
                }),
            }
        }
        (Self(meshes), warnings)
    }

    pub(super) fn get(&self, path: &str) -> Option<&TriangleMesh> {
        self.0.get(path)
    }
}

fn load_mesh(root: &Path, relative: &str) -> Result<TriangleMesh, String> {
    let data = MeshData::from_library(root, relative)?;
    TriangleMesh::new(&data).ok_or_else(|| "the mesh contains no usable triangles".into())
}
