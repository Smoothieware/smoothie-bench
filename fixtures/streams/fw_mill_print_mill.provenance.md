# fw_mill_print_mill.sbrec.zst

- Firmware: SmoothieV2 e9eef522aa4bae253027f2ac36e247e20b4e362c (firmware.lock), build record job 6c04714b2a384739b14ad0f1936ce595, binary sha256 6b359609a83ac6ff9952cb7c75c786d30976f5b6ed71945de1e5baab11486de5 (includes the simulated-time `safe_sleep` of `firmware/tools/stage_v2_console.py`)
- Config: the generated card of the fixture machine `fixtures/machines/mill_print_300.toml` (a 3-axis mill with a spindle and a hot end 40 mm in +X of it), one board.
- G-code (sent over the board's WebSocket console, relative moves): spindle on (`M3 S100`), 3 s dwell (spin-up), a 0.6 mm deep 4 mm slot along X, retract, `M5`; heat the hot end (`M109 S205`), bring the nozzle over the slot, four layers of 13 back-and-forth 4 mm lines (0.45 mm apart, 0.2 mm high, the last above the original top), retract, `M104 S0`; spindle back over the slot, `M3 S100`, dwell, face flush with the original top, `M5`. The exact lines are `MILL_PRINT_MILL`, `print_lines` and `mill_print_mill_program` in `crates/bench_boards/tests/print_live.rs`.
- Capture setup (both print fixtures): the machine's own thermal model (150 s, 500 °C rise); the `config.ini` hot end is set to `hotend.bang_bang = true`, `hotend.hysteresis = 2` (`bang_bang_hot_end` in `print_live.rs`) only to keep the file under 200 KB: under PID the heater pin toggling is recorded for the whole warm-up.
- Capture: `crates/bench_boards/tests/print_live.rs` (`mill_print_mill_fixture`, ignored test, run with `--ignored --nocapture`), real firmware, paced by the bench; boot HELLO, declarations and the last full state are kept, PACE records removed; converted to `.sbrec` and compressed with zstd level 19.
- Size: raw records 988073 bytes, `.sbrec` 817211 bytes, compressed 141754 bytes (sha256 df64e7ad89261821e329d18e165e6f1e23e29602e93161164787290eed70db01), 44369 records (31174 STEP).
- Checks: no DROPPED records, no alarm in the console; the extruder fed 655 steps and retracted 39.
- Consumer: `crates/bench_simulator/tests/fdm_fixtures.rs` (M4 exit criteria: material tags, extrusion over a milled surface fuses with it, facing flush).
- Captured: 2026-11-26
