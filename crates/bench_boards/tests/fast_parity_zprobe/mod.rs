//! Z-probe leveling and calibration strategies, fast board versus firmware (`parity_cfg` on edited cards): the
//! configuration texts, every strategy M-code, the failure paths of G29-G32 (the probe never touches without a
//! simulator), and the compensation transforms loaded from M561 words or seeded grid files, read back through
//! M114 and `get pos` after moves and homing.
use super::parity_cfg;
/// The mill's `[zprobe]` (probe on PB10) with the pin inverted, so it reads open without a simulated contact, short
/// probe travel so failed probes end quickly, and `keys` added; then `sections` appended.
fn mill_zprobe(keys: &'static str, sections: &'static str) -> impl Fn(String) -> String {
    move |config: String| {
        assert!(config.contains("probe_pin = PB10\n"), "mill card has no PB10 probe:\n{config}");
        let probe = format!(
            "probe_pin = PB10!\nmax_travel = 3\nslow_feedrate = 50\nfast_feedrate = 100\nprobe_height = 1\n{keys}"
        );
        format!("{}\n{sections}", config.replace("probe_pin = PB10\n", &probe))
    }
}

/// Strategy commands that need no probe contact: configuration texts, M-codes and the failure paths of G29-G32.
const ZPROBE_FAIL: &[&str] =
    &["G28", "M114", "G29", "G31", "G32", "G31 P1", "G31 P2", "G29 P0", "M114", "get pos"];

#[test]
#[ignore = "needs the staged firmware and the fast board binary"]
fn parity_zprobe_three_point() {
    let edit = mill_zprobe(
        "leveling = three point\n",
        "[three point leveling strategy]\npoint1 = 20,20\npoint2 = 120,20\npoint3 = 20,120\nhome_first = false\n\
         save_plane = true\n",
    );
    let extra = [
        "M557",
        "M557 P3 X1 Y1",
        "M557 P1 X100 Y20",
        "M565 X1 Y2 Z0.5",
        "M503",
        "M561 A1031798784 C1065353216",
        "G31",
        "M503",
        "G91",
        "G1 X40 Y10 F3000",
        "G90",
        "M400",
        "M114",
        "M114.1",
        "M114.2",
        "M114.3",
        "get pos",
        "G28",
        "M114",
        "get pos",
        "M561",
        "M114",
        "get pos",
        "M565",
        "M503",
    ];
    parity_cfg("zprobe-three-point", "mill_3axis_300", ZPROBE_FAIL, &extra, 0x9b0, &edit, &[]);
}

/// A 5 x 5 `/sd/cartesian.grid` for a 20 x 20 mm grid: `z = 0.01 x - 0.02 y` per cell.
fn cart_grid_file() -> Vec<u8> {
    let mut bytes = vec![5u8];
    bytes.extend_from_slice(&20.0_f32.to_le_bytes());
    bytes.extend_from_slice(&20.0_f32.to_le_bytes());
    for y in 0..5u8 {
        for x in 0..5u8 {
            let z = 0.01 * f32::from(x) * 5.0 - 0.02 * f32::from(y) * 5.0;
            bytes.extend_from_slice(&z.to_le_bytes());
        }
    }
    bytes
}

