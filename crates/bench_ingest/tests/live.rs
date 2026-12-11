//! Live source and return path on real socket pairs (plan 02 step 2.7).
#![allow(unsafe_code)]
use bench_ingest::channel::{BoardChannelSource, SourceResult};
use bench_ingest::event::GenerationEndReason;
use bench_ingest::return_writer::ReturnWriter;
use bench_types::PinIndex;
use bench_wire::{parse_records, record_kind as k};
use std::os::fd::RawFd;
use std::time::{Duration, Instant};

fn pair() -> (RawFd, RawFd) {
    let mut fds = [0 as RawFd; 2];
    // SAFETY: valid array.
    assert_eq!(unsafe { libc::socketpair(libc::AF_UNIX, libc::SOCK_SEQPACKET, 0, fds.as_mut_ptr()) }, 0);
    (fds[0], fds[1])
}

fn send(fd: RawFd, bytes: &[u8]) {
    // SAFETY: valid buffer.
    assert!(unsafe { libc::send(fd, bytes.as_ptr().cast(), bytes.len(), 0) } >= 0);
}

fn recv_all(fd: RawFd) -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    let mut buf = vec![0u8; 65536];
    loop {
        // SAFETY: valid buffer.
        let n = unsafe { libc::recv(fd, buf.as_mut_ptr().cast(), buf.len(), libc::MSG_DONTWAIT) };
        if n <= 0 {
            return out;
        }
        out.push(buf[..n as usize].to_vec());
    }
}

fn next_packet(source: &BoardChannelSource) -> SourceResult {
    for _ in 0..100 {
        match source.next(Duration::from_millis(50)) {
            SourceResult::Timeout | SourceResult::GenerationStarted { .. } => {}
            other => return other,
        }
    }
    SourceResult::Timeout
}

#[test]
fn packets_cross_intact_and_in_order_and_an_oversized_one_is_flagged() {
    let (bench, firmware) = pair();
    let mut source = BoardChannelSource::new(64);
    source.attach(2, 9, bench);
    for i in 0..5u8 {
        send(firmware, &[i; 20]);
    }
    for i in 0..5u8 {
        let SourceResult::Packet(p) = next_packet(&source) else { panic!("no packet {i}") };
        assert_eq!((p.board, p.generation, p.bytes, p.truncated), (2, 9, vec![i; 20], false));
    }
    send(firmware, &vec![7u8; 65537]);
    send(firmware, &[1, 2, 3]);
    let SourceResult::Packet(big) = next_packet(&source) else { panic!() };
    assert!(big.truncated);
    let SourceResult::Packet(after) = next_packet(&source) else { panic!() };
    assert_eq!(after.bytes, vec![1, 2, 3]);
}

#[test]
fn eof_ends_the_generation_and_stop_is_prompt() {
    let (bench, firmware) = pair();
    let mut source = BoardChannelSource::new(8);
    source.attach(0, 1, bench);
    // SAFETY: closing our own end.
    unsafe { libc::close(firmware) };
    let end = Instant::now() + Duration::from_secs(3);
    loop {
        match source.next(Duration::from_millis(100)) {
            SourceResult::GenerationEnded { board: 0, generation: 1, reason: GenerationEndReason::Eof } => {
                break
            }
            _ if Instant::now() > end => panic!("no end"),
            _ => {}
        }
    }
    let (bench2, firmware2) = pair();
    source.attach(1, 1, bench2);
    let started = Instant::now();
    source.stop();
    assert!(started.elapsed() < Duration::from_millis(500));
    // SAFETY: closing our own end.
    unsafe { libc::close(firmware2) };
}

#[test]
fn a_full_reader_queue_does_not_block_generation_replacement() {
    let (bench, firmware) = pair();
    let mut source = BoardChannelSource::new(1);
    source.attach(0, 1, bench);
    send(firmware, &[1]);
    send(firmware, &[2]);
    let deadline = Instant::now() + Duration::from_secs(2);
    while source.max_packet_depth() == 0 {
        assert!(Instant::now() < deadline, "reader never filled its queue");
        std::thread::sleep(Duration::from_millis(1));
    }
    let (replacement, replacement_firmware) = pair();
    let started = Instant::now();
    source.attach(0, 2, replacement);
    assert!(started.elapsed() < Duration::from_millis(500));
    let next = || source.next(Duration::ZERO);
    assert_eq!(next(), SourceResult::GenerationStarted { board: 0, generation: 1, context: None });
    assert!(matches!(next(), SourceResult::Packet(packet) if packet.bytes == [1]));
    assert_eq!(
        next(),
        SourceResult::GenerationEnded { board: 0, generation: 1, reason: GenerationEndReason::Reset }
    );
    assert_eq!(next(), SourceResult::GenerationStarted { board: 0, generation: 2, context: None });
    assert_eq!(source.max_packet_depth(), 1);
    // SAFETY: the test owns the firmware ends.
    unsafe {
        libc::close(firmware);
        libc::close(replacement_firmware);
    }
}

