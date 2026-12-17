//! `record` and `replay` subcommands (plan 02 step 2.11): JSONL on stdout, one object per line.
use bench_ingest::replay::{event_hash, replay, ReplayMode};
use bench_ingest::sbrec::{self, entry, Recording};
use bench_ingest::BenchEventKind as K;
use std::collections::BTreeMap;
use std::fmt::Write;

/// Exit code for a corrupt input that was processed up to the corruption.
pub const EXIT_CORRUPT: i32 = 3;

fn load(path: &str) -> Result<Recording, (i32, String)> {
    let data = std::fs::read(path).map_err(|e| (1, format!("{path}: {e}")))?;
    sbrec::read(data.as_slice()).map_err(|e| (EXIT_CORRUPT, format!("{path}: {e:?}")))
}

fn line(value: &serde_json::Value) {
    println!("{value}");
}

fn finish(recording: &Recording) -> i32 {
    if recording.truncated {
        EXIT_CORRUPT
    } else {
        0
    }
}

/// `record inspect FILE`.
pub fn inspect(path: &str, events: bool, limit: usize) -> Result<i32, (i32, String)> {
    let r = load(path)?;
    let mut kinds: BTreeMap<String, u64> = BTreeMap::new();
    for e in &r.entries {
        *kinds.entry(format!("{}:{}", e.board, e.kind)).or_default() += 1;
    }
    let generations: Vec<_> = r
        .entries
        .iter()
        .filter(|e| e.kind == entry::GENERATION_START)
        .map(|e| serde_json::json!({"board": e.board, "generation": e.generation}))
        .collect();
    line(&serde_json::json!({
        "type": "result", "meta": r.meta, "entries": r.entries.len(), "per_board_kind": kinds,
        "generations": generations, "truncated": r.truncated, "footer": r.index.is_some(), "lossy": r.lossy,
        "size_bytes": std::fs::metadata(path).map_or(0, |m| m.len()),
    }));
    if events {
        for ev in replay(&r, ReplayMode::AsFastAsPossible).events.iter().take(limit) {
            line(&serde_json::json!({"type": "event", "event": ev}));
        }
    }
    Ok(finish(&r))
}

/// `replay FILE`.
pub fn run_replay(
    path: &str,
    mode: &str,
    speed: f64,
    until_us: Option<u64>,
    print: &str,
) -> Result<i32, (i32, String)> {
    let r = load(path)?;
    let mode = match mode {
        "fast" => ReplayMode::AsFastAsPossible,
        "realtime" => ReplayMode::Realtime { speed },
        "stepped" => ReplayMode::Stepped { until_us, events: None },
        other => return Err((2, format!("unknown mode {other}"))),
    };
    let result = replay(&r, mode);
    if print == "events" {
        for ev in &result.events {
            line(&serde_json::json!({"type": "event", "event": ev}));
        }
    }
    for w in &result.warnings {
        line(&serde_json::json!({"type": "warning", "code": w.code, "message": w.message}));
    }
    let mut kinds: BTreeMap<&str, u64> = BTreeMap::new();
    let mut steps: BTreeMap<u8, (u64, u64)> = BTreeMap::new();
    for ev in &result.events {
        let name = match &ev.kind {
            K::Step { actuator, positive } => {
                let s = steps.entry(actuator.0).or_default();
                if *positive {
                    s.0 += 1;
                } else {
                    s.1 += 1;
                }
                "step"
            }
            K::Move(piece) => {
                // A fast board's whole-move piece: count its steps per actuator like single step records.
                for (slot, delta) in piece.deltas.iter().enumerate() {
                    let s = steps.entry(u8::try_from(slot).unwrap_or(u8::MAX)).or_default();
                    if *delta > 0 {
                        s.0 += u64::from(delta.unsigned_abs());
                    } else {
                        s.1 += u64::from(delta.unsigned_abs());
                    }
                }
                "move"
            }
            K::FullState(_) => "state",
            K::PinLevel { .. } => "pin",
            K::Duty { .. } => "duty",
            K::PaceReport { .. } => "pace",
            K::Temperature { .. } => "temp",
            _ => "other",
        };
        *kinds.entry(name).or_default() += 1;
    }
    let (verified, uncertain, diverged) = result.counters.iter().fold((0, 0, 0), |a, c| {
        (a.0 + c.2.keyframes_verified, a.1 + c.2.keyframes_uncertain, a.2 + c.2.keyframes_diverged)
    });
    line(&serde_json::json!({
        "type": "summary", "events": result.events.len(), "kinds": kinds, "steps_up_down_per_actuator": steps,
        "keyframes_verified": verified, "keyframes_uncertain": uncertain, "keyframes_diverged": diverged,
        "warnings": result.warnings.len(), "truncated": result.truncated, "hash": event_hash(&result),
    }));
    Ok(finish(&r))
}

