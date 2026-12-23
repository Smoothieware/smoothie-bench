//! Small offline archives. Full card images require a separate streaming budget.
use super::{failed, invalid, BundleError, SimpleFileOptions, MAX_ENTRIES, MAX_MESH_BYTES};
use std::collections::{BTreeMap, BTreeSet};
use std::io::{Cursor, Read, Write};

pub(super) type Files = BTreeMap<String, Vec<u8>>;

fn validate(name: &str, seen: &mut BTreeSet<String>) -> Result<(), BundleError> {
    if name.len() > 1024
        || name.split('/').count() > 16
        || name.split('/').any(|p| {
            p.is_empty() || p.starts_with('.') || p.ends_with('.') || p.len() > 255
                || !p.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        })
        || !seen.insert(name.to_ascii_lowercase())
    {
        return Err(invalid(format!("invalid or duplicate path {name:?}")));
    }
    Ok(())
}

pub(super) fn write(files: Files) -> Result<Vec<u8>, BundleError> {
    if files.len() > MAX_ENTRIES {
        return Err(invalid("too many entries"));
    }
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let mut seen = BTreeSet::new();
    let mut left = MAX_MESH_BYTES;
    for (name, bytes) in files {
        validate(&name, &mut seen)?;
        left = left.checked_sub(bytes.len()).ok_or_else(|| invalid("bundle exceeds 64 MiB"))?;
        writer.start_file(name, SimpleFileOptions::default()).map_err(failed)?;
        writer.write_all(&bytes).map_err(failed)?;
    }
    Ok(writer.finish().map_err(failed)?.into_inner())
}

// ZipArchive indexes by name. Check the original entry count too, before
// accepting the resulting map, or duplicate central records can disappear.
fn count(bytes: &[u8]) -> Result<usize, BundleError> {
    let tail = &bytes[bytes.len().saturating_sub(65535 + 22)..];
    let record = tail.windows(22).enumerate().rev().find_map(|(i, r)| {
        let comment = usize::from(u16::from_le_bytes([r[20], r[21]]));
        (r.starts_with(b"PK\x05\x06") && i + 22 + comment == tail.len()).then_some(r)
    }).ok_or_else(|| invalid("missing ZIP directory"))?;
    let entries = usize::from(u16::from_le_bytes([record[10], record[11]]));
    if entries > MAX_ENTRIES || record[4..8] != [0; 4] || record[8..10] != record[10..12] {
        return Err(invalid("oversized or multi-volume ZIP directory"));
    }
    Ok(entries)
}

pub(super) fn read(bytes: &[u8]) -> Result<Files, BundleError> {
    let expected = count(bytes)?;
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).map_err(invalid)?;
    if archive.len() != expected {
        return Err(invalid("ambiguous ZIP directory"));
    }
    let mut seen = BTreeSet::new();
    let mut files = Files::new();
    let mut left = MAX_MESH_BYTES;
    for index in 0..archive.len() {
        let entry = archive.by_index(index).map_err(invalid)?;
        let name = entry.name().to_owned();
        validate(&name, &mut seen)?;
        let size = usize::try_from(entry.size()).map_err(invalid)?;
        if entry.name_raw() != name.as_bytes() || !entry.is_file()
            || entry.unix_mode().is_some_and(|mode| !matches!(mode & 0o170000, 0 | 0o100000))
            || entry.size() > entry.compressed_size().saturating_mul(1500)
        {
            return Err(invalid(format!("unsupported ZIP entry {name:?}")));
        }
        left = left.checked_sub(size).ok_or_else(|| invalid("bundle expands past 64 MiB"))?;
        let mut content = Vec::new();
        entry.take(u64::try_from(size).map_err(invalid)? + 1).read_to_end(&mut content).map_err(invalid)?;
        if content.len() != size {
            return Err(invalid(format!("size mismatch for {name}")));
        }
        files.insert(name, content);
    }
    Ok(files)
}
