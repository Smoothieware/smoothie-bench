//! Stock inspection shares one worker across clients with one waiting request each.
use crate::run::Simulation;
use bench_types::snapshot::CommandError;
use bench_wire::{channel::ControlChannel, ipc::InspectQuery};
use std::collections::VecDeque;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use std::thread::JoinHandle;

type Answer = Result<String, CommandError>;
const MAX_WAITING_CLIENTS: usize = 8;

struct Waiting {
    client: u32,
    request_id: u64,
    query: InspectQuery,
}

struct Running {
    request_id: u64,
    cancelled: Arc<AtomicBool>,
    worker: JoinHandle<Answer>,
}

#[derive(Default)]
pub(super) struct InspectionWorker {
    running: Option<Running>,
    waiting: VecDeque<Waiting>,
}

fn busy(reason: &str) -> Answer {
    Err(CommandError::new("inspection.busy", reason))
}

impl InspectionWorker {
    pub(super) fn submit(
        &mut self,
        sim: &Simulation,
        channel: &ControlChannel,
        client: u32,
        request_id: u64,
        query: InspectQuery,
    ) {
        let next = Waiting { client, request_id, query };
        if let Some(waiting) = self.waiting.iter_mut().find(|waiting| waiting.client == client) {
            let old = std::mem::replace(waiting, next).request_id;
            crate::query::reply(channel, old, busy("a newer inspection is waiting"));
        } else if self.waiting.len() == MAX_WAITING_CLIENTS {
            crate::query::reply(channel, request_id, busy("the inspection queue is full"));
        } else {
            self.waiting.push_back(next);
        }
        self.advance(sim, channel);
    }

    pub(super) fn advance(&mut self, sim: &Simulation, channel: &ControlChannel) {
        if let Some(running) = &self.running {
            if !running.worker.is_finished() {
                return;
            }
        }
        if let Some(running) = self.running.take() {
            let answer = running.worker.join().unwrap_or_else(|_| busy("the inspection worker failed"));
            if !running.cancelled.load(Ordering::Relaxed) {
                crate::query::reply(channel, running.request_id, answer);
            }
        }
        let Some(Waiting { request_id, query, .. }) = self.waiting.pop_front() else { return };
        match sim.inspection_job(query) {
            Ok(job) => {
                let cancelled = Arc::new(AtomicBool::new(false));
                let stop = cancelled.clone();
                match std::thread::Builder::new().name("stock-inspection".into()).spawn(move || job(&stop)) {
                    Ok(worker) => self.running = Some(Running { request_id, cancelled, worker }),
                    Err(_) => {
                        crate::query::reply(channel, request_id, busy("cannot start the inspection worker"))
                    }
                }
            }
            Err(error) => crate::query::reply(channel, request_id, Err(error)),
        }
    }

    pub(super) fn cancel(&mut self, request_id: u64) {
        if let Some(running) = &self.running {
            if running.request_id == request_id {
                running.cancelled.store(true, Ordering::Relaxed);
            }
        }
        self.waiting.retain(|waiting| waiting.request_id != request_id);
    }
}

impl Drop for InspectionWorker {
    fn drop(&mut self) {
        if let Some(running) = &self.running {
            running.cancelled.store(true, Ordering::Relaxed);
        }
    }
}
