# Changelog

## [Unreleased]

### Added

- A 2 mm touch probe tip in the tool library, so probing can be tried on the template mills.
- The settings file now accepts the startup keys (listen address and port, data folder, board port base, firmware, renderer); command-line flags override it.
- Workshop: the room is a real room (plank floor, brick wall, window that follows daylight, clock showing the time, shadows) with working things in it: a light switch, a radio that mutes and unmutes, a red stop button, a bin you drop things into, and a pinned to-do note that opens the first-steps list.
- Workshop: the first-steps checklist no longer floats over the room; it is the note pinned on the wall (click it or press T to read it).
- Workshop: rename a thing by writing on a name tag over it (F2, or Rename in its menu).
- Workshop: a cat that hops between its favourite places when clicked, a mug of coffee to sip, and a trophy shelf with one cup per achievement (click it to read them).
- Workshop: a tool rail in the machine view (tape, glue, screwdriver, vise handle, clamps, vacuum switch, magnet, wrench): pick a tool up and use it on the block or the collet; what holds a block is drawn on it. On a running machine the rail also carries the height gauge, and the calipers, IR thermometer (if owned) and a print spatula; using one reads the value out over the room.
- Workshop: a running mill or printer moves its head and gantry in the room, from the positions its simulator reports.
- Workshop: machines and the computer have a power switch on their front; hovering anything says what a click does; things bounce and raise dust when they land; milestones pop up as achievements.
- Workshop: a machine view in the room itself. Click a machine's work area or "Open the machine view"; blanks and workholding lie on a tray in front, are placed and slid by dragging (the simulator gets the same shift and turn), and Esc or Leave goes back. N, P, arrows, brackets and Enter do the same from the keyboard.
- Workshop: parcels are opened on the box in the room (cutter along the tape, screws, straps, cap) instead of in a dialog.
- Workshop: a laptop opens with a click, its screen goes into the computer and the rest of it shuts it.
- Sound effects across the application, all synthesized (no audio files): picking up, putting down (by item and place), drawers, trash, undo, mounting, tightening, switching on and off, the laptop, day and night lights, shop and parcels, pendant and jog, warnings, finished jobs and the bench connection. The Simulation page also plays running machines (motion, spindle, laser, fan, extruder, vacuum) and endstop, probe, tool change and relay events. A speaker button in the header mutes everything; the workshop settings have a volume per group and a "Try every sound" list. Replaces the former eight cues.
- Workshop shop browser: a Help bookmark with a short help page, and a Reload button.
- Workshop: drag a bench's name sideways to move the bench along the row.
- Workshop: a flood coolant tank can be filled from a bottle of coolant concentrate.
- Workshop: a USB stick or SD card copies a program file from your computer to a machine's card.
- Workshop: a laser cutter switched on with no air-assist pump or compressor in the workshop warns (WKS_NO_AIR).
- Workshop: machines carry a small stack light (green when switched on, amber when they have a warning, dark when off).
- Workshop: a room light setting (follow the clock with dusk and dawn, always day, always night), kept per browser.
- Workshop control app: an Edit button on each program on the board's card opens its text in an editor; Save writes it back over the file.
- Workshop: a Calculator app on the computer's desktop (plain arithmetic with brackets, powers, pi, sqrt and degree trigonometry, a short log; nothing is evaluated as a script).
- Simulation view frees tile meshes out of view to stay within the graphics preset's tile budget and rebuilds them when they return; large workpieces load with batched tile reads (up to 64 tiles per request).
- Machine wizard layout step: a request to trim the plate around the tools (the plate drawn stays full until the server can trim), a per-tool placement table and arrow-key nudging of tool footprints (1 mm, 5 mm with Shift).
- Camera image sizes above 4096 pixels per side or 16 777 216 pixels, or below 16, are refused with `400 invalid_query` before rendering.
- Tool changers can be a drawer (one row of slots along Y) or a turret (a compact circle of slots), besides rack, carousel and manual; the slot layout suggestion handles both.
- Homing endstop edges are recorded as probe results (source `endstop`, endstop id, machine-frame tool position, lockstep timing with the held ceiling, lateness and travel budget) and listed in the probe results panel; they get no mark in the 3D view.
- Machine wizard Tools step: an "Items your tools usually need" dialog proposes accessories a chosen tool implies (CO2 laser: air assist, exhaust, power supply, chiller; water-cooled spindle: pump, chiller; vacuum nozzle: pump, valve) with one-click Add; nothing is added silently.
- Workshop: aluminium tube stock (25 x 19 x 100 mm) is sold, drawn hollow and becomes a tube-shaped workpiece on a machine.
- Optimized resolution merges runs of collinear milling segments into one sweep (setting `optimized_coalesce_max_segments`, default 8, 0 turns it off; Full resolution, probing and open precision windows never merge). The removed volume and the workpiece are identical to the per-segment run; per-segment edit reports and warnings are batched per run, said once by the Info warning MILL_REPORTS_BATCHED. The face-and-pocket benchmark mills 33,000 to 40,000 segments/s in Optimized resolution (7,000 in Full). Runs also form in live simulator runs, where segments arrive one per event: a run continues across events inside one journal item and is applied at the end of the item, before any probe contact, checkpoint or end of stream.
- Workshop: switching on a plotter without a pen, a printer without a filament spool, or a mill or router without a cutter shows a warning (WKS_NO_PEN, WKS_NO_FILAMENT, WKS_NO_TOOL).
- Workshop: pick and place machines offer a "Pick here, place 20 mm along X" example in the control app's Files list.

