//! Port of the bench firmware host's `resolve_fatfs_path` (`firmware/host/storage/v2_fatfs_paths.cpp`).

/// Why a path was refused, with the FatFs result code the firmware prints for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PathError {
    /// `EINVAL`: control character, `:`, a `..` after a name, or an empty path (`FR_INVALID_NAME`, 6).
    Invalid,
    /// `EACCES`: `..` above the SD root (`FR_DENIED`, 7).
    Denied,
    /// `ENOENT`: a `/demo` path the bench could not make exist, or `/demo` without the volume (`FR_NO_FILE`, 4).
    NotFound,
    /// `EROFS`: a write under `/demo` (`FR_WRITE_PROTECTED`, 10).
    ReadOnly,
}

impl PathError {
    /// The `FRESULT` number.
    pub(crate) fn fresult(self) -> u8 {
        match self {
            Self::Invalid => 6,
            Self::Denied => 7,
            Self::NotFound => 4,
            Self::ReadOnly => 10,
        }
    }
}

fn separator(c: u8) -> bool {
    c == b'/' || c == b'\\'
}

fn append(path: &str, parts: &mut Vec<String>, cwd: bool) -> Result<(), PathError> {
    let b = path.as_bytes();
    let mut i = 0;
    let mut saw_name = false;
    while i < b.len() {
        while i < b.len() && separator(b[i]) {
            i += 1;
        }
        let start = i;
        while i < b.len() && !separator(b[i]) {
            if b[i] < b' ' || b[i] == b':' {
                return Err(PathError::Invalid);
            }
            i += 1;
        }
        if start == i {
            continue;
        }
        let part = &path[start..i];
        if part == "." {
            if cwd && path != "." {
                return Err(PathError::Invalid);
            }
        } else if part == ".." {
            if cwd || saw_name {
                return Err(PathError::Invalid);
            }
            if parts.pop().is_none() {
                return Err(PathError::Denied);
            }
        } else {
            parts.push(part.to_owned());
            saw_name = true;
        }
    }
    Ok(())
}

/// Resolves `path` against the working directory `cwd` (`.` for the SD root, else `a/b`) to a path relative to
/// the SD root (`.` for the root itself). `/sd` and `0:` prefixes select the volume, other absolute paths start
/// at the root, so nothing can leave the SD folder.
pub(super) fn resolve(cwd: &str, path: &str) -> Result<String, PathError> {
    if path.is_empty() {
        return Err(PathError::Invalid);
    }
    let mut parts = Vec::new();
    append(cwd, &mut parts, true)?;
    let mut rest = path;
    let numbered = rest.as_bytes().get(1) == Some(&b':');
    if numbered {
        if !rest.starts_with('0') {
            return Err(PathError::Invalid);
        }
        rest = &rest[2..];
        if rest.is_empty() {
            return Err(PathError::Invalid);
        }
    }
    let b = rest.as_bytes();
    let volume = b.len() >= 3
        && b[0] == b'/'
        && b[1].eq_ignore_ascii_case(&b's')
        && b[2].eq_ignore_ascii_case(&b'd')
        && (b.len() == 3 || b[3] == b'/');
    if !numbered && volume {
        rest = &rest[3..];
    }
    if rest.is_empty() {
        return Ok(".".to_owned());
    }
    if separator(rest.as_bytes()[0]) {
        parts.clear();
    }
    append(rest, &mut parts, false)?;
    Ok(if parts.is_empty() { ".".to_owned() } else { parts.join("/") })
}
