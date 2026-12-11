//! Part of `workpiece`, split out to keep each file readable.
#![allow(clippy::wildcard_imports)] // A child of one logical module: it shares the parent's names.

use super::*;

pub(super) fn tile_busy(message: &'static str) -> ApiError {
    ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "tile_busy", message)
}

#[allow(clippy::needless_pass_by_value)] // used as an error mapper, which passes by value
pub(in super::super) fn tile_read_error(
    error: WorkpieceError,
    other: impl FnOnce(String) -> ApiError,
) -> ApiError {
    if matches!(error, WorkpieceError::TileBusy(_)) {
        tile_busy("the shared tile directory is being updated")
    } else {
        other(error.to_string())
    }
}

impl TileAccept {
    pub(super) fn from_headers(headers: &HeaderMap) -> Result<Self, ApiError> {
        for value in headers.get_all(header::ACCEPT) {
            let Ok(value) = value.to_str() else { continue };
            for representation in value.split(',') {
                let mut parameters = representation.split(';').map(str::trim);
                if !parameters.next().is_some_and(|value| value.eq_ignore_ascii_case(TILE_MEDIA_TYPE)) {
                    continue;
                }
                let mut accept = Self::default();
                for parameter in parameters {
                    let Some((name, value)) = parameter.split_once('=') else { continue };
                    match name.trim().to_ascii_lowercase().as_str() {
                        "intervals" => {
                            accept.f16 = value.trim().trim_matches('"').eq_ignore_ascii_case("f16");
                        }
                        "max_bytes" => {
                            accept.max_bytes =
                                Some(value.trim().trim_matches('"').parse().map_err(|_| {
                                    ApiError::validation(
                                        "/accept/max_bytes",
                                        "invalid_limit",
                                        "max_bytes must be a byte count",
                                    )
                                })?);
                        }
                        _ => {}
                    }
                }
                return Ok(accept);
            }
        }
        Ok(Self::default())
    }
}

/// `GET /sessions/{id}/workpieces/{wid}/tiles/{axis}/{level}/{u}/{v}/{w}`: the `SBTL` record.
pub async fn tile(
    State(state): State<Shared>,
    Path(path): Path<TilePath>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let accept = TileAccept::from_headers(&headers)?;
    let variant = if accept.f16 { "-f16" } else { "" };
    let media_type =
        if accept.f16 { "application/vnd.smoothie-bench.tile; intervals=f16" } else { TILE_MEDIA_TYPE };
    tile_response(&state, &path, &headers, media_type, variant, |bytes, _| {
        let payload = if accept.f16 {
            to_f16_wire(&bytes).map_err(|error| ApiError::internal(error.to_string()))?
        } else {
            bytes
        };
        if accept.max_bytes.is_some_and(|max| payload.len() > max) {
            return Err(ApiError::new(
                StatusCode::CONFLICT,
                "tile_too_large",
                "tile exceeds the requested byte limit",
            )
            .with_details(json!({"suggest": "use_heightfield_or_mesh", "bytes": payload.len()})));
        }
        Ok(payload)
    })
}

/// `GET .../tiles/z/{level}/{u}/{v}/{w}/heightfield`: the tile's top and bottom surface as `SBHF`.
pub async fn heightfield(
    State(state): State<Shared>,
    Path(path): Path<TilePath>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    if path.2 != "z" || !(MIN_PRECISION_LEVEL..=COARSEST_LEVEL).contains(&path.3) {
        return Err(ApiError::validation(
            "/axis",
            "unsupported",
            "heightfields require a Z tile at a supported level",
        ));
    }
    tile_response(&state, &path, &headers, HEIGHTFIELD_MEDIA_TYPE, "-hf", |bytes, epoch| {
        let record = decode_record(&bytes).map_err(|e| ApiError::internal(e.to_string()))?;
        let header = record.header;
        let edge = u32::from(tile_edge(header.id.level));
        let index =
            |i: i32| u32::try_from(i).map_err(|_| ApiError::internal(format!("negative tile index {i}")));
        let (a0, b0) = (index(header.id.u)? * edge, index(header.id.v)? * edge);
        let pitch = header.geometry.pitch_mm;
        let region = HeightfieldRegion {
            a0,
            b0,
            width: u32::from(header.rays.0),
            height: u32::from(header.rays.1),
            level: header.id.level,
            pitch_mm: pitch,
            origin: [
                header.geometry.origin_u_mm - f64::from(a0) * pitch,
                header.geometry.origin_v_mm - f64::from(b0) * pitch,
                header.geometry.ray_origin_mm,
            ],
        };
        Ok(build_heightfield(&[&record as &dyn TileView], &region, epoch).encode())
    })
}

