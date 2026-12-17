//! `ConfigDocument`: the line model of a SmoothieV2 `config.ini` with the effective values computed exactly as
//! `Firmware/src/ConfigReader.cpp` (SmoothieV2 `e9eef522`) computes them (spec 08 8.3, 8.4).
//!
//! Reader rules copied from the source:
//! - each line (split at `\n`) is trimmed with C `isspace` (space, `\t`, `\n`, `\v`, `\f`, `\r`); empty lines and
//!   lines starting with `#` are skipped; elsewhere everything from the first `#` is stripped, **without** a second
//!   trim;
//! - the stripped text must be at least 3 bytes long; a header starts with `[` and its name is the raw text up to
//!   the first `]` (untrimmed, case sensitive, text after `]` ignored); a `[` line without `]` is not a header;
//! - an entry splits at the first `=`, key and value trimmed; in sub-section reads the line must be at least 5
//!   bytes and its first `.` must come before the `=` (`minx.pin = PD0` is instance `minx`, key `pin`);
//! - a section is read from its first header up to the next header with a **different** name, so adjacent blocks
//!   with the same header merge while a later block after another header is ignored (shadowed);
//! - within the read range the last occurrence of a key wins; booleans are exactly `true`, `t` or `1`.
//!
//! Every line keeps its raw bytes including its `\n`, so serialising is concatenation and `parse -> serialise` is
//! the identity on any input, including invalid UTF-8 (such a line is `Ignored` with `CFG_P001`).
use super::keys;
use crate::finding::FindingSeverity;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::ops::Range;

/// Largest `config.ini` the bench reads (spec 08 8.16).
pub const MAX_CONFIG_BYTES: usize = 1024 * 1024;
/// Longest line the bench parses; longer lines are kept verbatim with `CFG_P001`.
pub const MAX_LINE_BYTES: usize = 4096;

macro_rules! parse_codes {
    ($( $ident:ident = $code:literal, $severity:ident; )*) => {
        $( #[doc = $code] pub const $ident: &str = $code; )*
        /// Every parse diagnostic code with its severity (spec 08 8.4.1).
        pub const PARSE_CODES: &[(&str, FindingSeverity)] = &[ $( ($code, FindingSeverity::$severity) ),* ];
    };
}

parse_codes! {
    CFG_P001 = "CFG_P001", Warning;
    CFG_P002 = "CFG_P002", Warning;
    CFG_P003 = "CFG_P003", Warning;
    CFG_P004 = "CFG_P004", Error;
    CFG_P005 = "CFG_P005", Warning;
    CFG_P006 = "CFG_P006", Info;
    CFG_P007 = "CFG_P007", Warning;
    CFG_P008 = "CFG_P008", Warning;
}

/// Line ending style of a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LineEnding {
    /// `\n` (also the choice for files without any line break).
    Lf,
    /// `\r\n`, only when every terminated line had it.
    CrLf,
}

impl LineEnding {
    /// The bytes written after a new line.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Lf => "\n",
            Self::CrLf => "\r\n",
        }
    }
}

/// A key = value line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ConfigEntry {
    /// Key as the plain-section reader sees it (`minx.pin`).
    pub key: String,
    /// Sub-section instance (`minx`) when the line qualifies for sub-section reads.
    pub instance: Option<String>,
    /// Key inside the instance (`pin`).
    pub sub_key: Option<String>,
    /// Trimmed value without the comment.
    pub value: String,
    /// Trailing comment from the first `#`.
    pub comment: Option<String>,
    /// Block (index into [`ConfigDocument::sections`]) the entry belongs to; `None` before the first header.
    pub section_index: Option<usize>,
}

/// What a line is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LineKind {
    /// Empty after trimming.
    Blank,
    /// Starts with `#` after trimming.
    Comment,
    /// `[name]`.
    SectionHeader {
        /// Raw text between `[` and the first `]`.
        name: String,
        /// The `[a.b = c]` quirk: `get_sub_sections` also splits the header line itself as an entry.
        sub_entry: Option<(String, String, String)>,
    },
    /// `key = value`.
    Entry(ConfigEntry),
    /// Shorter than 3 bytes, no `=` and not a header, undecodable or too long: kept verbatim.
    Ignored,
}

/// One physical line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ConfigLine {
    /// Raw bytes including the terminating `\n` when present.
    pub raw: Vec<u8>,
    /// Classification.
    pub kind: LineKind,
}

