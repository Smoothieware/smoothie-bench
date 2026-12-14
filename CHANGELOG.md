# Changelog

## [Unreleased]

### Added
- Setup wizard: the side nozzle camera now becomes a camera aimed at the tool tip, instead of a drawn-only shape.
- Setup wizard: the spindle-inserted touch probe now becomes a working switch probe (placed as its own head tool).
- Setup wizard: dockable (klicky) and nozzle-contact probes now become working switch probes; the dock motion is not simulated.
- Setup wizard: a capacitive proximity probe now becomes a working probe that senses any material within its standoff.
- Setup wizard: asking for a trimmed head plate now cuts a rectangular plate around its tools, keeping a band along the machine-side edge; other plate shapes still show the full plate.
- A machine's front panel now shows a lit picture of the smoothie-control home screen on its touch screen (dark glass when the machine is off), and the shop no longer mounts its generic operator box over it on machines that have their own panel.


- Bench name plates have a 3D workbench. Double clicking a bench's name plate, from any view where it is visible (the plate hangs lower and larger, and its click no longer moves the camera), lays it on a wooden desk seen in perspective: write the name on the plate by typing, take a 3D marker pen from the mug (ink colour), press a stencil from the loose heap on the plate (lettering face), or pull a blank panel from the overlapping pile (plate material). A look nobody has used yet joins the pile as a saved style, so any other bench can pick it with one click; looks and styles are kept in the browser. Click the dark beyond the desk or press Enter to hang the plate back, Esc to put it back unchanged. The navigation bar lets clicks through between its buttons.
- Panel buttons act on the board (fan, bed and the pause hold/resume) or say they have no function; C closes or reopens the control dock and each machine reopens on its last screen size.
- Control screens run smoothie-control. Clicking the touch screen on a machine's front panel (in the workshop room or on the simulation page) opens the real smoothie-control web app in a dock on the right while the camera keeps the machine centred in the free space. The app connects to the machine's own simulated board through its WebSocket port, picks the interface set from what the machine does (printer, laser, plotter, cnc or universal) and the display from the screen size (5.0 inch, 3.49 inch bar, 2.41 inch), so jogging, homing, jobs and outputs on that screen move the machine. The panel's POWER button switches the machine on or off, Esc closes the dock, and a pop-out link opens the screen in its own tab. The bench serves the staged build under `/control/` (`tools/stage_control.sh` builds it through ni-build; `BENCH_CONTROL_DIR` overrides the folder). Panel screens and buttons are tagged `screen:control:<size>` and `button:<label>` in the machine models.
- A front control panel on all sixteen generic machines (printers, mills, routers, lasers, plotters, pick and place): a black sheet with a labelled POWER button on the left, labelled function buttons (vacuum, coolant, light, bed, air and so on) in the middle and a touch screen on the right. Each machine has the panel in its natural spot and the largest screen that fits, from a 2.41 inch display up to 10.1 inch. Built by `tools/machine_models/panel.py`.
- Thirteen real machines in the shop, each with a detailed working 3D model and a ready Smoothie configuration: Prusa MK4S, Prusa Core One and Ultimaker S5 printers; Glowforge Pro, Epilog Zing 24, Universal VLS6.60 and Trotec Speedy 400 laser cutters; Haas VF-2, Haas Mini Mill and Tormach PCNC 1100 mills; Shapeoko 5 Pro, Onefinity Journeyman and ShopBot PRSalpha 96-48 routers. The vertical mills move the table in X and Y under a head that only moves in Z.

