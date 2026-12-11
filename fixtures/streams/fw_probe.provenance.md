# fw_probe.rawrec.fixture

- Firmware: SmoothieV2 e9eef522aa4bae253027f2ac36e247e20b4e362c (firmware.lock), build record job 3327c04c34ae45608ed30915af347d7c, binary sha256 99c0c1e1ff67317ac3ab913badb8499c8ee2b8644424928db6e1a9ec35eb3723
- Config: Cnc mill with [zprobe] enabled, 80 steps/mm; probe pin driven high 3 mm below the start. Step and direction pins are added by `bench_config::first_boot` (alpha PA0/PA1, beta PB0/PB1, gamma PC0/PC1).
- G-code (sent over the board's WebSocket console): G21, G91, G38.2 Z-10 F100, M400
- Capture: `crates/bench_boards/tests/capture.rs` (`fw_probe` test), real firmware, one board, paced by the bench; PACE records removed.
- Format: repeated u32 little-endian length + one record (16-byte header and payload). Expected summary: `fixtures/expected/fw_probe.summary.json`.
- Checks: Z stops within five steps of the 240-step trigger.
- Captured: 2026-11-21
