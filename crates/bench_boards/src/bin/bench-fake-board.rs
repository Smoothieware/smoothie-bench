//! Stand-in for the firmware executable, used by supervisor tests (plan 13 AB-09).
//! Modes: `fds OUTFILE` writes the open descriptor numbers and exits; `sleep` waits; `ignore-term` waits and ignores SIGTERM;
//! `exit CODE` exits with CODE.
#![allow(unsafe_code)]

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if std::env::args().next().is_some_and(|a| a.ends_with("-exit")) {
        std::process::exit(1);
    }
    match args.first().map(String::as_str) {
        Some("fds") => {
            let mut fds: Vec<u32> = std::fs::read_dir("/proc/self/fd")
                .map(|d| d.filter_map(|e| e.ok()?.file_name().to_str()?.parse().ok()).collect())
                .unwrap_or_default();
            fds.sort_unstable();
            let text = fds.iter().map(u32::to_string).collect::<Vec<_>>().join(" ");
            if let Some(path) = args.get(1) {
                let _ = std::fs::write(path, text);
            }
        }
        Some("ignore-term") => {
            // SAFETY: installing SIG_IGN for SIGTERM.
            unsafe { libc::signal(libc::SIGTERM, libc::SIG_IGN) };
            std::thread::sleep(std::time::Duration::from_mins(2));
        }
        Some("exit") => std::process::exit(args.get(1).and_then(|c| c.parse().ok()).unwrap_or(1)),
        _ => std::thread::sleep(std::time::Duration::from_mins(2)),
    }
}
