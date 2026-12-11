//! Part of `supervise`, split out to keep each file readable.
#![allow(clippy::wildcard_imports)] // A child of one logical module: it shares the parent's names.

use super::*;

impl RendererSupervisor {
    /// Starts the renderer binary and waits up to `handshake_ms` for its `Hello`.
    ///
    /// # Errors
    /// Returns the spawn error text.
    pub fn start(
        binary: &str,
        envs: &[(&str, &str)],
        max_restarts: usize,
        window: Duration,
        handshake_ms: i32,
    ) -> Result<Self, String> {
        let mut me = Self::new(binary, envs, max_restarts, window);
        me.spawn(handshake_ms)?;
        Ok(me)
    }

    pub(super) fn new(binary: &str, envs: &[(&str, &str)], max_restarts: usize, window: Duration) -> Self {
        Self {
            binary: binary.into(),
            envs: envs.iter().map(|(k, v)| ((*k).into(), (*v).into())).collect(),
            backend: "auto".into(),
            child: None,
            channel: None,
            render_store: Weak::new(),
            crashes: Vec::new(),
            max_restarts,
            window,
            state: RendererState::Starting,
            starts: 0,
            last_exit: None,
            gpu: None,
            restart_at: None,
        }
    }

    pub(super) fn try_start(&mut self, handshake_ms: i32) {
        self.restart_at = None;
        if let Err(error) = self.spawn(handshake_ms) {
            self.last_exit = Some(error);
            self.state = RendererState::Unavailable(SERVER_RENDER_UNAVAILABLE);
        }
    }

    pub(super) fn spawn(&mut self, handshake_ms: i32) -> Result<(), String> {
        self.gpu = None;
        self.render_store = Weak::new();
        let (mine, theirs) = ControlChannel::pair().map_err(|e| format!("control socketpair: {e}"))?;
        let mut command = Command::new(&self.binary);
        for (k, v) in &self.envs {
            command.env(k, v);
        }
        let child = {
            let _spawn = bench_boards::child::spawn_guard();
            let fd = theirs.make_inheritable();
            let child = command.arg(format!("--control-fd={fd}")).spawn();
            drop(theirs);
            child.map_err(|e| format!("{}: {e}", self.binary))?
        };
        self.starts += 1;
        self.child = Some(child);
        self.state = RendererState::Starting;
        let configure = MainToRenderer::Configure { settings_json: self.backend.clone() };
        if let Err(error) = mine.send(0, &configure, &[]) {
            self.kill_child();
            return Err(format!("renderer configure: {error}"));
        }
        use bench_wire::channel::OwnedReceived;
        match mine.recv_owned::<RendererToMain>(handshake_ms) {
            OwnedReceived::Message { message: RendererToMain::Hello(hello), .. } => {
                if hello.build_id == build_id() {
                    self.state = RendererState::Ready(hello.pid);
                    self.gpu = Some(GpuInfo {
                        available: !hello.software,
                        adapter: Some(hello.adapter),
                        backend: Some("vulkan".into()),
                        software_fallback: hello.software,
                    });
                } else {
                    self.kill_child();
                    self.last_exit = Some(format!("renderer build mismatch: {}", hello.build_id));
                    self.state = RendererState::BuildMismatch;
                }
            }
            OwnedReceived::Message { message: RendererToMain::Exiting { reason }, .. } => {
                self.kill_child();
                return Err(reason);
            }
            _ => {
                self.kill_child();
                return Err("renderer did not finish its startup handshake".into());
            }
        }
        self.channel = Some(mine);
        Ok(())
    }

    pub(super) fn kill_child(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    /// Reaps an exited child and applies the crash policy; call periodically.
    pub fn check(&mut self, handshake_ms: i32) -> &RendererState {
        if matches!(
            self.state,
            RendererState::Stopped | RendererState::BuildMismatch | RendererState::Unavailable(_)
        ) {
            return &self.state;
        }
        let now = Instant::now();
        if let Some(restart) = self.restart_at {
            if now >= restart {
                self.try_start(handshake_ms);
            }
            return &self.state;
        }
        let exited = self.child.as_mut().is_none_or(|child| match child.try_wait() {
            Ok(Some(status)) => {
                self.last_exit = Some(status.to_string());
                true
            }
            _ => false,
        });
        if !exited {
            return &self.state;
        }
        self.child = None;
        self.channel = None;
        self.gpu = None;
        self.crashes.retain(|t| now.duration_since(*t) < self.window);
        self.crashes.push(now);
        if self.crashes.len() > self.max_restarts {
            self.state = RendererState::Unavailable(SERVER_RENDER_UNAVAILABLE);
        } else {
            let millis = 500 << (self.crashes.len() - 1).min(2);
            self.restart_at = Some(now + Duration::from_millis(millis));
            self.state = RendererState::Starting;
        }
        &self.state
    }

    /// Pid of the running child.
    #[must_use]
    pub fn pid(&self) -> Option<u32> {
        self.child.as_ref().map(Child::id)
    }

    /// Orderly shutdown: send `Shutdown`, wait for `Exiting` up to `deadline_ms`, kill when it does not come.
    /// Returns true when the child exited by itself.
    pub fn shutdown(&mut self, deadline_ms: u32) -> bool {
        let clean = shutdown_child(
            &mut self.child,
            self.channel.as_ref(),
            &MainToRenderer::Shutdown { deadline_ms },
            |message: &RendererToMain| matches!(message, RendererToMain::Exiting { .. }),
            deadline_ms,
        );
        self.channel = None;
        self.restart_at = None;
        self.state = RendererState::Stopped;
        clean
    }
}

impl Drop for RendererSupervisor {
    fn drop(&mut self) {
        self.kill_child();
    }
}

/// Sends a shutdown request and reaps the child within the same deadline,
/// even if it acknowledges the request but never exits.
pub(crate) fn shutdown_child<Request, Reply>(
    child: &mut Option<Child>,
    channel: Option<&ControlChannel>,
    shutdown: &Request,
    is_exiting: impl Fn(&Reply) -> bool,
    deadline_ms: u32,
) -> bool
where
    Request: bench_wire::ipc::Message,
    Reply: bench_wire::ipc::Message,
{
    let deadline = Instant::now() + Duration::from_millis(u64::from(deadline_ms));
    let mut acknowledged = false;
    if let (Some(channel), Some(_)) = (channel, child.as_ref()) {
        let mut sent = false;
        while Instant::now() < deadline {
            if !sent {
                let Ok(accepted) = channel.try_send(0, shutdown) else { break };
                sent = accepted;
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            let wait_ms = remaining.as_micros().div_ceil(1000).min(50) as i32;
            match channel.recv::<Reply>(wait_ms) {
                Received::Message { message, fds, .. } => {
                    for fd in fds {
                        // SAFETY: this receive owns every attached descriptor once.
                        #[allow(unsafe_code)]
                        unsafe {
                            libc::close(fd)
                        };
                    }
                    if sent && is_exiting(&message) {
                        acknowledged = true;
                        break;
                    }
                }
                Received::Closed | Received::Invalid(_) => break,
                Received::Timeout => {}
            }
        }
    }
    let mut clean = false;
    if let Some(mut child) = child.take() {
        if acknowledged {
            loop {
                match child.try_wait() {
                    Ok(Some(status)) => {
                        clean = status.success();
                        break;
                    }
                    Ok(None) if Instant::now() < deadline => {
                        std::thread::sleep(
                            deadline.saturating_duration_since(Instant::now()).min(Duration::from_millis(10)),
                        );
                    }
                    _ => break,
                }
            }
        }
        if !clean {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
    clean
}
