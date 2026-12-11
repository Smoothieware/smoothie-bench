//! Offline FAT32 image round trip through the command-line entry point.
use std::fs;
use std::process::Command;

#[test]
fn image_round_trip_preserves_files_and_refuses_existing_outputs() {
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("source");
    fs::create_dir_all(source.join("nested")).unwrap();
    fs::write(source.join("nested/file.bin"), [0, 1, 255]).unwrap();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_smoothie-bench-cli"))
            .current_dir(root.path())
            .args(args)
            .output()
            .unwrap()
    };
    let create = ["sd", "create", "--size-mib", "64", "--from", "source", "--image", "card.img"];
    let extract = ["sd", "extract", "--image", "card.img", "--to", "restored"];
    for args in [&create[..], &extract[..]] {
        let result = run(args);
        assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
        assert!(!run(args).status.success());
    }
    assert_eq!(fs::read(root.path().join("restored/nested/file.bin")).unwrap(), [0, 1, 255]);
    assert!(!run(&["sd", "extract", "--image", "missing.img", "--to", "failed"]).status.success());
    assert!(!root.path().join("failed").exists());
}
