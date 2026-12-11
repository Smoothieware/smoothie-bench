//! `from_sbwp` stock (spec 06 6.14.8): the host restores a saved workpiece, restores it again on reset and can
//! rebuild it at another pitch.
use bench_simulator::workpiece_host::WorkpieceHost;
use bench_types::resolution::ResolutionCommand;
use bench_types::snapshot::ControlCommand;
use bench_types::workpiece::{StockShape, WorkpieceCreate};
use bench_types::SimTime;
use bench_workpiece::export::{encode_sbwp, encode_stl};
use bench_workpiece::journal::ChangeSource;
use bench_workpiece::ops::{EditOp, InitialShape, WorkpieceConfig};
use bench_workpiece::types::MaterialId;
use bench_workpiece::TriDexelWorkpiece;
use glam::DVec3;
use std::path::Path;

#[test]
fn a_saved_workpiece_is_opened_reset_and_resampled() {
    let size = DVec3::new(10.0, 8.0, 4.0);
    let config =
        WorkpieceConfig::new("old", DVec3::ZERO, size, 0.25, InitialShape::Block { material: MaterialId(1) });
    let mut saved = TriDexelWorkpiece::create(config, 1).unwrap();
    // A 4 x 4 x 2 mm pocket leaves about 288 of 320 mm3, which a rebuild without the saved ops would not give.
    let pocket = EditOp::SubtractBox { min: DVec3::new(2.0, 2.0, 2.0), max: DVec3::new(6.0, 6.0, 5.0) };
    saved.apply(&pocket, SimTime(0), &ChangeSource::User).unwrap();
    let left = saved.volume().total_mm3;
    assert!((left - 288.0).abs() < 1.0, "{left}");
    let path = std::env::temp_dir().join(format!("saved-stock-{}.sbwp", std::process::id()));
    std::fs::write(&path, encode_sbwp(&saved)).unwrap();
    for mode in ["full", "inherit"] {
        open_reset_resample(&path, size, &saved, mode);
    }
    std::fs::remove_file(&path).unwrap();
}

fn open_reset_resample(path: &Path, size: DVec3, saved: &TriDexelWorkpiece, mode: &str) {
    let request = WorkpieceCreate {
        id: "wp_main".into(),
        name: "saved".into(),
        shape: StockShape::FromSbwp { file: path.to_string_lossy().into_owned(), size_mm: size.to_array() },
        origin_in_machine_mm: [0.0; 3],
        material: "aluminium_6061".into(),
        pitch_mm: 0.25,
        resolution_mode: mode.into(),
        rotation_deg: [0.0; 3],
    };
    let mut host = WorkpieceHost::default();
    host.create(&serde_json::to_string(&request).unwrap()).unwrap();
    assert_eq!(host.workpiece().unwrap().checksum(), saved.checksum());
    let stl = path.with_extension(format!("{mode}.stl"));
    host.command(&ControlCommand::ExportWorkpiece {
        id: request.id.clone(),
        format: "stl".into(),
        path: stl.to_string_lossy().into_owned(),
        level: None,
    })
    .unwrap()
    .unwrap();
    let actual = std::fs::read(&stl).unwrap();
    let expected = encode_stl(saved).unwrap();
    assert_eq!(&actual[80..], &expected[80..], "default export is full-resolution");
    std::fs::remove_file(&stl).unwrap();
    let resample = ResolutionCommand::Resample { job_id: "j1".into(), pitch_mm: 0.5 };
    host.resolution_command(&serde_json::to_string(&resample).unwrap(), 0).unwrap();
    let rebuilt = host.workpiece().unwrap();
    assert!((rebuilt.config().full_pitch_mm - 0.5).abs() < 1e-12);
    // Rebuild starts with the saved stock and replays each edit after that reset.
    assert_eq!(rebuilt.op_log().len(), saved.op_log().len(), "{mode}: the saved ops are replayed");
    if mode == "full" {
        // Coarse cells overstate volumes, so only the full-resolution run measures the pocket.
        let volume = rebuilt.volume().total_mm3;
        assert!((volume - 288.0).abs() < 4.0, "{volume}");
    }
    // Reset returns to the saved file, at the file's pitch.
    host.reset("wp_main").unwrap();
    let again = host.workpiece().unwrap();
    assert!((again.config().full_pitch_mm - 0.25).abs() < 1e-12);
    assert_eq!(again.checksum(), saved.checksum(), "{mode}");
}
