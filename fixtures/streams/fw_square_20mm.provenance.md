# fw_square_20mm.rawrec.fixture

- Firmware: SmoothieV2 e9eef522aa4bae253027f2ac36e247e20b4e362c (firmware.lock), build record job 3327c04c34ae45608ed30915af347d7c, binary sha256 99c0c1e1ff67317ac3ab913badb8499c8ee2b8644424928db6e1a9ec35eb3723
- Config: Cartesian 3-axis mill (Template::Cnc), hard limits off. Step and direction pins are added by `bench_config::first_boot` (alpha PA0/PA1, beta PB0/PB1, gamma PC0/PC1).
- G-code (sent over the board's WebSocket console): G21, G90, then a 20 mm square at F600 (G1 X20, Y20, X0, Y0, M400)
- Capture: `crates/bench_boards/tests/capture.rs` (`fw_square_20mm` test), real firmware, one board, paced by the bench; PACE records removed.
- Format: repeated u32 little-endian length + one record (16-byte header and payload). Expected summary: `fixtures/expected/fw_square_20mm.summary.json`.
- Checks: Whole run asserted (X and Y totals 16000 steps up and 16000 down at 800 steps/mm, back at origin, no DROPPED); the stored log is cut after the 8000th STEP record (the full log is 1.3 MB).
- Captured: 2026-11-21
