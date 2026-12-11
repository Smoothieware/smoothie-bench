//! Main process custody during shutdown.
use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

/// Keeps the data directory exclusive for the lifetime of the main process.
#[allow(unsafe_code)]
pub fn lock_root(data_dir: &Path) -> io::Result<File> {
    let fleet = data_dir.join("fleet");
    std::fs::create_dir_all(&fleet)?;
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(fleet.join(".lock"))?;
    // SAFETY: the File owns a valid descriptor for the whole call and retains it across the run.
    if unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(lock)
}

fn is_child(pid: u32) -> bool {
    std::fs::read_to_string(format!("/proc/{pid}/status")).is_ok_and(|status| {
        status
            .lines()
            .find_map(|line| line.strip_prefix("PPid:"))
            .and_then(|parent| parent.trim().parse::<u32>().ok())
            == Some(std::process::id())
    })
}

/// Escalation must run even while a child owner is blocked on an orderly wait.
#[allow(unsafe_code)]
pub fn force_exit() -> ! {
    let _hold_spawns = bench_boards::child::spawn_guard();
    let mut children = Vec::new();
    if let Ok(entries) = std::fs::read_dir("/proc") {
        for entry in entries.flatten() {
            let Some(pid) = entry.file_name().to_str().and_then(|name| name.parse::<u32>().ok()) else {
                continue;
            };
            if !is_child(pid) {
                continue;
            }
            // SAFETY: pidfd_open returns a fresh descriptor for exactly one process identity.
            let fd = unsafe { libc::syscall(libc::SYS_pidfd_open, pid, 0) as i32 };
            if fd < 0 {
                continue;
            }
            // SAFETY: a successful syscall transferred unique ownership of the descriptor.
            let fd = unsafe { OwnedFd::from_raw_fd(fd) };
            // Repeat the parent check after opening so a recycled PID cannot target an unrelated child.
            if is_child(pid) {
                // SAFETY: this descriptor now denotes a verified direct child. No siginfo is passed.
                unsafe {
                    libc::syscall(
                        libc::SYS_pidfd_send_signal,
                        fd.as_raw_fd(),
                        libc::SIGKILL,
                        std::ptr::null::<libc::siginfo_t>(),
                        0,
                    );
                }
                children.push(fd);
            }
        }
    }
    // Give the owners a single shared bounded window to observe exits before the server disappears.
    let end = std::time::Instant::now() + std::time::Duration::from_millis(200);
    for child in children {
        let ms = end.saturating_duration_since(std::time::Instant::now()).as_millis() as libc::c_int;
        let mut poll_fd = libc::pollfd { fd: child.as_raw_fd(), events: libc::POLLIN, revents: 0 };
        // SAFETY: poll_fd is live, writable and describes one valid pidfd.
        if unsafe { libc::poll(&raw mut poll_fd, 1, ms) } > 0 {
            // SAFETY: the pidfd still identifies the original child. Its owner may already have reaped it.
            unsafe {
                let mut info: libc::siginfo_t = std::mem::zeroed();
                libc::waitid(
                    libc::P_PIDFD,
                    child.as_raw_fd() as libc::id_t,
                    &raw mut info,
                    libc::WEXITED | libc::WNOHANG,
                );
            }
        }
    }
    eprintln!("smoothie-bench: escalating shutdown after another signal");
    let _ = io::stdout().flush();
    let _ = io::stderr().flush();
    std::process::exit(130);
}
