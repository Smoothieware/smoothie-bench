# fw_square_full.rawrec.fixture

- Pinned SmoothieV2 commit `e9eef522aa4bae253027f2ac36e247e20b4e362c`, firmware SHA-256 `34695c8e0a5d23c6b48fd2dcf433a7e3f956952812420767bb9c74e931f434fd`, firmware build receipt `77f860b8559a43b0a2858a4c9efbc903`.
- Real-firmware capture `fw_square_full` in `crates/bench_boards/tests/capture.rs` passed in 45.78 seconds through ni-build (receipt `d87393a8609148ea8a28b2cd9bf4ed92`).
- The Cartesian mill template used 80 steps/mm with hard limits disabled. The board received G21, G90, a 20 mm square at F600, then M400 over its WebSocket console.
- The complete trace contains four ordered 1,600-step legs. The last keyframe reports zero position on both moving axes and the capture reports zero dropped records.
- The format is a sequence of little-endian 32-bit lengths followed by the corresponding record bytes. See `fixtures/expected/fw_square_full.summary.json`.
