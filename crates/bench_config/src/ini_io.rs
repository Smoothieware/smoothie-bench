//! Size-capped reads and atomic writes of INI files in a board's SD folder.
use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

static COUNTER: AtomicU64 = AtomicU64::new(0);

/// Largest INI file the bench reads.
pub const MAX_INI_BYTES: u64 = 1024 * 1024;

/// Reads `path` as UTF-8 text, refusing files over [`MAX_INI_BYTES`].
///
/// # Errors
/// Returns a message when the file is missing, too large or not UTF-8.
pub fn read_ini(path: &Path) -> Result<String, String> {
    let meta = std::fs::metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if meta.len() > MAX_INI_BYTES {
        return Err(format!("{}: larger than {MAX_INI_BYTES} bytes", path.display()));
    }
    std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))
}

/// Writes `text` atomically: temp file in the same folder, fsync, rename.
///
/// # Errors
/// Returns a message when any step fails; the old file stays intact then.
pub fn write_ini_atomic(path: &Path, text: &str) -> Result<(), String> {
    if text.len() as u64 > MAX_INI_BYTES {
        return Err("file would exceed the size cap".into());
    }
    let dir = path.parent().ok_or("no parent folder")?;
    let temp = dir.join(format!(
        ".{}.tmp{}-{}",
        path.file_name().and_then(|n| n.to_str()).unwrap_or("ini"),
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let result = (|| -> std::io::Result<()> {
        let mut file = std::fs::File::create(&temp)?;
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        std::fs::rename(&temp, path)
    })();
    if let Err(error) = result {
        let _ = std::fs::remove_file(&temp);
        return Err(format!("{}: {error}", path.display()));
    }
    Ok(())
}
