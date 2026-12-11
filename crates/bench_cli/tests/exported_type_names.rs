//! Exported TypeScript types share one folder, one file per type name: two Rust types with the same name
//! silently overwrite each other there.
use std::collections::BTreeMap;
use std::path::Path;

fn collect(dir: &Path, found: &mut BTreeMap<String, Vec<String>>) {
    for entry in std::fs::read_dir(dir).expect("source folder") {
        let path = entry.expect("source entry").path();
        if path.is_dir() {
            collect(&path, found);
            continue;
        }
        if path.extension().is_none_or(|e| e != "rs") {
            continue;
        }
        let mut is_exported = false;
        for line in std::fs::read_to_string(&path).expect("source file").lines() {
            let line = line.trim_start();
            if line.starts_with("#[derive(") || line.starts_with("#[cfg_attr(") {
                is_exported |= line.split(|c: char| !c.is_alphanumeric()).any(|word| word == "TS");
            }
            let item = line.strip_prefix("pub struct ").or_else(|| line.strip_prefix("pub enum "));
            if let Some(rest) = item {
                if is_exported {
                    let name: String = rest.chars().take_while(|c| c.is_alphanumeric()).collect();
                    // Macro bodies (`pub struct $name`) have no name here.
                    if !name.is_empty() {
                        found.entry(name).or_default().push(path.display().to_string());
                    }
                }
                is_exported = false;
            }
        }
    }
}

#[test]
fn every_exported_type_has_its_own_name() {
    let mut found = BTreeMap::new();
    for entry in std::fs::read_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("..")).expect("crates") {
        let source = entry.expect("crate").path().join("src");
        if source.is_dir() {
            collect(&source, &mut found);
        }
    }
    assert!(found.len() > 200, "only {} exported types found", found.len());
    found.retain(|_, files| files.len() > 1);
    assert!(found.is_empty(), "types exported twice: {found:#?}");
}
