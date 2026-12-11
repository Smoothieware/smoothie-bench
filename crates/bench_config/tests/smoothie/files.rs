//! Apply-fix file procedure (spec 08 8.2.1): stale base, backup, crash between backup and rename, restore,
//! history line, pruning.
use super::support::{board0, scratch};
use bench_config::smoothie::{
    list_backups, read_board_files, restore_backup, sha256, write_board_file, BoardFile, BoardFolder,
    ConfigEdit, FileState, WriteContext, WriteError, WriteReason,
};
use std::time::{Duration, UNIX_EPOCH};

/// 2026-11-20 14:30:05 UTC.
const T0: u64 = 1_795_185_005;

fn at(seconds: u64) -> WriteContext {
    WriteContext { time: UNIX_EPOCH + Duration::from_secs(seconds), crash_before_rename: false }
}

fn folder(name: &str) -> BoardFolder {
    BoardFolder::in_fleet(&scratch(name), &board0())
}

fn write(
    folder: &BoardFolder,
    base: Option<&[u8]>,
    content: &[u8],
    seconds: u64,
) -> Result<String, WriteError> {
    write_board_file(
        folder,
        BoardFile::ConfigIni,
        base.map(sha256),
        content,
        WriteReason::ApplyFix,
        &[],
        at(seconds),
    )
    .map(|outcome| outcome.history_line)
}

fn config(folder: &BoardFolder) -> Vec<u8> {
    std::fs::read(folder.path(BoardFile::ConfigIni)).unwrap()
}

#[test]
fn stale_base_is_rejected_with_412() {
    let folder = folder("stale");
    write(&folder, None, b"[general]\ngrbl_mode = true\n", T0).unwrap();
    let error = write(&folder, Some(b"something else"), b"new", T0 + 1).unwrap_err();
    assert_eq!((error.status(), error.code()), (412, "stale_config"));
    assert_eq!(config(&folder), b"[general]\ngrbl_mode = true\n");
    let error = write(&folder, None, b"new", T0 + 2).unwrap_err();
    assert_eq!(error.status(), 412, "absent base while the file exists");
    let fresh = self::folder("stale-missing");
    let error = write(&fresh, Some(b"old"), b"new", T0).unwrap_err();
    assert_eq!(error.status(), 412, "non-null base while the file is missing");
    assert!(!fresh.path(BoardFile::ConfigIni).exists());
}

#[test]
fn written_board_folders_stay_private_so_the_board_can_start() {
    use std::os::unix::fs::PermissionsExt;
    let folder = folder("private");
    std::fs::create_dir_all(&folder.state).unwrap();
    std::fs::set_permissions(&folder.state, std::fs::Permissions::from_mode(0o775)).unwrap();
    write(&folder, None, b"[general]\n", T0).unwrap();
    for path in [&folder.sd, &folder.state] {
        assert_eq!(std::fs::metadata(path).unwrap().permissions().mode() & 0o077, 0, "{}", path.display());
    }
}

#[test]
fn backup_is_byte_equal_to_the_old_file() {
    let folder = folder("backup");
    let old = b"[general]\r\ngrbl_mode = true\r\n\xff\n".to_vec();
    write(&folder, None, &old, T0 - 10).unwrap();
    let outcome = write_board_file(
        &folder,
        BoardFile::ConfigIni,
        Some(sha256(&old)),
        b"[general]\ngrbl_mode = false\n",
        WriteReason::ApplyFix,
        &[],
        at(T0),
    )
    .unwrap();
    assert_eq!(outcome.backup.as_deref(), Some("config.ini.bak-20261120-143005"));
    assert_eq!(std::fs::read(folder.sd.join("config.ini.bak-20261120-143005")).unwrap(), old);
    assert_eq!(config(&folder), b"[general]\ngrbl_mode = false\n");
    let leftovers: Vec<_> = std::fs::read_dir(&folder.sd)
        .unwrap()
        .filter_map(|e| e.unwrap().file_name().into_string().ok())
        .filter(|n| n.contains(".tmp-"))
        .collect();
    assert!(leftovers.is_empty(), "{leftovers:?}");
}

#[test]
fn crash_between_backup_and_rename_leaves_the_original() {
    let folder = folder("crash");
    write(&folder, None, b"original\n", T0).unwrap();
    let context = WriteContext { crash_before_rename: true, ..at(T0 + 1) };
    let error = write_board_file(
        &folder,
        BoardFile::ConfigIni,
        Some(sha256(b"original\n")),
        b"replacement\n",
        WriteReason::ApplyFix,
        &[],
        context,
    )
    .unwrap_err();
    assert!(matches!(error, WriteError::Interrupted));
    assert_eq!(config(&folder), b"original\n");
    assert_eq!(list_backups(&folder, BoardFile::ConfigIni).len(), 1);
    let history = std::fs::read_to_string(folder.state.join("config-history.jsonl")).unwrap();
    assert_eq!(history.lines().count(), 1, "no history line for the interrupted write");
}

