# Changelog

## [Unreleased]

### Fixed

- Workshop: a thing dropped on a machine lands where it was dropped, not at the middle of the bed. Ctrl+X in the room now halts every machine, as the button said.
- The Stock dialog no longer cuts off its fields and Create button on the right; the shape buttons wrap.
- A generated board configuration now drives servos at 50 Hz instead of 10 kHz, and new servos added on the Configuration page start with a correct calibration table.
- Surfaces of workpieces with mixed detail levels no longer show cracks where a cut crosses between a coarse and a fine region.
- The stock panel remembers its draft per running machine instead of sharing one draft between all machines.
- Replaying a recording that started while a switch rested triggered now models that switch's later release.
- The simulator wakes when firmware records reach the ingest queue. Homing and probing can service a held report without waiting for the next control poll, with the same simulated timing limits.

- Live stock drawing groups flat, uniformly coloured tile tops into shared draws and skips geometry rebuilds when a tile read matches the cached version.

- The simulation canvas follows compact layouts and display pixel-ratio changes. The resolution popover keeps a stable width while its contents update.

- Temporary workpiece tile publication responses retain the previous geometry while the browser retries at a bounded rate. A previous workpiece epoch can no longer discard a new tile request. Other exhausted retries show the server error.

- A second termination signal immediately stops the bench's child processes and exits with status 130. The main process now locks its data directory for its lifetime.

- Ctrl+C and `SIGTERM` drain API requests and close WebSockets with code `1001`. The server stops firmware before the simulator and renderer and finalizes active recordings on graceful shutdown.

- Automatic recording captures the first firmware packets. Recordings retain the booted card configuration for each firmware generation and report loss even when it is first observed at stop.

- Adaptive tile and tile-heightfield requests return empty data for an unallocated tile at the cell's current level. Requests for another level report the current level.

- Negative-level interval requests inside the lattice report the active base cell level when no precision window covers the tile.

- Tile reads report a retryable busy response when the shared directory is changing. Multipart batches separately list any tile that becomes busy after streaming starts, so clients can keep their cached geometry.

- Recreating a live session keeps its journaled stock edits when a newer machine definition was saved before deletion.

- Milling skips virtual contact for a touch probe that shares its spindle mount with the running cutter. Fixed probes and explicit firmware probe cycles still evaluate contact.

- Simulated-time grants are bounded by the firmware's reported clock, so a restarted board can arm a probe without waiting for a distant grant ceiling.

- A restarted simulator waits for the running firmware's fresh full state and clock ceiling before reasserting inputs and advancing an armed probe. Exact replay skips unchanged input reassertions across firmware generations.

- Firmware replacement records the new generation before sending inputs, discards the previous generation's outstanding transitions and clears its last-read levels.

- Live probe subscriptions update the same result when firmware confirms the input application or first read.

- The firmware return channel preserves short pulses and other successive input levels. Probe result JSON and CSV report when compatible firmware applied each edge and when its first pin read saw it. Recordings retain both observations and verify the ordered input transitions during replay.

- Probe debounce follows contact, release and recontact in motion order, including multiple transitions within one motor step. Point and ball probes check isolated tangencies against rotating fixtures. Mixed mesh queries share candidate constraints across coplanar triangles and check their intersections against the edit history.

- Probe release timing follows the first clearance crossing, including gaps between convex fixtures within one motor step. Rotating beams also check isolated sphere tangencies, and edited mesh stock checks nearby triangle junctions.

- Flat cylindrical tips and finite optical or inductive beams check for contact between motor positions. When a turn cannot be resolved, the simulator reports a probe query warning.

- Ball probes check mixed cut and deposit histories for contacts between samples, including grazing curved stock and cut rims. Unresolved queries report a warning.

- Lockstep probing skips repeated stock ray queries when a recorded cut proves the whole ball tip is in a cavity. The live-milled pocket check took 52 seconds at 5 mm/s with zero electrical lateness.

- The standalone server builds with read-only saved-workpiece validation. Stock upload and simulator import share the same file checks.

- Emulated boards report the motor pins selected by SmoothieV2, including the Prime defaults. The compatibility checker flags extruders that share an actuator with another machine role on the same board.

- An ingest pipeline can stop or replace a firmware connection while its packet queue is full.
- A recovered simulator requests a fresh firmware announcement and state keyframe when it reattaches to a running board.

