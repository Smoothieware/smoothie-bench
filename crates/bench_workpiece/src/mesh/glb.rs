//! Decode uncompressed triangle geometry from a binary glTF 2 asset.
use super::{MeshData, MAX_TRIANGLES};
use glam::{DMat4, DQuat, DVec3};
use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Document {
    #[serde(default)]
    scene: usize,
    #[serde(default)]
    scenes: Vec<Scene>,
    #[serde(default)]
    nodes: Vec<Node>,
    meshes: Vec<Mesh>,
    accessors: Vec<Accessor>,
    buffer_views: Vec<View>,
}

#[derive(Deserialize)]
struct Scene {
    #[serde(default)]
    nodes: Vec<usize>,
}

#[derive(Deserialize)]
struct Node {
    mesh: Option<usize>,
    #[serde(default)]
    children: Vec<usize>,
    matrix: Option<[f64; 16]>,
    rotation: Option<[f64; 4]>,
    translation: Option<[f64; 3]>,
    scale: Option<[f64; 3]>,
}

impl Node {
    fn transform(&self) -> Result<DMat4, &'static str> {
        if let Some(matrix) = &self.matrix {
            return Ok(DMat4::from_cols_array(matrix));
        }
        let rotation = self.rotation.map_or(DQuat::IDENTITY, DQuat::from_array);
        if !rotation.is_finite() || rotation.length_squared() == 0.0 {
            return Err("invalid node rotation");
        }
        Ok(DMat4::from_scale_rotation_translation(
            self.scale.map_or(DVec3::ONE, DVec3::from_array),
            rotation.normalize(),
            self.translation.map_or(DVec3::ZERO, DVec3::from_array),
        ))
    }
}

#[derive(Deserialize)]
struct Mesh {
    primitives: Vec<Primitive>,
}

#[derive(Deserialize)]
struct Primitive {
    attributes: BTreeMap<String, usize>,
    indices: Option<usize>,
    mode: Option<u8>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Accessor {
    buffer_view: Option<usize>,
    component_type: u32,
    count: usize,
    #[serde(default)]
    byte_offset: usize,
    #[serde(rename = "type")]
    kind: String,
    sparse: Option<serde::de::IgnoredAny>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct View {
    buffer: usize,
    byte_length: usize,
    #[serde(default)]
    byte_offset: usize,
    byte_stride: Option<usize>,
}

fn word(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at.checked_add(4)?)?.try_into().ok()?))
}

pub(super) fn parse(bytes: &[u8]) -> Result<MeshData, String> {
    let (document, binary) = chunks(bytes).ok_or("invalid GLB header or chunks")?;
    let document: Document = serde_json::from_slice(document).map_err(|error| error.to_string())?;
    let mut reader = Reader { document: &document, binary, corners: Vec::new(), visited: 0 };
    if let Some(scene) = document.scenes.get(document.scene) {
        for &root in &scene.nodes {
            reader.node(root, DMat4::IDENTITY, 0)?;
        }
    } else if document.scenes.is_empty() && document.nodes.is_empty() {
        for mesh in &document.meshes {
            reader.mesh(mesh, DMat4::IDENTITY)?;
        }
    } else if document.scenes.is_empty() {
        let mut children = vec![false; document.nodes.len()];
        for &child in document.nodes.iter().flat_map(|node| &node.children) {
            *children.get_mut(child).ok_or("invalid child index")? = true;
        }
        for (i, child) in children.into_iter().enumerate() {
            if !child {
                reader.node(i, DMat4::IDENTITY, 0)?;
            }
        }
    } else {
        return Err("invalid default scene index".into());
    }
    MeshData::from_corners(&reader.corners).map_err(|error| error.to_string())
}

fn chunks(bytes: &[u8]) -> Option<(&[u8], &[u8])> {
    let size = bytes.len();
    if !bytes.starts_with(b"glTF") || word(bytes, 4)? != 2 || word(bytes, 8)? as usize != size {
        return None;
    }
    let mut offset = 12_usize;
    let mut json = None;
    let mut binary = None;
    while offset < size {
        let length = word(bytes, offset)? as usize;
        let kind = word(bytes, offset + 4)?;
        let start = offset + 8;
        offset = start.checked_add(length)?;
        let chunk = bytes.get(start..offset)?;
        match kind {
            0x4e4f_534a if json.is_none() => json = Some(chunk),
            0x004e_4942 if binary.is_none() => binary = Some(chunk),
            _ => {}
        }
    }
    Some((json?, binary?))
}