#[test]
fn flush_orders_hello_then_inputs_then_one_pace_within_4096_bytes() {
    let (bench, firmware) = pair();
    let mut w = ReturnWriter::new(bench);
    w.request_hello();
    for pin in 0..300u16 {
        w.set_input(PinIndex((pin % 176) as u8), pin % 2 == 0);
    }
    w.probe_ready(PinIndex(26), 41);
    w.grant(500);
    w.grant(100);
    let result = w.flush();
    assert!(!result.pending);
    let packets = recv_all(firmware);
    assert!(!packets.is_empty() && packets.iter().all(|p| p.len() <= 4096), "{} packets", packets.len());
    let kinds: Vec<u8> = packets.iter().flat_map(|p| parse_records(p).unwrap()).map(|r| r.kind).collect();
    assert_eq!(kinds[0], k::HELLO);
    assert_eq!(kinds.iter().map(|k| usize::from(*k == k::PACE)).sum::<usize>(), 1);
    assert_eq!(*kinds.last().unwrap(), k::PACE, "the single Pace comes after every Input");
    let final_packet = parse_records(packets.last().unwrap()).unwrap();
    let [ready, grant] = &final_packet[final_packet.len() - 2..] else { unreachable!() };
    assert_eq!((ready.kind, ready.index, ready.payload.as_slice()), (k::PROBE, 26, &[41, 0, 0, 0][..]));
    assert_eq!(
        grant.index, 0b1111,
        "the simulator requests probe and homing arms, input observations and homing debounce"
    );
    assert!(final_packet[..final_packet.len() - 2].iter().any(|record| record.kind == k::INPUT));
    assert_eq!(
        u64::from_le_bytes(grant.payload[..8].try_into().unwrap()),
        500,
        "a lower ceiling never replaces a higher one"
    );
    // SAFETY: closing both ends.
    unsafe {
        libc::close(bench);
        libc::close(firmware);
    }
}

#[test]
fn a_full_socket_keeps_the_latest_state_until_it_drains() {
    let (bench, firmware) = pair();
    // SAFETY: shrink the send buffer so the socket fills quickly.
    unsafe {
        let small: libc::c_int = 4096;
        libc::setsockopt(bench, libc::SOL_SOCKET, libc::SO_SNDBUF, (&raw const small).cast(), 4);
    }
    let mut w = ReturnWriter::new(bench);
    let mut round = 0u64;
    loop {
        round += 1;
        w.set_input(PinIndex(3), round.is_multiple_of(2));
        w.grant(round * 10);
        if w.flush().pending || round > 100_000 {
            break;
        }
    }
    assert!(round < 100_000, "the socket never filled");
    w.set_input(PinIndex(3), true);
    w.set_input(PinIndex(4), false);
    w.grant(10_000_000);
    recv_all(firmware);
    while w.flush().pending {
        recv_all(firmware);
    }
    let rest = recv_all(firmware);
    let records: Vec<_> = rest.iter().flat_map(|p| parse_records(p).unwrap()).collect();
    let last_grant = records.iter().rev().find(|r| r.kind == k::PACE).unwrap();
    assert_eq!(u64::from_le_bytes(last_grant.payload[..8].try_into().unwrap()), 10_000_000);
    let last_pin3 = records.iter().rev().find(|r| r.kind == k::INPUT && r.index == 3).unwrap();
    assert_eq!(last_pin3.payload[0], 1);
    // SAFETY: closing both ends.
    unsafe {
        libc::close(bench);
        libc::close(firmware);
    }
}

#[test]
fn a_new_generation_reasserts_active_overrides_before_the_first_grant() {
    let (bench1, firmware1) = pair();
    let mut w = ReturnWriter::new(bench1);
    w.set_input(PinIndex(37), true);
    w.set_input(PinIndex(9), false);
    w.release_input(PinIndex(9));
    w.grant(1000);
    let _ = w.flush();
    // This grant is still queued when the old connection is replaced.
    w.grant(2000);
    let (bench2, firmware2) = pair();
    w.new_generation(bench2);
    w.grant(50);
    let _ = w.flush();
    let records: Vec<_> = recv_all(firmware2).iter().flat_map(|p| parse_records(p).unwrap()).collect();
    assert_eq!(records[0].kind, k::INPUT);
    assert_eq!((records[0].index, records[0].payload[0]), (37, 1));
    let grant = records.last().unwrap();
    assert_eq!(grant.kind, k::PACE);
    assert_eq!(u64::from_le_bytes(grant.payload[..8].try_into().unwrap()), 50);
    assert_eq!(records.len(), 2, "the released pin is not re-asserted");
    // SAFETY: closing the descriptors.
    unsafe {
        for fd in [bench1, bench2, firmware1, firmware2] {
            libc::close(fd);
        }
    }
}

#[test]
fn queued_pulses_survive_socket_backpressure_in_original_order() {
    let (bench, firmware) = pair();
    let small: libc::c_int = 4096;
    // SAFETY: the bench socket and buffer-size argument are valid.
    let status =
        unsafe { libc::setsockopt(bench, libc::SOL_SOCKET, libc::SO_SNDBUF, (&raw const small).cast(), 4) };
    assert_eq!(status, 0);
    let mut writer = ReturnWriter::new(bench);
    let levels: Vec<_> = (0..4400).map(|offset| (100 + offset, offset % 2 == 0)).collect();
    for &(at, level) in &levels {
        writer.set_input_at(PinIndex(3), level, at);
    }
    writer.grant(12_000);
    assert!(writer.flush().pending, "the small socket should force retries");
    let mut received = recv_all(firmware);
    loop {
        let result = writer.flush();
        received.extend(recv_all(firmware));
        if !result.pending {
            break;
        }
        assert!(result.packets > 0, "draining the peer must permit more writes");
    }
    let records: Vec<_> = received.iter().flat_map(|packet| parse_records(packet).unwrap()).collect();
    let (grant, inputs) = records.split_last().unwrap();
    assert_eq!(grant.kind, k::PACE);
    let actual: Vec<_> = inputs
        .iter()
        .map(|input| {
            assert_eq!((input.kind, input.index), (k::INPUT, 3));
            (input.time_us, input.payload[0] == 1)
        })
        .collect();
    assert_eq!(actual, levels);
    // SAFETY: closing the two test descriptors after the writer's last use.
    unsafe {
        libc::close(bench);
        libc::close(firmware);
    }
}
