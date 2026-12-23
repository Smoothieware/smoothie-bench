//! Directory transport for the split machine definition.
use super::{Error, Package};
use std::fs;
use std::io::Read;
use std::path::Path;

fn read_file(root: &Path, name: &str) -> Result<String, Error> {
    let path = root.join(name);
    let fail = |e| Error::File(format!("{}: {e}", path.display()));
    if !path.symlink_metadata().map_err(fail)?.is_file() {
        return Err(Error::File(format!("{name}: expected regular file")));
    }
    let mut text = String::new();
    let limit = crate::ini_io::MAX_INI_BYTES;
    fs::File::open(&path).map_err(fail)?.take(limit + 1).read_to_string(&mut text).map_err(fail)?;
    if text.len() as u64 > limit {
        return Err(Error::File(format!("{name}: larger than {limit} bytes")));
    }
    Ok(text)
}

impl Package {
    /// Read the four bounded documents. Call resolve to verify and bind them.
    ///
    /// # Errors
    /// Missing, oversized, non-regular or unreadable files.
    pub fn read(root: &Path) -> Result<Self, Error> {
        Ok(Self {
            manifest: read_file(root, "manifest.toml")?,
            machine: read_file(root, "machine.toml")?,
            geometry: read_file(root, "geometry.toml")?,
            collision: read_file(root, "collision.toml")?,
        })
    }

    /// The manifest comes last so incomplete writes cannot appear valid.
    #[must_use]
    pub fn documents(&self) -> [(&'static str, &str); 4] {
        [
            ("machine.toml", &self.machine),
            ("geometry.toml", &self.geometry),
            ("collision.toml", &self.collision),
            ("manifest.toml", &self.manifest),
        ]
    }
}