/// Query of `GET .../journal`.
#[derive(Debug, Deserialize)]
pub struct JournalQuery {
    /// Entries after this version (default 0).
    #[serde(default)]
    pub since: u64,
    /// Most entries (default 1000).
    pub limit: Option<usize>,
}

/// `GET /sessions/{id}/workpieces/{wid}/journal?since=&limit=`.
pub async fn journal(
    State(state): State<Shared>,
    Path((id, wid)): Path<(String, String)>,
    Query(query): Query<JournalQuery>,
) -> Result<Json<WorkpieceJournal>, ApiError> {
    let handle = session(&state, &id)?;
    summary(&handle, &wid)?;
    Ok(Json(handle.tiles.journal(&wid, query.since, query.limit.unwrap_or(1000))))
}

/// Query of `GET .../export`.
#[derive(Debug, Deserialize)]
pub struct ExportQuery {
    /// `sbwp`, `stl` or `heightmap_png`.
    pub format: String,
    /// Export at this cell level (0 to 6; absent: the stored levels; plan 12 AR-16).
    #[serde(default)]
    pub level: Option<i8>,
}

/// `GET /sessions/{id}/workpieces/{wid}/export?format=`: the simulator writes the file under
/// `<data_dir>/exports/`; main streams it and removes it.
pub async fn export(
    State(state): State<Shared>,
    Path((id, wid)): Path<(String, String)>,
    Query(query): Query<ExportQuery>,
) -> Result<Response, ApiError> {
    let handle = session(&state, &id)?;
    summary(&handle, &wid)?;
    let (extension, media_type) = match query.format.as_str() {
        "sbwp" => ("sbwp", "application/vnd.smoothie-bench.workpiece"),
        "stl" => ("stl", "model/stl"),
        "heightmap_png" => ("png", "image/png"),
        other => {
            return Err(ApiError::validation(
                "/format",
                "invalid_format",
                format!("unknown format {other:?}"),
            ))
        }
    };
    let path = write_export(&state, &handle, &id, &wid, &query.format, extension, query.level).await?;
    // The simulator already wrote the file: one local read.
    let bytes = std::fs::read(&path).map_err(|e| ApiError::internal(format!("{}: {e}", path.display())))?;
    let _ = std::fs::remove_file(&path);
    let mut response =
        ([(header::CONTENT_TYPE, HeaderValue::from_static(media_type))], bytes).into_response();
    let disposition = format!("attachment; filename=\"{wid}.{extension}\"");
    if let Ok(value) = HeaderValue::from_str(&disposition) {
        response.headers_mut().insert(header::CONTENT_DISPOSITION, value);
    }
    let sidecar = path.with_extension("json");
    if let Ok(text) = std::fs::read_to_string(&sidecar) {
        let _ = std::fs::remove_file(&sidecar);
        if let Ok(value) = HeaderValue::from_str(&text) {
            response.headers_mut().insert("x-heightmap-range", value);
        }
    }
    Ok(response)
}

/// Has the simulator write an export of `format` into the data directory and returns the file's path.
pub(super) async fn write_export(
    state: &Shared,
    handle: &SessionHandle,
    id: &str,
    wid: &str,
    format: &str,
    extension: &str,
    level: Option<i8>,
) -> Result<std::path::PathBuf, ApiError> {
    let folder = state.config.data_dir.join("exports");
    std::fs::create_dir_all(&folder).map_err(|e| ApiError::internal(format!("{}: {e}", folder.display())))?;
    let n = EXPORTS.fetch_add(1, Ordering::Relaxed);
    let path = folder.join(format!("{id}-{wid}-{}-{n}.{extension}", std::process::id()));
    let path_text = path.to_string_lossy().into_owned();
    let command = ControlCommand::ExportWorkpiece {
        id: wid.to_owned(),
        format: format.to_owned(),
        path: path_text,
        level,
    };
    run_within(handle, command, EXPORT_TIMEOUT).await?;
    Ok(path)
}

