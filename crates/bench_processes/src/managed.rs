//! Supervised helper process (simulator, renderer) with a crash policy (plan 13 AB-15).
use bench_types::warning::BOARD_SIMULATOR_CRASH_LOOP;
use std::process::{Child, Command};
use std::time::{Duration, Instant};

/// What [`ManagedProcess::check`] found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Health {
    /// Running.
    Running,
    /// It had exited and was started again.
    Restarted,
    /// Too many crashes in the window; not restarted. Carries the warning code to raise.
    CrashLoop(&'static str),
}

/// A child process the bench restarts after a crash, at most `max_restarts` times per `window`.
pub struct ManagedProcess {
    command: String,
    args: Vec<String>,
    child: Option<Child>,
    crashes: Vec<Instant>,
    max_restarts: usize,
    window: Duration,
}

impl ManagedProcess {
    /// Starts `command` (an absolute path) with `args`.
    ///
    /// # Errors
    /// Returns the spawn error text.
    pub fn start(
        command: &str,
        args: &[String],
        max_restarts: usize,
        window: Duration,
    ) -> Result<Self, String> {
        let mut process = Self {
            command: command.into(),
            args: args.to_vec(),
            child: None,
            crashes: Vec::new(),
            max_restarts,
            window,
        };
        process.spawn()?;
        Ok(process)
    }

    fn spawn(&mut self) -> Result<(), String> {
        let child = Command::new(&self.command)
            .args(&self.args)
            .spawn()
            .map_err(|e| format!("{}: {e}", self.command))?;
        self.child = Some(child);
        Ok(())
    }

    /// Reaps an exited child and applies the crash policy.
    pub fn check(&mut self) -> Health {
        let Some(child) = self.child.as_mut() else { return Health::CrashLoop(BOARD_SIMULATOR_CRASH_LOOP) };
        if !matches!(child.try_wait(), Ok(Some(_))) {
            return Health::Running;
        }
        self.child = None;
        let now = Instant::now();
        self.crashes.retain(|t| now.duration_since(*t) < self.window);
        self.crashes.push(now);
        if self.crashes.len() > self.max_restarts || self.spawn().is_err() {
            return Health::CrashLoop(BOARD_SIMULATOR_CRASH_LOOP);
        }
        Health::Restarted
    }

    /// Stops the child (kill, then reap).
    pub fn stop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Drop for ManagedProcess {
    fn drop(&mut self) {
        self.stop();
    }
}
