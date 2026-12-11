//! SD image routes and multipart uploads (spec 06 section 6.6.4).
use super::board_sd::card;
use super::boards::{is_active, parse, require_stopped, store_error};
use super::error::ApiError;
use super::Shared;
use crate::sd_card::CardError;
use axum::extract::{FromRequest, Multipart, Path, Query, Request, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use bench_boards::card_images::{self as sd_images, ImageError};
use bench_config::board_api::{
    SdEntry, SdImageAttachRequest, SdImageCreateRequest, SdImageExtractRequest, SdImageInfo,
};
use bench_config::smoothie::utc_fields;
use bench_config::{BoardDefinition, SdBacking};
use bench_types::api::ListPage;
use bench_types::resolution::{JobState, JobView};
use serde::Deserialize;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use tokio::io::AsyncWriteExt;

static NEXT_JOB: AtomicU64 = AtomicU64::new(1);

#[allow(clippy::needless_pass_by_value)] // Passed to `map_err`.
fn image_error(error: ImageError) -> ApiError {
    let message = error.to_string();
    match error {
        ImageError::Invalid(_) => ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, "image_invalid", message),
        ImageError::Size { .. } => ApiError::validation("/size_mib", "range", message),
        ImageError::Failed(_) => ApiError::internal(message),
    }
}

fn internal(error: impl std::fmt::Display) -> ApiError {
    ApiError::internal(error.to_string())
}

fn definition(state: &Shared, id: &str) -> Result<(BoardDefinition, PathBuf), ApiError> {
    let board = parse(id)?;
    let definition = state.boards.read(&board).map_err(|e| store_error(&e))?;
    let folder = state.boards.folder(&board);
    Ok((definition, folder))
}

fn image_size(definition: &BoardDefinition) -> Result<u32, ApiError> {
    match definition.sd {
        SdBacking::Image { size_mib } => Ok(size_mib),
        SdBacking::Folder => {
            Err(ApiError::new(StatusCode::CONFLICT, "not_image_backed", "the card is a folder"))
        }
    }
}

/// Runs `work` on a stopped board as a job of `kind`; on success the returned backing is stored.
fn job(
    state: &Shared,
    id: &str,
    kind: &str,
    work: impl FnOnce(&BoardDefinition, &std::path::Path) -> Result<SdBacking, ImageError> + Send + 'static,
) -> Result<Response, ApiError> {
    let (current, folder) = definition(state, id)?;
    require_stopped(state, &current.board_id)?;
    let mut view = JobView {
        job_id: format!("job_sd{}", NEXT_JOB.fetch_add(1, Ordering::Relaxed)),
        kind: kind.into(),
        session_id: String::new(),
        board_id: Some(current.board_id.as_str().into()),
        state: JobState::Running,
        progress: 0.0,
        message: String::new(),
    };
    state.jobs.put(view.clone());
    let (shared, started) = (Shared::clone(state), view.clone());
    tokio::task::spawn_blocking(move || {
        // Lifecycle actions take the same lock before reading the card.
        let _lock = shared.boards.lock();
        let done = if is_active(&shared, &current.board_id) {
            Err("the board was started meanwhile".to_owned())
        } else {
            work(&current, &folder).map_err(|e| e.to_string()).and_then(|sd| {
                let next = BoardDefinition { sd, ..current.clone() };
                shared.boards.write(&next).map_err(|e| e.to_string())
            })
        };
        view.state = if done.is_ok() { JobState::Done } else { JobState::Failed };
        view.progress = 1.0;
        view.message = done.err().unwrap_or_default();
        shared.jobs.put(view);
    });
    Ok((StatusCode::ACCEPTED, Json(started)).into_response())
}

