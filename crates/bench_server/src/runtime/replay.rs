//! Replay session admission and process ownership.
use super::{live, FleetRuntime, SessionHandle, SessionRegistry};
use std::sync::Arc;

pub(crate) const MAX_REPLAYS: usize = 4;

pub(crate) enum StartReplayError {
    Limit,
    Unavailable(String),
}

impl FleetRuntime {
    pub(crate) fn create_replay(
        &self,
        registry: &SessionRegistry,
        replay: live::ReplaySetup,
    ) -> Result<SessionHandle, StartReplayError> {
        let mut inner = self.inner();
        if inner.replays.len() >= MAX_REPLAYS {
            return Err(StartReplayError::Limit);
        }
        let options = self
            .options()
            .ok_or_else(|| StartReplayError::Unavailable("simulator executable is not configured".into()))?;
        let session =
            live::start_replay(&self.data_dir, &options.simulator, replay, Arc::clone(&self.logger))
                .map_err(StartReplayError::Unavailable)?;
        let handle = session.handle.clone();
        registry.insert(handle.clone());
        inner.replays.insert(handle.id.clone(), session);
        Ok(handle)
    }
}
