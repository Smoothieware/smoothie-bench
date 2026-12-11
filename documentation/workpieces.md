# Workpieces

A workpiece is the stock a machine cuts. smoothie-bench models it as a tri-dexel volume and removes material where
the tool sweeps through it while the spindle runs. The 3D view updates as the tool moves. This page covers what works
in milestone M3.

## What is modelled

- **Volume.** Three perpendicular sets of rays sample the volume. Each ray keeps the intervals along it that are
  inside material. The spacing between rays is the pitch, chosen when the workpiece is created (default 0.1 mm).
  In `full` mode every part of the stock is stored at full resolution (level 0); in `optimized` mode (the default)
  cells far from the tool and the camera are kept coarser and refined exactly when needed, see
  [Adaptive resolution](adaptive-resolution.md).
- **Stock shapes.** A box, or a cylinder along X, Y or Z. Each session has one workpiece; creating another replaces
  it.
- **Tools.** Flat, ball and bull-nose end mills, drills and V-bits, taken from the built-in tool library (for
  example `endmill_6mm_2f`, the default tool of the bundled mill).
- **Cuts.** A move cuts only when the spindle is on and has reached 90 % of its speed. If the tool passes through
  material with the spindle off or still spinning up, nothing is removed and a warning is raised
  (`MILL_CUT_WITHOUT_SPINDLE`, `MILL_SPINDLE_NOT_AT_SPEED`). A rapid move through material, or an axial plunge with
  a tool that cannot cut at its centre, still removes material and raises a warning.
- **Exact level moves.** A straight move at constant height with a vertical tool is cut as one exact swept shape,
  not as a row of separate tool imprints, so slot walls and floors carry no scallops between imprints. Other moves
  (plunges, ramps, tilted tools) are cut as imprints spaced at most half a pitch apart.
- **Volume removed.** Volumes are measured on the Z rays. The error against the true shape is bounded by the surface
  area times half the pitch. On the face-mill and pocket recording the result is within 0.5 % of the analytic
  volume.
- **Checksum.** A 64-bit hash of the stored intervals. It depends only on the recorded input: neither the number
  of edit threads nor the way events are batched changes it.

The workpiece always sits in the part frame of the table mount. M3 assumes a fixed fixture: the stock never moves
relative to the table.

## Creating a workpiece

From the web UI: in the Workpiece panel of the Simulation page, choose **New stock**, fill in the shape, size,
placement, material and pitch, and check the memory estimate before creating. The same panel resets and deletes
the stock.

From the command line, when starting a simulated machine:

```
smoothie-bench --simulate mill_3axis_300 --board --stock stock.json
```

Add `--save-workpiece-on-exit part.sbwp` to write the workpiece to a file when the server stops (headless runs). With several sessions each workpiece goes to the name with `-<session>-<workpiece>` added before the extension.

`stock.json` holds the same body as the HTTP create request:

```json
{
  "id": "stock",
  "shape": { "kind": "box", "size_mm": [100, 100, 30] },
  "origin_in_machine_mm": [100, -200, -40],
  "material": "aluminium_6061",
  "pitch_mm": 0.1
}
```

`origin_in_machine_mm` places the stock's minimum corner in the part frame.

## HTTP routes

All routes are under `/api/v1/sessions/{session}/workpieces`:

| Route | Purpose |
|---|---|
| `GET` / `POST` `` | List the workpieces, or create one (201 with its description) |
| `GET` / `DELETE` `/{id}` | Describe, or delete (204) |
| `POST /{id}/reset` | Restore the initial stock; the epoch increments |
| `PATCH /{id}` | Change `name`, `origin_in_machine_mm` or `orientation_deg` while the session is paused or before the first motion. Turning needs a workpiece nothing has cut or printed on, and rebuilds the stock. A refusal is 409 `session_state_conflict` |
| `GET /{id}/stats` | Description, tile store and journal counters |
| `GET /{id}/tiles?axis=z` | Published tiles with their versions and sizes |
| `GET /{id}/tiles/{axis}/{level}/{u}/{v}/{w}` | One tile as an `SBTL` record, with an `ETag`; `If-None-Match` gives 304 |
| `GET /{id}/tiles/z/0/{u}/{v}/{w}/heightfield` | The tile's top and bottom surfaces as `SBHF` |
| `GET /{id}/surface/heightfield?region=x0,y0,x1,y1&level=k` | A regional heightfield using the requested lattice level, or the coarsest level present by default |
| `GET /{id}/tiles/z/{level}/{u}/{v}/{w}/mesh` | The full height of a tile footprint as an `SBMS` mesh |
| `GET /{id}/surface/mesh?region=x0,y0,z0,x1,y1,z1&max_triangles=500000` | A 3D mesh clipped by face ownership to the requested region |
| `POST /{id}/tiles:batch` | Stream up to 256 interval, heightfield, or mesh tiles and a final JSON summary |
| `GET /{id}/journal?since=&limit=` | Tile change entries after a version |
| `GET /{id}/export?format=sbwp\|stl\|heightmap_png` | Download the workpiece |