/// `GET /boards/{id}/sd/image`.
pub async fn info(
    State(state): State<Shared>,
    Path(id): Path<String>,
) -> Result<Json<SdImageInfo>, ApiError> {
    let (definition, folder) = definition(&state, &id)?;
    let SdBacking::Image { size_mib } = definition.sd else {
        return Ok(Json(SdImageInfo {
            backing: definition.sd,
            last_writeback_at: None,
            is_recovery_pending: false,
            free_bytes_estimate: None,
        }));
    };
    let written = std::fs::metadata(sd_images::image_path(&folder)).and_then(|m| m.modified()).ok();
    let last_writeback_at = written.map(|at| {
        let (y, mo, d, h, mi, s) = utc_fields(at);
        format!("{y:04}-{mo:02}-{d:02}T{h:02}:{mi:02}:{s:02}Z")
    });
    let used = card(&state, &id)?.used_bytes().map_err(internal)?;
    Ok(Json(SdImageInfo {
        backing: definition.sd,
        last_writeback_at,
        is_recovery_pending: !is_active(&state, &parse(&id)?) && sd_images::is_open(&folder),
        free_bytes_estimate: Some((u64::from(size_mib) << 20).saturating_sub(used)),
    }))
}

/// `POST /boards/{id}/sd/image`.
pub async fn create(
    State(state): State<Shared>,
    Path(id): Path<String>,
    Json(request): Json<SdImageCreateRequest>,
) -> Result<Response, ApiError> {
    job(&state, &id, "sd_image_create", move |current, folder| {
        // An older image that is newer in the folder is written back before it is set aside.
        if matches!(current.sd, SdBacking::Image { .. }) {
            sd_images::write_back(folder)?;
        }
        sd_images::create(folder, request.size_mib)?;
        Ok(SdBacking::Image { size_mib: request.size_mib })
    })
}

/// `POST /boards/{id}/sd/image/extract`.
pub async fn extract(
    State(state): State<Shared>,
    Path(id): Path<String>,
    Json(request): Json<SdImageExtractRequest>,
) -> Result<Response, ApiError> {
    image_size(&definition(&state, &id)?.0)?;
    job(&state, &id, "sd_image_extract", move |current, folder| {
        sd_images::extract(folder, request.switch_to_folder)?;
        Ok(if request.switch_to_folder { SdBacking::Folder } else { current.sd })
    })
}

/// Streams one multipart field into a new file.
async fn save(
    mut field: axum::extract::multipart::Field<'_>,
    path: &std::path::Path,
    limit: u64,
) -> Result<(), ApiError> {
    let mut file =
        tokio::fs::OpenOptions::new().write(true).create_new(true).open(path).await.map_err(internal)?;
    let mut total = 0u64;
    while let Some(chunk) =
        field.chunk().await.map_err(|e| ApiError::validation("/", "multipart", e.to_string()))?
    {
        total += chunk.len() as u64;
        if total > limit {
            return Err(ApiError::new(
                StatusCode::PAYLOAD_TOO_LARGE,
                "payload_too_large",
                "the file is too large",
            ));
        }
        file.write_all(&chunk).await.map_err(internal)?;
    }
    file.sync_all().await.map_err(internal)
}

/// `POST /boards/{id}/sd/image/attach`: a multipart `.img` upload or `{ "data_path": ... }`.
pub async fn attach(
    State(state): State<Shared>,
    Path(id): Path<String>,
    request: Request,
) -> Result<Json<SdImageInfo>, ApiError> {
    let (current, folder) = definition(&state, &id)?;
    require_stopped(&state, &current.board_id)?;
    let staged = folder.join(format!("sd.upload-{}.img", NEXT_JOB.fetch_add(1, Ordering::Relaxed)));
    let is_multipart = request
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.starts_with("multipart/"));
    let received = if is_multipart {
        let mut form = Multipart::from_request(request, &state)
            .await
            .map_err(|e| ApiError::validation("/", "multipart", e.to_string()))?;
        match form.next_field().await.map_err(|e| ApiError::validation("/", "multipart", e.to_string()))? {
            Some(field) => save(field, &staged, sd_images::LARGEST_IMAGE_BYTES).await,
            None => Err(ApiError::validation("/", "multipart", "no file in the upload")),
        }
    } else {
        let Json(body) = Json::<SdImageAttachRequest>::from_request(request, &state)
            .await
            .map_err(|e| ApiError::validation("/data_path", "body", e.to_string()))?;
        copy_data_file(&state, &body.data_path, &staged)
    };
    let done = received.and_then(|()| {
        let _lock = state.boards.lock();
        require_stopped(&state, &current.board_id)?;
        let size_mib = sd_images::attach(&folder, &staged).map_err(image_error)?;
        let next = BoardDefinition { sd: SdBacking::Image { size_mib }, ..current.clone() };
        state.boards.write(&next).map_err(|e| store_error(&e))
    });
    // Gone after success (renamed); a refused upload is removed.
    let _ = std::fs::remove_file(&staged);
    done?;
    info(State(state), Path(id)).await
}