- Machine wizard: heads may carry several tools (a spindle plus up to three extruders, pen, laser or drawn knife, one touch probe), and six more example machines generate: CoreXY with two extruders, hybrid mill and extruder, bed slinger printer, drag knife cutter, Morgan SCARA pen plotter and five-axis trunnion mill. The SCARA arms are not drawn and have no endstops. Two more examples generate with a tool changer: a router with a six-station rack and a column mill with an eight-station carousel, both with the automatic tool-change spindle (a changer accessory, slot rows holding built-in cutters and a tool-changing process). The part-moving delta is not generated: the catalogue has no qualified firmware solution for it.
- Boards list shows each board's simulated time against the limit of the last grant sent to its firmware.
- Workshop: printers offer a "Print a 20 mm line" example in the control app's Files list.
- Workshop: items hung on the pegboard show a hanger (hook, double hook, shelf bracket, tool clip, bin, spool peg, magnetic strip or cable loop), chosen from what is dragged onto the wall.
- Workshop: a Tidy button in the drawers view packs the open drawer's contents row by row (command `arrange_drawer`, refused when they cannot be packed).
- Workshop: the overlay says when a played file has ended on a machine.
- Crash recovery resumes from a state saved every 10 seconds and replays only the journal written after it, instead of replaying the whole session. A damaged, outdated or unrelated state file is ignored and the whole journal is replayed.
- Machine editor: the servo duty/angle table is now addressable like every other definition field.
- Workshop: drag stock, tools and holders straight onto a machine to fit them; the machine is outlined while you hover over it.