impl ConfigLine {
    /// Raw bytes without the terminating `\n`.
    #[must_use]
    pub fn content(&self) -> &[u8] {
        self.raw.strip_suffix(b"\n").unwrap_or(&self.raw)
    }

    /// The entry when the line is one.
    #[must_use]
    pub fn entry(&self) -> Option<&ConfigEntry> {
        match &self.kind {
            LineKind::Entry(entry) => Some(entry),
            _ => None,
        }
    }
}

/// One block of a section: a header and the lines up to the next header.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ConfigSection {
    /// Header name.
    pub name: String,
    /// Line indices (0-based) from the header to the line before the next header.
    pub line_range: Range<usize>,
    /// Line indices of the block's entries.
    pub entries: Vec<usize>,
    /// A later block with the same name after another header: the firmware never reads it.
    pub shadowed: bool,
}

/// A parse-level finding.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ConfigDiagnostic {
    /// 1-based line number (0: the whole file).
    pub line: usize,
    /// Stable code (`CFG_P003`).
    pub code: &'static str,
    /// Severity of the code.
    pub severity: FindingSeverity,
    /// Explanation.
    pub message: String,
}

impl ConfigDiagnostic {
    /// A diagnostic with the severity of its code.
    #[must_use]
    pub fn new(line: usize, code: &'static str, message: impl Into<String>) -> Self {
        let severity =
            PARSE_CODES.iter().find(|(known, _)| *known == code).map_or(FindingSeverity::Error, |(_, s)| *s);
        Self { line, code, severity, message: message.into() }
    }
}

/// An effective value with its 1-based line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Located {
    /// The value text.
    pub value: String,
    /// 1-based line it came from.
    pub line: usize,
}

/// Effective values of one plain section (`get_section`).
pub type SectionMap = BTreeMap<String, Located>;
/// Effective values of a sub-section section (`get_sub_sections`): instance, then key.
pub type SubSectionMap = BTreeMap<String, SectionMap>;

/// A parsed `config.ini`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ConfigDocument {
    /// sha256 of the raw bytes.
    pub source_hash: [u8; 32],
    /// Line ending used for new lines.
    pub line_ending: LineEnding,
    /// Every line in file order.
    pub lines: Vec<ConfigLine>,
    /// Every block in file order (duplicate headers kept, later ones flagged `shadowed`).
    pub sections: Vec<ConfigSection>,
    /// Parse diagnostics sorted by line.
    pub diagnostics: Vec<ConfigDiagnostic>,
}

/// C `isspace` in the "C" locale.
fn is_c_space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r')
}

/// `stringutils::trim`.
pub(crate) fn c_trim(text: &str) -> &str {
    text.trim_matches(|c: char| c.is_ascii() && is_c_space(c as u8))
}

/// `extract_sub_key_value`: instance, key and value when the stripped line qualifies.
fn split_sub(stripped: &str) -> Option<(String, String, String)> {
    if stripped.len() < 5 {
        return None;
    }
    let eq = stripped.find('=')?;
    let dot = stripped.find('.')?;
    (dot < eq).then(|| {
        (
            c_trim(&stripped[..dot]).to_owned(),
            c_trim(&stripped[dot + 1..eq]).to_owned(),
            c_trim(&stripped[eq + 1..]).to_owned(),
        )
    })
}

/// Classifies one line's content; pushes diagnostics with the 1-based `number`.
fn classify(content: &[u8], number: usize, out: &mut Vec<ConfigDiagnostic>) -> LineKind {
    if content.len() > MAX_LINE_BYTES {
        out.push(ConfigDiagnostic::new(number, CFG_P001, format!("line longer than {MAX_LINE_BYTES} bytes")));
        return LineKind::Ignored;
    }
    let Ok(text) = std::str::from_utf8(content) else {
        out.push(ConfigDiagnostic::new(number, CFG_P001, "line is not valid UTF-8"));
        return LineKind::Ignored;
    };
    let trimmed = c_trim(text);
    if trimmed.is_empty() {
        return LineKind::Blank;
    }
    if trimmed.starts_with('#') {
        return LineKind::Comment;
    }
    let (stripped, comment) = match trimmed.find('#') {
        Some(at) => (&trimmed[..at], Some(trimmed[at..].to_owned())),
        None => (trimmed, None),
    };
    if stripped.len() < 3 {
        out.push(ConfigDiagnostic::new(number, CFG_P001, "line shorter than 3 characters is ignored"));
        return LineKind::Ignored;
    }
    let mut unclosed = false;
    if stripped.starts_with('[') {
        if let Some(end) = stripped.find(']') {
            return LineKind::SectionHeader {
                name: stripped[1..end].to_owned(),
                sub_entry: split_sub(stripped),
            };
        }
        unclosed = true;
        out.push(ConfigDiagnostic::new(number, CFG_P007, "`[` without `]`: not a section header"));
    }
    let Some(eq) = stripped.find('=') else {
        if !unclosed {
            out.push(ConfigDiagnostic::new(number, CFG_P001, "neither a section header nor `key = value`"));
        }
        return LineKind::Ignored;
    };
    let sub = split_sub(stripped);
    LineKind::Entry(ConfigEntry {
        key: c_trim(&stripped[..eq]).to_owned(),
        instance: sub.as_ref().map(|(instance, _, _)| instance.clone()),
        sub_key: sub.map(|(_, key, _)| key),
        value: c_trim(&stripped[eq + 1..]).to_owned(),
        comment,
        section_index: None,
    })
}

