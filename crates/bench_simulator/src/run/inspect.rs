//! Inspection queries of the simulation (plan improve-6): stock questions go to the workpiece host, the
//! part-relative motion trace is answered here. Queries take the simulation by shared reference; only the
//! recording of executed motion and collision warnings write.
pub(super) mod part_trace;

use super::Simulation;
use crate::snapshot::{push_contextual_warning, push_warning};
use bench_machine::ToolMotionSegment;
use bench_processes::warnings::{MILL_HOLDER_COLLISION, MILL_SHANK_COLLISION, MILL_TABLE_COLLISION};
use bench_types::snapshot::CommandError;
use bench_types::warning::{CollisionEvidence, Warning, WarningContext};
use bench_wire::ipc::InspectQuery;
pub(super) use part_trace::PartTrace;

impl Simulation {
    /// Answers an inspection query (section, starting stock, classification or part trace) as JSON. It takes
    /// the simulation by shared reference: inspection never changes what the simulation computes.
    ///
    /// # Errors
    /// A stale or unknown workpiece, missing history, an exhausted budget or an invalid request.
    pub fn answer_inspection(&self, query: InspectQuery) -> Result<String, CommandError> {
        self.inspect(query)
    }

    pub(super) fn inspect(&self, query: InspectQuery) -> Result<String, CommandError> {
        match query {
            InspectQuery::Trace { after, before, limit } => {
                let page = self
                    .part_trace
                    .page(self.generation, after, before, limit)
                    .map_err(|why| CommandError::new("command.invalid_argument", why))?;
                serde_json::to_string(&page)
                    .map_err(|error| CommandError::new("query.encode", error.to_string()))
            }
            stock => self.host.inspect(stock, self.generation),
        }
    }

    pub(crate) fn inspection_job(
        &self,
        query: InspectQuery,
    ) -> Result<
        impl FnOnce(&std::sync::atomic::AtomicBool) -> Result<String, CommandError> + Send + 'static,
        CommandError,
    > {
        self.host.inspection_job(query, self.generation)
    }

    /// Labels one executed segment once and records it in the machine path and the part-relative trace.
    pub(super) fn record_motion(&mut self, segment: &ToolMotionSegment) {
        let state = self.part_trace.label(segment);
        self.path.record(segment, state);
        self.part_trace.record_as(segment, self.host.trace_identity(), state);
    }

    /// Journals process warnings; a collision becomes its own occurrence carrying its evidence (tool, body,
    /// segment and the labelled part-frame point), so repeated contacts stay countable.
    pub(super) fn push_process_warnings(&mut self, warnings: Vec<Warning>) {
        let mut evidence = self.host.take_collisions();
        for warning in warnings {
            let at = evidence.iter().position(|item| collision_code(item) == Some(warning.code.as_str()));
            let Some(at) = at else {
                push_warning(&mut self.warnings, &mut self.counters, self.logger.as_ref(), warning);
                continue;
            };
            let collision = evidence.remove(at);
            let context = WarningContext {
                tool_id: Some(collision.tool_id.clone()),
                collision: Some(Box::new(collision)),
                ..WarningContext::default()
            };
            push_contextual_warning(
                &mut self.warnings,
                &mut self.counters,
                self.logger.as_ref(),
                warning,
                context,
                true,
            );
        }
    }
}

fn collision_code(evidence: &CollisionEvidence) -> Option<&'static str> {
    match evidence.tool_part.as_str() {
        "shank" => Some(MILL_SHANK_COLLISION),
        "holder" => Some(MILL_HOLDER_COLLISION),
        "tool" => Some(MILL_TABLE_COLLISION),
        _ => None,
    }
}

#[cfg(test)]
mod replay_tests;
