# expected

Small fixtures (under 200 KB) with a sibling .provenance.md.

`kin_{linear_delta,rotary_delta,morgan,corexz,five_axis,cartesian,corexy}.state.json` (consumer `crates/bench_simulator/tests/kin_fixtures.rs`): what the simulator must derive from the recording of the same name in `fixtures/streams/`: per-axis excursion and end offset in thousandths of a mm or degree, and `[actuator, net steps, forward, backward]`. Provenance: produced 2026-11-26 by that test from the recordings (it prints the value when a file is missing); checked against the recorded programs (endpoints and extents) by the same test.