struct Reader<'a> {
    document: &'a Document,
    binary: &'a [u8],
    corners: Vec<[f64; 3]>,
    visited: usize,
}

impl<'a> Reader<'a> {
    fn node(&mut self, index: usize, parent: DMat4, depth: usize) -> Result<(), &'static str> {
        self.visited += 1;
        if depth > 128 || self.visited > 100_000 {
            return Err("scene graph is cyclic or exceeds the node limit");
        }
        let node = self.document.nodes.get(index).ok_or("invalid node index")?;
        let transform = parent * node.transform()?;
        if let Some(mesh) = node.mesh {
            self.mesh(self.document.meshes.get(mesh).ok_or("invalid mesh index")?, transform)?;
        }
        for &child in &node.children {
            self.node(child, transform, depth + 1)?;
        }
        Ok(())
    }

    fn mesh(&mut self, mesh: &Mesh, transform: DMat4) -> Result<(), &'static str> {
        for primitive in &mesh.primitives {
            let mode = primitive.mode.unwrap_or(4);
            if !matches!(mode, 4..=6) {
                continue;
            }
            let position = *primitive.attributes.get("POSITION").ok_or("mesh has no POSITION attribute")?;
            let positions = self.access(position, "VEC3", 3)?;
            if positions.component_type != 5126 {
                return Err("expected floating point positions");
            }
            let indices = primitive.indices.map(|index| self.access(index, "SCALAR", 1)).transpose()?;
            let count = indices.as_ref().map_or(positions.count, |access| access.count);
            let faces = if mode == 4 {
                if count % 3 != 0 {
                    return Err("incomplete GLB triangle face");
                }
                count / 3
            } else {
                count.saturating_sub(2)
            };
            if faces > MAX_TRIANGLES - self.corners.len() / 3 {
                return Err("mesh exceeds the maximum triangle count");
            }
            let reverse = transform.determinant().is_sign_negative();
            for face in 0..faces {
                let mut corners = match mode {
                    4 => [face * 3, face * 3 + 1, face * 3 + 2],
                    5 if face % 2 == 0 => [face, face + 1, face + 2],
                    5 => [face + 1, face, face + 2],
                    _ => [0, face + 1, face + 2],
                };
                if reverse {
                    corners.swap(1, 2);
                }
                for corner in corners {
                    let index = indices.as_ref().map_or(Ok(corner), |access| access.index(corner))?;
                    let vertex = positions.element(index)?;
                    let x = f64::from(f32::from_bits(word(vertex, 0).ok_or("missing x")?));
                    let y = f64::from(f32::from_bits(word(vertex, 4).ok_or("missing y")?));
                    let z = f64::from(f32::from_bits(word(vertex, 8).ok_or("missing z")?));
                    self.corners.push(transform.transform_point3(DVec3::new(x, y, z)).to_array());
                }
            }
        }
        Ok(())
    }

    fn access(&self, index: usize, kind: &str, components: usize) -> Result<Elements<'a>, &'static str> {
        let accessor = self.document.accessors.get(index).ok_or("invalid accessor index")?;
        if accessor.kind != kind || accessor.sparse.is_some() {
            return Err("unsupported accessor shape or sparse data");
        }
        let width = match accessor.component_type {
            5121 => 1,
            5123 => 2,
            5125 | 5126 => 4,
            _ => return Err("unsupported accessor component type"),
        } * components;
        let view = self
            .document
            .buffer_views
            .get(accessor.buffer_view.ok_or("missing buffer view")?)
            .ok_or("invalid buffer view index")?;
        if view.buffer != 0 {
            return Err("external buffers are unsupported for probe meshes");
        }
        let stride = view.byte_stride.unwrap_or(width);
        if stride < width {
            return Err("invalid buffer view stride");
        }
        let start = view.byte_offset.checked_add(accessor.byte_offset).ok_or("buffer offset overflow")?;
        let end = view.byte_offset.checked_add(view.byte_length).ok_or("buffer length overflow")?;
        let bytes = self.binary.get(start..end).ok_or("buffer view outside the GLB data")?;
        let remaining = accessor
            .count
            .saturating_sub(1)
            .checked_mul(stride)
            .and_then(|len| len.checked_add(width))
            .ok_or("accessor length overflow")?;
        if accessor.count > 0 && remaining > bytes.len() {
            return Err("accessor exceeds its buffer view");
        }
        Ok(Elements { bytes, count: accessor.count, stride, width, component_type: accessor.component_type })
    }
}

