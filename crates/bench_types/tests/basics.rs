//! M0 step 1.10 tests for `bench_types`.
use bench_types::geometry::Isometry3;
use bench_types::ids::{AxisId, BoardId, MachineId};
use bench_types::logging::{BenchLogger, LogEvent, LogScope, RecordingLogger};
use bench_types::time::{SimDuration, SimTime};
use bench_types::warning::{default_severity, WarningSeverity, ALL_WARNING_CODES, RESOLUTION_WARNING_CODES};
use glam::{DQuat, DVec3};
use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

struct Lcg(u64);
impl Lcg {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        ((self.0 >> 11) as f64) / ((1u64 << 53) as f64) * 2.0 - 1.0
    }
    fn iso(&mut self) -> Isometry3 {
        let q = DQuat::from_xyzw(self.next(), self.next(), self.next(), self.next() + 2.0).normalize();
        Isometry3 {
            rotation: q,
            translation: DVec3::new(self.next() * 50.0, self.next() * 50.0, self.next() * 50.0),
        }
    }
}

#[test]
fn ids_valid() {
    assert!(MachineId::new("mill_3axis-300").is_valid());
    for bad in ["", "Upper", "has space", "ünï"] {
        assert!(!MachineId::new(bad).is_valid(), "{bad}");
    }
    assert!(!MachineId::new("a".repeat(65)).is_valid());
    assert!(MachineId::new("a".repeat(64)).is_valid());
}

#[test]
fn ids_serde_roundtrip() {
    let m = MachineId::new("m1");
    assert_eq!(serde_json::from_str::<MachineId>(&serde_json::to_string(&m).unwrap()).unwrap(), m);
    assert_eq!(serde_json::to_string(&AxisId('x')).unwrap(), "\"x\"");
}

#[test]
fn simtime_ordering_and_saturation() {
    assert_eq!(SimTime(5).saturating_since(SimTime(9)), SimDuration(0));
    assert_eq!(SimTime(u64::MAX - 1).plus(SimDuration(10)), SimTime(u64::MAX));
    assert!(SimTime(1) < SimTime(2));
}

#[test]
#[allow(clippy::many_single_char_names)]
fn isometry_compose_inverse() {
    let mut rng = Lcg(7);
    for _ in 0..50 {
        let (a, b, c) = (rng.iso(), rng.iso(), rng.iso());
        let id = a.compose(&a.inverse());
        assert!(id.translation.length() < 1e-9 && id.rotation.dot(DQuat::IDENTITY).abs() > 1.0 - 1e-12);
        let p = DVec3::new(1.0, 2.0, 3.0);
        let l = a.compose(&b).compose(&c).transform_point(p);
        let r = a.compose(&b.compose(&c)).transform_point(p);
        assert!((l - r).length() < 1e-9);
        assert!((a.to_affine().transform_point3(p) - a.transform_point(p)).length() < 1e-9);
    }
}

#[test]
fn isometry_slerp_endpoints() {
    let mut rng = Lcg(11);
    let (a, b) = (rng.iso(), rng.iso());
    let s0 = a.lerp_slerp(&b, 0.0);
    let s1 = a.lerp_slerp(&b, 1.0);
    assert!((s0.translation - a.translation).length() < 1e-9 && s0.rotation.angle_between(a.rotation) < 1e-6);
    assert!((s1.translation - b.translation).length() < 1e-9 && s1.rotation.angle_between(b.rotation) < 1e-6);
}

#[test]
fn warning_codes_unique_and_wellformed() {
    let mut seen = std::collections::HashSet::new();
    let spec = std::fs::read_dir(root().join("docs/spec")).ok().map(|d| {
        d.filter_map(Result::ok).filter_map(|e| std::fs::read_to_string(e.path()).ok()).collect::<String>()
    });
    for (code, _) in ALL_WARNING_CODES {
        // The probing, input and workshop codes keep the upper-case names fixed by specs 05, 06, 07 and plan 23.
        if ![
            "INPUT_USER_OVERRIDE",
            "PROBE_LATE_EDGE",
            "PROBE_CRASH",
            "PROBE_MESH_UNAVAILABLE",
            "PROBE_NO_CONTACT",
            "PROBE_ARMED_WHILE_CUTTING",
            "INPUT_OVERRIDE_UNREAD",
            "RETURN_CHANNEL_UNAVAILABLE",
            "PROBE_FALSE_TRIGGER",
            "UNSUPPORTED_FEATURE",
            "WKS_PART_NOT_HELD",
        ]
        .contains(code)
        {
            let (family, name) = code.split_once('.').expect("dot");
            assert!(family.bytes().all(|b| b.is_ascii_lowercase()), "{code}");
            assert!(
                !name.is_empty()
                    && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'),
                "{code}"
            );
        }
        assert!(seen.insert(*code), "duplicate {code}");
        if let Some(text) = &spec {
            assert!(text.contains(code), "undocumented warning code {code}");
        }
    }
    let _ = WarningSeverity::Info;
}

