//! The `config.ini` every suggested fix would give (spec 06 section 6.6.5, `config/diff`).
use super::api::{ConfigComparison, SectionHunk, SectionHunkKind};
use super::{CompatibilityReport, Suggestion};
use crate::diff::unified_diff;
use crate::smoothie::{apply_edits, ConfigDocument, ConfigEdit, EditError};

/// The first config edit of each finding, one per key.
fn wanted(report: &CompatibilityReport) -> Vec<ConfigEdit> {
    let mut seen: Vec<(String, String)> = Vec::new();
    let mut edits = Vec::new();
    let suggested = report.findings.iter().filter_map(|finding| {
        finding.suggestions.iter().find_map(|s| match s {
            Suggestion::EditConfig { edits, .. } => Some(edits),
            _ => None,
        })
    });
    for edit in suggested.flatten() {
        if let ConfigEdit::SetKey { section, key, .. } = edit {
            let name = (section.clone(), key.clone());
            if seen.contains(&name) {
                continue;
            }
            seen.push(name);
        }
        edits.push(edit.clone());
    }
    edits
}

fn hunks(document: &ConfigDocument, edits: &[ConfigEdit]) -> Vec<SectionHunk> {
    let mut out: Vec<SectionHunk> = Vec::new();
    let mut push = |section: &str, kind: SectionHunkKind, line: String| match out
        .iter_mut()
        .find(|h| h.section == section && h.kind == kind)
    {
        Some(hunk) => hunk.lines.push(line),
        None => out.push(SectionHunk { section: section.to_owned(), kind, lines: vec![line] }),
    };
    for edit in edits {
        match edit {
            ConfigEdit::SetKey { section, key, value } => match document.value(section, key) {
                Some(found) if found.value == *value => {}
                found => {
                    let kind = if found.is_some() { SectionHunkKind::Change } else { SectionHunkKind::Add };
                    push(section, kind, format!("{key} = {value}"));
                }
            },
            ConfigEdit::AppendEntries { section, entries } | ConfigEdit::AddSection { section, entries } => {
                for (key, value) in entries {
                    push(section, SectionHunkKind::Add, format!("{key} = {value}"));
                }
            }
            ConfigEdit::CommentOutKey { section, key } => {
                push(section, SectionHunkKind::Remove, key.clone());
            }
            ConfigEdit::RemoveSection { section } => {
                push(section, SectionHunkKind::Remove, format!("[{section}]"));
            }
        }
    }
    out
}

/// Compares `current` (the card's file) with the report's suggested edits applied to it.
///
/// # Errors
/// An edit that does not apply to the file.
pub fn compare(
    current: Option<&[u8]>,
    generated: Option<&str>,
    report: &CompatibilityReport,
) -> Result<ConfigComparison, EditError> {
    // Without a file there is nothing to edit: what is required is the generated file.
    let (current, generated) = match current {
        Some(bytes) => (bytes, None),
        None => (&[][..], generated),
    };
    let document = ConfigDocument::parse(current);
    let edits = if generated.is_some() { Vec::new() } else { wanted(report) };
    let required = match generated {
        Some(text) => text.as_bytes().to_vec(),
        None => apply_edits(&document, &edits)?,
    };
    let current_text = String::from_utf8_lossy(current).into_owned();
    let required_text = String::from_utf8_lossy(&required).into_owned();
    Ok(ConfigComparison {
        unified_diff: unified_diff("config.ini", &current_text, &required_text),
        hunks: hunks(&document, &edits),
        current_text,
        required_text,
    })
}
