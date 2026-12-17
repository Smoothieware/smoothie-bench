# fast_face_pocket.sbrec.zst

- Board: the fast board (`smoothie-bench-fastboard`, crate `bench_fastboard`, plan 31), not the firmware. Same job as `fw_face_pocket.sbrec.zst`, for the exact versus fast comparison.
- Config: the generated `mill_3axis_300` card (`bench_config` template, 400 steps/mm on X), one board.
- G-code (sent over the board's WebSocket console, relative moves): `PROGRAM` in `crates/bench_boards/tests/fast_live.rs` (the face pass and square pocket of `face_pocket_live.rs`), followed by the queries `M114`, `$G` and `$#`.
- Capture: `crates/bench_boards/tests/fast_live.rs` (`face_pocket_fast_matches_exact`, ignored test, run with `--ignored --nocapture` and `FAST_LIVE_OUT=<folder>`), paced by the bench; boot HELLO and declarations kept, PACE records removed; converted to `.sbrec` and compressed with zstd level 19.
- Size: `.sbrec` 24511 bytes, compressed 4940 bytes (sha256 5c34264ac1bc447eae34d80d13b329c3d0a6589fbc038344ba40f5812192a8ea), 928 MOVE records and no STEP records in the run.
- Checks (same run): final per-axis step totals equal to the firmware run's, Move deltas add up to the final positions, X travel 41600 steps (104 mm), no DROPPED records, query answers equal to the firmware's, motion lasting 17.704 s against the firmware's 17.696 s.
- Consumer: `crates/bench_simulator/tests/fast_face_pocket.rs` (removed volume against the analytic volume and against `fw_face_pocket`, replay time).
- Captured: 2026-12-17