- Firmware pacing reports capture-ring occupancy band changes that occur before a drain while preserving the grant-hold watermark.

- Firmware record streaming retries a blocked packet before draining more records, preventing a stalled reader from growing the packet beyond the socket limit.

- Shutdown now reaps a simulator that acknowledges the stop request and then fails to exit within the deadline.

- Live board grants follow the wall clock at the default 1× playback speed, including after resuming a paused session.
- Firmware rebuilds with the pinned inputs and toolchain now reproduce the locked binary digest across build jobs.
- The firmware position shown for an axis now follows the firmware after homing; before, it stayed counted from the power-on position.
- Replaying a recording that was started while the machine was already moving now begins from the machine's saved positions instead of raising a kinematics mismatch.
- The probe tip marker is no longer hidden inside the head, in the machine builder preview and on the Simulation page.
- Homing no longer raises an out-of-travel warning when the firmware reads an endstop a few milliseconds late.
- An empty pin field says that no pin is chosen instead of a garbled message.
- "Add extruder" says why nothing can be added when every motor is in use, instead of doing nothing.
- A material or tool added while a session runs can be used for new stock without restarting the server.
- A material colour changed in the machine builder shows on the Simulation page without reloading the application.
- Machine builder pages no longer scroll sideways on narrow screens.
- The machine builder could stay on "Loading" forever when the browser never answered a storage request (for example while the previous page sat in the back/forward cache). Browser storage is now closed for cached pages, and the editor now shows the machine without waiting for browser storage and offers a saved draft when storage answers; a request unanswered for 30 seconds fails.
- Links to a `config.ini` line now select the named board and highlight the line.
- The builder receives board file changes live even when the Simulation page was never opened.
- Board declarations made after a board started (PWM channels, newly used pins) are no longer lost.

- The machine builder compares settings with the board of the open machine, not always the first board.
- The interface now uses its dark theme for all controls.
- The generated interface type of the tool library list (`LibraryTool`) no longer overwrites the session's tool type.
- Tool paths no longer cut sharp corners: a motion segment ends before any position passed would leave its straight path by more than 0.03 mm, and curved kinematics (delta, SCARA, polar, five-axis) are subdivided along the true path.
- A workpiece tile that an edit only inspects keeps its compact form, so the same cuts give the same workpiece checksum whatever the resolution history.
- The filament runout input of a machine is now driven when the simulated spool runs out, and cleared when the spool is replaced.
- Material deposited by a movement wholly above the original stock is no longer dropped from the workpiece.
- Extruder definitions with impossible sizes, spool or temperature values are reported as errors (`def.extruder_params`).
- Emulated firmware: `G4` and other waits last simulated time; they counted wall-clock ticks and ran short whenever the bench paced the simulation, so a spindle could still be spinning up after its dwell.
- The default simulated hot end (150 s time constant, 500 °C rise) reaches its target under the firmware's default PID; the former 10 s default stalled near 150 °C.
- The adaptive-resolution planner builds its refine and coarsen lists in parallel.

### Added

- Server API for the machine builder: create, edit (revision checked), duplicate, delete and export machine definitions; user machine templates; kinematic tree preview; board pin catalogue; user tools and materials, which new simulator sessions use.
- Server API for board files: compatibility check with fix preview and apply, edit, generate, backups and restore of `config.ini` and `simulation.ini`.
- Compatibility check covers missing modules, pin clashes, kinematic parameters and configuration warnings, with suggested fixes.
- Warnings can be acknowledged per board, and a comparison shows the config the suggested fixes would give.
- Linear delta, rotary delta, Morgan SCARA, polar and five-axis machines, with seven more machine templates (router, delta with spindle, CoreXY laser, trunnion and head five-axis mills, five-axis mill with extruder, SCARA pick and place). The bench firmware supports six motors.
- A Configuration page listing the built-in machine templates (`GET /api/v1/machines/templates`), delta arms drawn in the 3D view, and `documentation/kinematics.md`.
- Milling warns about a spindle turning the wrong way, a plunge faster than the tool allows, the shank or the
  holder touching material, the tool reaching the table, a vise or a fixture, two materials being cut at once and,
  when a tool life is set, a worn tool. The built-in tools gained synthetic direction, plunge limit and holder sizes.

