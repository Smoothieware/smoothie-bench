//! AB-06 tests: pack, extract, limits.
use bench_fat32::{extract_image, format_image, write_tree, MIN_IMAGE_BYTES};
use std::fs;
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("sb-fat32-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn snapshot(root: &Path) -> Vec<(String, Option<Vec<u8>>)> {
    let mut out = Vec::new();
    fn walk(base: &Path, dir: &Path, out: &mut Vec<(String, Option<Vec<u8>>)>) {
        for e in fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            let rel = p.strip_prefix(base).unwrap().to_string_lossy().into_owned();
            if p.is_dir() {
                out.push((rel, None));
                walk(base, &p, out);
            } else {
                out.push((rel, Some(fs::read(&p).unwrap())));
            }
        }
    }
    walk(root, root, &mut out);
    out.sort();
    out
}

fn open_dir(p: &Path) -> fs::File {
    fs::File::open(p).unwrap()
}

#[test]
fn round_trip_tree() {
    let base = scratch("rt");
    let tree = base.join("tree");
    let mut deep = tree.clone();
    for i in 0..8 {
        deep = deep.join(format!("d{i}"));
    }
    fs::create_dir_all(&deep).unwrap();
    fs::create_dir_all(tree.join("empty_dir")).unwrap();
    fs::write(deep.join("empty.txt"), b"").unwrap();
    fs::write(tree.join("config.ini"), b"[network]\nenable = true\n").unwrap();
    fs::write(tree.join("simulation.ini"), b"[thermal]\n").unwrap();
    fs::write(tree.join(format!("{}.txt", "n".repeat(200))), b"long").unwrap();
    fs::write(tree.join("Case.txt"), b"upper").unwrap();
    fs::write(tree.join("other.TXT"), b"other").unwrap();
    fs::create_dir_all(tree.join("many")).unwrap();
    for i in 0..1000 {
        fs::write(tree.join("many").join(format!("f{i:04}.gco")), format!("G1 X{i}\n")).unwrap();
    }
    fs::write(tree.join("big.bin"), (0..4 * 1024 * 1024u32).map(|i| (i % 251) as u8).collect::<Vec<_>>())
        .unwrap();
    let image = base.join("card.img");
    format_image(image.to_str().unwrap(), 128 * 1024 * 1024).unwrap();
    write_tree(image.to_str().unwrap(), open_dir(&tree).as_raw_fd()).unwrap();
    let out = base.join("out");
    fs::create_dir_all(&out).unwrap();
    extract_image(image.to_str().unwrap(), open_dir(&out).as_raw_fd()).unwrap();
    let (a, b) = (snapshot(&tree), snapshot(&out));
    let lower = |v: &Vec<(String, Option<Vec<u8>>)>| {
        v.iter().map(|(n, d)| (n.to_ascii_lowercase(), d.clone())).collect::<Vec<_>>()
    };
    assert_eq!(lower(&a).len(), lower(&b).len());
    let mut la = lower(&a);
    let mut lb = lower(&b);
    la.sort();
    lb.sort();
    assert_eq!(la, lb);
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn oversize_tree_fails_and_keeps_old_image() {
    let base = scratch("lim");
    let tree = base.join("tree");
    fs::create_dir_all(&tree).unwrap();
    fs::write(tree.join("huge.bin"), vec![7u8; (MIN_IMAGE_BYTES as usize) + 1024 * 1024]).unwrap();
    let image = base.join("card.img");
    format_image(image.to_str().unwrap(), MIN_IMAGE_BYTES).unwrap();
    let before = fs::read(&image).unwrap();
    assert!(write_tree(image.to_str().unwrap(), open_dir(&tree).as_raw_fd()).is_err());
    assert_eq!(fs::read(&image).unwrap(), before);
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn extract_refuses_nonempty_target() {
    let base = scratch("ne");
    let image = base.join("card.img");
    format_image(image.to_str().unwrap(), MIN_IMAGE_BYTES).unwrap();
    let out = base.join("out");
    fs::create_dir_all(&out).unwrap();
    fs::write(out.join("x"), b"1").unwrap();
    assert!(extract_image(image.to_str().unwrap(), open_dir(&out).as_raw_fd()).is_err());
    let _ = fs::remove_dir_all(&base);
}
