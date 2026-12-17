# Shop thumbnails

Pre-rendered studio pictures of every shop product (`ui/public/shop-thumbs/<catalogue id>.webp`, 480 x 330).

1. `expand_catalogue.py OUT.json` expands `crates/bench_workshop/catalogue/*.toml` like `catalogue.rs` does.
2. `render_blender.py` (Blender, Cycles on CPU) renders each for-sale entry; run it on a build host (`remote_render.sh` waits for a quiet host and shards it; `probe.py` is the Ilium progress probe).
3. `to_webp.py DIR` converts the PNGs to WebP.

Re-render after the catalogue gains products or changes a size, shape or colour.

## Detailed models (current pipeline)

Each product is a TypeScript Three.js builder in `ui/src/three/workshop/models/` (rules in `registry.ts`), used by the room and exported to glb.
`preview.sh REGEX OUTDIR` previews a family; full run: `bun run scripts/export_shop_models.ts ENTRIES.json GLBDIR` (from `ui/`), then Blender `render_glb.py -- GLBDIR PNGDIR 0 1` (auto-framing camera), then `to_webp.py PNGDIR`.
`bun run scripts/check_shop_models.ts ENTRIES.json` must report bare 0, outside 0, heavy 0, dupes 0.

## Machines (current pipeline)

Machine thumbnails are NOT drawn from the TypeScript builders (`models/machines.ts` are stylised stand-ins). The room draws a machine from its template definition, so its thumbnail must too:
`blender -b -P render_template.py -- crates/bench_config/templates OUT_DIR TEMPLATE_ID ...` renders each template's primitive tree at its zero pose (box, cylinder, sphere, triangle prism like `ui/src/three/shapes.ts`), then `to_webp.py OUT_DIR`, then copy `<template>.webp` to `ui/public/shop-thumbs/<catalogue id>.webp` for every machine entry whose `template` in `crates/bench_workshop/catalogue/machines.toml` is that template. Re-render after a template changes.
