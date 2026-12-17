//! Lossless edits of a `config.ini` line model (spec 08 8.10.1). Untouched lines stay byte-identical; new lines
//! use the file's line ending; values are written in the section's `=` alignment when one is detectable.
use super::keys;
use super::reader::{c_trim, ConfigDocument, LineKind};
use serde::{Deserialize, Serialize};
use std::fmt::Write as _;
use ts_rs::TS;

/// One edit of a `config.ini`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "op", rename_all = "snake_case")]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub enum ConfigEdit {
    /// Replaces the value on the effective line of `key` (`inst.sub` allowed), or appends the key to the first
    /// block of `section` (adding the section when absent).
    SetKey {
        /// Section name.
        section: String,
        /// Key (`enable` or `minx.pin`).
        key: String,
        /// New value.
        value: String,
    },
    /// Adds entries to the first block of `section` (adding the section when absent).
    AppendEntries {
        /// Section name.
        section: String,
        /// Key and value pairs.
        entries: Vec<(String, String)>,
    },
    /// Adds a new section after the last one; when the section exists the entries go to its first block instead,
    /// because the firmware ignores a second block.
    AddSection {
        /// Section name.
        section: String,
        /// Key and value pairs.
        entries: Vec<(String, String)>,
    },
    /// Prefixes `# ` to the effective line of `key`.
    CommentOutKey {
        /// Section name.
        section: String,
        /// Key.
        key: String,
    },
    /// Comments out every non-comment line of every block of a bench-recognised section.
    RemoveSection {
        /// Section name.
        section: String,
    },
}

/// Why an edit cannot be applied.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EditError {
    /// `CommentOutKey` on a key the firmware does not read.
    #[error("[{section}] has no effective `{key}`")]
    KeyNotFound {
        /// Section.
        section: String,
        /// Key.
        key: String,
    },
    /// `RemoveSection` on a section the bench does not recognise, or that is absent.
    #[error("[{0}] cannot be removed (absent or not recognised by the bench)")]
    SectionNotRemovable(String),
    /// A key, value or section that would not survive a re-read (contains `#`, `=`, a line break or `]`).
    #[error("`{0}` cannot be written to config.ini")]
    InvalidText(String),
}

/// Applies `edits` in order and returns the new file bytes.
///
/// # Errors
/// Returns the first edit that cannot be applied; nothing is written then.
pub fn apply_edits(document: &ConfigDocument, edits: &[ConfigEdit]) -> Result<Vec<u8>, EditError> {
    // The input document is borrowed until the first edit produces a new one (no up-front clone).
    let mut current: Option<ConfigDocument> = None;
    for edit in edits {
        let bytes = apply_edit(current.as_ref().unwrap_or(document), edit)?;
        current = Some(ConfigDocument::parse(&bytes));
    }
    Ok(current.as_ref().unwrap_or(document).to_bytes())
}

fn check_text(text: &str, extra: &[char]) -> Result<(), EditError> {
    let bad = text.contains(['#', '\n', '\r']) || text.contains(extra) || c_trim(text) != text;
    if bad {
        return Err(EditError::InvalidText(text.to_owned()));
    }
    Ok(())
}

/// Index of the effective line of `key` in `section`.
fn effective_line(document: &ConfigDocument, section: &str, key: &str) -> Option<usize> {
    let sub = key.split_once('.');
    document.effective_entry_lines(section).into_iter().rev().find(|index| {
        document.lines[*index].entry().is_some_and(|entry| {
            entry.key == key
                || sub.is_some_and(|(instance, sub_key)| {
                    entry.instance.as_deref() == Some(instance) && entry.sub_key.as_deref() == Some(sub_key)
                })
        })
    })
}

