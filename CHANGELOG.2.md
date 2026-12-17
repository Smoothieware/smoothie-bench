# Changelog

## [Unreleased]

### Added

- Simulation page: a banner states why the bench is holding the simulation, with its numbers and suggested fixes, and the resolution control offers mode, a resolution map and kept-fine regions.
- "Remove a cut-out piece" in the workpiece panel takes a loose piece out of the stock.
- Fitting a cutting tool to a running workshop mill changes the tool the simulator cuts with (`POST /api/v1/sessions/{id}/tool`); a running spindle refuses the change.

- A "Laser marks" view of surface darkening between the marking and cutting thresholds of the stock material.
- A warning when the machine moves with a tool the tool library does not hold, and validation of gripper placement limits and jaw range.
- Pick and place: `PNP_BODY_COLLISION` when a held part moves into a released one (parts are cubes of the feeder's `part_width_mm`).
- Pick and place: per-gripper `place_tolerance_mm` and `max_drop_mm`, editable in the machine configuration.
- The session snapshot lists consumables used (cutter wear, pen ink, laser beam hours) and the simulation page shows them in a "Wear and use" panel.

- Warnings for the input return path: `INPUT_OVERRIDE_UNREAD` when the firmware has not read an active simulated input after two seconds, and `RETURN_CHANNEL_UNAVAILABLE` in a replay, where inputs cannot be sent to a board.
- Pick and place: mechanical grippers (`jaw_range_mm`, feeder `part_width_mm`) warn `PNP_GRIPPER_EMPTY_CLOSE` when they close on nothing they can hold.
- Milling cutters can declare `life_mm3` and `worn_radius_loss_mm`: the tool warns when nearly worn out (`MILL_TOOL_WORN`) and cuts narrower as it wears.
- Pick and place: a gripper can declare `place_targets_mm`; releasing a part beside a target (`PNP_PLACE_OFFSET`) or too high above it (`PNP_DROP_HEIGHT`) is warned.
- `POST /sessions/{id}/workpieces/{wid}/remove_body` takes a loose piece, such as a laser cut-out, out of the workpiece.
- A warning, `PROBE_FALSE_TRIGGER`, when the firmware reads a probe level other than the one the bench wrote.
- A warning, `PROBE_ARMED_WHILE_CUTTING`, when a probing move starts with the spindle turning.
- A warning, `PROBE_NO_CONTACT`, when a probing move ends without the probe touching anything.
- A warning, `INPUT_PIN_NOT_READ`, when the firmware does not read the pin that a modelled switch or sensor drives.
- Pen plotters can lift the pen with a servo angle range or a solenoid relay, and there is a new `plotter_a3` servo plotter template ([documentation](documentation/laser-and-plotter.md)).
- Tool changers can follow a drawbar release and clamp cycle (`sequence_hint = "drawbar_cycle"`), with slot occupancy, safety warnings and tool-present and tool-clamped inputs ([documentation](documentation/tool-changes.md)).
- Basic pick and place: feeders and a vacuum nozzle pick and release parts in the machine model, with warnings for missed picks and empty or unadvanced feeders ([documentation](documentation/pick-and-place.md)).
- On machines with a tool changer, `M6 T<n>` now loads the tool of that slot, with warnings for a missing tool, a running spindle and manual changes ([documentation](documentation/tool-changes.md)).
- Pick and place: the SCARA template switches the vacuum with `M10`/`M11`, and part counts appear in the session state and on the simulation page.
- The laser dose map can be downloaded (`.../layers/dose`) and shown on the simulation page ("Laser dose").
- A pen plotter machine template (`plotter_corexy_400`).
- Plotter pens can have an ink capacity and run dry.
- Pen drawings can be downloaded from the API as JSON or SVG, and shown on the simulation page with the "Pen drawing" checkbox.
- Laser machines now burn: energy accumulates in the workpiece, material is removed above its cut threshold, and focus, held-beam, rapid-move and missed-stock warnings are raised ([documentation](documentation/laser-and-plotter.md)).
- Pen plotting: two built-in pens draw strokes on the top face of the workpiece, with travel-speed, tearing and off-sheet warnings.
- Configuration check `CFG_W043`: warns that the pinned firmware cannot home a CoreXZ machine with endstops.

- Probe contact marks are coloured by stock material and show the surface normal; the results table adds source, deviation and body columns.
- Probe results now show a plane fit over the contacts and the centre between two opposing faces, in the panel and through the API.
- A workpiece can be renamed, moved or turned before machining with `PATCH` on its API route.
- Workshop (`/workshop`): right-click item menu, trash with restore, editable machine table (`edit_stand`), a laptop desktop with embedded Boards, simulation and other app windows plus feeds-and-speeds and notes tools, shop sort, subcategories, typo-tolerant search, product pages, orders and wishlist, tape-cutter unboxing and Open all parcels, stock, workholding and tools fitted to machines (`take_off`, `set_hold` commands, one workpiece per work area, one tool per spindle), filament spools that must match the printer's diameter, pens, nozzles and pick and place feeder lanes, a laser warning when no extractor is owned, a pen plotter in the shop, and every shop machine now unboxes into a definition and board (before, only the desktop mill did); a powered machine gets a simulator workpiece or spool when they are fitted.
- A first slice of the virtual workshop at `/workshop`: a 3D bench with pegboard wall and drawers, a laptop with a pretend shop (robosprout), ordering a desktop mill, opening the parcel (which creates its machine definition and board), switching it on, and sending G-code to its board from the laptop's machine-control app. The server keeps the workshop (`/api/v1/workshops`, atomic idempotent commands with undo and redo and stable `workshop.*` refusals, `/api/v1/shop/catalogue`); adding benches, arrow-key navigation and undo work; drag and drop and wall and drawer placement are present but not yet verified, and the WebSocket workshop topic is not built.

- Simulation graphics settings offer Automatic, High, Medium and Low, with matching display scaling, antialiasing, shadows and trail capacity.

- The paused Simulation viewport redraws when its camera, stock or overlays change. Browser panels pace their live readouts independently of 3D motion.

- Warning history retains observed occurrences across reconnects and supports contextual highlights and a diagnostics drawer.

- A guided Cartesian router design flow generates a machine and can create its board, with layout, tool-height and axis calibration controls.

- The guided wizard supports a fixed-bridge Cartesian mill and an optional 3D touch probe. Its review retains expert edits by default and lets you restore individual generated values. Start the wizard from an expert definition to create a guided copy with inferred answers.

- Expert Compatibility shows saved wizard findings and lets you force or remove an acknowledgement. Overview shows the wizard origin, saved catalogue, forced count and tools without a simulation model.

- The Cartesian wizard shows sourced estimates for moving mass, force, ideal drive torque, pulse and motor speed, beam deflection load, and cutter surface speed. Findings explain when a numerical change beyond 5% or a changed choice expires an acknowledgement.

- The guided wizard generates C-frame column mills with a two-axis moving table. It estimates tipping acceleration on moving tables, charts gantry stiffness and load against span, and calculates horizontal reach and carriage speed ratio in linear delta drafts.

- The guided wizard generates a moving-tool linear delta spindle mill with three homing carriages and a fixed table. Configure a shared carriage stroke and calibration, then check the reachable radius at the intended part height.

- The linear delta wizard edits a triangular effector in the head layout and generates its three-dimensional plate. Measured linkage inputs enable sampled arm interference warnings and ideal arm-only stiffness estimates. A generated delta mill with a spherical touch probe can detect a virtual workpiece with the pinned firmware.

- The guided wizard generates moving-tool rotary delta mills with angular homing switches, shared arm calibration, a triangular head and a sampled reach chart. Board compatibility uses the firmware's boolean rules for the rotary delta XY mirroring setting.

- Warning occurrences have individual acknowledgements that survive browser reloads; the interface reports missed event sequences.

- A machine-design catalogue provides configurable schematic previews, a validation command and read-only API endpoints.

- Camera endpoints and browser previews render live machine geometry through supervised Vulkan workers. Captures include colour, depth, normals and segmentation, with calibrated projection and deterministic lens and sensor effects.

- The application shell keeps its connection across navigation and displays connection, firmware, network exposure and version status.

- Startup settings enable HTTP shutdown and configure firmware and simulator stop deadlines. A clean stop writes a board marker and a simulator checkpoint beside the session journal.

- Replay stream statistics report the captured firmware records and packet bytes consumed during playback.

- Server metrics include per-board wire records and losses, elapsed holds by cause, published tile counts by level, refinement jobs and WebSocket losses by topic in JSON and Prometheus text.

- Probe windows and signed user pins share a bounded precision overlay. Simulation composites mixed-resolution stock layers, outlines committed regions and shows local level and pitch on hover. Probe results expose solver tolerance and an optional display-ray normal. Published precision tiles support bounded mesh extraction.

- Optimized stock publishes finer display tiles around an armed or selected probe. The resolution map outlines the window, and the resolution API reports its bounds, pitch and ray usage.

- The bench API negotiates zstd and gzip for eligible responses of at least 512 bytes. Images, multipart streams and SD image downloads retain their original bytes.

- Playback timeline holds show measured wall time and persist in recordings. Warning markers show their message, and the density index keeps exact microsecond counts in a more compact representation.

- A normal board stop waits for firmware confirmation of pending pin writes and final releases. The server reports when the channel closes or the stop deadline expires before confirmation.
- Virtual endstop homing confirms switch changes at held firmware grant boundaries. Compatible CoreXY drives and vertical linear-delta moves use loop timing based on switch clearance. Machine definitions can seed repeatable hidden startup positions for homing tests. Homing takes configured firmware debounce into account when checking for travel beyond the switch.

- The inputs WebSocket delivers ordered pin writes and releases, including short pulses. Simulation shows a notice when a client misses transitions or the input history restarts.

- Board inputs can hand a pin back to the firmware's configured idle state. The API and Simulation show which source controls the pin.

- Oblique point-probe sweeps and directional beams intersect mixed editable stock directly. New input recordings capture the simulator-consumed firmware event position for exact replay checks.

- Point and ball probes can detect oblique and grazing contacts against unedited stock cylinders and meshes and stock shaped by box edits. Effective contact resolution accounts for coupled motors and rotary leverage.

- Fixed tool setters can measure the mounted tool's stick-out from a configured spindle gauge plane. Probe results report the surface normal, stock material and Cartesian contact resolution when available.

- The simulator can compare recomputed electrical input transitions with the timed answers captured in a bench recording, with an optional exact packet position check.

- Point and ball sweeps check rotating rigid targets and grazing contacts against convex fixtures.

- Virtual probes can hit STL and static GLB collision meshes on fixtures. A swept point probe can detect a thin rigid target or an axis-aligned stock wall crossed entirely between motor steps.

- Virtual probes support point and cylindrical tips, conductive fixture contact, optical and inductive sensing, and fixed tool-setter contact. The machine builder can mark fixtures conductive. Deploy outputs, mechanical pretravel, release clearance, and overtravel affect the modelled switch.

- Live sessions can select lockstep or lookahead probe pacing. Probe results show firmware timing bounds, lateness and a travel budget in Simulation, the API and CSV.

- Simulated firmware announces probe moves before motion so the bench can pace a spherical workpiece approach and deliver contact at a confirmed grant ceiling.

- Simulation lists live probe contacts and releases, with CSV export and a clear action. Contacts also appear on the playback timeline and as cyan markers in the 3D view.

- A spherical probe can drive the virtual board's probe input when it touches a workpiece.

- Simulation shows model-driven board inputs with live updates and lets users force a level and return control to the model.

- The live machine API can read model-driven board inputs, force a readable pin to an electrical level and release it back to the model.

- The Simulation timeline shows live and replay event density, with a keyboard-accessible list of warning, tool change, board restart and hold markers.

- The session compatibility API lists findings for each attached board and shares warning acknowledgments with the board API.

- Optional strict compatibility holds simulated time for a blocking board configuration and keeps the firmware HTTP interface available for repairs.
- Simulation shows board compatibility findings in both advisory and strict mode, with links to the board configuration and machine builder.

- Settings saves strict compatibility and automatic recording defaults for new live sessions.

- The Simulation transport offers 10 ms, 100 ms and 1 s live steps, a live speed selector and keyboard shortcuts for pause, resume, stepping and speed.
- The Simulation transport can start and stop live recording and shows the measured playback speed.

- The Simulation page can select a running replay and scrub to an earlier point. Seeking rebuilds machine and workpiece state, and recovery restores the sought position.

- The playback API can step a paused replay by decoded event count or elapsed simulated time. A paused live session can also advance by an exact simulated interval once its boards reach their current grant limits.

- Replay can run at maximum speed through the API and the Simulation speed selector. Live sessions remain capped at 1×.

- The API allows up to four replay sessions and makes a slot available when a replay is deleted.

- A session reset restores the original stock by default. Use the keep-workpieces option to reset machine state while preserving stock.

- The Simulation viewport reads the definition from the running simulator for live and replay sessions and reloads it when the running revision changes.

- Simulation shows a colour-coded recent toolpath trail and can display the full retained path from the simulator.

- The machine builder shows the revision the live session uses and offers to reload a newer saved revision.
- Live sessions report the loaded machine revision and can load the saved revision while held or waiting for a board. The journal records the applied definition for recovery.

- The machine-state API supports field selection, sampled history, and a decimated tool tip path by simulated time. The session kinematic tree endpoint returns the definition loaded by the simulator.
- Added per-board stream statistics for live and replay sessions.
- The session pace API reports measured input and processing rates, queue fill, and hold state. Resume now temporarily lifts overridable load holds.
- Replay sessions can be started and deleted through the API. A replay can restart after its library recording is renamed. Pause, resume and numeric speed changes control the replay feed.
- Live sessions can be created without a board and deleted through the API. Deleting preserves the journal by default so the next session can recover it.
- Exact workpiece interval tiles can also be requested in a compact display format, with an optional response size limit.
- The workpiece API streams batches of up to 256 tiles in interval, heightfield, or mesh format.
- The workpiece API serves 3D meshes for a requested region or tile footprint and serves regional heightfields, and supports conditional requests.

- The main server supervises the renderer process. The processes API reports its status and restart count and lets operators restart it after the automatic restart budget is exhausted.
- The command line can create a FAT32 SD image from a folder and extract an image into a new folder.

- The workspace check now compares the checked-in TypeScript bindings with the Rust API contract and fails if any file differs.
- API: `GET /version`, `GET /metrics` (JSON or Prometheus text), a `processes` WebSocket topic, and start time and last exit of simulator processes.
- Session recording and a recordings library over HTTP: start and stop recording a live session, then list, inspect, rename, download, upload and delete recordings, or read their events as JSON lines (`documentation/recordings.md`).
- A configuration file (`--config`, default `~/.config/smoothie-bench/smoothie-bench.toml`) and `GET`/`PATCH /api/v1/settings`. The first setting, `recorder.auto_start`, records every new session from its start; other keys are refused until they take effect.
- A warning when a recording loses entries because the disk is too slow.
- Recordings page: record the live session, list, inspect, rename, download, upload and delete recordings.
- Stock from an uploaded closed STL or OBJ mesh, or from a saved `.sbwp` workpiece.
- The tool library shows which machines use each tool. Deleting a tool kept in a tool changer slot is now refused, as deleting a mounted one already was.
- Boards page: the boards with their state and addresses, start, stop, restart, delete and create.
- First-run setup page (`/welcome`, opened from `/` while there is no machine or no board): firmware check, a machine from a template, a board with generated files, then start with a checklist.
- Process table on the Boards page (state, pid, restarts, memory, CPU) with a restart button for simulators, backed by `GET /api/v1/processes` and `GET /api/v1/setup_status`.
- After creating a board, the dialog offers "Review config.ini" and "Start now".
- A page per board:
  - ports, checked while typed, with a confirmation before the board is exposed to the network;
  - SD card files: add, download, delete, new folder;
  - editors for `config.ini` and `simulation.ini` that keep unsaved edits, show conflicting changes and compare with the machine;
  - the live firmware log.
- Compatibility findings link to the part of the machine and the config.ini line they are about.
- Tube and extruded-outline stock, and turning stock about X, Y and Z.
- The machine builder preview shows fixtures, the stock being edited, tool changer slots and feeder pick positions as see-through solids.
- The tool library drawing shows the diameter and length.
- The board config page highlights card files, searches them and jumps between their sections.
- Command palette entries to work on a saved machine and to open a board's config page.
- Spindle speed chart, laser PWM-frequency indicator and probe tip markers in the machine builder; the setup checklist covers the stock.
- A Stock page in the machine builder: create and reset the running session's workpiece, with a logarithmic pitch slider and a one-click suggested pitch.
- An Import / export menu in the machine builder header.
- A mock API server (`tools/mock_server`) for developing the machine builder without the Rust server.
- Command palette (Ctrl+K) for pages and machine builder actions, and arrow-key navigation between builder sections.

- Overview section of the machine builder: name and description, capability counts and a setup checklist that links to the sections still to complete.

- Import and export section of the machine builder: definition and bundle downloads, import with preview, renaming or confirmed replacement, a machine from a board's `config.ini`, and saving as a template. The server gained `POST /machines/import/preview` and the `machine_id` and `replace` options of import.

- Board config and Compatibility sections of the machine builder: view and generate the board files, restore backups, preview and apply fixes as a diff, and restart the board. Adding a device the board files lack offers to add its module.

- Tool library and material table editors in the machine builder, with tool import and export.

- Machine builder sections for tool changers (with automatic slot layout), grippers, feeders, relays, servos, cameras and fixtures.

- Machine builder sections for spindles, lasers, extruders, heaters, fans and probes: add, edit, duplicate and delete devices.

- While a board runs, the builder shows the steps per unit its firmware declared and marks the pins it uses (`GET /boards/{id}/declarations`).

- Machine builder, Axes section: an axis table and editor with travel diagram, motor settings compared with `config.ini`, endstops, extruder motors and copying settings between axes.

- Machine builder, Kinematics section: choose the kinematics type (the motors and joints are rewired in one undoable step), edit its geometry with a comparison against `config.ini`, see a linear delta's reachable radius, and add heads (spindle, extruder, laser, gripper) to the moving platform.
- A warning (`def.head_without_device`) for a head that carries no device and no default tool.

- Machine builder screen: section navigation with finding badges, undo and redo (Ctrl+Z, Ctrl+Y), saving with Ctrl+S, recovery of unsaved changes, a choice when the machine was saved elsewhere, read-only mode when another tab holds it, and a preview with joint sliders. The section editors themselves are not built yet.
- The Configuration page lists saved machines and creates one from a template, with its board and config files; machines can be duplicated, deleted and chosen from the top bar. The list stays readable when the server cannot be reached.
- A machine created from a template gets its board with a generated `config.ini`.
- A session fed from a recording reports itself as `replay`.
- The API builds a machine from a board's `config.ini`, proposes tool changer slot positions, describes the machine editor's fields, stores part meshes, downloads a machine as a bundle with the tools, materials and meshes it uses, and imports TOML, JSON or bundle files without replacing anything.
- While a board runs, the bench shows when its config files differ from the ones the firmware started with.
- Changes to a board's config files are reported live, and compatibility findings can add a missing laser, probe, extruder or relay to the machine.
- A booting board reports `starting` until its firmware answers.
- The WebSocket reports board status changes, board console lines and job progress.
- `GET /firmware` shows the simulated firmware's build and pin; a board refuses to start with a firmware that does not match unless `--allow-unpinned-firmware` is given. Job lists can be filtered by board, kind and state.
- The API creates, lists, changes and removes boards (`/boards`), stores their port redirects and checks a port map for conflicts before it is saved. Boards can be started, stopped and restarted through the API while the main process runs, and their console output can be read. The files of a board's SD card can be listed, read, written, uploaded and deleted through the API, and a card can be turned into a FAT32 image, replaced by an uploaded image, downloaded and extracted again. The default WebSocket redirect of a board is now named `ws`.

