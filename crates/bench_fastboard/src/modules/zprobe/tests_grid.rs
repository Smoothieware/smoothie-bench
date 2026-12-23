//! Cartesian and delta grid leveling on the module test rig, against a synthetic tilted bed.
use super::super::endstops::tests::{board, Rig};
use super::tests_strategies::{actuator_z, close, model, z_at, Bed, PROBE};
use crate::motion::Compensation;

/// A fresh SD folder for the grid files.
fn sd(rig: &Rig, name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("bench-zprobe-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("sd dir");
    rig.board.borrow_mut().sd = crate::sd::SdCard::new(dir.clone());
    dir
}

fn cart(extra: &str) -> String {
    format!(
        "{PROBE}leveling = cartesian grid\n[cartesian grid leveling strategy]\nx_size = 40\ny_size = 40\n\
         grid_x_size = 5\ngrid_y_size = 5\ndo_home = false\nsave = true\ninitial_height = 10\n{extra}"
    )
}

fn floats(line: &str) -> Vec<f64> {
    line.split_whitespace().map(|v| v.parse().expect("number")).collect()
}

#[test]
fn cart_grid_probes_saves_loads_and_clears() {
    let (mut rig, log) = board(&cart(""));
    assert!(
        log.contains(&"INFO: config-zprobe: loaded cartesian grid leveling strategy\n".to_owned()),
        "{log:?}"
    );
    let dir = sd(&rig, "cart");
    let bed = Bed { z0: -5.0, ax: 0.01, ay: -0.02 };
    model(&mut rig, bed, 1000.0);
    assert_eq!(rig.run_line("M374"), "error:No grid to save\nok\n");
    let reply = rig.run_line("G31");
    assert!(reply.starts_with("Rectangular Grid Probe...\nProbe start ht: 2.000 mm, start MCS x,y: 0.000,0.000, \
                               rectangular bed width,height in mm: 40.000,40.000, grid size: 5x5\nprobe at 0,0 is "));
    assert_eq!(reply.lines().filter(|l| l.starts_with("DEBUG: X")).count(), 25, "{reply}");
    assert!(reply.ends_with("Probe completed. Enter M374 to save this grid\nok\n"), "{reply}");
    // Serpentine: the second row starts at the far end.
    let debug: Vec<&str> = reply.lines().filter(|l| l.starts_with("DEBUG: X")).collect();
    assert!(debug[5].starts_with("DEBUG: X40.000, Y10.000, Z"), "{reply}");
    let rows: Vec<Vec<f64>> = reply
        .lines()
        .filter(|l| l.split_whitespace().count() == 5 && !l.starts_with("DEBUG"))
        .map(floats)
        .collect();
    assert_eq!(rows.len(), 5, "{reply}");
    for (y, row) in rows.iter().enumerate() {
        for (x, z) in row.iter().enumerate() {
            let want = bed.at(10.0 * x as f64, 10.0 * y as f64) - bed.at(0.0, 0.0);
            assert!(close(*z, want, 0.03), "grid {x},{y}: {z} vs {want}\n{reply}");
        }
    }
    assert!(matches!(rig.board.borrow().motion.compensation(), Compensation::CartGrid(_)));
    // Moves at Z0 follow the probed surface, relative to the reference probe at X0 Y0.
    let base = z_at(&mut rig, 0.0, 0.0);
    for (x, y) in [(40.0, 0.0), (0.0, 40.0), (25.0, 15.0)] {
        let got = z_at(&mut rig, x, y) - base;
        let want = bed.at(x, y) - bed.at(0.0, 0.0);
        assert!(close(got, want, 0.04), "X{x} Y{y}: {got} vs {want}");
    }
    assert_eq!(rig.run_line("M374"), "grid saved to /sd/cartesian.grid\nok\n");
    let bytes = std::fs::read(dir.join("cartesian.grid")).expect("grid file");
    assert_eq!(bytes.len(), 1 + 8 + 25 * 4);
    assert_eq!(&bytes[1..5], &40.0_f32.to_le_bytes());
    assert!(rig
        .run_line("M500")
        .contains(";Probe offsets:\nM565 X0.00000 Y0.00000 Z0.00000\n;Load saved grid\nM375\n"));
    assert_eq!(rig.run_line("M370"), "grid cleared and disabled\nok\n");
    rig.run_line("M400");
    assert!(!rig.board.borrow().motion.compensation().is_set());
    assert!(close(actuator_z(&rig), base, 0.02), "Z back to the uncompensated height");
    assert_eq!(rig.run_line("M375"), "grid loaded, grid: (40.000000, 40.000000), size: 5 x 5\nok\n");
    assert!(matches!(rig.board.borrow().motion.compensation(), Compensation::CartGrid(_)));
    let printed = rig.run_line("M375.1");
    assert_eq!(printed.lines().count(), 6, "{printed}");
    assert_eq!(rig.run_line("M561"), "grid cleared and disabled\nok\n");
    assert_eq!(rig.run_line("M374.1"), "/sd/cartesian.grid deleted\nok\n");
    assert_eq!(rig.run_line("M375"), "error:Failed to open grid /sd/cartesian.grid\nok\n");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn cart_grid_argument_errors_and_scan() {
    let (mut rig, _) = board(&cart("human_readable = true\n"));
    let bed = Bed { z0: -5.0, ax: 0.0, ay: 0.0 };
    model(&mut rig, bed, 1000.0);
    assert_eq!(
        rig.run_line("G31 I9 J9"),
        "Rectangular Grid Probe...\nGrid size (9 x 9 = 81) bigger than configured (5 x 5 = 25). Change configuration.\n\
         Probe failed to complete, check the initial probe height and/or initial_height settings\nok\n"
    );
    assert_eq!(
        rig.run_line("G31 R1 X1"),
        "Rectangular Grid Probe...\nNOTE: only by two corners mode using current position for start, offset by XY\n\
         In only_by_two_corners mode all XYAB parameters needed\n\
         Probe failed to complete, check the initial probe height and/or initial_height settings\nok\n"
    );
    assert_eq!(rig.run_line("G29 I3"), "Need at least a 5x5 grid to scan\nscan failed to complete\nok\n");
    assert_eq!(
        rig.run_line("G29"),
        "X and Y parameters needed to specify x size and y size\nscan failed to complete\nok\n"
    );
    let reply = rig.run_line("G29 X10 Y10");
    assert!(reply.starts_with("first probe at X0.000, Y0.000 is "), "{reply}");
    // A flat bed: within one step (1/80 mm) of the first probe.
    assert!(
        reply.ends_with("Maximum delta: 0.000\nok\n") || reply.ends_with("Maximum delta: 0.012\nok\n"),
        "{reply}"
    );
    // Human readable print: rows labelled by Y, footer of X labels.
    let printed = rig.run_line("M375.1");
    assert!(printed.contains('|'), "{printed}");
    assert!(printed.contains("-----+-----"), "{printed}");
}

fn delta(extra: &str) -> String {
    format!(
        "{PROBE}leveling = delta grid\n[delta grid leveling strategy]\nradius = 20\nsize = 5\ndo_home = false\n\
         initial_height = 10\n{extra}"
    )
}

#[test]
fn delta_grid_probes_and_compensates() {
    let (mut rig, log) = board(&delta(""));
    assert!(
        log.contains(&"INFO: config-zprobe: loaded delta grid leveling strategy\n".to_owned()),
        "{log:?}"
    );
    let dir = sd(&rig, "delta");
    // The grid is centred on X0 Y0; the rig has no soft limits, so negative positions are reachable.
    let bed = Bed { z0: -5.0, ax: 0.01, ay: 0.005 };
    model(&mut rig, bed, 1000.0);
    let reply = rig.run_line("G31");
    assert!(reply.starts_with("Delta Grid Probe...\nProbe start ht is "), "{reply}");
    assert!(
        reply.contains(" mm, probe radius is 20.000000 mm, grid size is 5x5\nprobe at 0,0 is "),
        "{reply}"
    );
    // 5x5 at 10 mm pitch within radius 20: 13 points (the 3x3 centre and the four axis ends); the rest is
    // extrapolated.
    assert_eq!(reply.lines().filter(|l| l.starts_with("DEBUG: X")).count(), 13, "{reply}");
    assert!(reply.ends_with("Probe completed. Use M374 to save it\nok\n"), "{reply}");
    assert!(matches!(rig.board.borrow().motion.compensation(), Compensation::DeltaGrid { .. }));
    let base = z_at(&mut rig, 0.0, 0.0);
    for (x, y) in [(10.0, 0.0), (0.0, -10.0), (5.0, 5.0)] {
        let got = z_at(&mut rig, x, y) - base;
        let want = bed.at(x, y) - bed.at(0.0, 0.0);
        assert!(close(got, want, 0.04), "X{x} Y{y}: {got} vs {want}");
    }
    assert_eq!(rig.run_line("M374"), "grid saved to /sd/delta.grid\nok\n");
    assert_eq!(rig.run_line("M370"), "grid cleared and disabled\nok\n");
    assert_eq!(rig.run_line("M375"), "grid loaded, radius: 20.000000, size: 5\nok\n");
    assert!(matches!(rig.board.borrow().motion.compensation(), Compensation::DeltaGrid { .. }));
    let reply = rig.run_line("G29");
    assert!(reply.contains("max: ") && reply.contains(", delta: "), "{reply}");
    assert_eq!(rig.run_line("G29 I3"), "Need at least a 5x5 grid to probe\nok\n");
    let reply = rig.run_line("G29.1 I5");
    assert_eq!(reply.lines().filter(|l| l.starts_with("PROBE: X")).count(), 5, "{reply}");
    // No G32 in this strategy.
    assert!(rig.run_line("G32").starts_with("No strategy found to handle G32\n"));
    let _ = std::fs::remove_dir_all(dir);
}
