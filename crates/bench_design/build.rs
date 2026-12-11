//! Embed sorted catalogue sources from the package so installed binaries are self-contained.
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

fn children(path: &Path) -> Vec<PathBuf> {
    let mut paths: Vec<_> = std::fs::read_dir(path)
        .expect("read built-in catalogue directory")
        .map(|entry| entry.expect("read built-in catalogue path").path())
        .collect();
    paths.sort_unstable();
    paths
}

fn main() {
    println!("cargo:rerun-if-changed=catalogue");
    let package = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("Cargo package path"));
    let root = package.join("catalogue");
    let mut code = String::from("const BUILT_IN: &[(&str, &str)] = &[\n");
    for directory in children(&root).into_iter().filter(|path| path.is_dir()) {
        if directory.file_name().is_some_and(|name| name == "constants") {
            continue;
        }
        for path in
            children(&directory).into_iter().filter(|path| path.extension().is_some_and(|ext| ext == "toml"))
        {
            let relative = path
                .strip_prefix(&root)
                .expect("catalogue-relative path")
                .to_str()
                .expect("UTF-8 catalogue entry filename");
            let path = path.to_str().expect("UTF-8 catalogue source directory");
            // String debug formatting emits the quoted, escaped Rust literals required by include_str!.
            writeln!(code, "({relative:?}, include_str!({path:?})),").expect("write to string");
        }
    }
    code.push_str("];\n");
    let output = PathBuf::from(std::env::var_os("OUT_DIR").expect("Cargo output path"));
    std::fs::write(output.join("catalogue_manifest.rs"), code).expect("write built-in catalogue manifest");
}
