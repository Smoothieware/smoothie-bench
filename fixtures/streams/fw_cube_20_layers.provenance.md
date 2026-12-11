# fw_cube_20_layers.sbrec.zst

- Firmware: SmoothieV2 e9eef522aa4bae253027f2ac36e247e20b4e362c (firmware.lock), build record job 6c04714b2a384739b14ad0f1936ce595, binary sha256 6b359609a83ac6ff9952cb7c75c786d30976f5b6ed71945de1e5baab11486de5 (includes the simulated-time `safe_sleep` of `firmware/tools/stage_v2_console.py`)
- Config: the generated `corexy_printer_250` card (`bench_config` template), one board.
- G-code (sent over the board's WebSocket console, relative moves): `M109 S205`, bed up 19.8 mm to 0.2 mm under the nozzle, 20 layers of a 3 mm square perimeter (0.2 mm per layer, `E` in mm³ for a 0.45 x 0.2 mm bead (the card sets `filament_diameter`, so Smoothie reads `E` as a volume), F1200), retract 1 mm, bed down 5 mm, `M104 S0`, `M400`. The bed is not heated. The exact lines are `cube_program` in `crates/bench_boards/tests/print_live.rs`.
- Capture setup (both print fixtures): the machine's own thermal model (150 s, 500 °C rise); the `config.ini` hot end is set to `hotend.bang_bang = true`, `hotend.hysteresis = 2` (`bang_bang_hot_end` in `print_live.rs`) only to keep the file under 200 KB: under PID the heater pin toggling is recorded for the whole warm-up.
- Capture: `crates/bench_boards/tests/print_live.rs` (`cube_20_layers_fixture`, ignored test, run with `--ignored --nocapture`), real firmware, paced by the bench; boot HELLO, declarations and the last full state are kept, PACE records removed; converted to `.sbrec` and compressed with zstd level 19.
- Size: raw records 1386015 bytes, `.sbrec` 1139947 bytes, compressed 180959 bytes (sha256 7fc79bce9b058fc2a594383a2df2e0d253ba474b8d92103a4153afb91c3d1be2), 63493 records (50635 STEP).
- Checks: X and Y motors return to the start (9600 steps each way), the extruder fed 756 steps and retracted 39, no DROPPED records, no alarm in the console.
- Consumer: `crates/bench_simulator/tests/fdm_fixtures.rs` (M4 exit criteria: volume within 3 % of the filament fed, material tag, layer heights).
- Captured: 2026-11-26