- Machine wizard: start a new machine from one of eight example designs (router, PCB mill, C-frame mill, delta printer, delta with spindle, diode laser, CO2 laser, pen plotter).
- Recordings: add named markers while recording, and replay from a marker.
- Simulation page: left, right and bottom panels that can be resized and hidden; the browser remembers the layout.
- The config fix popup has Proposed change, Resulting file and Pins tabs; pins of the proposed lines can be changed before applying.
- The first-run start checklist shows when the board's network answers.
- The overview names the template a machine came from, and importing from `config.ini` lists the values that were defaulted. The firmware log tab shows the last exit, simulation.ini marks sections that would be refused, and long pin lists scroll virtually. The first-run checklist shows when the first firmware message arrives. View tools gained floor grid, travel limit and machine origin overlays. The simulation page's panel column can be resized and keeps its width.
- Workshop: an IR thermometer in the workshop reads the hot end and bed temperatures of a running printer.
- SD card tab: switch a stopped board between a folder and a FAT32 image (convert, attach, download, back to folder), read and edit small text files, refresh, drag and drop, and upload progress.
- Board page: delete a stopped board, optionally with its card files.
- config.ini comparisons can be shown side by side.
- Boards: simulated time, records, listening ports and a link to the simulation; optional host ports when creating; section list and fix buttons in the config.ini tab; known addresses offered for the listening address.
- Compatibility: per-board summary, findings focus the field they are about, restart progress, no restart question for a stopped board, and a warning when the machine and config.ini state different steps per unit. The ports page suggests the addresses the server can listen on.
- Simulation page: board start and stop, pins and outputs, an event list, process health, view presets, follow tool, section cut, point-to-point measuring and camera outlines.
- The SD card tab opens in `gcode/` when the card has that folder; saved cameras show their image address with a copy button.
- Workshop: with the "Numpad macro keys" item, numeric keypad keys 1 to 9 run the control app macros.
- Workshop control app: a "Draw a 20 mm house" example program for pen plotters.
- Workshop shop: product pages show a 3D preview that turns by dragging or with the arrow keys.
- Workshop shop: browser bar with back, forward, home, in-game addresses, bookmarks and a "no internet" page.
- Built-in plotter pens have an ink capacity (synthetic, about 1 km of line): the machine view shows use and the simulator warns when a pen is dry.
- Workshop: a cutter fitted in a mill starts loose; tighten its collet from the machine panel, or get WKS_TOOL_LOOSE when the control app starts the spindle.
- Every milling cutter's wear (material removed) is counted and shown in the machine view, including cutters with no declared lifetime.

- Workshop: a webcam on a stand shows a rendered picture of the nearest running machine.
- Workshop: releasing a glued part uses up release solvent when you own some.
- Workshop: putting things on a machine or taking them off is refused while its spindle is turning.
- Workshop Files app: two more milling examples, a 12 mm pocket and a 3 x 3 drilling grid.
- Workshop shop: two-colour engraving laminate, envelopes and five odd blanks, listed as coming later.
- The guided design generator also writes an FDM head (extruder, hot end heater, thermistor channel, fourth motor, extrusion process) and a servo pen-lift plotter head; each generates a config that checks clean.
- Guided design accessories that only add a shape are drawn on a chosen link (frame, table or head); the wizard has a new Accessories step, per-axis drive, guide, motor and switch pickers in the Travel step, and a separate Wiring step component.
- Recovery reports when the journal is shorter than the last periodic checkpoint recorded.
- The guided design generator writes a Cartesian machine with a diode or other laser head in place of the spindle (laser peripheral, laser process, PWM power pin); the generated config checks clean.
- The simulator writes a periodic checkpoint file `checkpoint-periodic.sbpk` (every 10 s: durable journal length, item count, time) beside the session journal; it is a different file and format from the clean-shutdown marker.
- The wizard review step exports the wiring and parts lists as CSV and can save the new machine as a template; the starting cutter can be chosen.
- The guided wizard has a First workpiece step; its stock is saved with the design and prefills the Stock dialog on the Simulation page.
- In the guided wizard the head tool can now be a spindle, laser, extruder or servo pen lift (it offered spindles only).
- `GET /api/v1/openapi.json` now includes JSON schemas for all contracts and the request, query and response schemas of the typed routes (generated by `tools/openapi_schemas.py`).
- `DeltaCore::forward_firmware`: a single-precision mirror of the firmware's linear delta forward solution, equal to the real firmware code on 1000 test points.
- Workshop: the machine panel marks stock that only rests on a mill or router as loose.
- Workshop: type the exact X, Y and angle of stock on a running machine.
- Workshop: switching on a laser with no goggles in the workshop warns you.
- Workshop: the control app offers an engraving example on lasers and a shallow milling example on mills and routers.
- Workshop: "Save shape (STL)" on a running machine downloads what is left of its workpiece.
- Workshop: if the graphics driver drops the 3D view, a message says so until it comes back.
- Workshop: switching on a pick-and-place with no compressor in the workshop warns about it.
- Workshop: a power strip or main switch can switch off the machines on its bench.
- Workshop: with calipers owned, measure the overall size of the workpiece on a running machine.
- Workshop: the e-stop box halts, and the feed-hold pedal pauses or resumes, the switched-on machines of the nearest bench that has one (a software command, not a safety circuit). Stop buttons retry a board that refuses the connection.
- Workshop control app: two example programs (20 mm square and circle, movement only) can be copied to the board and played.
- Workshop setting "Open parcels as they arrive" skips unboxing.
- Workshop: gluing or taping a part, by hand or automatically as stock lands, uses up an owned tube or roll (invented figures: 20 glue, 50 tape applications).
- Workshop shop: the A3 pen plotter can be ordered.
- Workshop: copy an empty bench or remove one from the bench name control; a bench that holds something is refused with the reason.
- Workshop settings: separate volumes for handling, machines, shop and refusal sounds.
- Workshop: select several items with Shift+click or by dragging a box on a bench top, then move, put away or trash them together.
- Workshop: while dragging, resting at the top or bottom of the view switches between wall, table and drawers, and at the sides moves to the next bench; the wheel zooms a bench view, with a Reset view button.
- Workshop: bench dots, chips for switched-on machines, a parcel notice, Inventory and photo buttons; H hides the controls.
- Workshop: the wheel turns an item while it is dragged (Shift: 1 degree) and G snaps drops to a 50 mm grid; with nothing held the wheel zooms between one bench and the row.
- Workshop: "Whole row" shows every bench side by side (also M with nothing selected); Escape returns to one bench.
- Workshop: each bench has a name plate and a task lamp, and the pencil button beside the bench name renames it.
- Workshop: a wireless pendant has a battery that drains while the pendant is in use, goes dead when empty and can be replaced.
- Workshop: a wired pendant's cable now hangs under gravity as a coiled rope resting on the bench; holding a pendant's Feed or Spindle key keeps stepping.

