# Notice

smoothie-bench is licensed GPL-3.0-or-later. Code copied from sibling projects is GPL-2.0-or-later (compatible).

## Copied code (by source project)

See [firmware/provenance.json](firmware/provenance.json) for per-file origins and digests recorded by [scripts/copy-sources.py](scripts/copy-sources.py).

## Third-party code

- SmoothieV2 firmware: GPL-3.0-or-later (cloned into `third_party/`, not redistributed here).
- FreeRTOS kernel and FreeRTOS+TCP: MIT. FreeRTOS-Kernel POSIX port: MIT.
- libslirp: BSD-3-Clause, linked dynamically from the system.

## Virtual workshop catalogue

The workshop's shop items (machines, tools, stock, workholding, consumables) are generic descriptions written for this project. Their 3D shapes are drawn procedurally in code; no third-party model, texture, brand name or image is bundled. The reconciled list is `docs/catalogue_inventory.md`.

## Machine design catalogue

The built-in catalogue (`crates/bench_design/catalogue/`) draws every entry from parametric primitives generated in Rust. It contains no imported 3D meshes, so no third-party model files, licences or conversion steps apply. The catalogue checker rejects an entry that names a mesh asset until the asset registry exists, and each entry's numeric defaults carry a recorded source in its `sources` table.
