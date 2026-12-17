//! The on-disk cache behind `/demo`: a directory shared by all boards that the firmware may only read. Directories
//! and zero-length placeholder files are made when a listing is requested; a file's content is generated the first
//! time it is asked for and then kept until the generator version changes.
use crate::layout::{self, Target};
use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

const VERSION_FILE: &str = ".generator-version";

/// A cache directory.
pub struct Cache {
    root: PathBuf,
    counter: AtomicU64,
}

fn errno(error: &std::io::Error) -> i32 {
    error.raw_os_error().unwrap_or(5)
}

impl Cache {
    /// Opens (creating it if needed) the cache at `root`; a cache written by another generator version is emptied.
    ///
    /// # Errors
    /// The I/O error that stopped the setup.
    pub fn open(root: &Path) -> std::io::Result<Self> {
        std::os::unix::fs::DirBuilderExt::mode(fs::DirBuilder::new().recursive(true), 0o700).create(root)?;
        let marker = root.join(VERSION_FILE);
        let current = crate::GENERATOR_VERSION.to_string();
        if fs::read_to_string(&marker).ok().as_deref() != Some(current.as_str()) {
            match fs::remove_dir_all(root.join("gcode")) {
                Err(e) if e.kind() != ErrorKind::NotFound => return Err(e),
                _ => {}
            }
            fs::write(&marker, &current)?;
        }
        Ok(Self { root: root.to_path_buf(), counter: AtomicU64::new(0) })
    }

    /// The cache directory.
    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Makes the path (relative to the demo root) exist and be complete enough to list or read: directories get their
    /// entries, files get their content. Returns an errno value on failure (`2` for a path outside the tree).
    ///
    /// # Errors
    /// An errno value.
    pub fn ensure(&self, rel: &str) -> Result<(), i32> {
        let target = layout::parse(rel).ok_or(2)?;
        let path = self.root.join(layout::path_of(&target));
        if let Target::File(d, corner, op, stock) = &target {
            return self.ensure_file(&path, *d, *corner, op, stock);
        }
        fs::create_dir_all(&path).map_err(|e| errno(&e))?;
        for child in layout::children(&target) {
            let entry = path.join(&child.name);
            let made = if child.dir {
                fs::create_dir(&entry)
            } else {
                OpenOptions::new().write(true).create_new(true).open(&entry).map(drop)
            };
            if let Err(e) = made {
                if e.kind() != ErrorKind::AlreadyExists {
                    return Err(errno(&e));
                }
            }
        }
        Ok(())
    }

    fn ensure_file(&self, path: &Path, d: u32, corner: bool, op: &crate::ops::Operation, stock: &crate::stocks::Stock) -> Result<(), i32> {
        if fs::metadata(path).is_ok_and(|m| m.len() > 0) {
            return Ok(());
        }
        let parent = path.parent().ok_or(2)?;
        fs::create_dir_all(parent).map_err(|e| errno(&e))?;
        let text = crate::ops::generate(d, corner, op, stock);
        let temp = parent.join(format!(".{}.{}.{}.tmp", stock.slug, std::process::id(), self.counter.fetch_add(1, Ordering::Relaxed)));
        let result = fs::File::create(&temp).and_then(|mut f| f.write_all(text.as_bytes())).and_then(|()| fs::rename(&temp, path));
        if let Err(e) = result {
            let _ = fs::remove_file(&temp);
            return Err(errno(&e));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listing_makes_placeholders_and_first_read_fills_them_once() {
        let dir = tempfile::tempdir().unwrap();
        let cache = Cache::open(dir.path()).unwrap();
        let leaf = "gcode/3/center/contour";
        cache.ensure("").unwrap();
        cache.ensure("gcode").unwrap();
        cache.ensure(leaf).unwrap();
        let listing: Vec<_> = fs::read_dir(dir.path().join(leaf)).unwrap().collect();
        assert_eq!(listing.len(), crate::stocks::all().len());
        let file = format!("{leaf}/{}.nc", crate::stocks::all()[0].slug);
        assert_eq!(fs::metadata(dir.path().join(&file)).unwrap().len(), 0);
        cache.ensure(&file).unwrap();
        let first = fs::read(dir.path().join(&file)).unwrap();
        assert!(first.starts_with(b"; smoothie-bench demo"));
        let stamp = fs::metadata(dir.path().join(&file)).unwrap().modified().unwrap();
        cache.ensure(&file).unwrap();
        assert_eq!(fs::metadata(dir.path().join(&file)).unwrap().modified().unwrap(), stamp);
        assert_eq!(cache.ensure("gcode/9"), Err(2));
        assert_eq!(cache.ensure("../etc"), Err(2));
    }

    #[test]
    fn another_generator_version_empties_the_cache() {
        let dir = tempfile::tempdir().unwrap();
        let cache = Cache::open(dir.path()).unwrap();
        cache.ensure("gcode/1").unwrap();
        fs::write(dir.path().join(VERSION_FILE), "0").unwrap();
        let _ = Cache::open(dir.path()).unwrap();
        assert!(!dir.path().join("gcode").exists());
    }
}
