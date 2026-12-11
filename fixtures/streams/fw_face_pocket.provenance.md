# fw_face_pocket.sbrec.zst

- Firmware: SmoothieV2 e9eef522aa4bae253027f2ac36e247e20b4e362c (firmware.lock), build record job d0be375e6b93441f88fc91c49b8e2317, binary sha256 e52256e0a969d75b0fc16602856de00cff661d242e31be61c76ae756f656181a
- Config: the generated `mill_3axis_300` card (`bench_config` template, 400 steps/mm on X), one board.
- G-code (sent over the board's WebSocket console, relative moves): spindle on (`M3 S100`), 3 s dwell, a 0.5 mm face pass in four rows along X, then a 2 mm deep square pocket lap with the 6 mm flat end mill, retract, `M5`, back to the start. The exact lines are `PROGRAM` in `crates/bench_boards/tests/face_pocket_live.rs`.
- Capture: `crates/bench_boards/tests/face_pocket_live.rs` (`face_pocket_fixture`, ignored test, run with `--ignored --nocapture`), real firmware, paced by the bench; boot HELLO, declarations and the last full state are kept, PACE records removed; converted to `.sbrec` and compressed with zstd level 19.
- Size: raw records 1266378 bytes, `.sbrec` 1031215 bytes, compressed 158774 bytes (sha256 0898214a3fc562b7ac9487853c2009133a37823bb2fbc0aea8dcd4ce56172788), 60223 records (60000 STEP).
- Checks: every axis returns to the start (steps up equal steps down), X travel 41600 steps (104 mm), no DROPPED records.
- Consumer: `crates/bench_simulator/tests/face_pocket.rs` (M3 exit criteria: analytic volume, checksums, PG3, crash recovery).
- Captured: 2026-11-23
