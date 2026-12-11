# Adaptive resolution

A workpiece is stored as rays spaced one pitch apart (see [Workpieces](workpieces.md)). Keeping every part of a
large stock at a fine pitch costs a lot of memory and time, yet most of it is either far from the camera or far
from the tool. Adaptive resolution keeps the stock fine only where it matters and coarse elsewhere, without ever
losing a cut. This page covers what works in milestone M3b.

## Modes

Each workpiece runs in one of two modes:

- **Optimized** (the default). The stock is split into cells of 256 pitches on a side (25.6 mm at 0.1 mm). Each
  cell has a level from 0 to 6: level 0 holds every ray, level k keeps one ray in 2^k along each direction. Cells
  near the tool, near what you look at closely, and inside regions you pinned are kept fine; the rest stay coarse.
- **Full**. Every cell is level 0, all the time. Use it to check fine detail everywhere, if the stock fits in memory.

Coarse cells lose nothing: every edit is kept in an op log, and a cell that becomes finer is rebuilt exactly from
that log. A refined cell is identical to the same cell of a Full-mode workpiece.

Collision checks (for example a rapid move through material) are exact in both modes. In a coarse cell, the check
looks at the full-resolution rays the tool's body crosses and evaluates them from the op log.

## Choosing a pitch

The pitch is set when the workpiece is created and is the level-0 spacing. The stock dialog offers presets:
Draft 0.5 mm, Normal 0.1 mm (the default), Fine 0.05 mm and Ultra 0.02 mm. Its memory estimate shows the bytes the
stock needs at full resolution and the expected bytes in Optimized mode.

A Full-mode workpiece whose estimate exceeds 90 % of the memory budget is refused with the violation code
`RES_FULL_TOO_BIG` and a suggested pitch; the dialog disables **Create stock** in that case. Optimized mode has no
such limit.

To change the pitch of an existing workpiece, use **Change...** in the resolution popover. The workpiece is rebuilt
from its op log at the new pitch (the epoch increments and views reload their tiles).

## The resolution pill

The pill at the top right of the Simulation page shows the mode, the memory in use against the budget, the number of
refinements running and, when it applies, **Slowed** or **Held**. Click it to open the popover:

- **Mode**: Optimized or Full.
- **Quality**: Draft, Balanced or Sharp. Sharper asks for fine cells further from the camera.
- **Memory budget (MB)**: 0 means unlimited. When the cells the tool and the pins need do not fit, the warning
  `RES_BUDGET_EXCEEDED` is raised; the budget never coarsens a cell the tool or a pin needs.
- **Resolution map**: tints every tile by level, green (level 0) to violet (level 6).
- **Cells per level**: a histogram of the levels in use.
- **Keep a region fine**: enter the box bounds in workpiece coordinates or pick two XY corners on the stock in
  the viewport. After picking, reopen the popover to review the footprint, enter the Z bounds and select level 0
  or a fine level from −1 to −8. Pins are listed with their level and a remove button.

## Simulation graphics quality

**Settings → Display and controls → Simulation graphics quality** controls how your browser draws the
viewport. High caps the display pixel ratio at 2× and enables antialiasing and shadows. Medium caps it at
1.5× and keeps antialiasing. Low caps it at 1×. Automatic starts at High and adjusts the preset to the visible
viewport’s frame rate. The resolution pill still controls the simulator’s stock policy and workpiece pitch.
Once a paused viewport settles, it redraws only when its camera, stock or overlays change.

## Probe precision window

In Optimized mode each selected or armed, deployed workpiece probe can request a fine display window. Probe
windows and negative-level pins share one tile overlay. Each probe window follows its sensing point and extends
ahead of its motion. Only the engine tiles covering those regions and their transitions are refined. Adjacent
tiles differ by at most one level. At the default 0.1 mm stock pitch,
the configured 0.005 mm probe pitch snaps to level −4, giving display rays 0.00625 mm apart.

The simulator rebuilds the window from the stock edit history and publishes complete replacement coverage,
including empty tiles. When the probe disarms, the overlay stays for the coarsen delay, five seconds by default.
The base lattice supplies the stock outside that coverage and returns when the window retires. Turn on
**Resolution map** to outline each committed region and tint its fine tiles cyan. Hover over the visible stock
to read the level and pitch of the displayed surface and whether that point lies in a precision region.

