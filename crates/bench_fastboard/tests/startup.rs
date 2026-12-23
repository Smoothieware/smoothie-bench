//! Exercise startup failures through the executable launched by the board supervisor.
use std::process::Command;

#[test]
fn startup_refuses_missing_or_unusable_sd_before_listening() {
    for (args, reason) in [
        (vec!["--listen=0"], "no SD folder"),
        (vec!["--sd=/dev/null", "--listen=0"], "cannot enter the SD folder"),
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_smoothie-bench-fastboard"))
            .args(args)
            .output()
            .expect("launch fast board");
        assert_eq!(output.status.code(), Some(2));
        assert!(String::from_utf8_lossy(&output.stderr).contains(reason));
    }
}