- The design wizard's Tools step lists every catalogue tool by family, adds any of them (duplicates allowed), shows each tool's catalogue parameters and removes tools with their placement and pin assignments.

- The main process serves the built UI at `/` (files by path, `index.html` for client routes, JSON 404 for `/api`). `--ui-dir PATH` picks the folder; by default `ui/dist` in the working directory or `ui/` next to the executable is used when it holds an `index.html`; `--no-ui` serves the API only.

- Laser material responses carry `char_color_srgb`, the surface colour a fully marked area reaches (optional in saved materials; defaults per material category).
- Workshop pendant: the full LHB04B key set (Reset, Stop, Start/Pause, Feed and Spindle +/-, homes, Safe Z, Probe Z, spindle on/off, Continuous, Step, Fn with ten macros), editable per machine, a display with feed, spindle and mode, merged wheel clicks and a continuous mode.
- Workshop: the control program and the pendant show "Simulation held" with the cause when the bench withholds time from a board.
- `smoothie-bench --save-workpiece-on-exit PATH` writes the workpiece of each session to an `.sbwp` file when the server stops (one workpiece goes to `PATH`; several go to `PATH` with `-<session>-<workpiece>` added before the extension).
- Settings `pace.window_us`, `pace.probe_window_us`, `pace.is_auto_resume`, `pace.lag_engage_us` and `pace.lag_release_us` tune how far the firmware may run ahead of the simulation and when load throttling starts and ends. They are changeable at run time (settings page or `PATCH /api/v1/settings`), reach running simulators at once, and the server refuses combinations that do not fit together.
- Settings `resolution.default_mode`, `resolution.target_pixels_per_cell`, `resolution.memory_budget_mb` and `resolution.probe_pitch_mm` set the resolution defaults of live sessions. They are changeable through `PATCH /api/v1/settings`, reach new simulators at start and running ones at once.
- Setting `workpiece.default_pitch_mm` (0.01 to 1.0 mm, default 0.1) gives the pitch of a workpiece created without one; changeable at run time through `PATCH /api/v1/settings` and the settings page.
- Setting `session.on_board_restart` (`keep_workpiece`, `reset_workpiece`, `ask`) decides what a live session does with the workpiece when a board restarts. With `ask`, the session reports that an answer is needed (interface banner, `is_answer_required` in the session state) and `POST /api/v1/sessions/{id}/keep_workpiece` or `POST /api/v1/sessions/{id}/reset` answers it. The settings page has the choice.
- `GET /api/v1/openapi.json` serves an OpenAPI 3.1 document of every route with its methods and path parameters, read from the router so it cannot drift. Request and response schemas are not included yet.
- Workshop control program: status panel with job progress and alarm text, program drawing before play, outputs offered only when the board configuration declares them, camera beside the controls, clearer connection-failure messages.
- Workshop control program: hold to jog, keyboard jog, single-axis homing, Z lift, card file deletion, console history, quiet mode and status and stop-jog buttons.
- Workshop: item menus and hover controls stay inside the window, and the controls return after use.
- Workshop: long press as right click, bracket keys for benches, an inventory list on I, Page Up and Page Down while moving, and tidying that uses pinned homes.
- Workshop: hover controls and double-click on items, more menu entries, pinned home positions with Put away, high-contrast outlines and an interface size setting.