#[test]
fn restore_round_trip_is_itself_backed_up() {
    let folder = folder("restore");
    write(&folder, None, b"v1\n", T0).unwrap();
    write(&folder, Some(b"v1\n"), b"v2\n", T0 + 1).unwrap();
    let backup = list_backups(&folder, BoardFile::ConfigIni).pop().unwrap();
    assert_eq!(std::fs::read(folder.sd.join(&backup)).unwrap(), b"v1\n");
    let outcome =
        restore_backup(&folder, BoardFile::ConfigIni, &backup, Some(sha256(b"v2\n")), at(T0 + 2)).unwrap();
    assert_eq!(config(&folder), b"v1\n");
    let second = outcome.backup.unwrap();
    assert_eq!(std::fs::read(folder.sd.join(second)).unwrap(), b"v2\n");
    assert!(outcome.history_line.contains("\"reason\":\"restore\""));
    let error =
        restore_backup(&folder, BoardFile::ConfigIni, "../config.ini", Some(sha256(b"v1\n")), at(T0 + 3));
    assert_eq!(error.unwrap_err().status(), 400);
}

#[test]
fn history_line_content() {
    let folder = folder("history");
    write(&folder, None, b"a\n", T0 - 1).unwrap();
    let edits =
        vec![ConfigEdit::SetKey { section: "general".into(), key: "grbl_mode".into(), value: "true".into() }];
    write_board_file(
        &folder,
        BoardFile::ConfigIni,
        Some(sha256(b"a\n")),
        b"b\n",
        WriteReason::ApplyFix,
        &edits,
        at(T0),
    )
    .unwrap();
    let history = std::fs::read_to_string(folder.state.join("config-history.jsonl")).unwrap();
    let lines: Vec<serde_json::Value> = history.lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0]["old_hash"], serde_json::Value::Null);
    assert_eq!(lines[0]["backup"], serde_json::Value::Null);
    assert_eq!(lines[0]["reason"], "apply_fix");
    let last = &lines[1];
    assert_eq!(last["time"], "2026-11-20 14:30:05");
    assert_eq!(last["file"], "config.ini");
    assert_eq!(last["old_hash"], bench_config::smoothie::hex(&sha256(b"a\n")));
    assert_eq!(last["new_hash"], bench_config::smoothie::hex(&sha256(b"b\n")));
    assert_eq!(last["backup"], "config.ini.bak-20261120-143005");
    assert_eq!(last["edits"][0]["op"], "set_key");
    assert_eq!(last["edits"][0]["key"], "grbl_mode");
}

#[test]
fn pruning_keeps_ten_by_exact_pattern() {
    let folder = folder("prune");
    std::fs::create_dir_all(&folder.sd).unwrap();
    std::fs::write(folder.sd.join("config.ini.bak-mine"), b"user file").unwrap();
    std::fs::write(folder.sd.join("simulation.ini.bak-20200101-000000"), b"other file").unwrap();
    let mut previous: Option<Vec<u8>> = None;
    for round in 0..14_u64 {
        let content = format!("round {round}\n").into_bytes();
        write(&folder, previous.as_deref(), &content, T0 + round / 3).unwrap();
        previous = Some(content);
    }
    let backups = list_backups(&folder, BoardFile::ConfigIni);
    assert_eq!(backups.len(), 10, "{backups:?}");
    assert_eq!(std::fs::read(folder.sd.join(backups.last().unwrap())).unwrap(), b"round 12\n");
    assert!(backups.iter().any(|b| b.ends_with("-1")), "same-second writes get a suffix: {backups:?}");
    assert!(folder.sd.join("config.ini.bak-mine").exists());
    assert!(folder.sd.join("simulation.ini.bak-20200101-000000").exists());
}

#[test]
fn read_board_files_reports_hashes_and_states() {
    let folder = folder("read");
    let files = read_board_files(&folder);
    assert!(files.card_empty);
    assert_eq!(files.config, FileState::Missing);
    write(&folder, None, b"[general]\ngrbl_mode = true\n", T0).unwrap();
    let files = read_board_files(&folder);
    assert!(!files.card_empty);
    assert_eq!(files.config.hash(), Some(sha256(b"[general]\ngrbl_mode = true\n")));
    assert!(files.simulation.document().is_none());
}
