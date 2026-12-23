//! The Makera boards under the bench's launcher: boot, declarations and the framed console.
//!
//! Needs `out/firmware/smoothie-bench-makera-{carvera,z1}` (`scripts/makera-build.sh`); run from the repository
//! root: `makera_check`.
#[allow(dead_code)]
#[path = "../tests/live/mod.rs"]
mod live;

use bench_boards::harness::{BoardSlot, FleetRunner};
use bench_wire::record_kind;
use live::{card_root, declarations, free_base};
use std::io::{Read, Write};
use std::time::{Duration, Instant};

/// A Makera frame: header, length, type, data, CRC-16/XMODEM, footer.
fn frame(kind: u8, data: &[u8]) -> Vec<u8> {
    let mut body = u16::try_from(data.len() + 3).unwrap().to_be_bytes().to_vec();
    body.push(kind);
    body.extend_from_slice(data);
    let crc = body.iter().fold(0u16, |crc, &byte| {
        (0..8).fold(crc ^ (u16::from(byte) << 8), |c, _| if c & 0x8000 != 0 { (c << 1) ^ 0x1021 } else { c << 1 })
    });
    let mut out = vec![0x86, 0x68];
    out.extend(body);
    out.extend(crc.to_be_bytes());
    out.extend([0x55, 0xaa]);
    out
}

fn boots(model: u8, family: &str) {
    let binary = format!("{}/out/firmware/smoothie-bench-makera-{family}", std::env::current_dir().unwrap().display());
    let root = card_root(&format!("makera-{model}"), &[]);
    let mut slot = BoardSlot::numbered(0, free_base(u64::from(model) * 0x5eed));
    slot.makera_model = Some(model);
    let port = slot.ports.redirects[0].host_port;
    let mut fleet =
        FleetRunner::start_boards(&binary, root.to_str().unwrap(), &[slot], 3, Duration::from_mins(10)).unwrap();
    fleet.channels[0].keep = true;

    let mut console = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    console.set_read_timeout(Some(Duration::from_millis(1))).unwrap();
    let mut answers = Vec::new();
    let (started, mut granted, mut asked) = (Instant::now(), 0, false);
    while started.elapsed() < Duration::from_secs(120) {
        granted = granted.max(fleet.channels[0].seen.max_time_us) + 20_000;
        fleet.channels[0].grant(granted);
        fleet.channels[0].poll(5);
        fleet.outputs[0].drain();
        if !asked && granted > 3_000_000 {
            let _ = console.write_all(&frame(0xa1, b"?"));
            let _ = console.write_all(&frame(0xa2, b"version\n"));
            println!("asked at {granted} us, reached {} us, pid {}", fleet.channels[0].seen.max_time_us, fleet.pid(0));
            asked = true;
        }
        let mut buffer = [0; 4096];
        if let Ok(count) = console.read(&mut buffer) {
            answers.extend_from_slice(&buffer[..count]);
        }
        if String::from_utf8_lossy(&answers).contains("version = 2.3.1c") {
            break;
        }
    }
    let declared = declarations(&fleet.channels[0].log);
    let parsed = bench_wire::declare::parse(&format!("{declared}\n"), &mut 0);
    let text = String::from_utf8_lossy(&answers).into_owned();
    let output: Vec<_> = fleet.outputs[0].entries_after(0);
    let states = fleet.channels[0].log.iter().filter(|r| r.kind == record_kind::STATE).count();
    fleet.stop();
    let _ = std::fs::remove_dir_all(&root);
    println!("DECLARED\n{declared}\nANSWERS {text:?}\nOUTPUT {output:?}");
    assert!(text.contains("version = 2.3.1c"), "no version answer");
    assert!(text.contains('<'), "no status report");
    assert!(parsed.bad.is_empty(), "bad declaration lines: {:?}", parsed.bad);
    let axes: std::collections::BTreeSet<_> = declared
        .lines()
        .filter_map(|line| line.strip_prefix("A ")?.split_whitespace().next())
        .collect();
    // The Z1 spare motor shares the Z step pin and must not consume its steps.
    assert_eq!(axes.len(), if family == "z1" { 4 } else { 5 }, "distinct driven axes");
    assert!(states > 0, "no state records");
}

fn main() {
    boots(1, "carvera");
    boots(2, "carvera");
    boots(3, "z1");
    boots(4, "z1");
}
