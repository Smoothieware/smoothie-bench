//! The built-in catalogue and the validated overlay from `data_dir/catalogue`.
use crate::{validate::valid_id, CatalogueEntry};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{self, Read};
use std::path::Path;
use std::sync::{Arc, OnceLock};
use ts_rs::TS;

include!(concat!(env!("OUT_DIR"), "/catalogue_manifest.rs"));

const MAX_ENTRY_BYTES: usize = 256 * 1024;

/// One rejected built-in or user entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export_to = "../../../shared-types/generated/")]
pub struct CatalogueIssue {
    /// A path relative to the catalogue source directory.
    pub path: String,
    /// File-level or field-level diagnostic.
    pub message: String,
}

/// Versioned wire representation of the catalogue.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export_to = "../../../shared-types/generated/")]
pub struct CatalogueView {
    /// Digest of the effective entries, including workshop metadata.
    pub version: String,
    /// Searchable entries in stable id order.
    pub entries: Vec<CatalogueEntry>,
    /// Rejected user files. Built-in errors fail loading instead.
    pub warnings: Vec<CatalogueIssue>,
}

/// A validated, deterministic catalogue snapshot.
#[derive(Debug, Clone)]
pub struct Catalogue {
    view: Arc<CatalogueView>,
}

impl Catalogue {
    /// Validate the sources embedded in the binary.
    pub fn built_in() -> Result<Self, Vec<CatalogueIssue>> {
        static BUILT_IN_SNAPSHOT: OnceLock<Result<Catalogue, Vec<CatalogueIssue>>> = OnceLock::new();
        BUILT_IN_SNAPSHOT.get_or_init(Self::validate_built_in).clone()
    }

    fn validate_built_in() -> Result<Self, Vec<CatalogueIssue>> {
        let mut entries = BTreeMap::new();
        let mut issues = Vec::new();
        for (path, text) in BUILT_IN {
            match parse(path, text) {
                Ok(entry) => {
                    if entries.insert(entry.id.clone(), (entry, (*path).to_owned())).is_some() {
                        issue(&mut issues, path, "id: duplicate built-in identifier");
                    }
                }
                Err(errors) => issues.extend(errors),
            }
        }
        for (entry, path) in entries.values() {
            issues.extend(
                relation_errors(entry, &entries)
                    .into_iter()
                    .map(|message| CatalogueIssue { path: path.clone(), message }),
            );
        }
        if entries.is_empty() {
            issue(&mut issues, "catalogue", "no built-in entries");
        }
        if !issues.is_empty() {
            return Err(issues);
        }
        Ok(Self::snapshot(entries, Vec::new()))
    }

    /// Load the embedded data and overlay `data_dir/catalogue/<category>/<id>.toml`.
    /// Rejected overrides leave the previously valid built-in entry in place.
    pub fn load(data_dir: &Path) -> Result<Self, Vec<CatalogueIssue>> {
        let catalogue = Self::built_in()?;
        let mut warnings = Vec::new();
        let overrides = user_entries(&data_dir.join("catalogue"), &mut warnings);
        if overrides.is_empty() && warnings.is_empty() {
            return Ok(catalogue);
        }
        let mut entries: BTreeMap<_, _> = catalogue
            .view
            .entries
            .iter()
            .cloned()
            .map(|entry| {
                let path = format!("{}/{}.toml", entry.category.directory(), entry.id);
                (entry.id.clone(), (entry, path))
            })
            .collect();
        let mut originals = BTreeMap::new();
        let mut active = BTreeSet::new();
        for (id, (entry, path)) in overrides {
            if entries.get(&id).is_some_and(|(original, _)| entry.category != original.category) {
                issue(
                    &mut warnings,
                    &path,
                    "category: an override cannot move a built-in identifier to another category",
                );
                continue;
            }
            active.insert(id.clone());
            if let Some(original) = entries.insert(id.clone(), (entry, path)) {
                originals.insert(id, original);
            }
        }
        // Validate references against the full overlay, then remove invalid files to a fixed point
        // so an entry cannot refer to an override that was itself rejected.
        loop {
            let mut rejected = Vec::new();
            for id in &active {
                let (entry, path) = &entries[id];
                let errors = relation_errors(entry, &entries);
                if !errors.is_empty() {
                    warnings.extend(
                        errors.into_iter().map(|message| CatalogueIssue { path: path.clone(), message }),
                    );
                    rejected.push(id.clone());
                }
            }
            if rejected.is_empty() {
                break;
            }
            for id in rejected {
                active.remove(&id);
                entries.remove(&id);
                if let Some(original) = originals.remove(&id) {
                    entries.insert(id, original);
                }
            }
        }
        Ok(Self::snapshot(entries, warnings))
    }

    fn snapshot(entries: BTreeMap<String, (CatalogueEntry, String)>, warnings: Vec<CatalogueIssue>) -> Self {
        let entries: Vec<_> = entries.into_values().map(|(entry, _)| entry).collect();
        let mut hash = Sha256::new();
        // Commit to data even when it is hidden from the M6b response, so a saved design pins a
        // complete catalogue version that upcoming workshop code can reproduce.
        for entry in &entries {
            hash.update(
                serde_json::to_vec(&(entry, &entry.shop, &entry.item)).expect("catalogue data serializes"),
            );
        }
        let version = format!("{:x}", hash.finalize());
        Self { view: Arc::new(CatalogueView { version, entries, warnings }) }
    }

