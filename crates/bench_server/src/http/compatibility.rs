//! The compatibility routes (spec 06 section 6.6.6): check, preview a suggested fix and apply it. Restarting the
//! board is never part of a fix.
use super::board_access::BoardAccess;
use super::board_files::generated_text;
use super::definition_writes::{from_value, merge, require_valid};
use super::definitions::library_error;
use super::error::ApiError;
use super::session::{session, SessionHandle};
use super::Shared;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use bench_config::check::api::{
    AcknowledgeRequest, CheckRequest, ConfigComparison, ConfigProposal, DiffRequest, FixApplied, FixPreview,
    FixRequest, SessionBoardCompatibility, SessionCompatibility,
};
use bench_config::check::proposal::compare;
use bench_config::check::{CompatibilityReport, Suggestion};
use bench_config::diff::unified_diff;
use bench_config::smoothie::{apply_edits, BoardFile, ConfigDocument, ConfigEdit, WriteReason};
use bench_config::MachineDefinition;
use std::collections::BTreeMap;

/// `GET /boards/{id}/compatibility`.
pub async fn report(
    State(state): State<Shared>,
    Path(id): Path<String>,
) -> Result<Json<CompatibilityReport>, ApiError> {
    BoardAccess::open(&state, &id)?.report(None, None).map(Json)
}

/// `POST /boards/{id}/compatibility/check`.
pub async fn check(
    State(state): State<Shared>,
    Path(id): Path<String>,
    Json(body): Json<CheckRequest>,
) -> Result<Json<CompatibilityReport>, ApiError> {
    let definition = body.definition.map(from_value).transpose()?;
    BoardAccess::open(&state, &id)?.report(definition.as_ref(), body.config_text.as_deref()).map(Json)
}

/// `POST /boards/{id}/config/diff`.
pub async fn diff(
    State(state): State<Shared>,
    Path(id): Path<String>,
    Json(body): Json<DiffRequest>,
) -> Result<Json<ConfigComparison>, ApiError> {
    let access = BoardAccess::open(&state, &id)?;
    let definition = body.definition.map(from_value).transpose()?;
    let report = access.report(definition.as_ref(), None)?;
    let current = access.bytes(BoardFile::ConfigIni)?;
    let generated = if current.is_some() {
        None
    } else {
        let definition = match definition {
            Some(definition) => definition,
            None => access.definition()?.definition,
        };
        Some(generated_text(&access, BoardFile::ConfigIni, &definition)?)
    };
    compare(current.as_deref(), generated.as_deref(), &report)
        .map(Json)
        .map_err(|e| not_applicable(&e.to_string()))
}

/// `POST /boards/{id}/compatibility/acknowledge`: warnings only; answers with the updated report.
pub async fn acknowledge(
    State(state): State<Shared>,
    Path(id): Path<String>,
    Json(body): Json<AcknowledgeRequest>,
) -> Result<Json<CompatibilityReport>, ApiError> {
    let _lock = state.boards.lock();
    let access = BoardAccess::open(&state, &id)?;
    let report = access.report(None, None)?;
    validate_acknowledgements(std::slice::from_ref(&report), &body.codes)?;
    store_acknowledgements(&access, &report, &body.codes)?;
    access.report(None, None).map(Json)
}

fn validate_acknowledgements(reports: &[CompatibilityReport], codes: &[String]) -> Result<(), ApiError> {
    for code in codes {
        let mut found =
            reports.iter().flat_map(|report| &report.findings).filter(|f| f.code == code.as_str()).peekable();
        if found.peek().is_none() {
            return Err(ApiError::not_found("finding_not_found", format!("no finding {code:?}")));
        }
        if found.any(|f| !f.acknowledgeable) {
            return Err(ApiError::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                "not_acknowledgeable",
                format!("{code} is not a warning"),
            ));
        }
    }
    Ok(())
}

fn store_acknowledgements(
    access: &BoardAccess<'_>,
    report: &CompatibilityReport,
    codes: &[String],
) -> Result<(), ApiError> {
    if codes.is_empty() {
        return Ok(());
    }
    crate::acknowledgements::store(&access.dir(), report, codes)
        .map_err(|e| ApiError::internal(format!("acknowledgements: {e}")))
}

fn session_boards<'a>(state: &'a Shared, handle: &SessionHandle) -> Result<Vec<BoardAccess<'a>>, ApiError> {
    if handle.is_replay {
        return Ok(Vec::new());
    }
    handle.board_ids.iter().map(|board| BoardAccess::open(state, board)).collect()
}

