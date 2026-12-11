//! Read-only helpers of the machine builder (spec 06 section 6.12): the preview tree and the pin catalogue.
use super::board_access::BoardAccess;
use super::definition_writes::from_value;
use super::definitions::{library_error, word};
use super::error::ApiError;
use super::Shared;
use crate::definition_library::{id_from_name, is_valid_id};
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::Json;
use bench_config::check::api::FromConfigRequest;
use bench_config::config_import::import_config;
use bench_config::smoothie::{pin_uses, prime_catalogue, BoardFile, ConfigDocument};
use bench_config::{KinematicTreeDefinition, MachineDefinition};
use bench_types::api::{PinCatalog, PinCatalogEntry, PinUseView};
use bench_types::BoardId;
use serde::Deserialize;
use serde_json::Value;

/// `POST /machines/preview/kinematic_tree`: the tree of an unsaved definition.
pub async fn preview_tree(Json(body): Json<Value>) -> Result<Json<KinematicTreeDefinition>, ApiError> {
    Ok(Json(from_value(body)?.tree))
}

/// `GET /machines/{id}/kinematic_tree`.
pub async fn stored_tree(
    State(state): State<Shared>,
    Path(id): Path<String>,
) -> Result<Json<KinematicTreeDefinition>, ApiError> {
    if !is_valid_id(&id) {
        return Err(ApiError::invalid_id(&id));
    }
    Ok(Json(state.library.read(&id).map_err(library_error)?.definition.tree))
}

/// Query of the pin catalogue.
#[derive(Debug, Deserialize)]
pub struct CatalogQuery {
    board_id: Option<String>,
}

fn board_config(state: &Shared, board_id: &str) -> Result<ConfigDocument, ApiError> {
    let board = BoardId::parse(board_id).ok_or_else(|| ApiError::invalid_id(board_id))?;
    let base = state.config.data_dir.join("fleet").join(board.as_str());
    if !base.is_dir() {
        return Err(ApiError::not_found("board_not_found", format!("no board {board_id:?}")));
    }
    match std::fs::read(base.join("sd/config.ini")) {
        Ok(bytes) => Ok(ConfigDocument::parse(&bytes)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Err(ApiError::new(
            axum::http::StatusCode::CONFLICT,
            "config_missing",
            format!("{board_id} has no config.ini"),
        )),
        Err(e) => Err(ApiError::internal(format!("{board_id}/config.ini: {e}"))),
    }
}

/// `GET /machines/pin_catalog`: the Prime board pins and, with `board_id`, what its `config.ini` uses each for
/// (a PWM or ADC channel is also used through its GPIO).
pub async fn pin_catalog(
    State(state): State<Shared>,
    Query(query): Query<CatalogQuery>,
) -> Result<Json<PinCatalog>, ApiError> {
    let uses = match &query.board_id {
        Some(id) => pin_uses(&board_config(&state, id)?),
        None => Vec::new(),
    };
    let catalogue = prime_catalogue();
    let pins = catalogue
        .iter()
        .map(|pin| {
            // Everything electrically behind this entry: its own name, its GPIO, and channels on that GPIO.
            let names: Vec<&str> = catalogue
                .iter()
                .filter(|other| other.gpio.as_deref() == Some(pin.name.as_str()))
                .map(|other| other.name.as_str())
                .chain([pin.name.as_str()])
                .chain(pin.gpio.as_deref())
                .collect();
            Ok(PinCatalogEntry {
                name: pin.name.clone(),
                gpio: pin.gpio.clone(),
                function: pin.function.clone(),
                capability: word(&pin.capability)
                    .ok_or_else(|| ApiError::internal("pin capability without a name"))?,
                uses: uses
                    .iter()
                    .filter(|u| names.contains(&u.pin.as_str()))
                    .map(|u| PinUseView { section: u.section.clone(), key: u.key.clone() })
                    .collect(),
            })
        })
        .collect::<Result<Vec<_>, ApiError>>()?;
    Ok(Json(PinCatalog { board_id: query.board_id, pins }))
}

/// `POST /machines/from_config`: a definition skeleton; nothing is stored.
pub async fn from_config(
    State(state): State<Shared>,
    Json(request): Json<FromConfigRequest>,
) -> Result<Json<MachineDefinition>, ApiError> {
    let text = match (request.board_id, request.config_text) {
        (Some(board_id), None) => {
            let access = BoardAccess::open(&state, &board_id)?;
            let bytes = access.bytes(BoardFile::ConfigIni)?.ok_or_else(|| {
                ApiError::new(StatusCode::CONFLICT, "config_missing", "the card has no config.ini")
            })?;
            String::from_utf8_lossy(&bytes).into_owned()
        }
        (None, Some(text)) => text,
        _ => return Err(ApiError::validation("/", "one_of", "give exactly one of board_id and config_text")),
    };
    let name = request.name.unwrap_or_else(|| "Imported machine".into());
    let id = id_from_name(&name);
    import_config(&text, &id, &name)
        .map(Json)
        .map_err(|e| ApiError::validation("/config_text", "import", e.to_string()))
}