/// Query of `GET .../layers/dose`.
#[derive(Debug, Deserialize)]
pub struct DoseQuery {
    /// `2^mip` cells per sample side (default 0).
    #[serde(default)]
    pub mip: u8,
    /// `dose` (default, J/mm²) or `mark` (surface darkening, 0 to 1).
    #[serde(default)]
    pub view: Option<String>,
    /// `x0,y0,x1,y1` in the part frame, mm: only cells inside.
    #[serde(default)]
    pub region: Option<String>,
}

/// `GET .../layers/dose`: the laser dose map as `SBHF`, `top` in J/mm² (spec 06 section 6.14.7).
pub async fn dose_layer(
    State(state): State<Shared>,
    Path((id, wid)): Path<(String, String)>,
    Query(query): Query<DoseQuery>,
) -> Result<Response, ApiError> {
    let handle = session(&state, &id)?;
    summary(&handle, &wid)?;
    let view = match query.view.as_deref() {
        None | Some("dose") => "dose",
        Some("mark") => "mark",
        Some(other) => {
            return Err(ApiError::validation("/view", "invalid_view", format!("unknown view {other:?}")))
        }
    };
    let mut layer = query.mip.to_string();
    if let Some(region) = &query.region {
        let values: Vec<f64> = region.split(',').filter_map(|value| value.trim().parse().ok()).collect();
        match values[..] {
            [x0, y0, x1, y1] if values.iter().all(|v| v.is_finite()) && x0 <= x1 && y0 <= y1 => {
                layer = format!("{layer}@{x0},{y0},{x1},{y1}");
            }
            _ => {
                return Err(ApiError::validation(
                    "/region",
                    "invalid_region",
                    "expected x0,y0,x1,y1".to_owned(),
                ))
            }
        }
    }
    let format = format!("{view}.{layer}.sbhf");
    let path = write_export(&state, &handle, &id, &wid, &format, "sbhf", None).await?;
    let bytes = std::fs::read(&path).map_err(|e| ApiError::internal(format!("{}: {e}", path.display())))?;
    let _ = std::fs::remove_file(&path);
    Ok(([(header::CONTENT_TYPE, HeaderValue::from_static("application/octet-stream"))], bytes)
        .into_response())
}

/// Query of `GET .../layers/plotter`.
#[derive(Debug, Deserialize)]
pub struct PlotterQuery {
    /// Sheet id (default 0).
    #[serde(default)]
    pub sheet: u8,
    /// `json` (default) or `svg`.
    #[serde(default)]
    pub format: Option<String>,
}

/// `GET .../layers/plotter`: the pen strokes of one sheet (spec 06 section 6.14.7).
pub async fn plotter_layer(
    State(state): State<Shared>,
    Path((id, wid)): Path<(String, String)>,
    Query(query): Query<PlotterQuery>,
) -> Result<Response, ApiError> {
    let handle = session(&state, &id)?;
    summary(&handle, &wid)?;
    let (kind, media_type) = match query.format.as_deref() {
        None | Some("json") => ("json", "application/json"),
        Some("svg") => ("svg", "image/svg+xml"),
        Some(other) => {
            return Err(ApiError::validation(
                "/format",
                "invalid_format",
                format!("unknown format {other:?}"),
            ))
        }
    };
    let format = format!("plotter.{}.{kind}", query.sheet);
    let path = write_export(&state, &handle, &id, &wid, &format, kind, None).await?;
    let bytes = std::fs::read(&path).map_err(|e| ApiError::internal(format!("{}: {e}", path.display())))?;
    let _ = std::fs::remove_file(&path);
    Ok(([(header::CONTENT_TYPE, HeaderValue::from_static(media_type))], bytes).into_response())
}

/// `POST /workpieces/estimate`: the memory a stock needs at its pitch (body as for create; `id` optional).
pub async fn estimate(
    State(state): State<Shared>,
    body: Request,
) -> Result<Json<WorkpieceEstimate>, ApiError> {
    let request = stock_request(body, None, state.config.settings.default_pitch_mm()).await?;
    Ok(Json(estimate_for(&request, available_memory())))
}