- Per-material colours in the 3D workpiece view, a filled cross-section in the layer view, and `GET /materials` / `GET /materials/{id}` (built-in table).
- Replace a filament spool while a session runs: the "New spool" button of the extrusion panel, or `POST /api/v1/sessions/{id}/extruders/{extruder}/spool`.
- FDM printing (M4, plan 05 PR-09 to PR-12): one extrusion process per extruder deposits stadium beads (height from the surface below the nozzle, width from the filament fed) into the tri-dexel workpiece as a union, so prints fuse with milled surfaces and keep their own material and a `DEPOSITED` flag; a thermal gate (`FDM_COLD_EXTRUSION`, `FDM_FILAMENT_GRIND`, `FDM_TEMP_LOW`, `FDM_TEMP_UNKNOWN`, `FDM_OVERTEMP`, `FDM_BED_TEMP_LOW`), spool model with runout (`FDM_FILAMENT_LOW`, `FDM_FILAMENT_RUNOUT`), retraction detection, support and first-layer checks (`FDM_UNSUPPORTED_BEAD`, `FDM_FIRST_LAYER_FLOATING`), nozzle dragging and travel checks, and overlap and flow limits.
- Materials carry print properties (minimum extrusion temperature, recommended range, bed minimum) for PLA, ABS and PETG; tool profiles gain the extrusion bead.
- Workpiece layers (plan 04 WP-28): a laser dose layer and a plotter layer applied through `LayerOp` edits, dose tile `SBTL` records (axis 3) and the golden `fixtures/formats/sbtl_v2_dose.bin`; exact top-surface queries on coarse cells.
- The machine model passes the extruder feed and the reported hot-end and bed temperatures to the processes per segment; the extruder nozzle is an adaptive-resolution interest like the tool tip.
- Snapshots carry `extruders` (filament left in mm and g, runout, filament fed, commanded and deposited volume, beads, layer height, hot-end and bed temperatures); TypeScript contract `ExtruderView`.
- Web UI: Extrusion panel (filament gauge, temperatures, layer height) and a layer view that hides the workpiece above a chosen height, one layer at a time; PETG and US-spelled aluminum colours.
- Real-firmware fixtures `fixtures/streams/fw_cube_20_layers.sbrec.zst` (20-layer square on `corexy_printer_250`) and `fw_mill_print_mill.sbrec.zst` (slot, four print layers, facing, on the fixture machine `fixtures/machines/mill_print_300.toml`), captured by `crates/bench_boards/tests/print_live.rs`; the M4 exit tests replay them.
- `documentation/printing.md`.
- Extrusion spreads each extruder step's volume over the path since the previous step (feed window), so beads from real step-quantised feed keep their width.
- `scripts/check.sh` stage `lines`: fails when an authored source file is longer than 600 lines (`scripts/check-file-lines.py`).
- Web UI: mixed-level workpieces are drawn without gaps or pops: tiles finer than the screen needs are decimated on the client (the same screen-space level function as the server, checked against a shared 50-row table), borders between tiles of different levels are stitched, and a tile replaced by another level blends into it over 200 ms (geomorph).
- Test support: the fake board can emit background records at `emit_rate_records_per_us` and report its pace ceiling (`pace_reports`); an end-to-end test shows a capture ring overflow raising `FLOW_RING_DROPPED` and the bench halving the grant window until no record is lost; invariant I6 is checked on the real-firmware face-and-pocket program with a planted collision and a near miss.
- Adaptive resolution (M3b, plan 12): workpieces are split into cells of 256 pitches that each hold a level 0 to 6; Optimized mode (the default) refines cells near the tool tip, near close views and inside pins exactly from the op log, coarsens far cells, and respects a memory budget (`RES_BUDGET_EXCEEDED`); Full mode keeps every cell at level 0.
- Collision checks stay exact on coarse cells: candidates are confirmed against full-resolution rays computed from the op log.
- Flow control: the bench throttles and holds board time grants on simulation lag, queue depth, memory or refinement backlog, with causes, suggestions, `resume_now` and the warnings `FLOW_HELD_REPEATED` and `FLOW_RING_DROPPED`.
- API: `GET`/`PUT .../workpieces/{id}/resolution`, pins, `request_level`, `resample` (jobs under `/api/v1/jobs`), `export?level=k`, `POST .../view_hint`, `GET`/`POST .../flow`; WebSocket `view_hint` messages and the `resolution` topic; creation refuses Full mode that does not fit memory (`RES_FULL_TOO_BIG`, with a suggested pitch) and the estimate reports the Optimized size.
- Web UI: resolution pill and popover (mode, quality, budget, histogram, pins, resample), resolution map overlay, Held/Throttled banner with fix buttons, view hints from the 3D camera, pitch presets and mode in the stock dialog.
- `documentation/adaptive-resolution.md`; golden `fixtures/formats/sbhf_v2_upsampled.bin`; benches `benches/resolution.rs` (PG20 to PG22, plus refine level 2, coarsen, oracle rays, cell index and op log figures); the resolution planner runs its per-cell steps in parallel and enforces the 2:1 level balance as an exact distance transform.
- Test support: the fake board's capture ring (`ring_capacity_records`, `reader_stall_ms`) drops the oldest records on overflow and reports them in `DROPPED` records; property tests for level walks (invariants I1 to I3) and 16-thread refinement determinism (I4); `tests/perf/budgets.toml` lists the performance gates PG1, PG2 and PG20 to PG23.
- Workpiece engine `bench_workpiece` (M3, plan 04): tri-dexel stock (box or cylinder) in tiles of 32 x 32 rays at full resolution, removal edits by stamps and exact swept segments for level 2.5D moves of vertical tools, change journal with versions, `checksum()` independent of thread count and batching, the op-log ray oracle, `.sbwp` save and load, STL and 16-bit heightmap PNG export, memory estimate with a suggested pitch (`RES_FULL_TOO_BIG`).
- Milling process: flat, ball and bull-nose end mills, drills and V-bits from the tool library cut while the spindle runs at speed; cutting with the spindle off or spinning up, rapids through material and centre plunges with non-centre-cutting tools raise warnings.
- Workpiece tiles published by the simulator into a shared-memory store; main maps it read-only and serves `/api/v1/sessions/{session}/workpieces` (create, describe, delete, reset, stats, tile lists, `SBTL` tiles with `ETag`, `SBHF` heightfields, journal, export) and the WebSocket topic `workpiece_changes`; `POST /api/v1/workpieces/estimate`.
- `smoothie-bench --stock FILE` creates the stock before the board or replay starts; `--replay-speed` paces a replay.
- Simulator crash journal: a restarted simulator replays its session journal and ends with the same workpiece checksum as an uninterrupted run.
- Web UI: the Simulation page draws the workpiece from heightfield tiles and updates it live; a Stock form creates, resets and deletes the stock with a memory estimate.
- `documentation/workpieces.md`.
- Workpiece benches print the host's 1-minute load and produce no gate result on a busy host (spec 11).
- Golden format files in `fixtures/formats/` (`SBTL`, `SBHF`, `SBMS`) checked byte for byte by the Rust encoders and, for `SBHF`, by the UI decoder; `scripts/write-goldens.py` refreshes them.
- Live board in a machine session (plan 03 step 3.14): `smoothie-bench --simulate <machine> --board [--board-port-base N] [--firmware PATH]` starts one real firmware board for the machine on `<data_dir>/fleet/board0/` (an empty card gets the generated `config.ini` and `simulation.ini`), hands its record channel to the machine's simulator and serves the board's own HTTP and WebSocket ports (default 9014 and 9015); a `fleet/board0/board.toml` with `autostart = true` starts it without flags. `--replay <file>` plays a `.sbrec` or raw record log through the simulator instead.
- Firmware parity harness `bench_firmware_parity` (feature `firmware`): the firmware's own Cartesian and H-bot (CoreXY) arm solutions against the bench solvers on 1000 points each; record fixtures `kin_cartesian` and `kin_corexy` captured from the real firmware on generated cards.
- M2 end-to-end tests: `tests/e2e/m2_replay.sh` (replayed state against `fixtures/expected/m2_replay.state.json`), a live test (real firmware: `$H`, then a square through the board's WebSocket port) and a release performance gate (1 million step events at 100 000 events/s).
- `documentation/machine-definitions.md` (first version).
- Web UI Simulation page (plan 3.13, `ui/`): typed `ApiService` (GET retries, error mapping, API version check, response validation) and `WebSocketService` (hello, subscriptions re-sent after reconnect, backoff with jitter, ping and pong timeout, latest-snapshot-wins queue), Pinia session and machine stores, and a Three.js view that draws the machine's links as primitives, moves them with the simulator's pose rule and interpolates between snapshots; side panels show axis positions, homed flags, tool tip, spindle rpm, heater temperatures, endstop and probe lamps and warnings; pause, resume and reset buttons; camera remembered per machine. Vitest suite (39 tests) and type check and build run through ni-build (`scripts/check.sh` stage `ui`).
- `smoothie-bench-cli export-types --out DIR | --check DIR` writes or checks the TypeScript contract types in `shared-types/generated/` (with an `index.ts`); a cargo test fails when the checked-in types are stale.
- Simulator loop (plan 3.11) in `bench_simulator`: records flow from the ingest pipeline through `Machine::apply` and the segmenter to state snapshots; input overrides are written back to the owning board before any pace grant; board generations (records before declarations, second HELLO, extra declared actuators, interleaved boards) are handled; commands Pause, Resume, Reset, SetPlaybackSpeed, ClearWarnings and ReloadDefinition.
- Minimal HTTP and WebSocket API (plan 3.12) under `/api/v1` in `smoothie-bench`: health, sessions, playback speed, reset, reload definition, machine state, machine definitions, board `config.ini` and `simulation.ini`; spec 06 error bodies with request ids; WebSocket hello, topic subscriptions (machine state, warnings, session events), ping and slow-client eviction (close code 4008). New flags `--bind`, `--port`, `--data-dir`, `--dev-origin` and `--simulate <machine>`.
- Machine model, plan 3.8-3.10 in `bench_machine`: tool-motion segmentation (feed, rapid and dwell segments with spindle state), peripheral models bound through a pin binding table (spindle spin-up and PWM-to-rpm, heater following firmware temperatures, extruder accounting with cold-extrusion detection, fan, relay and laser state), and machine inputs (virtual endstops with interpolated trigger times and latency, initial input overrides per board, electrical or logical override polarity, homing tracking, out-of-travel latch and unhomed-motion warning).
- Machine model (plan 3.3, 3.5-3.7) in `bench_machine`: Cartesian and linear-matrix kinematics (CoreXY, CoreXZ, custom matrices with singular and near-singular detection), the kinematic tree with tool, part, table and attachment frames, `MachineState`, and `Machine::apply`, which accumulates steps with the firmware's declared steps per unit, keeps the physical position across firmware restarts, drives spindle, laser, fan, relay, heater and other peripheral state from pin, PWM and temperature records, and checks positions against full-state keyframes (mismatch warning, adoption after loss, homing detection).
- Board configuration files (plan 3.2b): exact ConfigReader-compatible `config.ini` reader with parse problems CFG_P001-P008, lossless writer (`ConfigEdit`), typed `BoardConfig` with line numbers, module policy CFG_M001-M009, `generate_config` and `generate_simulation_ini`, atomic board-file writes with hash check (412 on stale base), backup, history line, pruning beyond 10 backups and restore, and the compatibility checker core (CFG_E004-E007, E013, E014, E016-E021, W013, W014, W040). Templates now ship generated `config.ini` (and `simulation.ini` for the CoreXY printer).
- Ingest layer (M2 part A): typed events, packet decoder with keyframe verification, per-board reader, return writer, pipeline, `.sbrec` recordings (zstd), replay with event hash, and the CLI commands `record-inspect`, `record-log`, `replay`, `hash`, `record-compress`, `convert`; the simulator process now reads boards through it. See `documentation/recordings.md`.
- `firmware-verify` checks the `firmware.lock` digests (closure, recipe, copied files, staged inventory, binary) and names the field that differs; closure derived from the compiler's dependency files; unused copied firmware sources removed.
- Control channel between the main process and children (`bench_wire` IPC, descriptor passing) and renderer supervision with restart and crash-loop reporting.
- Record channel reader in `bench_boards` (HELLO wait, PACE grants), `ManagedProcess` supervisor with crash policy, passthrough simulator `--record-fd`, firmware-line to warning mapping.
- Firmware: a full record socket now keeps its batch and pauses simulated time instead of dropping events.
- Board emulation (M1): the SmoothieV2 firmware (pinned in `firmware.lock`) is staged and built through ni-build; `smoothie-bench-cli firmware-fetch|firmware-verify|firmware-build|firmware-info`; `smoothie-bench-cli board-smoke` boots one board on a user-mode network and fetches `GET /` through its redirected HTTP port.
- Crates `bench_wire` (record codec, no UDP layer), `bench_fat32`, `bench_boards` (fleet storage, launch and sandbox, libslirp port redirects) and `bench_config` (module-support rule, `simulation.ini` check, first-boot templates).
- Firmware: PWM duty changes are ring events, `HELLO` re-announce with `--bench-generation`, `PACE` reports ring occupancy and the timer stops at 75 % ring fill.
- Cargo workspace with fifteen crates and four binaries (`smoothie-bench`, `smoothie-bench-sim`, `smoothie-bench-render`, `smoothie-bench-cli`); only version output works.
- Shared vocabulary crate `bench_types` (time, ids, warning codes, log events, geometry).
- `firmware/`, `third_party/` and `firmware.lock` skeletons, `NOTICE.md`.

### Fixed
- Collision and travel checks see material added above the stock's top face (a print on a part); they used to skip poses entirely above the stock.
- Flow control no longer holds an idle board for simulation lag: lag is now measured from the records actually received (newest received simulated time minus processed time), not from the grant ceiling, which runs ahead of an idle board.
- Switching a workpiece to Full mode (or resampling it in Full mode) re-measures its stock and removed volume at full resolution, so the reported removed volume matches a run made in Full mode from the start.
- The milling process times the spindle's spin-up from the spindle command, not from each segment's already lagged speed; before, the spin-up restarted on every segment and cuts right after `M3` were wrongly refused as not at speed.
- A homed axis no longer raises `machine.out_of_travel`: an excursion beyond a travel limit by no more than the endstop's hysteresis, while that end's endstop is triggered, is the homing overshoot and is accepted.
- Level slots cut by a vertical end mill have exact walls and floors (swept segments instead of spaced tool imprints); the removed volume of the face and pocket recording was 0.78 % short before.
- Homing is now detected from the firmware's real homing cycle (home endstop triggered, released and triggered again after the back-off); before, only a jump of the firmware's reported position counted, which the real firmware never sends, so live boards never showed as homed.
- Terminal log timestamps are local time (`YYYY-MM-DD HH:mm:ss`), not UTC.
- Generated `config.ini` files now include a `[pwmN] frequency` section for every PWM timer they use (spindle, laser, fan, servo); without it the firmware refused the `PWM1_2` spindle pin of the mill template ("Selected HWPWM output pin is not valid").
- Generated TypeScript types now use the snake_case tags the server sends (`box`, `tool_mount`, `folder`) instead of PascalCase: ts-rs ignored `rename_all` when it shared a serde attribute with `deny_unknown_fields`.
- The simulator no longer blocks when the main process stops reading its control socket (board time is sent without waiting).
- Attaching or detaching a board in the ingest pipeline no longer waits behind a busy decode thread.

### Changed
- Full-resolution milling does less work per segment: ray corners outside the tool footprint, tiles already cut to the floor and repeated identical rays of a column are skipped. Results are identical per segment; the gain on the one-core pocket benchmark is small (about 10 % less CPU time) and the 20 000 segments/s target is still not met.
- Workshop: when nothing is happening the 3D room redraws a few times a second instead of every frame.

- On a manual tool changer, clamping the drawbar now loads the tool selected by `M6`.
- Material removal is faster: about a third more milling segments per second and about half more laser segments per second in the process benchmark.
- Workpiece STL exports use all three sets of rays to preserve overhangs and undercuts. Optimized workpieces export at full resolution by default.

- Running image-backed SD cards check for changes every two seconds.
- Safety confirmation on coarse cells keeps a cache of full-resolution ray blocks, skips op-log entries whose swept box misses a block and clears poses above the stock top and every deposit without touching rays: replaying the face-and-pocket recording in Optimized mode with every check on a coarse cell drops from about 2 minutes to about 0.5 s (still above the 5 % screening target when the stock is raised into the rapids).
- Faster workpiece edits and planning: a stamp removes all its ranges from a ray in one pass, refinement replays swept segments in merged runs of substeps, and the resolution planner sorts refine orders as packed keys.
- The web UI refetches the tiles of a workpiece level change instead of reloading the whole workpiece.
- Kinematic tree evaluation is faster: principal-axis rotary joints under fixed orientations rotate only two columns, and constant rotations are written once per pose buffer (1M evaluations of the 12-link five-axis mill: about 150 ms instead of about 210 ms on the build host).
- The firmware's Cartesian mechanical model is removed; `simulation.ini` accepts only `[thermal]`.
