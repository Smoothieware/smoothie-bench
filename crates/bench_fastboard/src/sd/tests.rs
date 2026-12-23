use super::*;

fn card() -> (tempfile::TempDir, SdCard) {
    let dir = tempfile::tempdir().expect("tempdir");
    let card = SdCard::new(dir.path().to_path_buf());
    (dir, card)
}

fn text(out: &CommandOutput) -> String {
    out.frames.iter().map(|f| String::from_utf8_lossy(f).into_owned()).collect()
}

fn run(card: &mut SdCard, line: &str) -> CommandOutput {
    let (cmd, args) = line.split_once(' ').unwrap_or((line, ""));
    card.run_command(cmd, args).expect("file command")
}

#[test]
fn md5_known_digests() {
    assert_eq!(md5::hexdigest(b""), "d41d8cd98f00b204e9800998ecf8427e");
    assert_eq!(md5::hexdigest(b"abc"), "900150983cd24fb0d6963f7d28e17f72");
    assert_eq!(
        md5::hexdigest(b"12345678901234567890123456789012345678901234567890123456789012345678901234567890"),
        "57edf4a22be3c955ac49da2e2107b67a"
    );
}

#[test]
fn shift_parameter_quirks() {
    let mut p = "a \"b c\" d".to_owned();
    assert_eq!(params::shift(&mut p), "a");
    assert_eq!(params::shift(&mut p), "b c");
    assert_eq!(params::shift(&mut p), "d");
    assert_eq!(params::shift(&mut p), "");
    let mut p = "\"open".to_owned();
    assert_eq!(params::shift(&mut p), "");
    assert_eq!(p, "\"open");
}

#[test]
fn resolve_maps_and_rejects() {
    let (dir, mut sd) = card();
    let root = dir.path();
    assert_eq!(sd.resolve("/sd"), Some(root.to_path_buf()));
    assert_eq!(sd.resolve("/sd/a/b.g"), Some(root.join("a/b.g")));
    assert_eq!(sd.resolve("SD/x"), Some(root.join("SD/x")), "no leading slash: not the volume");
    assert_eq!(sd.resolve("/SD/x"), Some(root.join("x")));
    assert_eq!(sd.resolve("rel.g"), Some(root.join("rel.g")));
    assert_eq!(
        sd.resolve("/other/x"),
        Some(root.join("other/x")),
        "firmware: absolute paths start at the root"
    );
    assert_eq!(sd.resolve("/sd/.."), None);
    assert_eq!(sd.resolve("../x"), None);
    assert_eq!(sd.resolve("/sd/a/../b"), None, "firmware refuses .. after a name");
    assert_eq!(sd.resolve(""), None);
    assert_eq!(sd.resolve("/sd/a:b"), None);
    std::fs::create_dir(root.join("d")).unwrap();
    run(&mut sd, "cd d");
    assert_eq!(sd.resolve("x"), Some(root.join("d/x")));
    assert_eq!(sd.resolve(".."), Some(root.to_path_buf()));
    assert_eq!(sd.resolve("../y"), Some(root.join("y")));
    assert_eq!(sd.resolve("../../y"), None);
}

#[test]
fn resolve_rejects_symlink_escape() {
    let (dir, sd) = card();
    let outside = tempfile::tempdir().unwrap();
    std::os::unix::fs::symlink(outside.path(), dir.path().join("link")).unwrap();
    assert_eq!(sd.resolve("/sd/link/x"), None);
}

#[test]
fn ls_simple_and_errors() {
    let (dir, mut sd) = card();
    std::fs::write(dir.path().join("b.gcode"), "G1\n").unwrap();
    std::fs::write(dir.path().join("a.txt"), "x").unwrap();
    std::fs::create_dir(dir.path().join("sub")).unwrap();
    let out = run(&mut sd, "ls -1 /sd");
    // `readdir` order, like the host build.
    let mut frames = out.frames.clone();
    frames.sort();
    assert_eq!(frames, [b"a.txt\n".to_vec(), b"b.gcode\n".to_vec(), b"sub/\n".to_vec()]);
    assert!(out.ok);
    let out = run(&mut sd, "ls -1 /sd/nope");
    assert_eq!(text(&out), "Could not open directory /sd/nope (5)\n");
    assert!(out.ok);
    let out = run(&mut sd, "ls -1 /sd/..");
    assert_eq!(text(&out), "Could not open directory /sd/.. (7)\n");
    assert_eq!(text(&run(&mut sd, "ls -h")), "list files: dir [-1] [folder]\n");
}

