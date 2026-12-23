//! Converting a definition must never replace a user directory.
use std::{fs, process::Command};

#[test]
fn split_and_check_offline() {
    let root = tempfile::tempdir().unwrap();
    let source = bench_config::machine_template("mill_3axis_300").unwrap();
    fs::write(root.path().join("input.toml"), source.machine_toml).unwrap();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_smoothie-bench-cli"))
            .current_dir(root.path())
            .args(args)
            .output()
            .unwrap()
    };
    let split = ["package", "split", "input.toml", "mill"];
    let result = run(&split);
    assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
    let check = ["package", "check", "mill"];
    assert!(run(&check).status.success());
    let pose = run(&["package", "pose", "mill"]);
    assert!(pose.status.success(), "{}", String::from_utf8_lossy(&pose.stderr));
    let data: serde_json::Value = serde_json::from_slice(&pose.stdout).unwrap();
    assert_eq!(data["frames"]["x_gantry"]["translation"][0], 150.0);
    assert_eq!(data["links"]["frame"][0]["shape"]["box"]["size"][1], 640.0);
    assert_eq!(bench_config::load_definition(&root.path().join("mill")).unwrap(), source.definition().unwrap());
    let path = root.path().join("mill/geometry.toml");
    fs::write(&path, "edited").unwrap();
    assert!(!run(&check).status.success());
    assert!(!run(&split).status.success());
    assert_eq!(fs::read_to_string(path).unwrap(), "edited");
}
