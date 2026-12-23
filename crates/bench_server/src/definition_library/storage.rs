//! Read a single consistent document set and publish complete package replacements.
use super::{io, is_valid_id, DefinitionLibrary, LibraryError, MachineDefinition};
use bench_config::package::Package;
use rustix::fs::{renameat_with, RenameFlags, CWD};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

pub(super) enum Source {
    Legacy(Vec<u8>),
    Directory(Package),
}

impl Source {
    pub(super) fn bytes(&self) -> Vec<u8> {
        match self {
            Self::Legacy(data) => data.clone(),
            Self::Directory(package) => {
                let mut data = Vec::new();
                for (_, text) in package.documents() {
                    data.extend_from_slice(&(text.len() as u64).to_le_bytes());
                    data.extend_from_slice(text.as_bytes());
                }
                data
            }
        }
    }

    pub(super) fn parse(&self, id: &str) -> Result<MachineDefinition, LibraryError> {
        let model = match self {
            Self::Legacy(data) => bench_config::parse_definition(&String::from_utf8_lossy(data)),
            Self::Directory(package) => package.resolve(),
        }
        .map_err(LibraryError::Unreadable)?;
        if model.machine_id.as_str() != id {
            return Err(LibraryError::Io(format!("machine identity differs from {id}")));
        }
        Ok(model)
    }
}

impl DefinitionLibrary {
    pub(super) fn location(&self, id: &str) -> Result<PathBuf, LibraryError> {
        if !is_valid_id(id) {
            return Err(LibraryError::NotFound(id.into()));
        }
        let legacy = self.file(id);
        let package = self.dir().join(id);
        let exists = |path: &Path, directory: bool| match path.symlink_metadata() {
            Ok(meta) if (directory && meta.is_dir()) || (!directory && meta.is_file()) => Ok(true),
            Ok(_) => Err(LibraryError::Io(format!("invalid machine path {}", path.display()))),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(error) => Err(io(path, &error)),
        };
        match (exists(&legacy, false)?, exists(&package, true)?) {
            (true, true) => Err(LibraryError::IdTaken(id.into())),
            (false, true) => Ok(package),
            (true, false) => Ok(legacy),
            (false, false) => Err(LibraryError::NotFound(id.into())),
        }
    }

    pub(super) fn source(&self, id: &str) -> Result<(PathBuf, Source), LibraryError> {
        let path = self.location(id)?;
        if path.is_dir() {
            let package = Package::read(&path).map_err(LibraryError::Unreadable)?;
            Ok((path.join("manifest.toml"), Source::Directory(package)))
        } else {
            let bytes = fs::read(&path).map_err(|error| io(&path, &error))?;
            Ok((path, Source::Legacy(bytes)))
        }
    }
}

fn sync(path: &Path) -> std::io::Result<()> {
    File::open(path)?.sync_all()
}

// Keep large CAD and card assets on the same filesystem without copying their
// contents. Never write through these links or traverse symbolic links.
fn retain_assets(from: &Path, to: &Path, excluded: &[&str]) -> std::io::Result<()> {
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let name = entry.file_name();
        if excluded.iter().any(|key| name == *key) {
            continue;
        }
        let dest = to.join(name);
        let kind = entry.file_type()?;
        if kind.is_file() {
            fs::hard_link(entry.path(), dest)?;
        } else if kind.is_dir() {
            fs::create_dir(&dest)?;
            retain_assets(&entry.path(), &dest, &[])?;
            sync(&dest)?;
        } else {
            return Err(std::io::Error::other("unsupported package entry"));
        }
    }
    Ok(())
}

pub(super) fn publish(path: &Path, model: &MachineDefinition) -> Result<Vec<u8>, LibraryError> {
    let package = Package::split(model).map_err(LibraryError::Unreadable)?;
    let parent = path.parent().expect("machine library directory");
    let fail = |e| io(path, &e);
    let stage = tempfile::Builder::new().prefix(".package-").tempdir_in(parent).map_err(fail)?;
    let documents = package.documents();
    retain_assets(path, stage.path(), &documents.map(|(name, _)| name)).map_err(fail)?;
    for (name, text) in documents {
        let mut file = File::create_new(stage.path().join(name)).map_err(fail)?;
        file.write_all(text.as_bytes()).map_err(fail)?;
        file.sync_all().map_err(fail)?;
    }
    sync(stage.path()).map_err(fail)?;
    let check = Package::read(stage.path()).map_err(LibraryError::Unreadable)?;
    if check.resolve().map_err(LibraryError::Unreadable)? != *model {
        return Err(LibraryError::Io("staged machine did not round trip".into()));
    }
    renameat_with(CWD, stage.path(), CWD, path, RenameFlags::EXCHANGE)
        .map_err(|error| fail(error.into()))?;
    sync(parent).map_err(fail)?;
    Ok(Source::Directory(check).bytes())
}

pub(super) fn retire(path: &Path) -> Result<(), LibraryError> {
    let parent = path.parent().expect("machine library directory");
    let archive = tempfile::Builder::new().prefix(".removed-").tempdir_in(parent).map_err(|e| io(path, &e))?;
    let destination = archive.keep().join(path.file_name().expect("machine identifier"));
    fs::rename(path, &destination).map_err(|e| io(path, &e))?;
    sync(parent).map_err(|e| io(parent, &e))
}