/// `hash FILE`.
pub fn hash(path: &str) -> Result<i32, (i32, String)> {
    let r = load(path)?;
    println!("{}", event_hash(&replay(&r, ReplayMode::AsFastAsPossible)));
    Ok(finish(&r))
}

/// `record log FILE`: step-resolution text, one line per decoded event.
pub fn log(path: &str, out: Option<&str>) -> Result<i32, (i32, String)> {
    let r = load(path)?;
    let mut text = String::new();
    for ev in replay(&r, ReplayMode::AsFastAsPossible).events {
        // Written straight into `text`: one allocation-free line per event on large recordings.
        let _ = write!(text, "{:>12} b{} g{} ", ev.time.0, ev.board, ev.generation);
        let _ = match &ev.kind {
            K::Step { actuator, positive } => {
                write!(text, "step a{} {}", actuator.0, if *positive { "+" } else { "-" })
            }
            K::PinLevel { pin, level } => {
                write!(text, "pin {} {}", pin.name().unwrap_or_default(), u8::from(*level))
            }
            K::Duty { channel, duty, frequency_hz } => {
                write!(text, "duty {} {duty:.4} {frequency_hz}Hz", channel.0)
            }
            K::Temperature { channel, celsius, heater_on } => {
                write!(text, "temp {} {celsius:.2} heater={}", channel.0, u8::from(*heater_on))
            }
            K::ToolSelected { tool } => write!(text, "tool {tool}"),
            K::PaceReport { limit, held, .. } => {
                write!(text, "pace limit={} held={}", limit.0, u8::from(*held))
            }
            K::FullState(_) => write!(text, "state"),
            K::Move(piece) => {
                write!(
                    text,
                    "move {}us shape={:.3} deltas={:?}",
                    piece.duration_us, piece.shape, piece.deltas
                )
            }
            other => write!(
                text,
                "{}",
                format!("{other:?}").split([' ', '(', '{']).next().unwrap_or("event").to_lowercase()
            ),
        };
        text.push('\n');
    }
    match out {
        Some(p) => std::fs::write(p, text).map_err(|e| (1, format!("{p}: {e}")))?,
        None => print!("{text}"),
    }
    Ok(finish(&r))
}

/// `record compress FILE [--out PATH]`: writes `FILE.zst` (or `out`), a stream that every other command reads.
pub fn compress(path: &str, out: Option<&str>, level: i32) -> Result<i32, (i32, String)> {
    let data = std::fs::read(path).map_err(|e| (1, format!("{path}: {e}")))?;
    let packed = sbrec::compress(&data, level).map_err(|e| (1, e.to_string()))?;
    let target = out.map_or_else(|| format!("{path}.zst"), str::to_owned);
    std::fs::write(&target, &packed).map_err(|e| (1, format!("{target}: {e}")))?;
    line(
        &serde_json::json!({"type": "result", "output": target, "from_bytes": data.len(), "to_bytes": packed.len()}),
    );
    Ok(0)
}

/// `convert RAWREC OUT.sbrec`: converts a plan 13 `.rawrec` fixture.
pub fn convert(path: &str, out: &str) -> Result<i32, (i32, String)> {
    let data = std::fs::read(path).map_err(|e| (1, format!("{path}: {e}")))?;
    let meta = sbrec::Meta {
        created: String::new(),
        bench_version: env!("CARGO_PKG_VERSION").into(),
        machine_id: "converted".into(),
        note: format!("converted from {path}"),
        ..Default::default()
    };
    let file = std::fs::File::create(out).map_err(|e| (1, format!("{out}: {e}")))?;
    bench_ingest::rawrec::convert(&data, std::io::BufWriter::new(file), &meta)
        .map_err(|e| (EXIT_CORRUPT, e))?;
    line(&serde_json::json!({"type": "result", "output": out}));
    Ok(0)
}
