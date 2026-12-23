//! What the host takes from the session's setup; each change restarts the processes.
use super::WorkpieceHost;
use crate::process_setup::{self, ExtruderSetup, Libraries};
use glam::DVec3;

impl WorkpieceHost {
    /// Rebuild the dispatcher and establish new process baselines for the current stock.
    pub(super) fn restart_processes(&mut self) {
        self.dispatcher =
            process_setup::dispatcher(&self.params, &self.extruders, &self.lasers, &self.libraries);
        if let Some(active) = &mut self.workpiece {
            active.milling.rebase(&self.dispatcher);
        }
    }

    /// Takes the libraries (the built-ins plus the user's); when they differ, the processes restart.
    pub fn set_libraries(&mut self, libraries: Libraries) {
        if libraries == self.libraries {
            return;
        }
        self.libraries = libraries;
        self.restart_processes();
        self.fixtures.1 = None;
    }

    /// Takes the tool axis of the machine's first mount; the processes restart (spindle state, latches).
    pub fn set_tool_axis(&mut self, axis: [f64; 3]) {
        self.params.tool_axis = DVec3::from_array(axis);
        self.restart_processes();
        self.fixtures.1 = None;
    }

    /// Takes the machine's crash policy and default cutter wear; the processes restart.
    pub fn set_milling(&mut self, options: &bench_config::definition::MillingOptions) {
        self.params.pause_on_crash = options.crash_policy == bench_config::definition::CrashPolicy::Pause;
        self.params.tool_life_mm3 = options.tool_life_mm3;
        self.restart_processes();
        self.fixtures.1 = None;
    }

    /// Takes the machine's plotter sheet; the processes restart.
    pub fn set_plot_sheet(&mut self, sheet: Option<bench_config::definition::PlotSheet>) {
        self.libraries.plot_sheet = sheet;
        self.restart_processes();
        self.fixtures.1 = None;
    }

    /// Takes the machine's extruders (`process_setup::extruders`); the processes restart.
    pub fn set_extruders(&mut self, extruders: Vec<ExtruderSetup>) {
        self.extruders = extruders;
        self.restart_processes();
        self.fixtures.1 = None;
    }

    /// Whether pieces the laser cuts free fall away.
    pub fn set_cutouts_fall(&mut self, fall: bool) {
        self.cutouts = super::cutouts::Cutouts::new(fall);
    }

    /// Takes the machine's lasers (`process_setup::lasers`); the processes restart.
    pub fn set_lasers(&mut self, lasers: Vec<bench_processes::LaserParams>) {
        self.lasers = lasers;
        self.restart_processes();
        self.fixtures.1 = None;
    }
}