`POST /api/v1/workpieces/estimate` takes a create body and returns the ray count, the bytes needed at full
resolution, whether that fits in memory, and a suggested pitch when it does not (warning `RES_FULL_TOO_BIG`).

Interval requests return exact shared-memory record bytes by default. Send
`Accept: application/vnd.smoothie-bench.tile; intervals=f16` for a compact display format, or include
`max_bytes=N` to receive a `409 tile_too_large` error when the selected format exceeds the limit.

For batch fetch, send `tiles` as an array of tile IDs, `representation` as `intervals`, `heightfield` or
`mesh`, and optionally `if_none_match` as a map of tile IDs to cached entity tags. The multipart response
includes a `Content-Location` and an `ETag` for each returned tile. Its final JSON part lists `unchanged` and
`missing` tiles. Each tile is read independently.

Signed tile IDs can request a mesh for a published precision footprint. Fine mesh extraction has its own work
limit in addition to the triangle limit. A regional request can fall back to a coarser extraction when either
limit is reached. A single signed tile request reports `mesh_too_large` if its requested level exceeds either limit.

The WebSocket topic `workpiece_changes` (`session_id`, `workpiece_id`, optional `since`) pushes change entries as
they happen. A client that falls behind receives a `reset` entry, which tells it to fetch every tile again.

STL exports use the three ray sets to include overhangs and undercuts. An STL export defaults to the full
lattice resolution, including for workpieces in Optimized mode. Set `level=1` through `level=6` for a coarser
file. Rebuilding at a resolution absent from the stored part requires the edit history.

## How the data flows

The simulator process owns the workpiece. It publishes changed tiles into a shared-memory store about 30 times a
second. Main maps that store read-only and serves tiles straight from it. Tile data never goes through the control
socket; only short change entries do.

For individual tile, mesh and heightfield requests, send `Accept-Encoding: zstd, gzip` to compress eligible
payloads of at least 512 bytes. The server follows the client's quality weights and prefers zstd when they tie.
Reuse the returned `ETag` as-is for `If-None-Match` or in a tile batch request. Compressed tile and surface
responses use weak tags that identify the decoded data. Multipart batches and PNG exports stay uncompressed.

An unstable shared directory read returns `503 tile_busy` with `Retry-After: 0`. Retry the request and keep any
cached tile in the meantime. If the directory becomes busy after a multipart batch has started, the final
summary lists affected tile IDs in `busy` so clients can retry them. The `missing` list reports confirmed misses.

An unallocated tile inside the lattice returns an empty tile record or a heightfield with empty heights
when requested at the cell's current resolution. A request at another level returns `404 tile_not_found`
with `details.cell_level`. Requests outside the lattice return 404. The server checks the workpiece
version before confirming a miss and returns `tile_busy` while the directory and snapshot are out of sync.

## Crash recovery

Before applying any input (record events, commands, board attach and detach), the simulator writes it to a journal
at `<data_dir>/journals/<machine>/session.sbsj`. If the simulator crashes, its supervisor restarts it. The new
process replays the journal without pacing and restores the workpiece checksum. Recreating a fleet-managed live
session restores its journaled stock under the latest saved machine definition. If the definition changed, the
simulator first reconstructs the stock using the definitions in effect when the edits were made.

Deleting a live session preserves its journal by default. Add `discard_journal=true` to remove it. If the session
owns a running board, add `stop_boards=true` to stop the firmware before deleting the session. A held session can
still own a running board. The command-line `--simulate` mode without a board starts with a fresh journal.

## Limits

- One workpiece per session. No fixtures, clamps or moving tables yet.
- Adaptive resolution has its own limits, listed in [Adaptive resolution](adaptive-resolution.md).
- No additive processes (FDM) and no laser marking yet.
- The UI draws Z heightfields only, so undercuts made by tilted tools do not show.
