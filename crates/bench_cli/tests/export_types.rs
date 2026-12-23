//! `export-types --check`: the checked-in `shared-types/generated/` must equal the current ts-rs output
//! (plan 3.13: the UI uses generated contracts). Refresh with
//! `smoothie-bench-cli export-types --out shared-types/generated` from a returned binary.
use std::process::Command;

#[test]
fn checked_in_bindings_match_the_rust_contracts() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../shared-types/generated");
    let out = Command::new(env!("CARGO_BIN_EXE_smoothie-bench-cli"))
        .args(["export-types", "--check", dir])
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "shared-types/generated is stale; run export-types --out:\n{stdout}{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(stdout.contains("\"differences\":0"), "{stdout}");
}

#[test]
fn out_writes_an_index_and_the_snapshot_type() {
    let dir = std::env::temp_dir().join(format!("sb-export-types-{}", std::process::id()));
    let status = Command::new(env!("CARGO_BIN_EXE_smoothie-bench-cli"))
        .args(["export-types", "--out", dir.to_str().unwrap()])
        .status()
        .unwrap();
    assert!(status.success());
    let index = std::fs::read_to_string(dir.join("index.ts")).unwrap();
    assert!(index.contains("export type { Snapshot } from './Snapshot';"), "{index}");
    assert!(dir.join("MachineDefinition.ts").is_file());
    // ts-rs ignores a whole `#[serde(...)]` attribute it cannot parse (for example `rename_all` together with
    // `deny_unknown_fields`); then the TypeScript tags would not match the JSON. Spot-check the tag spelling.
    let shape = std::fs::read_to_string(dir.join("Shape.ts")).unwrap();
    assert!(shape.contains("{ \"box\":") && !shape.contains("\"Box\""), "{shape}");
    let attachment = std::fs::read_to_string(dir.join("Attachment.ts")).unwrap();
    assert!(attachment.contains("\"tool_mount\""), "{attachment}");
    let backing = std::fs::read_to_string(dir.join("SdBacking.ts")).unwrap();
    assert!(!backing.contains("\"Folder\"") && !backing.contains("\"Image\""), "{backing}");
    let rerun = || {
        let result = Command::new(env!("CARGO_BIN_EXE_smoothie-bench-cli"))
            .arg("export-types")
            .arg("--out")
            .arg(&dir)
            .output()
            .unwrap();
        assert!(result.status.success());
        serde_json::from_slice::<serde_json::Value>(&result.stdout).unwrap()
    };
    assert_eq!(rerun()["written"], 0);
    std::fs::write(dir.join("Shape.ts"), "outdated").unwrap();
    std::fs::write(dir.join("Old.ts"), "obsolete").unwrap();
    assert_eq!(rerun()["written"], 1);
    assert!(!dir.join("Old.ts").exists());
    assert_eq!(std::fs::read_to_string(dir.join("Shape.ts")).unwrap(), shape);
    let _ = std::fs::remove_dir_all(&dir);
}