/// Copies `<data_dir>/<data_path>` (the original is kept) to `target`.
fn copy_data_file(state: &Shared, data_path: &str, target: &std::path::Path) -> Result<(), ApiError> {
    let invalid = |message: &str| ApiError::validation("/data_path", "path", message.to_owned());
    let root = state.config.data_dir.canonicalize().map_err(internal)?;
    let source = root.join(data_path).canonicalize().map_err(|_| invalid("no such file"))?;
    if !source.starts_with(&root) || !source.is_file() {
        return Err(invalid("not a file under the data directory"));
    }
    std::fs::copy(source, target).map(|_| ()).map_err(internal)
}

/// `GET /boards/{id}/sd/image/download`.
pub async fn download(State(state): State<Shared>, Path(id): Path<String>) -> Result<Response, ApiError> {
    let (current, folder) = definition(&state, &id)?;
    image_size(&current)?;
    if !is_active(&state, &current.board_id) {
        let _lock = state.boards.lock();
        sd_images::write_back(&folder).map_err(image_error)?;
    }
    let file = tokio::fs::File::open(sd_images::image_path(&folder)).await.map_err(internal)?;
    let meta = file.metadata().await.map_err(internal)?;
    let (y, mo, d, h, mi, s) = utc_fields(meta.modified().map_err(internal)?);
    let at =
        HeaderValue::from_str(&format!("{y:04}-{mo:02}-{d:02}T{h:02}:{mi:02}:{s:02}Z")).map_err(internal)?;
    let headers = [
        (header::CONTENT_TYPE, HeaderValue::from_static("application/octet-stream")),
        (header::CONTENT_LENGTH, HeaderValue::from(meta.len())),
        (header::HeaderName::from_static("x-writeback-at"), at),
    ];
    let body = axum::body::Body::from_stream(tokio_util::io::ReaderStream::new(file));
    let mut response = (headers, body).into_response();
    response.extensions_mut().insert(super::compression::UnencodedDownload);
    Ok(response)
}

/// Query of an upload.
#[derive(Debug, Deserialize)]
pub struct UploadQuery {
    /// Target folder (default: the root).
    #[serde(default)]
    dir: String,
    /// Replace existing files.
    #[serde(default)]
    overwrite: bool,
}

/// `POST /boards/{id}/sd/upload`: one or more files.
pub async fn upload(
    State(state): State<Shared>,
    Path(id): Path<String>,
    Query(query): Query<UploadQuery>,
    mut form: Multipart,
) -> Result<(StatusCode, Json<ListPage<SdEntry>>), ApiError> {
    let card = card(&state, &id)?;
    let bad =
        |e: axum::extract::multipart::MultipartError| ApiError::validation("/", "multipart", e.to_string());
    let mut written = Vec::new();
    while let Some(field) = form.next_field().await.map_err(bad)? {
        let Some(name) = field.file_name().map(str::to_owned) else { continue };
        if name.contains('/') {
            return Err(super::board_sd::card_error(CardError::PathInvalid(name)));
        }
        let path = if query.dir.is_empty() { name } else { format!("{}/{name}", query.dir) };
        let bytes = field.bytes().await.map_err(bad)?;
        let _lock = state.boards.lock();
        match card.read(&path) {
            Err(CardError::NotFound(_)) => {}
            Ok(_) if query.overwrite => {}
            Ok(_) => {
                return Err(ApiError::new(StatusCode::CONFLICT, "file_exists", format!("{path:?} exists")))
            }
            Err(e) => return Err(super::board_sd::card_error(e)),
        }
        card.write(&path, &bytes).map_err(super::board_sd::card_error)?;
        super::board_sd::changed(&state, &id)?;
        let entry = card.entry(&path).map_err(super::board_sd::card_error)?;
        written.push(super::board_sd::entry(entry));
    }
    if written.is_empty() {
        return Err(ApiError::validation("/", "multipart", "no file in the upload"));
    }
    Ok((StatusCode::CREATED, Json(ListPage { items: written, next_cursor: None })))
}
