//! The workpiece as a session checkpoint keeps it: the `.sbwp` content and the runtime counters that the file
//! format leaves out.
use super::TriDexelWorkpiece;
use crate::journal::ChangeJournal;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Serialize, Deserialize)]
struct State {
    /// As JSON: its entries use serde forms that postcard cannot read back.
    journal: Vec<u8>,
    version: u64,
    level_epoch: u64,
    tile_versions: Vec<u64>,
    layer_versions: (u64, u64),
    notes: Vec<String>,
    sbwp: Vec<u8>,
}

impl TriDexelWorkpiece {
    /// The part and its change history; `None` if it cannot be written.
    #[must_use]
    pub fn save_state(&self) -> Option<Vec<u8>> {
        let mut bytes = postcard::to_stdvec(&State {
            journal: serde_json::to_vec(&self.journal).ok()?,
            version: self.version,
            level_epoch: self.level_epoch,
            tile_versions: self.tiles.values().map(|tile| tile.version).collect(),
            layer_versions: (self.layers.dose.version, self.layers.plotter.version),
            notes: self.notes.clone(),
            sbwp: crate::export::encode_sbwp(self),
        })
        .ok()?;
        // After the state, so checkpoints written before imports were marked still load.
        bytes.extend(postcard::to_stdvec(&self.imported_at_op).ok()?);
        Some(bytes)
    }

    /// Reads [`TriDexelWorkpiece::save_state`]. Worker threads are not part of it.
    #[must_use]
    pub fn from_state(bytes: &[u8]) -> Option<Self> {
        let (state, trailing): (State, &[u8]) = postcard::take_from_bytes(bytes).ok()?;
        let journal: ChangeJournal = serde_json::from_slice(&state.journal).ok()?;
        let mut wp = crate::export::decode_sbwp(&state.sbwp, journal.epoch()).ok()?;
        if wp.tiles.len() != state.tile_versions.len() {
            return None;
        }
        for (tile, version) in wp.tiles.values_mut().zip(state.tile_versions) {
            Arc::make_mut(tile).version = version;
        }
        wp.journal = journal;
        wp.version = state.version;
        wp.level_epoch = state.level_epoch;
        (wp.layers.dose.version, wp.layers.plotter.version) = state.layer_versions;
        wp.notes = state.notes;
        wp.imported_at_op = postcard::from_bytes(trailing).ok().flatten();
        Some(wp)
    }
}