fn apply_edit(document: &ConfigDocument, edit: &ConfigEdit) -> Result<Vec<u8>, EditError> {
    // Appends rebuild the line list themselves, so only the in-place edits clone it here.
    let set_index = match edit {
        ConfigEdit::SetKey { section, key, value } => {
            check_text(value, &[])?;
            match effective_line(document, section, key) {
                Some(index) => Some(index),
                None => return append(document, section, &[(key.clone(), value.clone())]),
            }
        }
        ConfigEdit::AppendEntries { section, entries } | ConfigEdit::AddSection { section, entries } => {
            return append(document, section, entries);
        }
        _ => None,
    };
    let mut lines: Vec<Vec<u8>> = document.lines.iter().map(|line| line.raw.clone()).collect();
    match edit {
        ConfigEdit::SetKey { value, .. } => {
            if let Some(index) = set_index {
                lines[index] = replace_value(&lines[index], value);
            }
        }
        ConfigEdit::AppendEntries { .. } | ConfigEdit::AddSection { .. } => {}
        ConfigEdit::CommentOutKey { section, key } => {
            let index = effective_line(document, section, key)
                .ok_or_else(|| EditError::KeyNotFound { section: section.clone(), key: key.clone() })?;
            lines[index].splice(0..0, b"# ".iter().copied());
        }
        ConfigEdit::RemoveSection { section } => {
            if !keys::is_recognised(section) || !document.has_section(section) {
                return Err(EditError::SectionNotRemovable(section.clone()));
            }
            for block in document.sections.iter().filter(|s| &s.name == section) {
                for index in block.line_range.clone() {
                    if !matches!(document.lines[index].kind, LineKind::Blank | LineKind::Comment) {
                        lines[index].splice(0..0, b"# ".iter().copied());
                    }
                }
            }
        }
    }
    Ok(lines.concat())
}

/// Replaces the value bytes of an entry line, keeping the key text, spacing and trailing comment.
fn replace_value(raw: &[u8], value: &str) -> Vec<u8> {
    let eq = raw.iter().position(|b| *b == b'=').unwrap_or(raw.len());
    let after = &raw[eq + 1..];
    let start = eq + 1 + after.iter().take_while(|b| **b == b' ' || **b == b'\t').count();
    let end_of_content = raw.len() - raw.iter().rev().take_while(|b| **b == b'\n' || **b == b'\r').count();
    let end_of_value =
        raw[start..end_of_content].iter().position(|b| *b == b'#').map_or(end_of_content, |p| start + p);
    let value_end = start + raw[start..end_of_value].len()
        - raw[start..end_of_value].iter().rev().take_while(|b| b.is_ascii_whitespace()).count();
    let mut out = raw[..start].to_vec();
    out.extend_from_slice(value.as_bytes());
    if raw.get(value_end) == Some(&b'#') {
        out.push(b' ');
    }
    out.extend_from_slice(&raw[value_end..]);
    out
}

/// Column of `=` shared by every entry of the block, when there are at least two entries.
fn aligned_column(document: &ConfigDocument, block: usize) -> Option<usize> {
    let columns: Vec<usize> = document.sections[block]
        .entries
        .iter()
        .filter_map(|index| document.lines[*index].content().iter().position(|b| *b == b'='))
        .collect();
    let first = *columns.first()?;
    (columns.len() >= 2 && columns.iter().all(|c| *c == first)).then_some(first)
}

fn format_entry(key: &str, value: &str, column: Option<usize>) -> String {
    match column {
        Some(column) if key.len() < column => format!("{key:<column$}= {value}"),
        _ => format!("{key} = {value}"),
    }
}

/// Appends entries to the first block of `section`, or adds the section at the end.
fn append(
    document: &ConfigDocument,
    section: &str,
    entries: &[(String, String)],
) -> Result<Vec<u8>, EditError> {
    check_text(section, &[']'])?;
    for (key, value) in entries {
        check_text(key, &['='])?;
        check_text(value, &[])?;
    }
    let ending = document.line_ending.as_str();
    let mut lines: Vec<Vec<u8>> = document.lines.iter().map(|line| line.raw.clone()).collect();
    if let Some(block) = document.sections.iter().position(|s| s.name == section) {
        let column = aligned_column(document, block);
        let range = &document.sections[block].line_range;
        let after = document.sections[block].entries.last().copied().unwrap_or(range.start);
        ensure_terminated(&mut lines[after], ending);
        let mut text = String::new();
        for (key, value) in entries {
            let _ = write!(text, "{}{ending}", format_entry(key, value, column));
        }
        lines.insert(after + 1, text.into_bytes());
        return Ok(lines.concat());
    }
    let mut text = String::new();
    if let Some(last) = lines.last_mut() {
        ensure_terminated(last, ending);
        if !document.lines.last().is_some_and(|line| matches!(line.kind, LineKind::Blank)) {
            text.push_str(ending);
        }
    }
    let _ = write!(text, "[{section}]{ending}");
    for (key, value) in entries {
        let _ = write!(text, "{}{ending}", format_entry(key, value, None));
    }
    lines.push(text.into_bytes());
    Ok(lines.concat())
}

fn ensure_terminated(line: &mut Vec<u8>, ending: &str) {
    if !line.ends_with(b"\n") {
        line.extend_from_slice(ending.as_bytes());
    }
}