#[test]
fn ls_long_listing_format() {
    let (dir, mut sd) = card();
    std::fs::write(dir.path().join("a.g"), "12345").unwrap();
    std::fs::create_dir(dir.path().join("sub")).unwrap();
    sd.set_free_bytes(2_000_000);
    let out = run(&mut sd, "ls /sd");
    assert!(!out.ok);
    let t = text(&out);
    let mut lines: Vec<&str> = t.lines().collect();
    assert_eq!(lines.len(), 4);
    // `readdir` order: put the file entry first.
    if lines[0].starts_with('D') {
        lines.swap(0, 1);
    }
    assert!(lines[0].starts_with("----- 20") && lines[0].ends_with("        5  a.g"), "{}", lines[0]);
    assert!(lines[1].starts_with("D---- 20") && lines[1].ends_with("        0  sub"), "{}", lines[1]);
    assert_eq!(lines[2], "   1 File(s),         5 bytes total");
    assert_eq!(lines[3], "   1 Dir(s),    2000000 bytes free");
    assert_eq!(out.frames.len(), 4, "entry, entry, totals, free");
    // date/time layout `Y/MM/DD HH:MM`
    assert_eq!(lines[0].as_bytes()[10], b'/');
    assert_eq!(lines[0].as_bytes()[19], b':');
    // no argument: the host firmware rejects the empty path
    assert_eq!(text(&run(&mut sd, "ls")), "Could not open directory  (6)\n");
}

#[test]
fn civil_dates() {
    assert_eq!(ls::civil(0), (1970, 1, 1));
    assert_eq!(ls::civil(19_723), (2024, 1, 1));
    assert_eq!(ls::civil(11_016), (2000, 2, 29));
}

#[test]
fn cd_and_relative_paths() {
    let (dir, mut sd) = card();
    std::fs::create_dir_all(dir.path().join("gcodes/deep")).unwrap();
    std::fs::write(dir.path().join("gcodes/a.g"), "G1 X1\n").unwrap();
    let out = run(&mut sd, "cd /sd/gcodes");
    assert!(out.frames.is_empty() && out.ok);
    // `readdir` order, like the host build.
    let listing = text(&run(&mut sd, "ls -1 ."));
    let mut names: Vec<&str> = listing.lines().collect();
    names.sort_unstable();
    assert_eq!(names, ["a.g", "deep/"]);
    assert_eq!(text(&run(&mut sd, "cat a.g")), "G1 X1\n");
    assert_eq!(text(&run(&mut sd, "cd deep")), "");
    assert_eq!(text(&run(&mut sd, "cd /nothing")), "failed to change to directory\n");
    assert_eq!(text(&run(&mut sd, "cd /sd/gcodes/a.g")), "failed to change to directory\n");
    assert_eq!(text(&run(&mut sd, "cd")), "");
    assert_eq!(text(&run(&mut sd, "ls -1")), "Could not open directory  (6)\n");
    assert_eq!(text(&run(&mut sd, "ls -1 .")), "gcodes/\n");
}

