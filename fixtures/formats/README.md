# format golden files

Byte-exact tile and surface records written by the `bench_workpiece` encoders and checked by
`crates/bench_workpiece/tests/golden.rs` (spec 04 4.23.5). Generated 2026-11-24 from synthetic stock at pitch
0.25 mm (a 16 x 16 x 4 mm block, plunged 2 mm at (4, 4) with a 3 mm flat end mill, and a 5 x 5 x 4 mm block).

| File | Content |
| --- | --- |
| `sbtl_v2_uniform.bin` | `SBTL` record of a uniform Z tile (every ray one interval) |
| `sbtl_v2_dense.bin` | `SBTL` record of a dense Z tile (the plunge) |
| `sbtl_v2_edge.bin` | `SBTL` record of an edge tile with absent rays (presence bitmap) |
| `sbtl_v2_dose.bin` | `SBTL` dose-layer record (axis 3): one 0.5 J Gaussian laser spot, 0.25 mm cells |
| `sbhf_v2_plain.bin` | `SBHF` heightfield of the dense tile, 32 x 32 samples |
| `sbhf_v2_material.bin` | `SBHF` 3 x 2 heightfield with two materials and an empty sample |
| `sbms_v2_closed.bin` | `SBMS` closed column mesh of a 6 x 6 heightfield region around the plunge |

The two `SBHF` files have byte-identical copies in `ui/src/test/golden/` for the UI decoder test
(`ui/src/test/063-workpiece-golden-unit.test.ts`); the Rust test checks both copies.

To refresh after a deliberate format change: run `cargo test -p bench_workpiece --test golden -- --ignored
--nocapture print_goldens` through ni-build and pass its log to `scripts/write-goldens.py`.
