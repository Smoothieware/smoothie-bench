//! Revision-checked acknowledgement writes for the expert builder.
use super::{
    catalogue, definition_writes, is_valid_id, library_error, wizard_origin_required, ApiError, LibraryError,
    Shared,
};
use crate::definition_library::Stored;
use crate::http::definitions::{definition_response, revision_response};
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::response::Response;
use axum::Json;
use bench_config::smoothie::utc_fields;
use bench_design::{
    change_design_acknowledgement, saved_design_advice, AcknowledgementError, DesignAcknowledgementChange,
    SavedDesignAdvice,
};
use std::time::SystemTime;

fn stored(state: &Shared, id: &str) -> Result<Stored, ApiError> {
    if !is_valid_id(id) {
        return Err(ApiError::invalid_id(id));
    }
    state.library.read(id).map_err(library_error)
}

fn review(state: &Shared, stored: &Stored) -> Result<SavedDesignAdvice, ApiError> {
    saved_design_advice(&stored.definition, catalogue(&state.design_catalogue)?)
        .ok_or_else(wizard_origin_required)
}

pub async fn get(State(state): State<Shared>, Path(id): Path<String>) -> Result<Response, ApiError> {
    let current = stored(&state, &id)?;
    revision_response(review(&state, &current)?, current.revision)
}

pub async fn update(
    State(state): State<Shared>,
    Path(id): Path<String>,
    headers: HeaderMap,
    Json(change): Json<DesignAcknowledgementChange>,
) -> Result<Response, ApiError> {
    let mut current = stored(&state, &id)?;
    let revision = definition_writes::if_match(&headers)?;
    if current.revision != revision {
        return Err(library_error(LibraryError::Stale { current: current.revision }));
    }
    let advice = review(&state, &current)?;
    let design = current.definition.design.as_mut().ok_or_else(wizard_origin_required)?;
    let (year, month, day, hour, minute, second) = utc_fields(SystemTime::now());
    let forced_at = format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z");
    let changed =
        change_design_acknowledgement(design, &advice, change, forced_at).map_err(|error| match error {
            AcknowledgementError::Unavailable => ApiError::validation(
                "/finding_id",
                "WIZ_NOT_FORCEABLE",
                "Choose a current wizard finding that can be forced.",
            ),
            AcknowledgementError::InputsChanged => ApiError::validation(
                "/subject_hash",
                "WIZ_ACKNOWLEDGEMENT_EXPIRED",
                "The finding's inputs changed. Review the current advice.",
            ),
        })?;
    if changed {
        definition_writes::store_replacement(&state, &id, &current.definition, revision)
    } else {
        definition_response(&current)
    }
}
