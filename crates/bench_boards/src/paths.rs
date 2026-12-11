//! Lexical path helpers (no filesystem access), matching `std::filesystem::path` semantics used by the C++ supervisor.

/// Collapses `.`, empty parts and `..` in an absolute path; the result always starts with `/`.
pub fn lexically_normal(path: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            other => parts.push(other),
        }
    }
    format!("/{}", parts.join("/"))
}

/// Absolute, free of NUL bytes and not the filesystem root.
pub fn valid_absolute_runtime_path(path: &str) -> bool {
    !path.contains('\0') && path.starts_with('/') && lexically_normal(path) != "/"
}

/// True when `parent` is `child` or one of its ancestors (both lexically normal).
pub fn contains_path(parent: &str, child: &str) -> bool {
    let mut p = parent.split('/').filter(|part| !part.is_empty());
    let mut c = child.split('/').filter(|part| !part.is_empty());
    loop {
        match (p.next(), c.next()) {
            (None, _) => return true,
            (Some(a), Some(b)) if a == b => {}
            _ => return false,
        }
    }
}