`GET /api/v1/sessions/{session}/workpieces/{id}/resolution` reports the committed `precision_window`, including
its aggregate bounds, pitch, ray capacity, approximate tile bytes and the base tile keys it replaced. Its
`regions` array gives the retained bounds and level of each interest.
`PUT` on the same route accepts `probe_max_window_rays` from 0 to 8,000,000. The cap covers all three ray sets and
the transition tiles. The simulator reserves an anchor for each interest that fits and shrinks large regions
around those anchors. Overlapping regions share tiles. A zero cap disables this display refinement. Probe contact
and its reported resolution use the separate stock oracle and firmware timing.

## Throttled and Held

The bench is the clock master: each board only runs as far as the time the bench has granted. When the simulation
cannot keep up, the bench first shrinks the grants (**Throttled**, shown as Slowed), then stops them (**Held**). No
record is lost: the firmware simply waits.

Simulation lag is the simulated time of the newest record the bench has received minus the time the simulator has
processed, so a board that is idle (nothing received) is never held for lag; queue depth is the share of decoded
record batches still waiting for the simulator.

While Held, a banner explains the cause and offers fixes:

| Cause | Fixes offered |
|---|---|
| Simulation lag, queue high water | Switch to Optimized (in Full mode), coarser pitch, lower playback speed, Resume now |
| Memory budget | Raise the memory budget, switch to Optimized, coarser workpiece |
| Refinement backlog | Probe pacing look-ahead, lower probe feed |
| User pause | Resume |
| Compatibility blocked | Fix the compatibility finding |
| Simulator restarting | None: the bench resumes by itself |

**Resume now** lifts a load hold for a short time (it never lifts a user pause). Unticking **Resume automatically**
keeps a load hold until you resume. Warnings `FLOW_HELD_REPEATED` (more than ten holds in a minute) and
`FLOW_RING_DROPPED` (the firmware's record ring overflowed; the grant window is halved) report repeated trouble.

## HTTP routes

Under `/api/v1/sessions/{session}`:

| Route | Purpose |
|---|---|
| `GET` / `PUT /workpieces/{id}/resolution` | Statistics (levels, memory, refinements, pins, flow) or a policy change (`mode`, `target_pixels_per_cell`, `memory_budget_mb`, ...) |
| `POST /workpieces/{id}/pins` | Pin a box `{min, max, level}` (201); `DELETE /workpieces/{id}/pins/{pin}` removes it (204) |
| `POST /workpieces/{id}/request_level` | Ask for a level in a box for `ttl_ms` (default 2000 ms) |
| `POST /workpieces/{id}/resample` | Rebuild at `{pitch_mm}`; returns a job |
| `GET /workpieces/{id}/export?format=...&level=k` | Export rebuilt at a uniform level |
| `POST /view_hint` | A camera (`perspective` or `orthographic`), viewport and `seq`; older `seq` values of a client are ignored, an invalid hint gives `400 invalid_view_hint` |
| `GET /pace` | Session pacing state, active causes, grant window, queue fill, and measured rates |
| `POST /pace/resume_now` | Temporarily lift a queue, lag, or memory hold |
| `GET` / `POST /flow` | The flow state, or `{"action": "resume_now"}` / `{"action": "set_resume_automatically", "on": false}` |

`GET /api/v1/jobs` and `GET` / `DELETE /api/v1/jobs/{job}` list and cancel jobs. The WebSocket accepts
`view_hint` messages and the `resolution` topic (`session_id`), which pushes the flow state and the statistics when
they change, at most four times a second.

## Limits

- The pin list reports the requested level. `precision_window.regions` reports committed coverage after stock
  clipping and budget limits.
- The heightfield view merges Z layers across differing tile footprints. A coarse layer keeps its own sampling
  accuracy when it supplies the visible surface over a finer layer.
- Camera renders do not add interest yet (cameras arrive with milestone M8).
- Neighbouring tiles of different levels are not stitched: a thin gap can show at a level boundary, and tiles switch
  level without a geomorph transition.
- Resampling runs on the simulation thread; the job is done when the request returns.
- Only Z heightfields are drawn; the resolution map tints whole tiles.

## Graphics memory

The viewer keeps tile meshes within the graphics preset's tile budget (192, 384 or 512 MB for Low, Medium, High). Meshes out of view are freed, longest unseen and finest first, and rebuilt when the tile returns; tiles in view are never freed. Big backlogs of tiles are fetched with batched reads (`tiles:batch`).