/// Refuses a create whose effective mode is Full when the full-resolution estimate exceeds 90 % of the budget
/// (plan 12 AR-14, spec 12 section 12.6): `422 validation_failed` with violation code `RES_FULL_TOO_BIG`, the
/// suggested pitch and the suggestions. `inherit` takes the mode of the session's current resolution policy
/// (Optimized when the session has no workpiece yet, the policy default).
pub(super) fn full_mode_gate(
    handle: &SessionHandle,
    request: &WorkpieceCreate,
    available: u64,
) -> Result<(), ApiError> {
    let inherited_full = || {
        handle
            .latest()
            .and_then(|s| s.resolution.clone())
            .is_some_and(|r| r.policy.mode == ResolutionMode::Full)
    };
    let full = match request.resolution_mode.as_str() {
        "full" => true,
        "inherit" | "" => inherited_full(),
        _ => false,
    };
    let estimate = estimate_for(request, available);
    if !full || estimate.fits_budget_full {
        return Ok(());
    }
    let message = format!(
        "Full resolution at {} mm needs about {} MB, more than 90 % of the {} MB budget; use a pitch of {} mm or Optimized mode",
        request.pitch_mm,
        estimate.full_resolution_bytes / 1_000_000,
        available / 2 / 1_000_000,
        estimate.suggested_pitch_mm,
    );
    Err(ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, "validation_failed", message.clone()).with_details(
        json!({
            "violations": [{ "pointer": "/pitch_mm", "code": "RES_FULL_TOO_BIG", "message": message }],
            "suggested_pitch_mm": estimate.suggested_pitch_mm,
            "optimized_estimate_bytes": estimate.optimized_estimate_bytes,
            "suggestions": ["coarser_pitch", "switch_to_optimized"],
        }),
    ))
}

/// Free memory per `/proc/meminfo` (`MemAvailable`), bytes; 8 GiB when unknown.
pub(super) fn available_memory() -> u64 {
    std::fs::read_to_string("/proc/meminfo")
        .ok()
        .and_then(|text| {
            let line = text.lines().find(|l| l.starts_with("MemAvailable:"))?;
            line.split_whitespace().nth(1)?.parse::<u64>().ok().map(|kib| kib * 1024)
        })
        .unwrap_or(8 << 30)
}

/// The estimate for `request` against `available` bytes (half of it is the budget of one workpiece).
#[must_use]
// Ray and cell counts are small positive whole numbers of f64 origin (sizes are validated as positive).
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
pub fn estimate_for(request: &WorkpieceCreate, available: u64) -> WorkpieceEstimate {
    let size = request.size_mm();
    let rays = |pitch: f64| {
        let n = size.map(|s| (s / pitch).ceil() as u64 + 1);
        n[0] * n[1] + n[1] * n[2] + n[0] * n[2]
    };
    let cells = size.iter().map(|s| (s / (request.pitch_mm * 256.0)).ceil().max(1.0) as u64).product::<u64>();
    let rays_total = rays(request.pitch_mm);
    let full = rays_total * BYTES_PER_RAY;
    // Spec 12 section 12.6: Full mode must stay under 90 % of the budget (half the free memory).
    let limit = available / 2 / 10 * 9;
    let fits = full <= limit;
    let mut suggested = request.pitch_mm;
    while rays(suggested) * BYTES_PER_RAY > limit && suggested < 10.0 {
        suggested *= 2.0;
    }
    // Optimized: the stock at the default background level (every ray of a coarse cell is one of every 2^k
    // level-0 rays), plus the tool-tip neighbourhood at level 0 (a few cells while cutting), capped by Full.
    let background = f64::from(ResolutionPolicy::default().background_level).exp2();
    let tool_tip = 4 * 3 * 256 * 256 * BYTES_PER_RAY;
    let optimized = (rays(request.pitch_mm * background) * BYTES_PER_RAY + tool_tip).min(full);
    WorkpieceEstimate {
        cells,
        rays_total,
        full_resolution_bytes: full,
        optimized_estimate_bytes: optimized,
        fits_budget_full: fits,
        warnings: if fits { Vec::new() } else { vec!["RES_FULL_TOO_BIG".to_owned()] },
        suggested_pitch_mm: suggested,
    }
}