struct Elements<'a> {
    bytes: &'a [u8],
    count: usize,
    stride: usize,
    width: usize,
    component_type: u32,
}

impl Elements<'_> {
    fn element(&self, index: usize) -> Result<&[u8], &'static str> {
        if index >= self.count {
            return Err("face index exceeds the vertex count");
        }
        let start = index * self.stride;
        self.bytes.get(start..start + self.width).ok_or("element outside the buffer")
    }

    fn index(&self, index: usize) -> Result<usize, &'static str> {
        let bytes = self.element(index)?;
        let value = match self.component_type {
            5121 => u32::from(bytes[0]),
            5123 => u32::from(u16::from_le_bytes(bytes.try_into().map_err(|_| "invalid 16-bit index")?)),
            5125 => word(bytes, 0).ok_or("invalid 32-bit index")?,
            _ => return Err("index accessor must be unsigned integer"),
        };
        Ok(value as usize)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::triangle_mesh::TriangleMesh;
    use serde_json::json;

    fn glb(document: &serde_json::Value, mut binary: Vec<u8>) -> Vec<u8> {
        let mut text = serde_json::to_vec(document).unwrap();
        text.resize(text.len().next_multiple_of(4), b' ');
        binary.resize(binary.len().next_multiple_of(4), 0);
        let mut file = b"glTF".to_vec();
        file.extend(2_u32.to_le_bytes());
        file.extend(((28 + text.len() + binary.len()) as u32).to_le_bytes());
        file.extend((text.len() as u32).to_le_bytes());
        file.extend(b"JSON");
        file.extend(text);
        file.extend((binary.len() as u32).to_le_bytes());
        file.extend(b"BIN\0");
        file.extend(binary);
        file
    }

    #[test]
    fn indexed_triangle_keeps_the_scene_transforms() {
        let source = json!({
            "asset": { "version": "2.0" },
            "scenes": [{ "nodes": [0] }],
            "nodes": [{ "translation": [5, 0, 0], "children": [1] },
                      { "translation": [2, 0, 0], "scale": [1, 2, 2], "mesh": 0 }],
            "meshes": [{ "primitives": [{ "attributes": { "POSITION": 0 }, "indices": 1 }] }],
            "buffers": [{ "byteLength": 42 }],
            "bufferViews": [{ "buffer": 0, "byteOffset": 0, "byteLength": 36 },
                            { "buffer": 0, "byteOffset": 36, "byteLength": 6 }],
            "accessors": [
                { "bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3" },
                { "bufferView": 1, "componentType": 5123, "count": 3, "type": "SCALAR" }
            ]
        });
        let binary: Vec<_> = [0.0_f32, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]
            .into_iter()
            .flat_map(f32::to_le_bytes)
            .chain([0_u16, 1, 2].into_iter().flat_map(u16::to_le_bytes))
            .collect();
        let cooked = glb(&source, binary);
        let mesh = TriangleMesh::new(&parse(&cooked).unwrap()).unwrap();
        let ray = DVec3::new(0.0, 0.3, 0.3);
        let mut spans = Vec::new();
        mesh.for_each_span(ray, DVec3::X, |span| spans.push(span));
        assert_eq!(spans, [(7.0, 7.0)]);
        assert_eq!(mesh.nearest(ray), DVec3::new(7.0, 0.3, 0.3));
        assert!(parse(&cooked[..cooked.len() - 1]).is_err());
    }
}
