#![allow(unsafe_code)]
//! AB-07..AB-10 unit tests (no firmware).
use bench_boards::diagnostics::warning_for_line;
use bench_boards::identity::load_or_create_board_mac;
use bench_boards::mac::{format_mac, parse_local_mac};
use bench_boards::paths::{contains_path, lexically_normal, valid_absolute_runtime_path};
use bench_boards::record_channel::{open_pair, RecordChannel};
use bench_boards::storage::open_fleet_storage;
use bench_wire::body::PaceReport;
use bench_wire::{put_record, record_kind, ROUTE_BENCH};
use std::os::fd::AsRawFd;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

fn fleet_root(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("sb-fleet-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o700)).unwrap();
    d
}

#[test]
fn mac_rules() {
    let mac = parse_local_mac("02:00:00:aa:bb:cc").unwrap();
    assert_eq!(format_mac(&mac), "02:00:00:aa:bb:cc");
    assert!(parse_local_mac("00:11:22:33:44:55").is_none(), "globally administered");
    assert!(parse_local_mac("03:00:00:00:00:01").is_none(), "multicast");
    assert!(parse_local_mac("02:00:00:00:00").is_none());
    assert!(parse_local_mac("02-00-00-00-00-01").is_none());
}

#[test]
fn path_rules() {
    assert_eq!(lexically_normal("/a/b/../c/./d//e"), "/a/c/d/e");
    assert_eq!(lexically_normal("/../.."), "/");
    assert!(valid_absolute_runtime_path("/a/b"));
    for bad in ["", "rel/path", "/", "/a/..", "/a\0b"] {
        assert!(!valid_absolute_runtime_path(bad), "{bad:?}");
    }
    assert!(contains_path("/a/b", "/a/b/c"));
    assert!(contains_path("/a/b", "/a/b"));
    assert!(!contains_path("/a/b", "/a/bc"));
}

#[test]
fn root_lock_contention_and_identity_persistence() {
    let root = fleet_root("lock");
    let first = open_fleet_storage(root.to_str().unwrap(), &[0, 1]).unwrap();
    assert_eq!(open_fleet_storage(root.to_str().unwrap(), &[0, 1]).err(), Some(libc::EWOULDBLOCK));
    let other = open_fleet_storage(root.to_str().unwrap(), &[2]).expect("another board of the same root");
    drop(other);
    let states = first.state_fds();
    let mac0 = load_or_create_board_mac(states[0]).unwrap();
    let mac1 = load_or_create_board_mac(states[1]).unwrap();
    assert_ne!(mac0, mac1);
    assert_eq!(load_or_create_board_mac(states[0]).unwrap(), mac0);
    drop(first);
    let second = open_fleet_storage(root.to_str().unwrap(), &[0, 1]).unwrap();
    assert_eq!(load_or_create_board_mac(second.state_fds()[0]).unwrap(), mac0);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn storage_refuses_loose_root_permissions() {
    let root = fleet_root("perm");
    std::fs::set_permissions(&root, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(open_fleet_storage(root.to_str().unwrap(), &[0]).is_err());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn failed_card_write_back_preserves_image_and_can_retry() {
    use bench_boards::card_images;
    use std::fs;

    let root = fleet_root("write-back");
    let card = root.join("sd");
    fs::create_dir(&card).unwrap();
    fs::write(card.join("config.ini"), b"old").unwrap();
    card_images::create(&root, 64).unwrap();
    let image = card_images::image_path(&root);
    let before = fs::read(&image).unwrap();
    fs::write(card.join("config.ini"), b"new").unwrap();
    let oversized = card.join("oversized.bin");
    fs::File::create(&oversized).unwrap().set_len(65 << 20).unwrap();
    card_images::mark_changed(&root).unwrap();
    assert!(card_images::write_back(&root).is_err());
    assert!(card_images::is_open(&root));
    assert!(fs::read(&image).unwrap() == before, "failed write replaced the previous image");
    assert_eq!(fs::read(card.join("config.ini")).unwrap(), b"new");
    fs::remove_file(oversized).unwrap();
    card_images::write_back(&root).unwrap();
    assert!(!card_images::is_open(&root));
    card_images::extract(&root, false).unwrap();
    assert_eq!(fs::read(card.join("config.ini")).unwrap(), b"new");
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn record_channel_hello_and_pace() {
    let (bench_end, board_end) = open_pair().unwrap();
    let mut channel = RecordChannel::new(bench_end);
    let mut batch = Vec::new();
    let mut hello = 2u16.to_le_bytes().to_vec();
    hello.extend_from_slice(&7u32.to_le_bytes());
    hello.extend_from_slice(&0u64.to_le_bytes());
    hello.extend_from_slice(&1u32.to_le_bytes());
    hello.push(3);
    hello.extend_from_slice(b"abc");
    put_record(&mut batch, record_kind::HELLO, 0, ROUTE_BENCH, 0, &hello);
    let mut pace = 5000u64.to_le_bytes().to_vec();
    pace.extend_from_slice(&[0, 4, 0, 0, 0]);
    put_record(&mut batch, record_kind::PACE, 0, ROUTE_BENCH, 0, &pace);
    // SAFETY: board_end is a valid socket owned by this test.
    unsafe { libc::send(board_end, batch.as_ptr().cast(), batch.len(), 0) };
    let records = channel.poll(1000);
    assert_eq!(records.len(), 2);
    let h = channel.seen.hello.clone().unwrap();
    assert_eq!((h.generation, h.build_id.as_str(), h.ring_capacity), (7, "abc", 1));
    assert_eq!(channel.seen.pace, Some(PaceReport { limit_us: 5000, held: false, ring_occupancy: 4 }));
    channel.grant(9000);
    channel.grant(100); // never lowers
    let mut buf = [0u8; 256];
    // SAFETY: valid buffer.
    let n = unsafe { libc::recv(board_end, buf.as_mut_ptr().cast(), buf.len(), libc::MSG_DONTWAIT) };
    assert!(n > 16);
    assert_eq!(buf[0], record_kind::PACE);
    assert_eq!(u64::from_le_bytes(buf[16..24].try_into().unwrap()), 9000);
    // SAFETY: no second packet is queued.
    assert!(unsafe { libc::recv(board_end, buf.as_mut_ptr().cast(), buf.len(), libc::MSG_DONTWAIT) } < 0);
    let _ = unsafe_owned(board_end).as_raw_fd();
}

fn unsafe_owned(fd: i32) -> std::os::fd::OwnedFd {
    use std::os::fd::FromRawFd;
    // SAFETY: the test owns this descriptor and closes it exactly once here.
    unsafe { std::os::fd::OwnedFd::from_raw_fd(fd) }
}

#[test]
fn diagnostics_mapping() {
    assert_eq!(warning_for_line("board0", "ERROR: Configure failed").unwrap().code, "board.firmware_error");
    assert!(warning_for_line("board0", "INFO: all fine").is_none());
}