    /// Stable, ordered representation for the API, checker and export.
    pub fn view(&self) -> &CatalogueView {
        &self.view
    }

    /// Resolve a global catalogue identifier.
    pub fn get(&self, id: &str) -> Option<&CatalogueEntry> {
        let index = self.view.entries.binary_search_by(|entry| entry.id.as_str().cmp(id)).ok()?;
        self.view.entries.get(index)
    }
}

fn issue(issues: &mut Vec<CatalogueIssue>, path: &str, message: impl Into<String>) {
    issues.push(CatalogueIssue { path: path.to_owned(), message: message.into() });
}

fn parse(path: &str, text: &str) -> Result<CatalogueEntry, Vec<CatalogueIssue>> {
    let entry = toml::from_str::<CatalogueEntry>(text)
        .map_err(|error| vec![CatalogueIssue { path: path.to_owned(), message: error.to_string() }])?;
    let mut errors = entry.validate();
    let canonical = format!("{}/{}.toml", entry.category.directory(), entry.id);
    if path != canonical {
        errors.push(format!("id/category: expected the entry at {canonical}"));
    }
    if errors.is_empty() {
        return Ok(entry);
    }
    Err(errors.into_iter().map(|message| CatalogueIssue { path: path.to_owned(), message }).collect())
}

fn directory_entries(path: &Path, relative: &str, warnings: &mut Vec<CatalogueIssue>) -> Vec<fs::DirEntry> {
    let directory = match fs::read_dir(path) {
        Ok(directory) => directory,
        Err(error) if relative.is_empty() && error.kind() == io::ErrorKind::NotFound => return Vec::new(),
        Err(error) => {
            issue(warnings, relative, error.to_string());
            return Vec::new();
        }
    };
    let mut entries = Vec::new();
    for result in directory {
        match result {
            Ok(entry) => entries.push(entry),
            Err(error) => issue(warnings, relative, error.to_string()),
        }
    }
    entries.sort_unstable_by_key(fs::DirEntry::file_name);
    entries
}

fn user_entries(
    root: &Path,
    warnings: &mut Vec<CatalogueIssue>,
) -> BTreeMap<String, (CatalogueEntry, String)> {
    let mut entries = BTreeMap::new();
    let mut duplicates = BTreeSet::new();
    for category in directory_entries(root, "", warnings) {
        let name = category.file_name();
        let name = name.to_string_lossy();
        if !valid_id(&name) || !category.file_type().is_ok_and(|kind| kind.is_dir()) {
            continue;
        }
        for file in directory_entries(&category.path(), &name, warnings) {
            let path = file.path();
            if path.extension().is_none_or(|ext| ext != "toml") {
                continue;
            }
            let relative = format!("{name}/{}", file.file_name().to_string_lossy());
            if !file.file_type().is_ok_and(|kind| kind.is_file()) {
                issue(warnings, &relative, "expected a regular TOML file");
                continue;
            }
            if let Some(entry) = read_user_entry(&path, &relative, warnings) {
                let id = entry.id.clone();
                if entries.insert(id.clone(), (entry, relative.clone())).is_some() {
                    duplicates.insert(id);
                    issue(
                        warnings,
                        &relative,
                        "id: duplicate user identifier; all files with this id were rejected",
                    );
                }
            }
        }
    }
    for duplicate in duplicates {
        entries.remove(&duplicate);
    }
    entries
}

fn read_user_entry(
    path: &Path,
    relative: &str,
    warnings: &mut Vec<CatalogueIssue>,
) -> Option<CatalogueEntry> {
    let mut text = String::new();
    if let Err(error) = fs::File::open(path)
        .and_then(|file| file.take((MAX_ENTRY_BYTES + 1) as u64).read_to_string(&mut text))
    {
        issue(warnings, relative, error.to_string());
        return None;
    }
    if text.len() > MAX_ENTRY_BYTES {
        issue(warnings, relative, "entry exceeds the 256 KiB limit");
        return None;
    }
    match parse(relative, &text) {
        Ok(entry) => Some(entry),
        Err(issues) => {
            warnings.extend(issues);
            None
        }
    }
}

fn relation_errors(
    entry: &CatalogueEntry,
    entries: &BTreeMap<String, (CatalogueEntry, String)>,
) -> Vec<String> {
    let mut errors = Vec::new();
    for (field, values) in [
        ("requires", &entry.requires),
        ("requires_any_of", &entry.requires_any_of),
        ("suggests", &entry.suggests),
        ("conflicts", &entry.conflicts),
    ] {
        for id in values {
            if !entries.contains_key(id) {
                errors.push(format!("{field}.{id}: unknown catalogue identifier"));
            }
        }
    }
    if let Some(architecture) = &entry.architecture {
        for frame in &architecture.frame_classes {
            if entries
                .get(&frame.guide_id)
                .is_none_or(|(guide, _)| guide.category != crate::CatalogueCategory::Guide)
            {
                errors.push(format!(
                    "architecture.frame_classes.{}.guide_id: unknown guide {}",
                    frame.class, frame.guide_id
                ));
            }
        }
    }
    let mut visited = BTreeSet::new();
    let mut pending = entry.requires.iter().collect::<Vec<_>>();
    while let Some(id) = pending.pop() {
        if id == &entry.id {
            errors.push("requires: cyclic catalogue dependency".to_owned());
            break;
        }
        if visited.insert(id) {
            if let Some((required, _)) = entries.get(id) {
                pending.extend(&required.requires);
            }
        }
    }
    errors
}