#[test]
fn cat_chunks_limit_and_missing() {
    let (dir, mut sd) = card();
    std::fs::write(dir.path().join("f.g"), "one\ntwo\nthree\n").unwrap();
    let out = run(&mut sd, "cat /sd/f.g");
    assert_eq!(out.frames, [b"one\n".to_vec(), b"two\n".to_vec(), b"three\n".to_vec()]);
    assert!(!out.ok);
    assert_eq!(text(&run(&mut sd, "cat /sd/f.g 2")), "one\ntwo\n");
    assert_eq!(text(&run(&mut sd, "cat /sd/f.g x")), "one\ntwo\nthree\n");
    assert_eq!(text(&run(&mut sd, "cat /sd/none")), "File not found: /sd/none\n");
    let out = run(&mut sd, "cat");
    assert_eq!(text(&out), "file name required\n");
    assert!(out.ok);
    // long line: 130-byte fgets chunks, no newline added
    std::fs::write(dir.path().join("long.g"), format!("{}\nend", "a".repeat(300))).unwrap();
    let out = run(&mut sd, "cat /sd/long.g");
    let sizes: Vec<usize> = out.frames.iter().map(Vec::len).collect();
    assert_eq!(sizes, [130, 130, 41, 3]);
}

#[test]
fn cat_with_delay_ends_with_ctrl_z_and_no_ok() {
    let (dir, mut sd) = card();
    std::fs::write(dir.path().join("f.g"), "G1\n").unwrap();
    let out = run(&mut sd, "cat /sd/f.g -d");
    assert_eq!(
        out.frames,
        [
            b"you have 5 seconds to initiate the upload command on the host...\n".to_vec(),
            b"G1\n".to_vec(),
            vec![0x1a]
        ]
    );
    assert!(!out.ok);
    let out = run(&mut sd, "cat /sd/f.g -d 1");
    assert_eq!(out.frames.len(), 3);
    let out = run(&mut sd, "cat /sd/none -d");
    assert_eq!(text(&out), "File not found: /sd/none\n");
}

#[test]
fn rm_mv_mkdir_cp() {
    let (dir, mut sd) = card();
    let root = dir.path();
    std::fs::write(root.join("a.g"), "abc").unwrap();
    assert_eq!(text(&run(&mut sd, "mkdir /sd/new")), "");
    assert_eq!(text(&run(&mut sd, "mkdir /sd/new")), "failed to make directory\n");
    assert_eq!(text(&run(&mut sd, "mkdir")), "directory name required\n");
    assert_eq!(text(&run(&mut sd, "mv /sd/a.g /sd/new/b.g")), "");
    assert!(root.join("new/b.g").exists() && !root.join("a.g").exists());
    assert_eq!(text(&run(&mut sd, "mv /sd/zzz /sd/y")), "Could not rename /sd/zzz to /sd/y\n");
    assert_eq!(text(&run(&mut sd, "mv /sd/new")), "from and to files required\n");
    assert_eq!(text(&run(&mut sd, "cp /sd/new/b.g /sd/c.g")), "");
    assert_eq!(std::fs::read(root.join("c.g")).unwrap(), b"abc");
    assert_eq!(text(&run(&mut sd, "cp /sd/none /sd/d.g")), "File /sd/none does not exist\n");
    assert_eq!(
        text(&run(&mut sd, "cp /sd/c.g /sd/nodir/d.g")),
        "Could not open File /sd/nodir/d.g for write\n"
    );
    let out = run(&mut sd, "rm /sd/c.g /sd/nothere \"/sd/new\"");
    assert_eq!(text(&out), "deleted /sd/c.g\nCould not delete /sd/nothere\nCould not delete /sd/new\n");
    assert!(!out.ok);
}

#[test]
fn rm_refuses_the_working_directory_and_escapes() {
    let (dir, mut sd) = card();
    std::fs::create_dir(dir.path().join("d")).unwrap();
    run(&mut sd, "cd d");
    assert_eq!(text(&run(&mut sd, "rm /sd/d")), "Could not delete /sd/d\n");
    assert_eq!(text(&run(&mut sd, "rm /sd/../x")), "Could not delete /sd/../x\n");
    run(&mut sd, "cd /");
    assert_eq!(text(&run(&mut sd, "rm /sd/d")), "deleted /sd/d\n");
}

#[test]
fn md5sum_output() {
    let (dir, mut sd) = card();
    std::fs::write(dir.path().join("abc.txt"), "abc").unwrap();
    let out = run(&mut sd, "md5sum /sd/abc.txt /sd/none");
    assert_eq!(text(&out), "900150983cd24fb0d6963f7d28e17f72 /sd/abc.txt\nFile not found: /sd/none\n");
    assert!(!out.ok);
}