/// sha256 of `bytes`.
#[must_use]
pub fn sha256(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

/// Lower-case hex of a hash.
#[must_use]
pub fn hex(hash: &[u8; 32]) -> String {
    use std::fmt::Write;
    hash.iter().fold(String::with_capacity(64), |mut out, byte| {
        let _ = write!(out, "{byte:02x}");
        out
    })
}

impl ConfigDocument {
    /// Parses `bytes`; never fails and never panics.
    #[must_use]
    pub fn parse(bytes: &[u8]) -> Self {
        let mut diagnostics = Vec::new();
        let mut lines = Vec::new();
        let mut sections: Vec<ConfigSection> = Vec::new();
        let (mut terminated, mut crlf) = (0_usize, 0_usize);
        for (index, raw) in bytes.split_inclusive(|byte| *byte == b'\n').enumerate() {
            let content = raw.strip_suffix(b"\n").unwrap_or(raw);
            if raw.len() != content.len() {
                terminated += 1;
                crlf += usize::from(content.ends_with(b"\r"));
            }
            let mut kind = classify(content, index + 1, &mut diagnostics);
            match &mut kind {
                LineKind::SectionHeader { name, .. } => {
                    if let Some(last) = sections.last_mut() {
                        last.line_range.end = index;
                    }
                    sections.push(ConfigSection {
                        name: name.clone(),
                        line_range: index..index + 1,
                        entries: Vec::new(),
                        shadowed: false,
                    });
                }
                LineKind::Entry(entry) => {
                    entry.section_index = sections.len().checked_sub(1);
                    if let Some(last) = sections.last_mut() {
                        last.entries.push(index);
                    }
                }
                _ => {}
            }
            lines.push(ConfigLine { raw: raw.to_vec(), kind });
        }
        if let Some(last) = sections.last_mut() {
            last.line_range.end = lines.len();
        }
        let line_ending =
            if terminated > 0 && crlf == terminated { LineEnding::CrLf } else { LineEnding::Lf };
        let mut document = Self { source_hash: sha256(bytes), line_ending, lines, sections, diagnostics };
        document.flag_shadowed_and_duplicates();
        let mut key_findings = keys::check_document(&document);
        document.diagnostics.append(&mut key_findings);
        document.diagnostics.sort_by_key(|d| d.line);
        document
    }

    /// Parses UTF-8 text.
    #[must_use]
    pub fn parse_str(text: &str) -> Self {
        Self::parse(text.as_bytes())
    }

    /// The file bytes (concatenation of every line's raw bytes).
    #[must_use]
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.lines.iter().map(|line| line.raw.len()).sum());
        for line in &self.lines {
            out.extend_from_slice(&line.raw);
        }
        out
    }

    /// `CFG_P008` for shadowed blocks and `CFG_P003` for duplicate keys in each effective range.
    fn flag_shadowed_and_duplicates(&mut self) {
        // A block is read when it is the first of its name or directly follows a read block of the same name.
        let mut shadowed: Vec<usize> = Vec::new();
        {
            let mut seen: std::collections::HashSet<&str> = std::collections::HashSet::new();
            let mut previous_read = false;
            for (index, section) in self.sections.iter().enumerate() {
                let first = seen.insert(section.name.as_str());
                let read = first || (index > 0 && previous_read && self.sections[index - 1].name == section.name);
                if !read {
                    shadowed.push(index);
                }
                previous_read = read;
            }
        }
        for index in shadowed {
            let section = &mut self.sections[index];
            section.shadowed = true;
            self.diagnostics.push(ConfigDiagnostic::new(
                section.line_range.start + 1,
                CFG_P008,
                format!("duplicate section [{}]: the firmware reads only the first block", section.name),
            ));
        }
        let names: Vec<String> = self.section_names().into_iter().map(str::to_owned).collect();
        for name in names {
            let mut keys: BTreeMap<&str, usize> = BTreeMap::new();
            for index in self.effective_entry_lines(&name) {
                let Some(entry) = self.lines[index].entry() else { continue };
                if let Some(first) = keys.insert(&entry.key, index + 1) {
                    self.diagnostics.push(ConfigDiagnostic::new(
                        index + 1,
                        CFG_P003,
                        format!("[{name}] `{}` repeats line {first}; the last one wins", entry.key),
                    ));
                }
            }
        }
    }

    /// Distinct section names in order of first appearance.
    #[must_use]
    pub fn section_names(&self) -> Vec<&str> {
        let mut names: Vec<&str> = Vec::new();
        let mut seen: std::collections::HashSet<&str> = std::collections::HashSet::new();
        for section in &self.sections {
            if seen.insert(section.name.as_str()) {
                names.push(&section.name);
            }
        }
        names
    }

    /// Whether a header `[name]` exists.
    #[must_use]
    pub fn has_section(&self, name: &str) -> bool {
        self.sections.iter().any(|s| s.name == name)
    }

    /// Indices of the blocks the firmware reads for `name`: the first block and the blocks directly after it
    /// with the same header.
    #[must_use]
    pub fn effective_blocks(&self, name: &str) -> Range<usize> {
        let Some(first) = self.sections.iter().position(|s| s.name == name) else {
            return 0..0;
        };
        let count = self.sections[first..].iter().take_while(|s| s.name == name).count();
        first..first + count
    }

    /// Line indices (0-based) of the entries the firmware reads for `name`, in file order.
    #[must_use]
    pub fn effective_entry_lines(&self, name: &str) -> Vec<usize> {
        self.effective_blocks(name).flat_map(|block| self.sections[block].entries.iter().copied()).collect()
    }

    /// `get_section`: `None` when the section is absent, else its effective key map (last occurrence wins).
    #[must_use]
    pub fn section(&self, name: &str) -> Option<SectionMap> {
        if !self.has_section(name) {
            return None;
        }
        let mut map = SectionMap::new();
        for index in self.effective_entry_lines(name) {
            if let Some(entry) = self.lines[index].entry() {
                map.insert(entry.key.clone(), Located { value: entry.value.clone(), line: index + 1 });
            }
        }
        Some(map)
    }

    /// `get_sub_sections`: instance to key map, empty when the section is absent or has no sub-keys.
    #[must_use]
    pub fn sub_sections(&self, name: &str) -> SubSectionMap {
        let mut map = SubSectionMap::new();
        for block in self.effective_blocks(name) {
            let range = self.sections[block].line_range.clone();
            for index in range {
                let triple = match &self.lines[index].kind {
                    LineKind::Entry(ConfigEntry { instance: Some(i), sub_key: Some(k), value, .. }) => {
                        Some((i, k, value))
                    }
                    LineKind::SectionHeader { sub_entry: Some((i, k, v)), .. } => Some((i, k, v)),
                    _ => None,
                };
                if let Some((instance, key, value)) = triple {
                    map.entry(instance.clone())
                        .or_default()
                        .insert(key.clone(), Located { value: value.clone(), line: index + 1 });
                }
            }
        }
        map
    }

    /// Effective value of `key` in plain section `section`.
    #[must_use]
    pub fn value(&self, section: &str, key: &str) -> Option<Located> {
        self.section(section).and_then(|mut map| map.remove(key))
    }

    /// Diagnostics with `code`.
    pub fn diagnostics_with<'a>(&'a self, code: &'a str) -> impl Iterator<Item = &'a ConfigDiagnostic> + 'a {
        self.diagnostics.iter().filter(move |d| d.code == code)
    }
}

/// `ConfigReader::get_bool` on a present value: exactly `true`, `t` or `1`.
#[must_use]
pub fn firmware_bool(value: &str) -> bool {
    matches!(value, "true" | "t" | "1")
}

/// `get_bool(map, key, default)`.
#[must_use]
pub fn get_bool(map: &SectionMap, key: &str, default: bool) -> bool {
    map.get(key).map_or(default, |located| firmware_bool(&located.value))
}
