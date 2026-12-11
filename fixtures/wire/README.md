# wire golden packets

One record-channel packet per record kind, written by the firmware's own `bench_wire.h` through
`firmware/tests/bench_wire_golden.cpp` (SmoothieV2 pin in `firmware.lock`; `g++ -std=c++17`, compiled and run by
`crates/bench_wire/tests/cpp_golden.rs` inside the ni-build job). Each file is a 16-byte record header
(kind, index, route 3, time 1234500 + kind) plus the payload listed in that test. Captured 2026-11-21.
To refresh after a deliberate protocol change: delete the files, run the test with `--nocapture` and
copy the `GOLDEN <name> <hex>` lines back.
