//! Acknowledged warnings of a board (spec 08 8.9): kept per code until the findings of that code change. The file
//! lives in the board's folder, outside its SD card.
use bench_config::check::{CompatibilityReport, Finding};
use bench_config::smoothie::{hex, sha256};
use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

const FILE: &str = "acknowledged.json";

/// Code to the fingerprint of the findings that were acknowledged.
type Stored = BTreeMap<String, String>;

fn path(board_dir: &Path) -> PathBuf {
    board_dir.join(FILE)
}

fn read(board_dir: &Path) -> io::Result<Stored> {
    match std::fs::read(path(board_dir)) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(io::Error::other),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Stored::new()),
        Err(e) => Err(e),
    }
}

/// Identifies the values behind the findings of `code`.
fn fingerprint(findings: &[Finding], code: &str) -> String {
    let mut lines: Vec<String> = findings
        .iter()
        .filter(|f| f.code == code)
        .map(|f| format!("{}\n{}", f.finding_id, f.message))
        .collect();
    lines.sort();
    hex(&sha256(lines.join("\n").as_bytes()))
}

/// Sets `acknowledged` on the findings whose stored fingerprint still matches.
///
/// # Errors
/// The file cannot be read.
pub fn apply(board_dir: &Path, report: &mut CompatibilityReport) -> io::Result<()> {
    let stored = read(board_dir)?;
    // One fingerprint per distinct code (it hashes every finding of the code).
    let mut current: Vec<&'static str> = Vec::new();
    let mut seen: Vec<&'static str> = Vec::new();
    for code in report.findings.iter().map(|f| f.code) {
        if seen.contains(&code) {
            continue;
        }
        seen.push(code);
        if stored.get(code).is_some_and(|f| *f == fingerprint(&report.findings, code)) {
            current.push(code);
        }
    }
    for finding in &mut report.findings {
        finding.acknowledged = finding.acknowledgeable && current.contains(&finding.code);
    }
    Ok(())
}

/// Stores the acknowledgement of `codes` as the report shows them now.
///
/// # Errors
/// The file cannot be read or written.
pub fn store(board_dir: &Path, report: &CompatibilityReport, codes: &[String]) -> io::Result<()> {
    let mut stored = read(board_dir)?;
    for code in codes {
        stored.insert(code.clone(), fingerprint(&report.findings, code));
    }
    let bytes = serde_json::to_vec_pretty(&stored).map_err(io::Error::other)?;
    let temporary = board_dir.join(format!("{FILE}.tmp"));
    std::fs::write(&temporary, bytes)?;
    std::fs::rename(temporary, path(board_dir))
}