#[test]
#[ignore = "needs the staged firmware and the fast board binary"]
fn parity_zprobe_cart_grid() {
    let edit = mill_zprobe(
        "leveling = cartesian grid\n",
        "[cartesian grid leveling strategy]\nx_size = 20\ny_size = 20\ngrid_x_size = 5\ngrid_y_size = 5\n\
         do_home = false\nsave = true\ninitial_height = 2\nhuman_readable = true\n",
    );
    let extra = [
        "M374",
        "M375.1",
        "M503",
        "M565 X1",
        "M503",
        "M565",
        "G31 R1 X1",
        "G31 R1 X0 Y0 A10 B10",
        "G31 R0",
        // G31 R1 .. A10 B10 leaves a 10 x 10 mm bed, so M375 would refuse the 20 x 20 mm grid file: back to the
        // configured bed first.
        "G31 X20 Y20 I5 J5",
        "G29 I3",
        "G29 X10 Y10",
        "M375",
        "M375.1",
        "M503",
        "G91",
        "G1 X15 Y5 F3000",
        "G90",
        "M400",
        "M114",
        "M114.1",
        "M114.2",
        "get pos",
        "G28",
        "M114",
        "get pos",
        "M374",
        "M370",
        "M400",
        "M114",
        "get pos",
        // No M375 after this: the exact build's remove() does not reach the SD folder (only fopen is redirected
        // by firmware/tools/stage_v2_file_consumers.py), so the grid file survives there but not on a real board.
        "M374.1",
        // Last on purpose: a refused G31 I9 J9 leaves the current grid at 9 x 9, and the next G31, M370 or M561
        // clears 81 cells of the firmware's 25-cell grid (CartGridStrategy::reset_bed_level), corrupting its heap;
        // the exact build then dies with SIGSEGV on the next fopen (M375).
        "G31 I9 J9",
    ];
    let grid = cart_grid_file();
    parity_cfg(
        "zprobe-cart-grid",
        "mill_3axis_300",
        ZPROBE_FAIL,
        &extra,
        0x9b1,
        &edit,
        &[("cartesian.grid", &grid)],
    );
}

/// A 5 x 5 `/sd/delta.grid` of radius 30 mm (the config says 25: the load overrides it).
fn delta_grid_file() -> Vec<u8> {
    let mut bytes = vec![5u8];
    bytes.extend_from_slice(&30.0_f32.to_le_bytes());
    for y in 0..5u8 {
        for x in 0..5u8 {
            let z = 0.004 * f32::from(x) - 0.006 * f32::from(y);
            bytes.extend_from_slice(&z.to_le_bytes());
        }
    }
    bytes
}

#[test]
#[ignore = "needs the staged firmware and the fast board binary"]
fn parity_zprobe_delta_grid() {
    let edit = mill_zprobe(
        "leveling = delta grid\n",
        "[delta grid leveling strategy]\nradius = 25\nsize = 5\ndo_home = false\nsave = true\n\
         initial_height = 2\n",
    );
    let extra = [
        "M374",
        "M375.1",
        "M503",
        "G29 I3",
        "G29.1 I5",
        "M375",
        "M375.1",
        "M503",
        "G91",
        "G1 X-20 Y-10 F3000",
        "G90",
        "M400",
        "M114",
        "M114.1",
        "get pos",
        "M370",
        "M400",
        "M114",
        "get pos",
        "M375",
        "M374",
        "M561",
        "M374.1",
    ];
    let grid = delta_grid_file();
    parity_cfg(
        "zprobe-delta-grid",
        "mill_3axis_300",
        ZPROBE_FAIL,
        &extra,
        0x9b2,
        &edit,
        &[("delta.grid", &grid)],
    );
}

#[test]
#[ignore = "needs the staged firmware and the fast board binary"]
fn parity_zprobe_delta_calibration() {
    // The delta has no probe: add one on the free PB10, inverted so it reads open.
    let edit = |config: String| {
        format!(
            "{config}\n[zprobe]\nenable = true\nprobe_pin = PB10!\nmax_travel = 3\nslow_feedrate = 50\n\
             fast_feedrate = 100\nprobe_height = 1\ncalibration = delta\n\
             [delta calibration strategy]\nradius = 50\ninitial_height = 20\n"
        )
    };
    let lines = [
        "G28",
        "M114",
        "M666",
        "G32",
        "M666",
        "G32 K1",
        "G32 R1",
        "G32 R1 E1",
        "G29",
        "G29.1",
        "G31",
        "M370",
        "M400",
        "M114",
        "get pos",
    ];
    parity_cfg("zprobe-delta-calibration", "delta_printer_r120", &lines, &[], 0x9b3, &edit, &[]);
}