fn session_reports(boards: &[BoardAccess<'_>]) -> Result<Json<SessionCompatibility>, ApiError> {
    let items = boards
        .iter()
        .map(|board| {
            Ok(SessionBoardCompatibility {
                board_id: board.board.as_str().to_owned(),
                report: board.report(None, None)?,
            })
        })
        .collect::<Result<_, ApiError>>()?;
    Ok(Json(SessionCompatibility { items }))
}

/// `GET /sessions/{id}/compatibility`.
pub async fn session_report(
    State(state): State<Shared>,
    Path(id): Path<String>,
) -> Result<Json<SessionCompatibility>, ApiError> {
    let handle = session(&state, &id)?;
    session_reports(&session_boards(&state, &handle)?)
}

/// `POST /sessions/{id}/compatibility/acknowledge`.
pub async fn session_acknowledge(
    State(state): State<Shared>,
    Path(id): Path<String>,
    Json(body): Json<AcknowledgeRequest>,
) -> Result<Json<SessionCompatibility>, ApiError> {
    let _lock = state.boards.lock();
    let handle = session(&state, &id)?;
    if handle.is_replay {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "not_live",
            "only a live session has boards to acknowledge",
        ));
    }
    let boards = session_boards(&state, &handle)?;
    let reports = boards.iter().map(|board| board.report(None, None)).collect::<Result<Vec<_>, _>>()?;
    validate_acknowledgements(&reports, &body.codes)?;
    for (board, report) in boards.iter().zip(&reports) {
        let codes: Vec<_> = body
            .codes
            .iter()
            .filter(|code| report.findings.iter().any(|f| f.code == code.as_str()))
            .cloned()
            .collect();
        store_acknowledgements(board, report, &codes)?;
    }
    session_reports(&boards)
}

/// What one suggestion changes.
struct Fix {
    file: Option<(BoardFile, Vec<ConfigEdit>, String, WriteReason)>,
    definition: Option<(serde_json::Value, MachineDefinition, u64)>,
}

fn not_applicable(message: &str) -> ApiError {
    ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, "not_applicable", message)
}

fn plan(access: &BoardAccess<'_>, request: &FixRequest) -> Result<Fix, ApiError> {
    let report = access.report(None, None)?;
    let finding =
        report.findings.into_iter().find(|f| f.finding_id == request.finding_id).ok_or_else(|| {
            ApiError::not_found("finding_not_found", format!("no finding {:?}", request.finding_id))
        })?;
    let suggestion =
        finding.suggestions.into_iter().nth(request.suggestion_index).ok_or_else(|| {
            ApiError::not_found("suggestion_not_found", "the finding has no such suggestion")
        })?;
    let stored = access.definition()?;
    let none = Fix { file: None, definition: None };
    let changed = |patch: serde_json::Value, value: serde_json::Value| -> Result<Fix, ApiError> {
        let definition = from_value(value)?;
        Ok(Fix { file: None, definition: Some((patch, definition, stored.revision)) })
    };
    let to_value = || serde_json::to_value(&stored.definition).map_err(|e| ApiError::internal(e.to_string()));
    let generated = |file: BoardFile| -> Result<Fix, ApiError> {
        let text = generated_text(access, file, &stored.definition)?;
        Ok(Fix { file: Some((file, Vec::new(), text, WriteReason::Generate)), definition: None })
    };
    match suggestion {
        Suggestion::EditDefinition { patch, .. } | Suggestion::AddPeripheral { patch, .. } => {
            let mut value = to_value()?;
            merge(&mut value, patch.clone());
            changed(patch, value)
        }
        Suggestion::RemovePeripheral { id } => {
            let mut value = to_value()?;
            let list = value["peripherals"]
                .as_array_mut()
                .ok_or_else(|| not_applicable("the machine has no peripherals"))?;
            list.retain(|p| p["peripheral_id"] != id.as_str());
            let patch = serde_json::json!({ "peripherals": list });
            changed(patch, value)
        }
        Suggestion::EditConfig { mut edits, .. } => {
            choose_pins(&mut edits, request.choices.as_ref())?;
            let bytes = access
                .bytes(BoardFile::ConfigIni)?
                .ok_or_else(|| not_applicable("config.ini does not exist"))?;
            let text = apply_edits(&ConfigDocument::parse(&bytes), &edits)
                .map_err(|e| not_applicable(&e.to_string()))?;
            let text = String::from_utf8_lossy(&text).into_owned();
            Ok(Fix { file: Some((BoardFile::ConfigIni, edits, text, WriteReason::ApplyFix)), ..none })
        }
        Suggestion::GenerateConfig { .. } => generated(BoardFile::ConfigIni),
        Suggestion::RegenerateSimulationIni { .. } => generated(BoardFile::SimulationIni),
        Suggestion::RestartBoard { .. } => Err(not_applicable("restart the board to apply this")),
    }
}

