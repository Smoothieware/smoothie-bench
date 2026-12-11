# bench_workpiece

The tri-dexel workpiece engine of smoothie-bench (spec 04, plan 04). This file is for contributors to the engine; users read `documentation/workpieces.md`.

## What it holds

- A workpiece is three perpendicular ray sets (X, Y, Z). Each ray stores sorted, disjoint material intervals `[lo, hi)` with a material id.
- Rays are grouped in tiles of 32 x 32 rays, one ray layer of 256 rays (cells) deep along the ray axis. A tile is `Uniform` (every ray identical) or `Dense`.
- Edits are `EditOp`s (stamps and sweeps of a `StampBody`). The op log is the truth; tiles are a cache that the ray oracle (`TriDexelWorkpiece::evaluate_ray`) can rebuild exactly from the log.
- The simulator publishes changed tiles as `SBTL` records into a shared-memory store (`shm::store_writer`); main and the renderer map it read-only (`shm::store_reader`) and build `SBHF` heightfields and `SBMS` meshes from it (`shm::surface`).

Features: `engine` (default) is the editable workpiece the simulator owns; `reader` is the codec, store reader and surface extraction without rayon or png.

Dependencies beyond the workspace: `libm` 0.2, `crc32fast` 1, `xxhash-rust` 0.8 (xxh3), `half` 2, `rayon` 1, `png` 0.17, `proptest` 1 (tests).

## Invariants

- Intervals in a ray are sorted, disjoint, non-empty and never touch with the same material; `validate::validate` checks this (the edit tests call it at `ValidationLevel::Full`).
- Every boundary snaps to the quantum `q = pitch / 4096` (`stamp::snap`), then converts to f32. Snapping and the f32 conversion are monotone, which is what makes the subtract cull in `engine::apply` exact.
- Stamps are half-open: a query ray is shifted laterally by `q / 16`, so a ray lying exactly on a tool side belongs to the lower side only. Adjacent cuts never leave a one-ray sliver and never double-cut.
- Intervals are clipped to the tile's layer; a tile never stores material outside its own layer.
- A tile's `version` grows on every change; the journal records `(tile, version)` pairs so readers fetch only what changed.
- Level 0 only in M3. Coarser levels and Optimized mode arrive with plan 12 (M3b); Optimized currently runs as Full.

## Determinism

- `checksum()` hashes tiles in `TileId` order with xxh3 and is identical for any thread count (`set_threads`) and any batching of the same ops. Tests check 1 and 8 threads and two replays.
- Tiles are edited in parallel, but each tile is edited by one thread, in op order. No floating-point reduction crosses tiles.
- Exact swept segments (`PreparedShape::Swept`) are used only for a vertical revolved body moved by a level translation; every other move falls back to one stamp per pose (`sweep::sweep_items`). Both paths give results the oracle reproduces bit for bit.
- Caches (per-column ranges for vertical cylinders, the collapse hint, the bounded hull) must return bit-identical results to the uncached path; the oracle test `every_stored_ray_matches_the_oracle_after_level_sweeps_and_stamps` guards this.

## Tests and benches

All compilation runs on ni-vm through ni-build, never locally.

- `cargo test -p bench_workpiece`: unit tests, `tests/edits.rs` (volumes, walls, oracle), `tests/files.rs` (`.sbwp`, STL, PNG), `tests/store.rs` (shared-memory store), `tests/golden.rs` (format fixtures).
- Golden fixtures live in `fixtures/formats/` (`SBTL` uniform, dense and edge records, `SBHF` plain and two-material heightfields, one closed `SBMS` mesh); the `SBHF` files are copied to `ui/src/test/golden/` for the UI decoder test, and `tests/golden.rs` checks both copies byte for byte. After an intended format change, run `cargo test -p bench_workpiece --test golden -- --ignored --nocapture print_goldens` through ni-build and feed its log to `scripts/write-goldens.py`; `UPDATE_GOLDEN=1` rewrites the files directly when the test runs in the source tree.
- `cargo test --release -p bench_workpiece --bench workpiece`: the PG1, PG2, PG3, PG7 and PG13 benches. One JSONL line per result. On a host whose 1-minute load is above half its cores the benches print `"pass":null` and never fail (spec 11 11.7); read the `host` info line before trusting a number.
- `cargo test --release -p bench_simulator --test face_pocket`: the M3 exit criteria (analytic volume, checksum across replays and threads, PG3 replay, killed simulator).

## Adding a tool kind

1. Add the profile constructor to `tool_profile.rs` as a list of frusta (radius at the bottom and top of each section, from the tip up). Arcs are split for the chord error; keep sections ordered and contiguous.
2. If the shape is not a body of revolution, add a `StampBody` variant and its `PreparedBody` ray math in `stamp.rs`. Return ranges snapped with `snap`, and honour the `q / 16` half-open shift.
3. Map the new `ToolKind` to the profile in `bench_processes/src/tools.rs` (`ToolDefinition::profile`), and say whether it plunges (`plunges`).
4. Add a test in `tests/edits.rs` that compares the removed volume with the analytic one and that every stored ray matches the oracle.
5. Run the PG2 bench; a new kind must not slow the flat end mill stamp.