#[test]
fn truncate_messages() {
    let (dir, mut sd) = card();
    std::fs::write(dir.path().join("t.g"), "0123456789").unwrap();
    assert_eq!(text(&run(&mut sd, "truncate /sd/t.g 4")), "File /sd/t.g truncated to 4 bytes\n");
    assert_eq!(std::fs::read(dir.path().join("t.g")).unwrap(), b"0123");
    assert_eq!(text(&run(&mut sd, "truncate /sd/t.g 0")), "size must be > 0\n");
    assert_eq!(text(&run(&mut sd, "truncate /sd/t.g")), "Usage: truncate filename size\n");
    assert_eq!(text(&run(&mut sd, "truncate /sd/x 3")), "file /sd/x does not exist\n");
}

#[test]
fn m20_listing_frames() {
    let (dir, sd) = card();
    std::fs::write(dir.path().join("a.g"), "").unwrap();
    std::fs::create_dir(dir.path().join("d")).unwrap();
    let out = sd.m20_listing();
    let t = text(&out);
    assert!(
        t == "Begin file list\na.g\nd/\nEnd file list\n" || t == "Begin file list\nd/\na.g\nEnd file list\n",
        "{t}"
    );
    assert_eq!(out.frames.len(), 4);
    assert!(out.ok);
}

#[test]
fn unknown_commands_are_not_ours() {
    let (_d, mut sd) = card();
    assert!(sd.run_command("pwd", "").is_none());
    assert!(sd.run_command("echo", "hi").is_none());
}

/// `/demo` through the bench's real demo service: listing and reading generate on demand, every write is refused,
/// and `/sd/demo` is the same volume (the SD folder's own `demo` entry is shadowed).
#[test]
fn demo_volume_reads_through_the_bench_service_and_refuses_writes() {
    let (_dir, mut card) = card();
    let cache_dir = tempfile::tempdir().expect("tempdir");
    let mut service =
        bench_demo::service::DemoService::new(bench_demo::cache::Cache::open(cache_dir.path()).unwrap());
    let socket = service.add_board().unwrap();
    card.set_demo(Demo::new(socket, cache_dir.path().canonicalize().unwrap()));
    let listing = text(&run(&mut card, "ls /demo/gcode/5/corner"));
    assert!(listing.lines().any(|l| l.ends_with(" surface")), "{listing}");
    let slug = &bench_demo::stocks::all()[1].slug;
    let file = format!("/demo/gcode/5/corner/surface/{slug}.nc");
    let path = card.resolve(&file).expect("the demo file exists once asked for");
    assert!(std::fs::metadata(&path).unwrap().len() > 100, "generated G-code");
    assert_eq!(card.resolve(&format!("/sd/demo/gcode/5/corner/surface/{slug}.nc")), Some(path.clone()));
    let head = text(&run(&mut card, &format!("cat {file} 3")));
    assert!(!head.is_empty() && !head.contains("not found"), "{head}");
    for line in [format!("rm {file}"), format!("mv {file} /sd/x.nc"), "mkdir /demo/new".into()] {
        run(&mut card, &line);
    }
    run(&mut card, &format!("cp /sd/nothere {file}"));
    assert!(path.is_file(), "the demo file survives write attempts");
    assert!(!card.root().join("x.nc").exists() && !cache_dir.path().join("new").exists());
    assert_eq!(card.resolve_mut(&file), None);
    assert_eq!(card.host_path_mut("/demo/a").unwrap_err().fresult(), 10);
    assert_eq!(card.resolve("/demo/no/such/thing.nc"), None);
}

#[test]
fn demo_without_the_volume_names_nothing() {
    let (dir, card) = card();
    std::fs::create_dir(dir.path().join("demo")).unwrap();
    assert_eq!(card.resolve("/demo"), None);
    assert_eq!(card.resolve("/sd/demo/x"), None);
}
