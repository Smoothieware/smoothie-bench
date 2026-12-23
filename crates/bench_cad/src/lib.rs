//! Offline assembly worker supervision. This crate never runs on a simulation tick.
use serde::Deserialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::Path;
use std::process::Command;

const FILES: [&str; 5] = [
    "assembly.step",
    "assembly.map.toml",
    "cache/assembly.glb",
    "cache/assembly.medium.glb",
    "cache/assembly.coarse.glb",
];

#[derive(Deserialize)]
struct Artwork {
    revision: String,
    files: BTreeMap<String, String>,
    occurrences: usize,
}

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

fn verify(root: &Path, report: &Artwork, count: usize) -> io::Result<()> {
    if report.revision.len() != 64 || !report.revision.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err(invalid("invalid assembly revision"));
    }
    let revision = root.join(&report.revision);
    if report.files.len() != FILES.len() || count == 0 || count != report.occurrences {
        return Err(invalid("incomplete assembly"));
    }
    if !revision.symlink_metadata()?.is_dir() || !revision.join("cache").symlink_metadata()?.is_dir() {
        return Err(invalid("invalid assembly directory"));
    }
    for name in FILES {
        let path = revision.join(name);
        let metadata = path.symlink_metadata()?;
        if !metadata.is_file() || !(1..=256 << 20).contains(&metadata.len()) {
            return Err(invalid(format!("invalid asset {name}")));
        }
        let mut hash = Sha256::new();
        io::copy(&mut File::open(path)?.take(metadata.len()), &mut hash)?;
        let digest = format!("{:x}", hash.finalize());
        if report.files.get(name) != Some(&digest) {
            return Err(invalid(format!("digest mismatch for {name}")));
        }
    }
    Ok(())
}

/// Build or reuse a STEP assembly and verify every file against the conversion report.
/// The caller supplies the trusted worker installation and a private output directory.
pub fn construct(worker: &Path, root: &Path, pose: &Value) -> io::Result<Value> {
    let links = pose["links"].as_object().ok_or_else(|| invalid("missing links"))?;
    let count = links.values().try_fold(0usize, |total, list| {
        let entries = list.as_array().ok_or_else(|| invalid("missing visuals"))?;
        Ok::<_, io::Error>(total + entries.len())
    })?;
    let bytes = serde_json::to_vec(pose)?;
    if bytes.len() > 16 << 20 || !(1..=10_000).contains(&count) {
        return Err(invalid("assembly outside worker limits"));
    }
    let mut input = tempfile::tempfile()?;
    input.write_all(&bytes)?;
    std::io::Seek::rewind(&mut input)?;
    let result = Command::new("timeout")
        .args(["--kill-after=5", "210", "python3", "-B"])
        .arg(worker.canonicalize()?)
        .arg("build")
        .arg(root)
        .stdin(input)
        .output()?;
    if !result.status.success() {
        let diagnostic = String::from_utf8_lossy(&result.stdout);
        let stderr = String::from_utf8_lossy(&result.stderr);
        return Err(invalid(format!("CAD worker {}: {diagnostic} {stderr}", result.status)));
    }
    let response: Value = serde_json::from_slice(&result.stdout)?;
    let report: Artwork = serde_json::from_value(response.clone())?;
    verify(root, &report, count)?;
    Ok(response)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn check_every_level_before_accepting_a_revision() {
        let root = tempfile::tempdir().unwrap();
        let revision = "a".repeat(64);
        let folder = root.path().join(&revision);
        fs::create_dir_all(folder.join("cache")).unwrap();
        let mut files = BTreeMap::new();
        for name in FILES {
            fs::write(folder.join(name), name).unwrap();
            files.insert(name.to_owned(), format!("{:x}", Sha256::digest(name.as_bytes())));
        }
        let report = Artwork { revision, files, occurrences: 1 };
        verify(root.path(), &report, 1).unwrap();
        assert!(verify(root.path(), &report, 2).is_err());
        fs::write(folder.join("cache/assembly.coarse.glb"), "changed").unwrap();
        assert!(verify(root.path(), &report, 1).is_err());
    }
}
