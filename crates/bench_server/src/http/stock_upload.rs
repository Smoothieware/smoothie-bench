//! The body of a stock request (spec 06 6.14.1 and 6.14.8): JSON, or a multipart form with a `request` field
//! holding that JSON and a `file` field holding the STL or OBJ of `import_mesh` stock or the `.sbwp` of
//! `from_sbwp` stock.
use super::error::ApiError;
use axum::body::Bytes;
use axum::extract::{FromRequest, Multipart, Request};
use axum::http::{header, StatusCode};
use bench_types::workpiece::{StockShape, WorkpieceCreate};
use bench_workpiece::mesh::{MeshError, StockMesh};
use bench_workpiece::mesh_shapes::extrusion;
use bench_workpiece::sbwp::inspect_sbwp;
use std::hash::{Hash, Hasher};
use std::path::Path;

/// Largest stock file accepted by the stock routes.
pub const MAX_STOCK_FILE_BYTES: usize = 256 * 1024 * 1024;

fn broken(error: impl std::fmt::Display) -> ApiError {
    ApiError::validation("/", "multipart", error.to_string())
}

/// The request text and the uploaded file, if any.
async fn parts(request: Request) -> Result<(Bytes, Option<Bytes>), ApiError> {
    let is_form = request
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.starts_with("multipart/"));
    if !is_form {
        let body = Bytes::from_request(request, &()).await;
        return body
            .map(|body| (body, None))
            .map_err(|e| ApiError::new(e.status(), "payload_too_large", e.body_text()));
    }
    let mut form = Multipart::from_request(request, &()).await.map_err(broken)?;
    let (mut text, mut file) = (None, None);
    while let Some(field) = form.next_field().await.map_err(broken)? {
        match field.name() {
            Some("request") => text = Some(field.bytes().await.map_err(broken)?),
            Some("file") => file = Some(field.bytes().await.map_err(broken)?),
            _ => {}
        }
    }
    let text = text.ok_or_else(|| ApiError::validation("/request", "required", "no `request` field"))?;
    Ok((text, file))
}

/// Reads the uploaded file of file-based stock, sets in the request what the file decides and, when `keep_in`
/// names the data directory, stores the file for the simulator and names it in the request.
fn adopt_file(
    request: &mut WorkpieceCreate,
    upload: Option<&[u8]>,
    keep_in: Option<&Path>,
) -> Result<(), ApiError> {
    let extension = match &mut request.shape {
        StockShape::ImportMesh { file, .. } | StockShape::FromSbwp { file, .. } => {
            // A path sent by the client is never used.
            file.clear();
            if matches!(request.shape, StockShape::ImportMesh { .. }) {
                "mesh"
            } else {
                "sbwp"
            }
        }
        _ => return Ok(()),
    };
    let bytes = upload.ok_or_else(|| {
        ApiError::validation("/file", "required", "this stock needs its file as the multipart field `file`")
    })?;
    match &mut request.shape {
        StockShape::ImportMesh { size_mm, .. } => {
            let mesh = StockMesh::parse(bytes).map_err(|e| match e {
                MeshError::NotClosed(_) => {
                    ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, "mesh_not_closed", e.to_string())
                }
                MeshError::Unreadable(_) => ApiError::validation("/file", "mesh", e.to_string()),
            })?;
            *size_mm = mesh.size_mm();
        }
        StockShape::FromSbwp { size_mm, .. } => {
            let dims =
                inspect_sbwp(bytes).map_err(|e| ApiError::validation("/file", "sbwp", e.to_string()))?;
            *size_mm = dims.extent.to_array();
            request.pitch_mm = dims.pitch;
        }
        _ => {}
    }
    if let Some(data_dir) = keep_in {
        let failed = |e: std::io::Error| ApiError::internal(format!("cannot store the stock file: {e}"));
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        bytes.hash(&mut hasher);
        let directory = std::path::absolute(data_dir).map_err(failed)?.join("stock_files");
        std::fs::create_dir_all(&directory).map_err(failed)?;
        let path = directory.join(format!("{:016x}-{}.{extension}", hasher.finish(), bytes.len()));
        // Written aside then renamed, so a simulator never reads half a file.
        let aside = path.with_extension("tmp-write");
        std::fs::write(&aside, bytes).and_then(|()| std::fs::rename(&aside, &path)).map_err(failed)?;
        if let StockShape::ImportMesh { file, .. } | StockShape::FromSbwp { file, .. } = &mut request.shape {
            *file = path.to_string_lossy().into_owned();
        }
    }
    Ok(())
}

/// Parses and checks a stock request; `keep_in` is the data directory when the stock is going to be created.
///
/// # Errors
/// `400` for unreadable JSON, `422` for a refused stock or mesh.
pub async fn stock_request(
    request: Request,
    keep_in: Option<&Path>,
    default_pitch_mm: f64,
) -> Result<WorkpieceCreate, ApiError> {
    let (text, upload) = parts(request).await?;
    // A request without a pitch takes the configured `workpiece.default_pitch_mm`.
    let text = match serde_json::from_slice::<serde_json::Value>(&text) {
        Ok(serde_json::Value::Object(mut fields)) if !fields.contains_key("pitch_mm") => {
            fields.insert("pitch_mm".into(), default_pitch_mm.into());
            serde_json::to_vec(&fields).unwrap_or_else(|_| text.to_vec()).into()
        }
        _ => text,
    };
    let mut parsed: WorkpieceCreate = serde_json::from_slice(&text).map_err(|e| {
        let code = if e.is_data() { "invalid_field" } else { "invalid_json" };
        ApiError::new(StatusCode::BAD_REQUEST, code, e.to_string())
    })?;
    let keep_in = keep_in.map(Path::to_path_buf);
    // Reading a large mesh takes long enough to leave the async workers.
    let parsed = tokio::task::spawn_blocking(move || {
        adopt_file(&mut parsed, upload.as_deref(), keep_in.as_deref()).map(|()| parsed)
    })
    .await
    .map_err(|e| ApiError::internal(e.to_string()))??;
    parsed.check().map_err(|message| ApiError::validation("", "invalid_stock", message))?;
    if let StockShape::Extrusion { points_mm, height_mm } = &parsed.shape {
        extrusion(points_mm, *height_mm)
            .map_err(|e| ApiError::validation("/shape/points_mm", "outline", e.to_string()))?;
    }
    Ok(parsed)
}