#[test]
fn resolution_codes_are_upper_case_documented_and_have_a_severity() {
    let spec = std::fs::read_to_string(root().join("docs/spec/12-adaptive-resolution.md")).ok();
    for (code, severity) in RESOLUTION_WARNING_CODES {
        assert!(code.starts_with("RES_") || code.starts_with("FLOW_"), "{code}");
        assert!(code.bytes().all(|b| b.is_ascii_uppercase() || b == b'_'), "{code}");
        assert_eq!(default_severity(code), Some(*severity));
        if let Some(text) = &spec {
            assert!(text.contains(code), "undocumented resolution code {code}");
        }
    }
    assert_eq!(default_severity("ingest.dropped"), Some(WarningSeverity::Problem));
    assert_eq!(default_severity("nothing.like_this"), None);
}

#[test]
fn recording_logger_depths() {
    let logger = RecordingLogger::default();
    let ev = || LogEvent::ServerReady { startup_ms: 1 };
    logger.log(ev());
    {
        let _g1 = logger.enter(LogScope("a".into()));
        logger.log(ev());
        {
            let _g2 = logger.enter(LogScope("b".into()));
            logger.log(ev());
        }
        logger.log(ev());
    }
    logger.log(ev());
    let depths: Vec<u32> = logger.events().iter().map(|(d, _)| *d).collect();
    assert_eq!(depths, [0, 1, 2, 1, 0]);
}

#[test]
fn log_event_json_shape() {
    let v = serde_json::to_value(LogEvent::ServerReady { startup_ms: 5 }).unwrap();
    assert_eq!(v["type"], "server_ready");
    assert_eq!(v["data"]["startup_ms"], 5);
}

#[test]
fn ts_export_exists() {
    // ts-rs writes below TS_RS_EXPORT_DIR (.cargo/config.toml) so the source tree stays untouched; the export path
    // `../../../shared-types/generated/` then lands in `<export root>/shared-types/generated`.
    let dir = std::env::var_os("TS_RS_EXPORT_DIR").map_or_else(
        || root().join("shared-types/generated"),
        |d| {
            PathBuf::from(d)
                .ancestors()
                .nth(3)
                .unwrap_or(std::path::Path::new("/"))
                .join("shared-types/generated")
        },
    );
    for name in ["MachineId.ts", "BoardId.ts", "Warning.ts"] {
        assert!(dir.join(name).is_file(), "{name} missing in {}", dir.display());
    }
}

#[test]
fn unsafe_only_in_allowed_modules() {
    fn walk(dir: &std::path::Path, out: &mut Vec<PathBuf>) {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                if p.file_name().is_some_and(|n| n != "target" && n != "tests") {
                    walk(&p, out);
                }
            } else if p.extension().is_some_and(|x| x == "rs") {
                out.push(p);
            }
        }
    }
    let mut files = Vec::new();
    walk(&root().join("crates"), &mut files);
    for f in files {
        let text = std::fs::read_to_string(&f).unwrap();
        let uses = text.lines().any(|l| {
            let t = l.trim_start();
            !t.starts_with("//")
                && (t.contains("unsafe {") || t.contains("unsafe fn") || t.contains("unsafe impl"))
        });
        let crate_root = f.ancestors().find(|a| a.join("Cargo.toml").is_file()).unwrap().join("src");
        let crate_allows = ["lib.rs", "main.rs"].iter().any(|n| {
            std::fs::read_to_string(crate_root.join(n)).is_ok_and(|t| t.contains("allow(unsafe_code"))
        });
        assert!(
            !uses || text.contains("allow(unsafe_code") || crate_allows,
            "unsafe without allow in {}",
            f.display()
        );
    }
}

#[test]
fn board_id_range() {
    for i in 0..=255u16 {
        assert!(BoardId::parse(&format!("board{i}")).is_some(), "{i}");
    }
    for bad in ["board256", "Board0", "board00", "board", "board-1"] {
        assert!(BoardId::parse(bad).is_none(), "{bad}");
    }
}
