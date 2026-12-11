# mill_print_300.toml

- Origin: hand-written for milestone M4 (plan 00, mill-print-mill fixture) from the `mill_3axis_300` template
  (`crates/bench_config/templates/mill_3axis_300/machine.toml`).
- Changes from the template: a second tool mount `hotend` on the Z slide, 40 mm in +X of the spindle with its nozzle
  tip at the spindle tip's height; an `extruder` peripheral on actuator 3 (1.75 mm PLA, 0.4 mm nozzle, 330 m spool);
  a `hotend` heater (`T`, tool 0); 50 steps/mm on X and Y so the recorded stream stays under 200 KB.
- Synthetic: a test fixture, not a shipped template and not a real machine.
- Consumers: `crates/bench_boards/tests/print_live.rs` (capture of `fixtures/streams/fw_mill_print_mill.sbrec.zst`)
  and `crates/bench_simulator/tests/fdm_fixtures.rs` (M4 exit criteria).
- Written: 2026-11-25