/// Puts the chosen pins into the proposed lines; only pin keys of the proposal can be chosen.
fn choose_pins(edits: &mut [ConfigEdit], choices: Option<&BTreeMap<String, String>>) -> Result<(), ApiError> {
    for (name, pin) in choices.into_iter().flatten() {
        let value = edits.iter_mut().find_map(|edit| match edit {
            ConfigEdit::SetKey { section, key, value } if format!("{section}.{key}") == *name => {
                key.ends_with("pin").then_some(value)
            }
            _ => None,
        });
        let value = value.ok_or_else(|| not_applicable(&format!("the proposal has no pin line {name}")))?;
        if pin.is_empty()
            || pin.chars().any(|c| c.is_whitespace() || matches!(c, '[' | ']' | '#' | ';' | '='))
        {
            return Err(not_applicable(&format!("{pin:?} is not a pin name")));
        }
        value.clone_from(pin);
    }
    Ok(())
}

/// `POST /boards/{id}/compatibility/preview_fix`.
pub async fn preview_fix(
    State(state): State<Shared>,
    Path(id): Path<String>,
    Json(request): Json<FixRequest>,
) -> Result<Json<FixPreview>, ApiError> {
    let access = BoardAccess::open(&state, &id)?;
    let fix = plan(&access, &request)?;
    let config_proposal = match fix.file {
        Some((file, edits, text, _)) => {
            let current = access.bytes(file)?.unwrap_or_default();
            Some(ConfigProposal {
                file: file.file_name().to_owned(),
                unified_diff: unified_diff(file.file_name(), &String::from_utf8_lossy(&current), &text),
                base_etag: access.etag(file)?,
                edits,
                text,
            })
        }
        None => None,
    };
    let (definition_patch, definition) = match fix.definition {
        Some((patch, definition, _)) => (Some(patch), Some(definition)),
        None => (None, None),
    };
    Ok(Json(FixPreview { config_proposal, definition_patch, definition }))
}

/// `POST /boards/{id}/compatibility/apply_fix`.
pub async fn apply_fix(
    State(state): State<Shared>,
    Path(id): Path<String>,
    Json(request): Json<FixRequest>,
) -> Result<Json<FixApplied>, ApiError> {
    let access = BoardAccess::open(&state, &id)?;
    let fix = plan(&access, &request)?;
    let mut written = Vec::new();
    let mut is_restart_required = false;
    let mut definition_revision = None;
    if let Some((file, edits, text, reason)) = fix.file {
        access.write(file, request.base_config_etag.as_deref(), text.as_bytes(), reason, &edits)?;
        written.push(file.file_name().to_owned());
        is_restart_required = !access.is_loaded(file)?;
    }
    if let Some((_, definition, current)) = fix.definition {
        require_valid(&state, &definition)?;
        let base = request.base_definition_revision.unwrap_or_default();
        if base != current {
            return Err(ApiError::new(
                StatusCode::PRECONDITION_FAILED,
                "stale_revision",
                "the machine definition changed",
            )
            .with_details(serde_json::json!({ "current_revision": current })));
        }
        definition_revision = Some(state.library.replace(&definition, base).map_err(library_error)?.revision);
    }
    Ok(Json(FixApplied {
        is_restart_required,
        written,
        definition_revision,
        report: access.report(None, None)?,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chosen_pin_replaces_only_a_pin_line_of_the_proposal() {
        let line = |key: &str, value: &str| ConfigEdit::SetKey {
            section: "laser".into(),
            key: key.into(),
            value: value.into(),
        };
        let mut edits = vec![line("enable", "true"), line("pwm_pin", "PWM1_1")];
        let chosen = |name: &str, pin: &str| BTreeMap::from([(name.to_owned(), pin.to_owned())]);
        choose_pins(&mut edits, Some(&chosen("laser.pwm_pin", "PWM2_1"))).unwrap();
        assert_eq!(edits[1], line("pwm_pin", "PWM2_1"));
        for (name, pin) in [("laser.enable", "PA1"), ("laser.other_pin", "PA1"), ("laser.pwm_pin", "a\n[x]")]
        {
            assert!(choose_pins(&mut edits, Some(&chosen(name, pin))).is_err(), "{name} {pin}");
        }
        assert_eq!(edits, vec![line("enable", "true"), line("pwm_pin", "PWM2_1")]);
    }
}
