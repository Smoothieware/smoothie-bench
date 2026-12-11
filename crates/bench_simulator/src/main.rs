//! The `smoothie-bench-sim` simulator process: with `--record-fd N` it serves the record channel.
fn control_fd() -> Option<i32> {
    std::env::args().find_map(|a| a.strip_prefix("--control-fd=").and_then(|v| v.parse().ok()))
}

fn main() {
    if let Some(fd) = control_fd() {
        let channel = bench_wire::channel::ControlChannel::from_raw(fd);
        std::process::exit(bench_simulator::control::serve(&channel));
    }
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).is_some_and(|arg| arg == "verify-inputs") {
        std::process::exit(bench_simulator::replay_inputs::run_cli(&args[1..]));
    }
    if let Some(at) = args.iter().position(|a| a == "--record-fd") {
        if let Some(fd) = args.get(at + 1).and_then(|v| v.parse().ok()) {
            println!("{}", bench_simulator::run(fd).summary_line());
            return;
        }
    }
    println!("smoothie-bench-sim {}", env!("CARGO_PKG_VERSION"));
}
