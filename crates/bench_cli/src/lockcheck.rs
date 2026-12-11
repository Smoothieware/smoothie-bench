//! Digest checks of `firmware.lock` against the repository (plan 13 AB-03/AB-04): names every field that differs.
use bench_types::firmware::{BuildRecord, FirmwareLock};
use sha2::{Digest, Sha256};
use std::path::Path;

/// SHA-256 of the concatenated parts, as lower-case hex.
#[must_use]
pub fn digest(parts: &[&[u8]]) -> String {
    let mut hasher = Sha256::new();
    for part in parts {
        hasher.update(part);
    }
    hasher.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

fn read(root: &Path, name: &str) -> Result<Vec<u8>, String> {
    std::fs::read(root.join(name)).map_err(|e| format!("{name}: {e}"))
}

/// The three repository digests the lock records: `(closure, recipe, copied)`.
///
/// # Errors
/// Returns the unreadable file's message.
pub fn input_digests(root: &Path) -> Result<(String, String, String), String> {
    let closure = digest(&[&read(root, "firmware/closure.txt")?]);
    let recipe =
        digest(&[&read(root, "firmware/recipe/build.sh")?, &read(root, "firmware/host/Makefile.v2")?]);
    let copied = digest(&[&read(root, "firmware/provenance.json")?]);
    Ok((closure, recipe, copied))
}

/// Compares the lock with the repository and the build record; returns one line per mismatching field.
#[must_use]
pub fn mismatches(lock: &FirmwareLock, root: &Path, record: Option<&BuildRecord>) -> Vec<String> {
    let mut out = Vec::new();
    match input_digests(root) {
        Ok((closure, recipe, copied)) => {
            for (field, locked, actual) in [
                ("inputs.closure_sha256", &lock.inputs.closure_sha256, closure),
                ("inputs.recipe_sha256", &lock.inputs.recipe_sha256, recipe),
                ("inputs.copied_sha256", &lock.inputs.copied_sha256, copied),
            ] {
                if locked != &actual {
                    out.push(format!("{field}: lock has '{locked}', repository gives {actual}"));
                }
            }
        }
        Err(error) => out.push(error),
    }
    if let Some(record) = record {
        if lock.smoothiev2.staged_inventory_sha256 != record.staged_inventory_sha256 {
            out.push(format!(
                "smoothiev2.staged_inventory_sha256: lock has '{}', build record has '{}'",
                lock.smoothiev2.staged_inventory_sha256, record.staged_inventory_sha256
            ));
        }
        if !lock.gate.binary_sha256.is_empty() && lock.gate.binary_sha256 != record.binary_sha256 {
            out.push(format!(
                "gate.binary_sha256: lock has '{}', build record has '{}'",
                lock.gate.binary_sha256, record.binary_sha256
            ));
        }
        if lock.smoothiev2.commit != record.smoothiev2_commit {
            out.push("smoothiev2.commit: build record was built from another commit".into());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree(dir: &Path) {
        for (name, text) in [
            ("firmware/closure.txt", "a\nb\n"),
            ("firmware/recipe/build.sh", "#!/bin/sh\n"),
            ("firmware/host/Makefile.v2", "all:\n"),
            ("firmware/provenance.json", "{}"),
        ] {
            let path = dir.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
    }

    fn lock_for(dir: &Path) -> FirmwareLock {
        let (closure, recipe, copied) = input_digests(dir).unwrap();
        let text = format!(
            "format = 1\n[smoothiev2]\nurl = \"u\"\ncommit = \"c\"\nstaged_inventory_sha256 = \"s\"\n[freertos_kernel]\nurl = \"u\"\ncommit = \"d\"\n[inputs]\nclosure_sha256 = \"{closure}\"\nrecipe_sha256 = \"{recipe}\"\ncopied_sha256 = \"{copied}\"\n[gate]\nbinary_sha256 = \"bin\"\n"
        );
        FirmwareLock::parse(&text).unwrap()
    }

    fn record() -> BuildRecord {
        BuildRecord {
            smoothiev2_commit: "c".into(),
            binary_sha256: "bin".into(),
            toolchain: String::new(),
            job_id: String::new(),
            staged_inventory_sha256: "s".into(),
        }
    }

    #[test]
    fn matching_tree_has_no_mismatch_and_each_change_names_its_field() {
        let dir = std::env::temp_dir().join(format!("sb-lockcheck-{}", std::process::id()));
        tree(&dir);
        let lock = lock_for(&dir);
        assert!(mismatches(&lock, &dir, Some(&record())).is_empty());
        std::fs::write(dir.join("firmware/closure.txt"), "a\nb\nc\n").unwrap();
        assert!(mismatches(&lock, &dir, None).iter().any(|m| m.starts_with("inputs.closure_sha256")));
        std::fs::write(dir.join("firmware/closure.txt"), "a\nb\n").unwrap();
        std::fs::write(dir.join("firmware/host/Makefile.v2"), "all:\n\t@true\n").unwrap();
        assert!(mismatches(&lock, &dir, None).iter().any(|m| m.starts_with("inputs.recipe_sha256")));
        std::fs::write(dir.join("firmware/host/Makefile.v2"), "all:\n").unwrap();
        std::fs::write(dir.join("firmware/provenance.json"), "{ }").unwrap();
        assert!(mismatches(&lock, &dir, None).iter().any(|m| m.starts_with("inputs.copied_sha256")));
        std::fs::write(dir.join("firmware/provenance.json"), "{}").unwrap();
        let mut other = record();
        other.staged_inventory_sha256 = "x".into();
        assert!(mismatches(&lock, &dir, Some(&other))
            .iter()
            .any(|m| m.starts_with("smoothiev2.staged_inventory_sha256")));
        other = record();
        other.binary_sha256 = "y".into();
        assert!(mismatches(&lock, &dir, Some(&other)).iter().any(|m| m.starts_with("gate.binary_sha256")));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
