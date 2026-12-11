//! One direct firmware child, killed by the kernel if its supervisor dies (port of `child_process.cpp`).
//! Uses a raw `fork`/`execve` so the descriptor grants, the Landlock policy and the test `execve` hook behave exactly as in C++.

use crate::sandbox::restrict_filesystem;
use std::ffi::CString;
use std::os::fd::RawFd;
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

extern "C" {
    static environ: *const *const libc::c_char;
}

static SPAWN_GATE: Mutex<()> = Mutex::new(());

/// Serializes direct child creation with the terminal escalation path.
pub fn spawn_guard() -> MutexGuard<'static, ()> {
    SPAWN_GATE.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ChildState {
    #[default]
    NotStarted,
    Running,
    Exited,
    Signalled,
    Lost,
}

impl ChildState {
    pub fn name(self) -> &'static str {
        match self {
            Self::NotStarted => "not-started",
            Self::Running => "running",
            Self::Exited => "exited",
            Self::Signalled => "signalled",
            Self::Lost => "lost",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ChildStatus {
    pub state: ChildState,
    pub exit_code: i32,
    pub signal: i32,
    pub error: i32,
}

#[derive(Clone, Debug)]
pub struct FilesystemPolicy {
    pub sd_root_fd: RawFd,
    pub runtime_fds: Vec<RawFd>,
}

fn errno() -> i32 {
    std::io::Error::last_os_error().raw_os_error().unwrap_or(libc::EIO)
}

/// Keeps only standard streams and the granted descriptors across `exec`.
fn prepare_exec_descriptors(grants: &[RawFd]) -> i32 {
    if grants.iter().any(|fd| *fd < 3) {
        return libc::EINVAL;
    }
    // SAFETY: plain syscalls; CLOSE_RANGE_CLOEXEC marks every descriptor from 3 up.
    unsafe {
        if libc::syscall(libc::SYS_close_range, 3u32, !0u32, libc::CLOSE_RANGE_CLOEXEC) != 0 {
            return errno();
        }
        for fd in grants {
            let flags = libc::fcntl(*fd, libc::F_GETFD);
            if flags < 0 || libc::fcntl(*fd, libc::F_SETFD, flags & !libc::FD_CLOEXEC) < 0 {
                return errno();
            }
        }
    }
    0
}

#[derive(Default)]
pub struct ChildProcess {
    /// When set, the child's stdout and stderr are redirected to this descriptor (borrowed; not inherited otherwise).
    pub output_fd: Option<RawFd>,
    pidfd: Option<RawFd>,
    pid: i32,
    status: ChildStatus,
}

impl Drop for ChildProcess {
    fn drop(&mut self) {
        if self.status.state == ChildState::Running {
            self.force_kill();
            self.wait();
        }
        if let Some(fd) = self.pidfd.take() {
            // SAFETY: the pidfd is owned by this value.
            unsafe { libc::close(fd) };
        }
    }
}

fn close_pair(pair: [RawFd; 2]) {
    // SAFETY: both descriptors were created by the caller and are closed once.
    unsafe {
        libc::close(pair[0]);
        libc::close(pair[1]);
    }
}

fn wait_pid(pid: libc::pid_t) {
    // SAFETY: reaps a child this function forked.
    while unsafe { libc::waitpid(pid, std::ptr::null_mut(), 0) } < 0 && errno() == libc::EINTR {}
}

impl ChildProcess {
    /// Starts the child; `allowed_descriptors` are borrowed and keep their numbers in the child. Returns 0 or an errno.
    pub fn start(
        &mut self,
        executable: &str,
        arguments: &[String],
        allowed_descriptors: &[RawFd],
        filesystem: Option<&FilesystemPolicy>,
    ) -> i32 {
        if self.status.state != ChildState::NotStarted {
            return libc::EALREADY;
        }
        if executable.is_empty() || !executable.starts_with('/') || executable.contains('\0') {
            return libc::EINVAL;
        }
        for (i, fd) in allowed_descriptors.iter().enumerate() {
            if *fd < 3 || allowed_descriptors[..i].contains(fd) {
                return libc::EINVAL;
            }
            // SAFETY: querying descriptor flags.
            if unsafe { libc::fcntl(*fd, libc::F_GETFD) } < 0 {
                return errno();
            }
        }
        if let Some(policy) = filesystem {
            if !allowed_descriptors.contains(&policy.sd_root_fd) {
                return libc::EINVAL;
            }
        }
        let mut owned: Vec<CString> = Vec::with_capacity(arguments.len() + 1);
        for text in std::iter::once(executable).chain(arguments.iter().map(String::as_str)) {
            match CString::new(text) {
                Ok(value) => owned.push(value),
                Err(_) => return libc::EINVAL,
            }
        }
        let mut argv: Vec<*const libc::c_char> = owned.iter().map(|value| value.as_ptr()).collect();
        argv.push(std::ptr::null());
        let output = self.output_fd;
        let runtime_fds: &[RawFd] = filesystem.map_or(&[], |policy| policy.runtime_fds.as_slice());

        let mut gate = [0 as RawFd; 2];
        let mut exec_error = [0 as RawFd; 2];
        // SAFETY: descriptor creation with valid arrays.
        unsafe {
            if libc::socketpair(libc::AF_UNIX, libc::SOCK_STREAM | libc::SOCK_CLOEXEC, 0, gate.as_mut_ptr())
                != 0
            {
                return errno();
            }
            if libc::pipe2(exec_error.as_mut_ptr(), libc::O_CLOEXEC) != 0 {
                let error = errno();
                close_pair(gate);
                return error;
            }
        }
        // SAFETY: getpid has no preconditions.
        let owner = unsafe { libc::getpid() };
        let spawn = spawn_guard();
        // SAFETY: the child below only performs async-signal-safe calls on data prepared before the fork.
        let child = unsafe { libc::fork() };
        if child != 0 {
            drop(spawn);
        }
        if child < 0 {
            let error = errno();
            close_pair(gate);
            close_pair(exec_error);
            return error;
        }
        if child == 0 {
            // SAFETY: child process; only syscalls on pre-built data until `_exit` or `execve`.
            unsafe {
                libc::close(gate[0]);
                libc::close(exec_error[0]);
                let report = |error: i32| -> ! {
                    let _ =
                        libc::write(exec_error[1], (&error as *const i32).cast(), std::mem::size_of::<i32>());
                    libc::_exit(127)
                };
                if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL) != 0 {
                    report(errno());
                }
                if libc::getppid() != owner {
                    libc::_exit(127);
                }
                let mut token = 0u8;
                let mut count;
                loop {
                    count = libc::read(gate[1], (&mut token as *mut u8).cast(), 1);
                    if !(count < 0 && errno() == libc::EINTR) {
                        break;
                    }
                }
                libc::close(gate[1]);
                if count != 1 {
                    libc::_exit(127);
                }
                if let Some(out) = output {
                    if libc::dup2(out, 1) < 0 || libc::dup2(out, 2) < 0 {
                        report(errno());
                    }
                }
                let mut error = prepare_exec_descriptors(allowed_descriptors);
                if error == 0 {
                    if let Some(policy) = filesystem {
                        error = restrict_filesystem(policy.sd_root_fd, runtime_fds);
                    }
                }
                if error == 0 {
                    libc::execve(argv[0], argv.as_ptr(), environ);
                    error = errno();
                }
                report(error)
            }
        }
        // SAFETY: parent side of the fork; descriptors are owned here.
        unsafe {
            libc::close(gate[1]);
            libc::close(exec_error[1]);
            let pidfd = libc::syscall(libc::SYS_pidfd_open, child, 0) as i32;
            if pidfd < 0 {
                let error = errno();
                libc::close(gate[0]);
                libc::close(exec_error[0]);
                wait_pid(child);
                return error;
            }
            let mut check: libc::siginfo_t = std::mem::zeroed();
            if libc::waitid(
                libc::P_PIDFD,
                pidfd as libc::id_t,
                &mut check,
                libc::WEXITED | libc::WNOHANG | libc::WNOWAIT,
            ) != 0
            {
                let error = errno();
                libc::close(gate[0]);
                libc::close(exec_error[0]);
                libc::close(pidfd);
                wait_pid(child);
                return error;
            }
            let token = 1u8;
            let mut sent;
            loop {
                sent = libc::send(gate[0], (&token as *const u8).cast(), 1, libc::MSG_NOSIGNAL);
                if !(sent < 0 && errno() == libc::EINTR) {
                    break;
                }
            }
            let send_error = if sent == 1 {
                0
            } else if sent < 0 {
                errno()
            } else {
                libc::EIO
            };
            libc::close(gate[0]);
            let mut child_error = 0i32;
            let mut got;
            loop {
                got = libc::read(
                    exec_error[0],
                    (&mut child_error as *mut i32).cast(),
                    std::mem::size_of::<i32>(),
                );
                if !(got < 0 && errno() == libc::EINTR) {
                    break;
                }
            }
            let read_error = if got < 0 { errno() } else { 0 };
            libc::close(exec_error[0]);
            if send_error != 0 || read_error != 0 || got != 0 {
                let error = if send_error != 0 {
                    send_error
                } else if read_error != 0 {
                    read_error
                } else if got == std::mem::size_of::<i32>() as isize {
                    child_error
                } else {
                    libc::EIO
                };
                libc::syscall(
                    libc::SYS_pidfd_send_signal,
                    pidfd,
                    libc::SIGKILL,
                    std::ptr::null::<libc::c_void>(),
                    0,
                );
                wait_pid(child);
                libc::close(pidfd);
                return error;
            }
            self.pidfd = Some(pidfd);
            self.pid = child;
        }
        self.status.state = ChildState::Running;
        0
    }

    fn collect(&mut self, block: bool) -> ChildStatus {
        let Some(pidfd) = self.pidfd.filter(|_| self.status.state == ChildState::Running) else {
            return self.status;
        };
        // SAFETY: waitid on a pidfd owned by this value.
        unsafe {
            let mut info: libc::siginfo_t = std::mem::zeroed();
            let mut result;
            loop {
                result = libc::waitid(
                    libc::P_PIDFD,
                    pidfd as libc::id_t,
                    &mut info,
                    libc::WEXITED | if block { 0 } else { libc::WNOHANG },
                );
                if !(result < 0 && errno() == libc::EINTR) {
                    break;
                }
            }
            if result < 0 {
                self.status.state = ChildState::Lost;
                self.status.error = errno();
            } else if info.si_pid() == 0 {
                return self.status;
            } else if info.si_code == libc::CLD_EXITED {
                self.status.state = ChildState::Exited;
                self.status.exit_code = info.si_status();
            } else if info.si_code == libc::CLD_KILLED || info.si_code == libc::CLD_DUMPED {
                self.status.state = ChildState::Signalled;
                self.status.signal = info.si_status();
            }
        }
        self.status
    }

    /// Process id of the started child (0 before a successful start).
    pub fn pid(&self) -> i32 {
        self.pid
    }

    pub fn poll(&mut self) -> ChildStatus {
        self.collect(false)
    }

    pub fn wait(&mut self) -> ChildStatus {
        self.collect(true)
    }

    /// Waits at most `timeout_ms`; a timeout returns the current Running status with error 0.
    pub fn wait_for(&mut self, timeout_ms: i32) -> (ChildStatus, i32) {
        if timeout_ms < 0 {
            return (self.status, libc::EINVAL);
        }
        let deadline = Instant::now() + Duration::from_millis(timeout_ms as u64);
        loop {
            let current = self.collect(false);
            if current.state != ChildState::Running {
                return (current, 0);
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return (current, 0);
            }
            let milliseconds = remaining.as_micros().div_ceil(1000) as i32;
            let mut descriptor =
                libc::pollfd { fd: self.pidfd.unwrap_or(-1), events: libc::POLLIN, revents: 0 };
            // SAFETY: one valid pollfd.
            let result = unsafe { libc::poll(&mut descriptor, 1, milliseconds) };
            if result < 0 && errno() == libc::EINTR {
                continue;
            }
            if result < 0 {
                return (current, errno());
            }
            if result == 0 {
                return (self.collect(false), 0);
            }
            if descriptor.revents & libc::POLLNVAL != 0 {
                return (current, libc::EBADF);
            }
            if descriptor.revents & (libc::POLLIN | libc::POLLHUP) == 0 {
                return (current, libc::EIO);
            }
        }
    }

    fn send_signal(&mut self, signal: i32) -> i32 {
        if self.poll().state != ChildState::Running {
            return libc::ECHILD;
        }
        // SAFETY: signalling through the pidfd owned by this value.
        let result = unsafe {
            libc::syscall(
                libc::SYS_pidfd_send_signal,
                self.pidfd.unwrap_or(-1),
                signal,
                std::ptr::null::<libc::c_void>(),
                0,
            )
        };
        if result != 0 {
            return errno();
        }
        0
    }

    pub fn terminate(&mut self) -> i32 {
        self.send_signal(libc::SIGTERM)
    }

    pub fn force_kill(&mut self) -> i32 {
        self.send_signal(libc::SIGKILL)
    }
}