- Probe results carry the position of the probe's reference point at the switch, and each 3D contact mark draws a line to it.

- Workshop: the server remembers how stock was shifted or turned on a machine table (`nudge_on_table` command) and puts it back there when the machine is switched on again.
- Machine templates have a rendered preview image, drawn at the first request and cached until the template changes (needs the camera renderer).

- Workshop: stock on a running machine can be shifted by 10 mm and turned a quarter; the item menu has "Move with the arrows"; the control program has a speed override, printer temperature fields and editable macros.
- Workshop: cutting a part that nothing holds down raises the `WKS_PART_NOT_HELD` warning (workpiece patch gains `is_held`).
- Workshop keyboard: the Menu key or Shift+F10 opens an item's actions; M moves the selected item with the arrows (Shift for fine steps), Enter keeps, Escape puts it back.
- Workshop: a "Stop all machines" button halts every switched-on machine (a software halt, Ctrl+X); items can be renamed; the machine control program has "Zero X Y here", "Zero Z here" and "Go to X0 Y0".
- The workshop computer has a Camera viewer program showing a live render from a machine's cameras.
- A feeder mounted in a lane of a workshop pick and place machine becomes a feeder of the simulated machine at its next power-on, holding 20 parts.
- "Your designs" in the workshop shop: a machine made in the wizard can be delivered to a bench in a parcel and keeps its definition. `GET /api/v1/machines/{id}/footprint` estimates a machine's outer size.
- The machine view of a workshop machine shows a pendant button when a pendant controls it; the pendant opens beside the live 3D machine.
- Laser materials accept a cut-width factor; the laser head reports the expected cut width in the current stock.

