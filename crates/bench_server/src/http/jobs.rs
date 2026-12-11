//! Jobs (spec 06 6.16) and the view-hint sequence filter (plan 12 AR-18): `GET /jobs`, `GET /jobs/{id}`,
//! `DELETE /jobs/{id}`; hints with a `seq` not above the last one seen for the same client are dropped.
use super::error::ApiError;
use super::Shared;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::Json;
use bench_types::api::ListPage;
use bench_types::resolution::{JobState, JobView};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::sync::Mutex;

/// Most jobs remembered (the oldest finished ones are forgotten first).
const MAX_JOBS: usize = 256;

/// Jobs by id.
#[derive(Debug, Default)]
pub struct JobRegistry {
    jobs: Mutex<BTreeMap<String, JobView>>,
}

impl JobRegistry {
    /// Inserts or replaces a job.
    pub fn put(&self, job: JobView) {
        let Ok(mut jobs) = self.jobs.lock() else { return };
        jobs.insert(job.job_id.clone(), job);
        while jobs.len() > MAX_JOBS {
            let oldest = jobs.iter().find(|(_, j)| j.state != JobState::Running).map(|(k, _)| k.clone());
            match oldest {
                Some(key) => {
                    jobs.remove(&key);
                }
                None => break,
            }
        }
    }

    /// One job.
    #[must_use]
    pub fn get(&self, id: &str) -> Option<JobView> {
        self.jobs.lock().ok()?.get(id).cloned()
    }

    /// The jobs `query` selects; an empty query selects every job.
    #[must_use]
    pub fn list(&self, query: &JobsQuery) -> Vec<JobView> {
        let wanted = |j: &&JobView| {
            query.session_id.as_ref().is_none_or(|s| &j.session_id == s)
                && query.board_id.as_ref().is_none_or(|b| j.board_id.as_ref() == Some(b))
                && query.kind.as_ref().is_none_or(|k| &j.kind == k)
                && query.state.is_none_or(|s| j.state == s)
        };
        self.jobs.lock().map_or_else(|_| Vec::new(), |jobs| jobs.values().filter(wanted).cloned().collect())
    }

    /// Marks a running job cancelled; whether it was running.
    pub fn cancel(&self, id: &str) -> Option<bool> {
        let mut jobs = self.jobs.lock().ok()?;
        let job = jobs.get_mut(id)?;
        let running = job.state == JobState::Running;
        if running {
            job.state = JobState::Cancelled;
        }
        Some(running)
    }
}

/// Last `seq` per session and client.
#[derive(Debug, Default)]
pub struct ViewHintSeq {
    last: Mutex<BTreeMap<(String, String), u64>>,
}

impl ViewHintSeq {
    /// Whether a hint with `seq` is newer than the last one of `client_id` in `session_id` (and records it).
    pub fn accept(&self, session_id: &str, client_id: &str, seq: u64) -> bool {
        let Ok(mut last) = self.last.lock() else { return true };
        let key = (session_id.to_owned(), client_id.to_owned());
        match last.get(&key) {
            Some(previous) if *previous >= seq => false,
            _ => {
                last.insert(key, seq);
                true
            }
        }
    }
}

/// Query of `GET /jobs`.
#[derive(Debug, Default, Deserialize)]
pub struct JobsQuery {
    /// Only this session's jobs.
    #[serde(default)]
    pub session_id: Option<String>,
    /// Only this board's jobs.
    #[serde(default)]
    pub board_id: Option<String>,
    /// Only jobs of this kind.
    #[serde(default)]
    pub kind: Option<String>,
    /// Only jobs in this state.
    #[serde(default)]
    pub state: Option<JobState>,
}

/// `GET /jobs`.
pub async fn list(State(state): State<Shared>, Query(query): Query<JobsQuery>) -> Json<ListPage<JobView>> {
    Json(ListPage { items: state.jobs.list(&query), next_cursor: None })
}

/// `GET /jobs/{job_id}`.
pub async fn get(State(state): State<Shared>, Path(id): Path<String>) -> Result<Json<JobView>, ApiError> {
    state
        .jobs
        .get(&id)
        .map(Json)
        .ok_or_else(|| ApiError::not_found("job_not_found", format!("no job {id:?}")))
}

/// `DELETE /jobs/{job_id}`: 204 when cancelled, 409 when it already finished.
pub async fn cancel(State(state): State<Shared>, Path(id): Path<String>) -> Result<StatusCode, ApiError> {
    match state.jobs.cancel(&id) {
        Some(true) => Ok(StatusCode::NO_CONTENT),
        Some(false) => {
            Err(ApiError::new(StatusCode::CONFLICT, "job_finished", format!("job {id:?} already finished")))
        }
        None => Err(ApiError::not_found("job_not_found", format!("no job {id:?}"))),
    }
}