### Changed
- Machine view looks at the machine more from the front (about 26° down instead of 42°), and holding and dragging on it turns the camera around it in 3D. The other machines turn mostly see-through while one is in view (lamps and desk things stay as they are), and the surroundings now blur and darken progressively with their distance from the machine's outline, in every direction, much more strongly than before.
- Workshop machine view: the camera now fills the window with the machine as closely as it can without cutting any of it off, and centres it (it used the catalogue size; it now fits the drawn machine's real box), and the room around the machine is blurred and darkened while you are in the view, so the machine is what you look at. The effect eases in and out and costs nothing outside the machine view.
- The generic router and the 5-axis trunnion mill (and so the hybrid mill with extruder) lose some control-panel button labels so their definitions fit the 170 kB limit for handing a machine to the simulator.
- The sixteen machines that were already supported now carry "Generic" in their names (the ids did not change), to tell them from machines of a real make and model.
- Every shop product (all 780, including distinct Haas, Tormach, Prusa and laser-cutter brand machines) now has its own detailed 3D model instead of one of 12 generic shapes: pendants, keyboards and laptops, end mills and holders, vises and clamps, filament spools, hand tools, measuring tools, machines, lathes, stock material and more. The shop thumbnails are re-rendered from those models with an auto-framing camera.
- Many models move: vise screws drive their jaws, calipers slide, hammers and saws hinge, spools and chucks spin, pendant keys press and selectors click between positions, machine axes slide.

### Fixed
- Clicking the screen of a computer whose display hangs on a swinging arm (the tablet on an arm) goes into the screen instead of swinging the arm around.

- Workshop: clicking the work area of a machine goes into the machine view again, whichever drawn part (gantry, column, table) is under the pointer (only a part named "bed" counted, and the drawn machines name their parts otherwise), and clicking a thing lying on a machine goes in at every zoom level, not only the bench overview.
- Workshop: the three-colour signal tower, the start and stop buttons, the power switch and the emergency stop of every machine were placed from the machine's bounding box and floated in the air. They are now an industrial signal tower and an operator panel (START, STOP, power rocker, mushroom e-stop on a yellow plate) mounted on real geometry found from the model's triangles: the tower on the highest suitable top surface, on the moving bridge of gantry machines so it travels with it, and the panel flush on the front or side of the frame, on a standoff block when the frame is only a thin post. The operator panel is now larger (270 × 115 mm, scaled up to 1.5× on big machines), its START, STOP, rocker and e-stop plate are spaced from their measured widths so nothing overlaps, and a console on a flat table is tilted 45°, and when only the back of a machine has room (the delivered SCARA pick and place) it stands on a short ground pedestal in front of the machine instead of sitting at the back. The SCARA pick-and-place template's tape reels no longer intersect their feeders.
- Listing boards (`GET /boards`) reads a board again once when a file problem hits it while another request writes or moves a board, instead of answering 500.
- `GET /sessions/{id}/state` waits up to 8 s for the first snapshot of a session that is still starting, instead of answering 503, which browsers log as a console error even when the caller retries.
- Several machine models were wrong when looked at from the side: the 5-axis tilting table was not under the tool, beds dropped out of the frame at full Z travel, a loose rod and a tank floated in the air, and an old wireframe enclosure box cut through the mills; all are corrected, and the plotters, diode laser and CoreXY printer frames are now deep enough for their Z travel.
- A saved workshop no longer refuses to open when a machine model became a few millimetres bigger and overhangs its bench: the machine is pulled back onto the bench (or moved to a free place) when the workshop loads.
- Workshop: workbenches are closed cabinets (solid sides, full-width drawer fronts with handles, thin ones high and taller ones low) instead of a top with open sides. Drawers start shut and slide out when clicked, pushed from the toolbar button, or when something is put in them; clicking the open front, pressing its button again or Escape pushes it back. Items can be dragged into and out of an open drawer like on the pegboard, and the camera looks down into the open drawer. Drawers accept things of any height. New workbenches are 30% wider, 20% deeper and have five full-width drawers, and benches stand 50% closer together.

### Changed
- Workshop: workbenches are 50% wider and 50% deeper (2250 x 1050 mm by default) and stand twice as close to each other (62.5 mm gap).

- The item card no longer has a "Put in the trash" button: carry the thing to the bin by hand (or press Delete).
- Workshop: the side card of a machine no longer has Undo, Redo, Stop all machines, remove-print, check-height, measure-stock or measure-temperature buttons; instruments are taken from the rail of the machine view, and Ctrl+X or the e-stop stops machines.
- Workshop: the laptop's desktop is a pixel-art computer ("BenchOS"): hand-drawn pixel icons, a dithered dusk wallpaper of a workbench with a mill and a printer, bevelled windows you drag, resize, maximise and minimise, a start menu, a taskbar with tray and clock, and pixel mouse pointers. Reading text uses Chakra Petch, a squared, smooth and legible face; the pixel font (Pixelify Sans) is kept for title bars, the start button and the laptop's chin. App contents are drawn 12.5% larger, and the laptop fills the view but for a thin margin. The apps and pages opened on it take the same look.
- Workshop: the laptop shop is simpler: no browser bar, banner, help page, wishlist, sort or fit filters, and a product card grid with a studio picture on every product (thumbnails rendered in advance with Blender, see tools/shop_thumbs).

### Added
- Setup wizard: the BLTouch probe can now be placed on a head; the wizard allocates its trigger input and a deploy output pin (the board deploys it from G-code, as SmoothieV2 has no deploy setting).
- Setup wizard: the inductive proximity probe can now be placed on a head and is written into the machine as an inductive probe (conductive stock only) triggering within its nominal standoff.
- Setup wizard: grippers, pick-and-place nozzles and the multi-spindle drill block can now be added to a head as drawn-only tools; the wizard warns that the bench does not simulate picking or releasing.
- Setup wizard: the torque an axis needs for its known moving mass is now compared with the holding torque of the reference NEMA 17, NEMA 23 or NEMA 34 motor (Oriental Motor PKP series); a motor that could not even hold the load raises the warning "motor torque low" on the Travel step.
- Setup wizard: each axis with parts of known weight now has a "moving mass by part" chart (one point per part, labelled in the chart title with the part names and a count of parts whose mass is still unknown).
- Workshop: switching on a laser warns when no key switch is owned (WKS_NO_KEY) and when an enclosure has no lid interlock switch (WKS_NO_INTERLOCK).
- Workshop: a spindle refuses a cutter made for a different collet size (the desktop mill takes ER11) with a sentence naming both sizes.
- Setup wizard: the guide carriage blocks of an axis now count in its "known moving mass" and appear in Show the math. The MGN miniature rail presets carry the HIWIN block weights (MGN7 0.010, MGN9 0.020, MGN12 0.030, MGN15 0.060 kg); the HGR heavy profile rail presets carry the HIWIN HGH15CA to HGH30CA block weights (0.18, 0.30, 0.51, 0.88 kg), so the router's default guides now count in the moving mass. Other guide types still have no sourced mass.
- Tests: `golden62` carries a thing by hand to the bin and checks it ends in the trash.
- Tests: `golden60` uses the hybrid mill with an extruder by pointer only (stock and cutter set on it by hand, power at the rocker).
- Tests: `golden59` uses a SCARA pick and place by pointer only (feeder, board and nozzle set on by hand, power at the rocker, one part placed); the golden helper kit gains `mount_by_pointer` and `rocker_click`.
- Tests: `golden58` uses a pen plotter by pointer only (drag the paper and marker on, switch on at the rocker, draw two lines).
- Tests: `golden57` walks a mill by pointer only (unpack, drag, clamp with the vise handle, tighten with the wrench, zero, cut) and checks for console errors; test hooks `where` and `under` report on-screen positions of parts in development builds.
- Workshop: four desk lamps in the shop (swing-arm, gooseneck, magnifier and counterbalance), as many as you like on any bench. Drag a lamp's arms or head to bend it, hold Shift to tilt the shade toward the pointer. Click a lamp to show glowing handles that turn one joint each: a ring on the desk around the base swings the whole lamp, a ring on each arm joint raises the lower arm or bends the elbow, and a knob on the back of the shade tilts it. Each lamp lights the desk by ray tracing, so things on the bench throw soft shadows; its pose is remembered.
- Shop search: a word typed in the search box now lists whole-word matches first ("lamp" shows the lamps before "clamp" and other names that only contain it).
- A vise refuses stock wider than its jaws, with a sentence saying how wide the stock and the opening are.
- Stock held by clamps or a vise starts loose: the wrench tightens the knob or screw, and a switched-on machine warns (WKS_LOOSE_WORK) while it is loose.
- Crash recovery keeps the previous simulation checkpoint and uses it when the newest one is damaged.

- Workshop: every machine has its own red emergency stop; pressing it (X in the machine view) halts that machine alone.
- Workshop: the laser cutter has a see-through lid you lift and shut. No door interlock is simulated, and the lid says so.
- Workshop: chips fly when the block changes under the tool, running spindles, fans and motors are heard in the room, and the simulator refines the part where you are looking.
- Workshop: the machine view's tools work from the keyboard (U to take one, Enter to use it); tape you have not bought lies there as a ghost.

- The settings file accepts `api.serve_ui`, `api.ui_dir` and `boards.autostart`.
- Switching on the tool-changer mill with no compressor in the workshop warns that its drawbar has no air.

- Machine wizard: a downward camera on the head becomes a camera of the generated machine.
- Machine wizard: tools the bench cannot simulate (torches, dispensers, knives and others) can be put on the head; they are drawn and marked as not simulated.
- Detailed machine models: every built-in machine is built from its real parts (extrusions, rails, screws, belts, motors, spindle or hot end, electronics) and moves like the machine it is, in the simulation view and in the workshop room; the delta printer is a real delta.
- Four new machines in the shop: a bed-slinger filament printer, a 600 x 400 mm CO2 laser, a 300 mm mill with a tool rack and power drawbar, and a gantry pick and place.
- Machine wizard: the Purpose step asks which materials you work and whether the machine is enclosed, and new warnings use the answers (laser without enclosure, diode laser on clear acrylic, metal on the light frame, laser beside a printing head, missing support accessory).
- Machine wizard Travel step: a chart of how fast each ball or lead screw may turn before it whirls, over screw length, and a warning when the axis top speed asks for more.

### Fixed
- A busy simulator that answers a camera view hint late is now a console warning, not an error.
- The workshop's settings and trash panels no longer cover the toolbar button that closes them.
- The shop can be ordered from again.
- The standard workbench is 1800 x 800 mm so the larger machines fit (workshops saved earlier keep their benches).
- The interface served by the development server no longer crashes the first time a page that needs a not yet bundled library is opened.

- A relay load with no usual G-code (dust collector, lights, solid-state relay) got a config the firmware rejected at boot; each now answers its own M42/M43 number.
- Machine wizard: fans and relay loads are now wired to a board output instead of blocking the design; other accessories are drawn and marked as visual only.

### Changed
- Workshop: benches no longer come with a fixed task lamp; the shop's desk lamps replace it. The old "Task lamp" box is no longer sold, and a task lamp already in a saved workshop now shows up as the swing-arm lamp. The soldering gear's "Magnifier lamp" box is gone too (the desk magnifier lamp replaces it, and one already in a saved workshop is drawn as that lamp).
- The mill starter kit now includes the 100 mm vise, because its 100 mm aluminium block does not fit between the jaws of a 75 mm vise.

- Workshop: how a block is held and whether the collet is tight are now done with the tools in the machine view; the "Held by" list and the tighten button are gone from the side card.
- The Simulation page and its links appear only with developer mode on; the application opens on the workshop.
- The server refuses to shift a part farther than the middle-to-edge distance of its machine.

- Workshop: dragging now moves the thing itself, with a light outline of its shape where it will come to rest. It lies on whatever is under it (things stack), slides beside what it cannot rest on, stays on the table, drawer or pegboard it is over, and takes what lies on it along. The outline turns red where it cannot go; Esc or a right click puts it back; a switched-on machine or computer stays put and says why.

- Workshop: a thing's side card opens when you click it a second time (a machine on its frame), use its info button, or walk to it with N and P, no longer on the first click.
- Workshop: the room fills the window; the application bars and the workshop menu appear when the pointer or keyboard goes to the screen edge. The first-steps list is closed until you click the note.
- The browser tab and the top bar show a pixel-art workbench with a vise and a hammer instead of a plain square and a cube.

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