- "Put away" in the workshop moves the loose tools and supplies on a bench to its pegboard or drawers; undo brings them back.
- A pen plotter in the workshop can save what it has drawn as a PNG picture.
- Fitting a different hot-end nozzle or a PLA, PETG or ABS spool to a printer in the workshop now changes the nozzle diameter or filament material in its machine definition.
- The camera image width and height fields state the accepted range, 16 to 4096 pixels.
- A Replay button on a recording opens a replay session on the simulation page.
- Board addresses can be copied (or selected when the browser blocks the clipboard) and opened, with an explanation of how port redirects work.
- A pick-and-place gripper shows its held part and the last release position and rotation.
- `UNSUPPORTED_FEATURE` warning when a machine selects a custom process, which has no model.
- `RETURN_CHANNEL_UNAVAILABLE` also reports an input change that cannot reach a firmware whose channel is closed.
- Tools lost from an open spindle are listed with their drop position in the tool changer's state.
- Pick and place releases are also checked for part rotation against each target (`place_target_yaws_deg`, `place_yaw_tolerance_deg`).
- Cutter wear can be saved to the tool library ("Wear and use" panel) and carries over to later sessions.
- A plotter can have its own sheet (corner, size, paper feed limit), set on the machine builder overview.
- The laser dose map API accepts `region=x0,y0,x1,y1`.
- Pens clipped into a plotter's holder draw in their own colour and line width (all sixteen shop pens).
- A material can carry its own laser response (absorption, marking and removal thresholds, energy per volume), editable in the materials library.
- A laser can be set to let pieces it cuts free fall away ("Pieces cut free" in the machine builder).
- Machine settings for milling: pause on a collision, and a default life for cutters; tool life and wear are editable in the tool library.
- Printing in the workshop: a powered printer has a build plate, and "Remove the print" makes the printed shape a part you can fit to another machine and cut.

### Fixed

- Camera renders: shadow edges are sharp instead of large stair steps (the floor no longer takes up almost all of the shadow resolution).
- The machine wizard's Travel step now offers drive, guide, motor and switch choices on a new design; it showed none before.
- Replaying a session at maximum speed in Full resolution answers status requests between replayed items more often: a simulator turn now ends after 50 ms of work, which removes the HTTP 503 `simulator_stalled` during full-resolution replay at maximum speed.- Probing no longer travels past the touch point when the simulation is allowed to run far ahead: while a probing move is armed, the firmware is granted at most 0.1 s of run time at once.
- Changing the pace settings no longer reports a false "simulator slowed down" warning when the allowed grant window grows.
- Narrow windows (phones): the simulation page keeps its 3D view, with the side panels as drawers, and the first-run steps wrap.
- First run: "Continue" no longer stays disabled after creating the board.
- A restarting simulator now shows its banner and a "Stale" badge on the 3D view; before, neither appeared.
- Delta printers: a level move is no longer split into fragments by step rounding of Z, which deposited several times the filament fed.
- Starting a board no longer fails with "simulator did not complete the handshake" on a loaded computer (it waits up to 20 s).
- The template picker retries a template picture when the renderer is busy (HTTP 429) instead of showing the placeholder for good.
- Raised-stock probing in Optimized resolution is faster: the contact search and the level-0 safety checks replay runs of collinear cuts as one sweep (replay of the face-and-pocket program on raised stock 9.4 s to 0.87 s, same results).

- A compatibility fix that changes the machine (such as removing a laser) can now be undone and saved back.
- A board whose configuration was saved from the web interface before its first start no longer fails to start with "fleet storage preparation failed".
 Workshop: on wide windows the bench overview no longer clips the top of the pegboard.
- The command palette (Ctrl+K) now puts the typing cursor in its search box.
- Workshop: round bar and dowel stock fitted to a machine is now a cylinder in the simulator, not a square block.
- Replaying a job over raised stock with a touch probe fitted is about 8 times faster.
- Workshop shop: item descriptions no longer promise behaviour that is not built (vise screw, hand and power tools, collet sizes, SD stick, spare parts and others); calipers are described as working.
- Workshop: dragging an item with a finger now moves it instead of the browser taking the gesture.
- Workshop control app: a board that does not answer (for example with all 12 client slots taken) is now explained instead of showing "connecting" forever, and commands typed before the connection opens are reported as not sent.
- Generated pen-plotter machines come with a default pen, so they no longer warn about an empty head.
- Workshop: the corner probing routine now reaches the second face instead of probing past the stock.
- Workshop shop: search now finds words with two letters swapped.
- Workshop: the camera re-aims after a bench is added or removed.
- Workshop: dragging a turned item no longer resets its rotation, and its button ring no longer stays behind.
- Probe contact search: a probe ball touching or inside a pocket made of many cuts is answered in about a millisecond instead of seconds.
- Workshop: the control program no longer follows status and stop characters with an empty line, which could keep a held jog from stopping; two quick turns of an item no longer cancel each other.

