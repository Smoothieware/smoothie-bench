//! `smoothie-bench-fastboard`: one fast board process, launched by the bench in place of the firmware binary.
//!
//! Usage: `smoothie-bench-fastboard (--sd-fd=N | --sd=PATH) [--listen-fd=N]... [--listen=PORT]...
//! [--bench-fd=N] [--bench-pace] [--bench-generation=G]`.
use bench_fastboard::engine::{run, setup};

fn main() {
    // Run each session before creating the board runtime. ECCE has process-global state.
    if std::env::args_os().nth(1).is_some_and(|arg| arg == "--ecce-worker") {
        std::process::exit(bench_fastboard::engine::file_editor::worker());
    }
    let options = match setup::Options::parse(std::env::args().skip(1)) {
        Ok(options) => options,
        Err(error) => {
            eprintln!("smoothie-bench-fastboard: {error}");
            std::process::exit(2);
        }
    };
    if let Err(error) = options.enter_sd() {
        eprintln!("smoothie-bench-fastboard: cannot enter the SD folder: {error}");
        std::process::exit(2);
    }
    let runtime = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
        Ok(runtime) => runtime,
        Err(error) => {
            eprintln!("smoothie-bench-fastboard: runtime: {error}");
            std::process::exit(1);
        }
    };
    let local = tokio::task::LocalSet::new();
    if let Err(error) = local.block_on(&runtime, run::run(options)) {
        eprintln!("smoothie-bench-fastboard: {error}");
        std::process::exit(1);
    }
}
