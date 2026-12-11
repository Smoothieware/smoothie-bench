//! Guided machine evaluation and writes through the ordinary definition library.
pub mod saved_advice;

use super::{
    definition_writes, definitions::library_error, design_catalogue::catalogue, error::ApiError, Shared,
};
use crate::definition_library::{id_from_name, is_valid_id, LibraryError};
use axum::extract::{Path, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::Response;
use axum::Json;
use bench_design::{
    evaluate_design, preview_expert_edits, review_expert_edits, DesignAxisProposal, DesignAxisRequest,
    DesignEvaluation, DesignHeightProposal, DesignHeightRequest, DesignLayoutProposal, DesignMergeField,
    DesignPreset, DesignRequest, DesignWiring,
};
use bench_types::api::ListPage;
use bench_types::MachineId;
use serde::Deserialize;
use serde_json::json;

pub async fn starter(State(state): State<Shared>) -> Result<Json<DesignRequest>, ApiError> {
    Ok(Json(bench_design::router_preset(catalogue(&state.design_catalogue)?)))
}

pub async fn examples(State(state): State<Shared>) -> Result<Json<ListPage<DesignPreset>>, ApiError> {
    let items = bench_design::golden_designs(catalogue(&state.design_catalogue)?);
    Ok(Json(ListPage { items, next_cursor: None }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InferenceRequest {
    pub machine_id: String,
}

pub async fn infer(
    State(state): State<Shared>,
    Json(body): Json<InferenceRequest>,
) -> Result<Json<bench_design::DesignInference>, ApiError> {
    if !is_valid_id(&body.machine_id) {
        return Err(ApiError::invalid_id(&body.machine_id));
    }
    let source = state.library.read(&body.machine_id).map_err(library_error)?;
    Ok(Json(bench_design::infer_design(&source.definition, catalogue(&state.design_catalogue)?)))
}

pub async fn evaluate(
    State(state): State<Shared>,
    Json(request): Json<DesignRequest>,
) -> Result<Json<DesignEvaluation>, ApiError> {
    Ok(Json(evaluate_design(
        &request,
        MachineId::new(id_from_name(&request.name)),
        catalogue(&state.design_catalogue)?,
    )))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LayoutRequest {
    pub request: DesignRequest,
    pub head_id: String,
}

pub async fn solve_layout(
    State(state): State<Shared>,
    Json(body): Json<LayoutRequest>,
) -> Result<Json<DesignLayoutProposal>, ApiError> {
    let catalogue = catalogue(&state.design_catalogue)?;
    require_current_answers(&body.request, catalogue)?;
    bench_design::propose_layout(&body.request, &body.head_id, catalogue).map(Json).ok_or_else(|| {
        ApiError::validation(
            "/head_id",
            "WIZ_LAYOUT_UNAVAILABLE",
            "The layout solver requires a named rectangular head plate.",
        )
    })
}

pub async fn solve_heights(
    State(state): State<Shared>,
    Json(body): Json<DesignHeightRequest>,
) -> Result<Json<DesignHeightProposal>, ApiError> {
    let catalogue = catalogue(&state.design_catalogue)?;
    require_current_answers(&body.request, catalogue)?;
    bench_design::propose_heights(&body, catalogue).map(Json).ok_or_else(|| {
        ApiError::validation(
            "/head_id",
            "WIZ_HEIGHT_UNAVAILABLE",
            "Select an existing head for height adjustment.",
        )
    })
}

pub async fn solve_axis(
    State(state): State<Shared>,
    Json(body): Json<DesignAxisRequest>,
) -> Result<Json<DesignAxisProposal>, ApiError> {
    let catalogue = catalogue(&state.design_catalogue)?;
    require_current_answers(&body.request, catalogue)?;
    bench_design::propose_axis(&body, catalogue).map(Json).ok_or_else(|| {
        ApiError::validation(
            "/axis_group",
            "WIZ_AXIS_SOLVER_UNAVAILABLE",
            "Choose X, Y or Z in a supported router design.",
        )
    })
}

pub async fn solve_pins(
    State(state): State<Shared>,
    Json(request): Json<DesignRequest>,
) -> Result<Json<DesignWiring>, ApiError> {
    let result = evaluate_design(
        &request,
        MachineId::new(id_from_name(&request.name)),
        catalogue(&state.design_catalogue)?,
    );
    let Some(wiring) = result.wiring else {
        return Err(incomplete(&result));
    };
    if result.findings.iter().any(|finding| finding.step == "electronics" && finding.blocks_write()) {
        return Err(ApiError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation_failed",
            "The wizard could not assign pins.",
        )
        .with_details(json!({"findings": result.findings, "wiring": wiring})));
    }
    Ok(Json(wiring))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DesignWriteRequest {
    name: String,
    design: bench_config::definition::design::MachineDesign,
    #[serde(default)]
    use_generated_fields: Vec<String>,
}

pub async fn merge_preview(
    State(state): State<Shared>,
    Path(id): Path<String>,
    headers: HeaderMap,
    Json(request): Json<DesignRequest>,
) -> Result<Json<Vec<DesignMergeField>>, ApiError> {
    if !is_valid_id(&id) {
        return Err(ApiError::invalid_id(&id));
    }
    let saved = state.library.read(&id).map_err(library_error)?;
    let revision = definition_writes::if_match(&headers)?;
    if saved.revision != revision {
        return Err(library_error(LibraryError::Stale { current: saved.revision }));
    }
    if saved.definition.design.is_none() {
        return Err(wizard_origin_required());
    }
    let result = evaluate_design(&request, MachineId::new(id), catalogue(&state.design_catalogue)?);
    if !result.ready {
        return Err(incomplete(&result));
    }
    let generated = result
        .definition_preview
        .ok_or_else(|| ApiError::internal("A complete wizard design has no definition."))?;
    preview_expert_edits(&saved.definition, generated)
        .map(Json)
        .map_err(|error| ApiError::internal(error.to_string()))
}

pub async fn write(
    State(state): State<Shared>,
    Path(id): Path<String>,
    headers: HeaderMap,
    Json(body): Json<DesignWriteRequest>,
) -> Result<Response, ApiError> {
    if !is_valid_id(&id) {
        return Err(ApiError::invalid_id(&id));
    }
    let create = headers.get(header::IF_NONE_MATCH).is_some_and(|tag| tag == "*");
    let (previous, revision) = if create && !headers.contains_key(header::IF_MATCH) {
        (None, None)
    } else {
        let current = state.library.read(&id).map_err(library_error)?;
        let revision = definition_writes::if_match(&headers)?;
        if revision != current.revision {
            return Err(library_error(LibraryError::Stale { current: current.revision }));
        }
        if current.definition.design.is_none() {
            return Err(wizard_origin_required());
        }
        (Some(current), Some(revision))
    };
    if previous.is_none() && !body.use_generated_fields.is_empty() {
        return Err(ApiError::validation(
            "/use_generated_fields",
            "wizard_merge_choice",
            "Field choices require a previously saved guided machine.",
        ));
    }
    let request = DesignRequest { name: body.name, design: body.design };
    let catalogue = catalogue(&state.design_catalogue)?;
    let result = evaluate_design(&request, MachineId::new(&id), catalogue);
    if !result.ready {
        return Err(incomplete(&result));
    }
    let Some(mut definition) = result.definition_preview else {
        return Err(ApiError::internal("A complete wizard design has no definition."));
    };
    if let (Some(previous), Some(revision)) = (previous, revision) {
        let (merged, review) =
            review_expert_edits(&previous.definition, definition, &body.use_generated_fields).map_err(
                |error| {
                    ApiError::validation("/use_generated_fields", "wizard_merge_invalid", error.to_string())
                },
            )?;
        if body
            .use_generated_fields
            .iter()
            .any(|choice| !review.iter().any(|row| row.can_use_wizard && row.path == *choice))
        {
            return Err(ApiError::validation(
                "/use_generated_fields",
                "wizard_merge_choice",
                "Only current generator-owned choices from the review can be restored.",
            ));
        }
        definition = merged;
        return definition_writes::store_replacement(&state, &id, &definition, revision);
    }
    definition_writes::require_valid(&state, &definition)?;
    let stored = state.library.create(&definition, None).map_err(|error| match error {
        LibraryError::IdTaken(_) => ApiError::new(
            StatusCode::PRECONDITION_FAILED,
            "stale_revision",
            "This machine id already exists.",
        ),
        other => library_error(other),
    })?;
    definition_writes::created(&stored)
}

fn wizard_origin_required() -> ApiError {
    ApiError::validation(
        "/design",
        "wizard_origin_required",
        "Create a separate guided machine to preserve this expert definition.",
    )
}

fn incomplete(result: &DesignEvaluation) -> ApiError {
    ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, "validation_failed", "The wizard design is incomplete.")
        .with_details(json!({"findings": result.findings, "definition_findings": result.definition_findings}))
}

fn require_current_answers(
    request: &DesignRequest,
    catalogue: &bench_design::Catalogue,
) -> Result<(), ApiError> {
    let findings = bench_config::validate::check_design_answers(&request.design);
    if !findings.is_empty() {
        return Err(ApiError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation_failed",
            "The wizard answers are invalid.",
        )
        .with_details(json!({"definition_findings": findings})));
    }
    if request.design.catalogue_version != catalogue.view().version {
        return Err(ApiError::validation(
            "/design/catalogue_version",
            "WIZ_CATALOGUE_VERSION",
            "The wizard must use the active catalogue version.",
        ));
    }
    Ok(())
}