- A restarted firmware now gets a new record channel. Input changes still queued for the stopped process no longer reach its replacement or get recorded under the previous run.

- Workshop: the power button ignores a second click while a machine is switching; switching on waits for a simulator that is still replaying its journal before restoring parts.
- A filament spool in the workshop keeps what is left on it: switching the printer off or taking the spool off no longer turns it back into a full spool.
- Saving or measuring a large part on a busy computer no longer fails after a few seconds with "the simulator did not answer".
- The five-axis mills and the hybrid machine no longer warn about steps per unit that differ only by the firmware's four-decimal rounding.
- A parcel that arrives on a pallet on the floor can now be opened: the bar above the workshop shows "Open parcels" while any parcel is sealed.
- A block machined on a second mill and brought back to a mill that was interrupted by a server restart keeps the newer shape instead of that mill's recovered copy.
- A pendant or computer opened right after being linked to another machine no longer controls the previously linked one.
- The shop no longer says calipers, gauges, probing aids, raise blocks, laser modules and beds, cutting mats or nozzles are simulated; circuit boards are machined as a new FR4 material instead of silently as aluminium.
- The tool changer's state showed no loaded tool after simulated time advanced.
- The volume shown for a part restored from a saved shape is measured again at full resolution (it stayed at the coarse figure from loading).
- A stock taken out of a switched-off machine can no longer reappear from the simulator's recovery journal, and a milling job interrupted by a server restart keeps what it had cut.
- Each computer in the workshop drives the machine it is linked to (the control app always followed the first computer).
- A pick-and-place machine accepts its vacuum nozzles (they were refused as printer nozzles) and bare circuit boards.
- Shop texts for pick-and-place nozzles, reels and feeders no longer claim the simulator uses them.
- A laser cut now removes material at the default optimized resolution: the stock is kept fine under the firing beam.
- The honeycomb and slat laser beds can be unpacked onto a bench or the floor (their parcel could not be opened).
- A probe touching the part in the same motion event as a cut now sees the part from before that cut.
- Large workshop stock no longer goes back under a low resting tool; it stands beside it and says part of it is out of reach.
- A simulator reset or definition reload keeps the cutter you fitted instead of bringing back the machine's default one.
- Most cutters sold in the workshop shop (other flat, ball, V, drill and face cutters) now actually cut; those without a simulator model are labelled visual only.
- With several machines, an unpinned computer or pendant controls the nearest one that is switched on instead of a nearer one that is off.
- Removing a loose piece from a large part no longer reports a simulator stall after 3 seconds while the removal succeeds.
- Workshop stock no longer appears around the resting tool, which made homing cut into it; it is set beside the tool instead.

- Benches can be moved left and right in the row.
- "Check tool height" on a running machine reads the gap between the tool tip and the stock or bed: paper-method wording, and for a laser the distance to its focus height.
- Stock fitted to a running machine is now centred on the table within the tool's reach (it used to sit in a corner the mill could barely touch).
- A part keeps its cut shape when it is taken off a machine or the machine is switched off, and gets it back when fitted again.
- After a server restart, machines show as switched off, matching their stopped boards (they used to stay shown as on).
- The shop basket has a destination bench and shows each machine's footprint and whether it needs its own table.
- Screwed holding works with a spoilboard on the work area, vacuum holding with a spoilboard and a vacuum pump; the old refusal wrongly said the shop sold neither.
- Pressing Enter on a focused button in the workshop now presses it; the room shortcuts used to swallow it.
- The drawer view pulls out one drawer at a time (with Drawer buttons), so the contents of lower drawers are no longer hidden behind the trays above.
- A switched-off machine no longer shows "Processes need attention"; only restarting, crashed or failed processes do.
- Parcels go to the floor when the bench is full, floor parcels open onto a workbench, and "Open all parcels" keeps the refusal message on screen.
- The missing favicon no longer logs 404 errors in the browser console.

