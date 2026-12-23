//! Byte layouts of inspection geometry (plan improve-6 "Wire limits"): the raw mesh arrays the simulator sends
//! to the server, and the `SBIB` body the server sends to the browser.
//!
//! `SBIB`: ASCII `SBIB`, little-endian `u32` format (1), `u32` metadata length, UTF-8 JSON metadata, then
//! tightly packed `f32` position triples (part mm), `f32` normal triples, one material byte per vertex and
//! little-endian `u32` indices. Offsets after the metadata are not aligned. Every count is checked against the
//! actual length before anything is allocated.

/// Leading bytes of an inspection mesh body.
pub const SBIB_MAGIC: [u8; 4] = *b"SBIB";
/// The only format understood.
pub const SBIB_FORMAT: u32 = 1;
/// Largest accepted body, header included.
pub const MAX_SBIB_BYTES: usize = 4 * 1024 * 1024;
/// Largest accepted metadata.
pub const MAX_SBIB_METADATA: usize = 64 * 1024;

/// Indexed triangle geometry with one material per vertex.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MeshArrays {
    /// Vertex positions, mm.
    pub positions: Vec<[f32; 3]>,
    /// Unit normals.
    pub normals: Vec<[f32; 3]>,
    /// Material id per vertex.
    pub materials: Vec<u8>,
    /// Triangle indices.
    pub indices: Vec<u32>,
}

/// A malformed geometry body.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
#[error("INSPECT_GEOMETRY_INVALID: {0}")]
pub struct WireError(pub String);

fn invalid(why: impl Into<String>) -> WireError {
    WireError(why.into())
}

/// Bytes of the arrays for `vertices` and `indices`, or `None` on overflow.
#[must_use]
pub fn array_bytes(vertices: usize, indices: usize) -> Option<usize> {
    vertices.checked_mul(25)?.checked_add(indices.checked_mul(4)?)
}

impl MeshArrays {
    /// Arrays of a contoured surface, positions made absolute by adding `offset` (mm).
    #[must_use]
    pub fn from_surface(mesh: &crate::shm::surface::SurfaceMesh, offset: [f64; 3]) -> Self {
        let base = [mesh.origin[0] + offset[0], mesh.origin[1] + offset[1], mesh.origin[2] + offset[2]];
        let positions =
            mesh.positions.iter().map(|p| [0, 1, 2].map(|i| (base[i] + f64::from(p[i])) as f32)).collect();
        Self {
            positions,
            normals: mesh.normals.clone(),
            materials: mesh.material.clone(),
            indices: mesh.indices.clone(),
        }
    }

    /// Move every position by `offset`, mm.
    pub fn translate(&mut self, offset: [f64; 3]) {
        for p in &mut self.positions {
            *p = [0, 1, 2].map(|i| (f64::from(p[i]) + offset[i]) as f32);
        }
    }

    /// The packed arrays without a header.
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(array_bytes(self.positions.len(), self.indices.len()).unwrap_or(0));
        for triple in self.positions.iter().chain(&self.normals) {
            for value in triple {
                out.extend_from_slice(&value.to_le_bytes());
            }
        }
        out.extend_from_slice(&self.materials);
        for index in &self.indices {
            out.extend_from_slice(&index.to_le_bytes());
        }
        out
    }

    /// Validate and decode packed arrays of `vertices` vertices and `indices` indices.
    ///
    /// # Errors
    /// Wrong length, a count not divisible by three, a non-finite vertex or an index outside the vertices.
    pub fn decode(bytes: &[u8], vertices: usize, indices: usize) -> Result<Self, WireError> {
        let expected = array_bytes(vertices, indices).ok_or_else(|| invalid("counts overflow"))?;
        if bytes.len() != expected {
            return Err(invalid(format!("expected {expected} array bytes, got {}", bytes.len())));
        }
        if !indices.is_multiple_of(3) {
            return Err(invalid("index count is not a multiple of three"));
        }
        let float = |offset: usize| f32::from_le_bytes([0, 1, 2, 3].map(|i| bytes[offset + i]));
        let triples = |start: usize| -> Result<Vec<[f32; 3]>, WireError> {
            (0..vertices)
                .map(|v| {
                    let t = [0, 1, 2].map(|i| float(start + (v * 3 + i) * 4));
                    t.iter().all(|x| x.is_finite()).then_some(t).ok_or_else(|| invalid("non-finite vertex"))
                })
                .collect()
        };
        let positions = triples(0)?;
        let normals = triples(vertices * 12)?;
        let materials = bytes[vertices * 24..vertices * 25].to_vec();
        let start = vertices * 25;
        let indices: Vec<u32> = (0..indices)
            .map(|i| u32::from_le_bytes([0, 1, 2, 3].map(|k| bytes[start + i * 4 + k])))
            .collect();
        if indices.iter().any(|&i| i as usize >= vertices) {
            return Err(invalid("index outside the vertex count"));
        }
        Ok(Self { positions, normals, materials, indices })
    }
}

/// The `SBIB` body for `metadata` (a JSON object) and `arrays`.
///
/// # Errors
/// Metadata over 64 KiB or a body over 4 MiB.
pub fn encode_sbib(metadata: &str, arrays: &MeshArrays) -> Result<Vec<u8>, WireError> {
    if metadata.len() > MAX_SBIB_METADATA {
        return Err(invalid("metadata exceeds 64 KiB"));
    }
    let payload =
        array_bytes(arrays.positions.len(), arrays.indices.len()).ok_or_else(|| invalid("overflow"))?;
    let total = 12 + metadata.len() + payload;
    if total > MAX_SBIB_BYTES {
        return Err(invalid(format!("{total} bytes exceed the 4 MiB geometry limit")));
    }
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(&SBIB_MAGIC);
    out.extend_from_slice(&SBIB_FORMAT.to_le_bytes());
    out.extend_from_slice(&(metadata.len() as u32).to_le_bytes());
    out.extend_from_slice(metadata.as_bytes());
    out.extend_from_slice(&arrays.encode());
    Ok(out)
}

/// Decode an `SBIB` body whose metadata gives `vertex_count` and `index_count`.
///
/// # Errors
/// Any malformed header, metadata, length or array.
pub fn decode_sbib(bytes: &[u8]) -> Result<(serde_json::Value, MeshArrays), WireError> {
    if bytes.len() > MAX_SBIB_BYTES {
        return Err(invalid("body exceeds 4 MiB"));
    }
    if bytes.len() < 12 || bytes[..4] != SBIB_MAGIC {
        return Err(invalid("missing SBIB header"));
    }
    let word = |offset: usize| u32::from_le_bytes([0, 1, 2, 3].map(|i| bytes[offset + i])) as usize;
    if word(4) != SBIB_FORMAT as usize {
        return Err(invalid("unknown SBIB format"));
    }
    let meta_len = word(8);
    if meta_len > MAX_SBIB_METADATA || 12 + meta_len > bytes.len() {
        return Err(invalid("metadata length out of range"));
    }
    let text =
        std::str::from_utf8(&bytes[12..12 + meta_len]).map_err(|_| invalid("metadata is not UTF-8"))?;
    let meta: serde_json::Value = serde_json::from_str(text).map_err(|e| invalid(e.to_string()))?;
    let count = |key: &str| {
        meta.get(key).and_then(serde_json::Value::as_u64).map(|n| n as usize).ok_or_else(|| invalid(key))
    };
    let arrays = MeshArrays::decode(&bytes[12 + meta_len..], count("vertex_count")?, count("index_count")?)?;
    Ok((meta, arrays))
}
