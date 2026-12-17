# Changelog

## [Unreleased]

### Added
- Fast board emulation. Settings → Board emulation switches every board between Exact (the real SmoothieV2 firmware, as before) and Fast (`smoothie-bench-fastboard`, a Rust re-implementation that parses and plans the G-code itself, answers on the same HTTP and WebSocket ports with the firmware's texts and sends whole moves instead of single steps). Switching restarts the running boards without restarting smoothie-bench; `boards.emulation` in the settings API and `SMOOTHIE_BENCH__BOARDS__EMULATION` set it too, and board status reports each board's mode. Commands the fast board does not emulate report `fastboard.unsupported_command`. [Fast board emulation](documentation/fast-mode.md)
- Recordings carry the fast board's Move records; `smoothie-bench-cli replay` and `record-log` count and print them.
- An idle fast board no longer exchanges about 25,000 time grants per second with its simulator: after catching up with its grant it waits up to 10 ms for the grant to grow, except during homing and probing (about 170 packets per second now).
- The golden scenario runner gives each scenario its own settings folder, so a scenario that changes a setting never writes the user's settings file; golden scenario 114 switches a running board from Exact to Fast and back from the Settings page.
- Parcels look and open like real ones. Cartons are textured corrugated board with a shipping label, packing-list pouch, handling marks, stickers, marker scribbles, stains, scuffs, crushed corners and odd bits of extra tape, different for every parcel. A 3D snap-off utility knife follows the pointer: slit the tape along the seam from either end, then lift the top: all four flaps swing open together (long ones first) and you look at the packing inside. Machines arrive in a heavy carton with two plastic straps to cut first; sheet stock in a screwed plywood crate (back out every screw with a 3D screwdriver, then lift the lid); pallets lose their straps and their carton is lifted off; padded mailers open by pulling the red tear strip; tubes by pulling off an end cap (grip it, or the tube just next to it, and draw it out). Once the top is open there is about a second to look inside before the contents come out. Enter and the skip-unboxing setting still open at once.
- Machine View has white and dark studio backgrounds, sound and settings shortcuts, and a compact touchscreen linked to the machine. Scroll over the marked pendant wheel to jog. Fresh cuts in wood show lighter fibres.
- On machines with built-in screens, the override controls sit on a bracket beside the buttons. The glue footprint stays under the mounted stock.
- Sound volumes have their own sliders for motors, spindles and other tools, fans, and frame knocks, plus one for everything. They are in the workshop's Settings panel and on the Settings page, go up to 200 %, and play a sample when released. A volume saved earlier for running machines carries over.
- The workshop laptop remembers its windows, their places and their order, for each laptop separately.
- Program drafts survive a browser reload and work while the board is off. Edits from two tabs are kept as two drafts.
- Drag a G-code file from your desktop onto the laptop screen, or open one by keyboard. It becomes a local draft and runs only after Save and Play.
- Machine monitor on the laptop: the state, job and data age of every machine in the workshop, from data the page already has.
- Machine control lists recent programs and machines, and says which part of the connection is broken and when it tries again.
- `DELETE /boards/{id}/sd/files/{path}` accepts `If-Match`, as `PUT` does, and answers `stale_file` when the file changed.
- Machine operation (improve-4, in progress): every machine now has one shared reading of its state, fresh or stale, from the simulator snapshot and the firmware status. Signal tower lamps follow it (steady, pulsing for caution, reduced-motion safe). A rotating spindle shows its actual speed and keeps turning while it coasts down. Every operator panel has a feed-override dial: drag up or down (Shift for fine steps) to send one `M220 S<percent>`; the dial shows the board's confirmed value until the board reports the new one, says so after 2 seconds if it does not, and the emergency stop cancels an edit first. Hovering a part of a machine will show commanded and actual values in a later change.
- New orders bring the sealed parcel into view. Drag a machine or its table to orbit in the workshop. Select an empty machine table by its top or frame to delete it.
- Move and rotate a group on one bench, then undo or redo the group in one step. Hover over the history arrows to see the next action.
- Workshop placement outlines show alignment and blocked drops. A stale undo leaves another player's move intact.
- Workshop objects turn around the grip on the bench. Shift slows movement and Alt bypasses optional alignment. Drawer fit accounts for rotation.
- In the workshop, switch machines with Page Up and Page Down, return to a saved viewing angle, focus a component, and follow the live tool with F. Home restores the front view.
- Workshop developer counters now report draw calls and triangles per frame next to drawn and skipped frames.
- A chosen machine in the workshop gets a turn gizmo on the bench round it: drag the ring or its white handle to turn the machine (5 degree steps, Shift for 45, with a live angle readout and wedge), or an amber arrow to pick it up and move it. Escape puts it back.

### Changed
- The workshop opens and reacts faster. Measured back to back on a busy computer, machines appear after a median 4.2 s instead of 7.1 s, and main-thread stalls during loading fall from 4.7 to 11.4 s to 1.7 to 2.6 s. Going from another page to the workshop takes about 1.3 s instead of about 4 s, because the workshop code now loads in idle time on other pages. Machine definitions load in parallel and are kept in the browser, so on later visits machines no longer wait for the server's answer. Repeated shop items reuse one built model. Desk-lamp lighting is traced coarsely first and refined in idle time. Shaders compile in parallel. Shadows are redrawn only when something changes. Repeated small parts such as keys and scale marks are drawn together, which brings a frame down to 540 draw calls instead of about 1190. The picture's resolution drops briefly while the view moves if frames are slow. An idle workshop draws about 4 frames a second instead of every frame.
- Moving axes sound like steppers on Trinamic drivers. Each motor has its own voice, pitched by its step rate, with tones modelled on recordings. It winds up and down with the move, and a short pendant step is a brief tick.
- Saving, replacing and deleting a card program apply only to the version you opened. A file changed elsewhere is kept, and so is your draft.
- The control console returns to your unfinished line after browsing the history, keeps a line it could not send, and holds still while you read earlier output.
- Frame sparks follow the struck carriage face. Machine size and equipment shape the knock, with pulse-driven chatter on stalled steppers and a short ring on servo trips.
- Workshop keyboard help: the help card rows for plain keys are generated from the same table that decides what each key does, so a key and its help text cannot disagree.
- Lathe tools now show distinct left, right and neutral insert seats, open mounting bores, a triangular threading insert and separate parting and grooving blades. The tool post wedge, stop screw, spring guide, twin rollers and hinged chip shield move in the workshop.
- Revised the 13 named machine models and rendered shop images with the tools over their work surfaces. Mill and router drive cabinets hang beside their machines on the workshop wall and no longer shift the machine centre. Corrected inherited printer and laser travel limits and aligned the ShopBot cutter with the moving gantry.
- The shop shows open drawer trays, supported filament rollers, separate dryer and dry-box interiors, marked laser modules and folding profile gauges. The two bare circuit boards now have different footprints.
- Plotter pens use the catalogue ink colours, individual nib shapes and printed fineliner sizes. Push buttons retract the nib. Pen cases open and individual pens lift out.
- Fluids and adhesives have labelled containers, moving caps and plungers. Paint tins have folding handles, and tape rolls have hollow cores and attached tails.
- Engraving tips match the simulator angles and flats. Taps and thread mills have different tooth profiles. Split collets have open bores, labelled seats and threaded holders.
- Bench clamps use separate cam, toggle, strap and side mechanisms. The clamping kit shows the studs, nuts and blocks together.
- Gloves and hearing protection have separate models. Lead and ball screws now drive travelling nuts instead of showing the fastener assortment.
- Component reels carry package labels and have open hubs. The tape feeder wheel advances a strip by one pocket, and its cover lifts for access.
- Pliers close both jaws from either grip. Seven variants have individual jaw profiles, handles and catalogue dimensions.
- Printer nozzles have size markings and matching openings. Drag knives show their individual angles, and the creasing wheel turns in its fork.
- Workshop metal tools reflect the room lighting. Hover over moving parts to see the action. Shift-click reverses wheels and selectors.
- The shop shows labelled input devices, open-hub filament reels, ground cutter profiles and graduated calipers. The caliper display follows the jaw opening. Machine exports now use the room’s link tree and leave wall-mounted equipment out of the picture.
- Workshop keys and pointer now have one owner at a time: Escape takes exactly one step (gesture, keyboard move, topmost surface, pendant or dock, held tool, laptop or machine view, group, selection, level), key repeat cannot double a step, a release outside the canvas, a lost mouse button, a blur or a hidden tab cancels a drag instead of leaving it stuck, and closing a menu or panel puts focus back where it came from.
- Machine snapshot reads are paced by one scheduler: at most four in flight, the focused machine first, then a rotating turn; slow or failing machines back off (0.5, 1, 2, 5 s) and a stale reply from a replaced board is ignored.
- The name tag and buttons over a chosen machine now sit above the machine's whole outline (or under it when there is no room above), never over it.

### Fixed
- Moving stock off the mill releases its old bed preview immediately. Workshop notices appear below the touchscreen so the buttons stay in place.
- The touch screen covers the printer demo while the mill interface loads. Long card directories scroll inside the file list.
- Stock labels and hold-downs follow the simulated workpiece when the table moves.
- New milling cards for machines with Smoothie Control screens use the firmware mode that supports listing files and homing from the panel. Existing cards keep their settings.
- Machine View follows moving tables when placing stock. Mill and router trays also offer loose simulated cutters that match the machine's collet requirements.
- The laptop says on its own screen why it refused a dropped file, and the program editor warns when a byte order mark would make the board skip the first command.
- A program dropped on the laptop a second time is marked as already being on the card, also when the card could not be reached when the control window opened.
- A simulated board no longer freezes during homing. A timer tick could interrupt the firmware while it held an internal lock, leaving the board unable to answer or move until it was restarted.
- A held jog button on the laptop runs until it is let go. It used to stop by itself as soon as the machine reported that it was moving.
- A console line typed but not sent stays in the field when the board restarts, and Enter says why nothing was sent.
- Screen readers hear workshop notices in their own words instead of a generic failure message.
- Live position, tool and switch readings no longer freeze on machines that have a pen lift, fan, gripper or any other peripheral besides a spindle.
- A drag cancels if another player moves the support under the preview. Fine movement also applies on the pegboard.
- Boards page: a start, stop or restart request that fails mid-call no longer leaves that board's buttons busy for ever.
- A simulated board no longer waits forever for more simulated time when the playback clock allows only a few microseconds more than it was granted (homing could stall part-way).
- Workshop: switching a machine on or off twice in quick succession no longer lets the slower board reply of the first switch act after the second.
- Workshop: undo and redo wait for the commands already being applied instead of overlapping them.
- Workshop: an unfinished name typed in the rename field is no longer wiped when the page redraws (for example after the 3D view is interrupted).
- Workshop stock stays put when selected. Screw-driven tools now stop at their travel limits, and self-centring vises close with two opposing jaws.
- An idle emulated board no longer burns a CPU core: the firmware's FreeRTOS idle task used to spin (idle hook off in the host build); it now sleeps 0.5 ms per pass. Idle mill firmware CPU: 0.58-0.97 -> 0.066 CPU-seconds per simulated second (`tools/bench_latency.py --probe-firmware` prints CPU per thread). The pinned firmware (`firmware.lock`, `out/firmware`) was rebuilt through ni-build; the host build only, the ARM firmware is unchanged.
- Panel screen pictures: of 318 capture ticks in one benchmark run, 189 (59%) were skipped because the page had not changed; the 129 taken cost about 11 ms each (80 KB), 1.4 s in total over the run (`tests/golden/golden85.py` prints these counters).
- The hidden panel page of a machine's 3D screen now keeps its own browser database, so the real control screen no longer shows "The previous page session may have ended with a command in flight".
- Much more responsive machine and panel: a powered machine with a fan or live screen no longer redraws the 3D workshop at full rate (a lone spinning fan is drawn 20 times a second, a new screen picture once), taking the page's main thread from 97% busy to 35% in the browser benchmark (`tests/golden/golden85.py`) and the 95th-percentile frame gap from 33-50 ms to 16.8 ms.
- The firmware and simulator no longer ping-pong tiny time grants while a board idles: grants are stepped by at least 10 ms (overrides and step targets stay exact). Idle mill: 738 -> 1 grants, 740 -> 22 batches and 879 -> 92 events per simulated second, simulator CPU -80%, and a 5 mm jog returns 25% sooner (`tools/bench_latency.py`).
- The live panel screen is captured only when its page changed (at most twice a second, style rules read once), instead of every 600 ms with per-element style copying.
- A smoothie-control page embedded by the bench now waits up to three minutes for a slow board (it gave up after 15 seconds, so a starved board never became usable); only the machine in view keeps a live panel screen runner.
- A computer or pendant that is not pinned to a machine now controls the nearest machine along the bench row, whether or not it is switched on; before, it jumped to a farther machine that happened to be powered.
- Shop machines no longer show the wrong design: thumbnails of every machine are rendered from the machine's own template model, and in the workshop a machine shows only a faint size box until its real model has loaded, instead of a stylised stand-in that was replaced a moment later.

### Added

- Every emulated board now has a read-only `/demo` volume next to `/sd`: ready-made G-code at `/demo/gcode/<tool-diameter 1, 3, 5 or 10>/<center or corner>/<operation>/<stock>.nc` for 15 operations (contour, surface, holes, waves, complex, pocket, spiral, hatch and more) and every size and material the shop sells. Files are generated on first use and cached; see `documentation/demo-gcode.md`.
- In machine view the camera now turns around the end of the tool (the middle of the tool tips when there are several) instead of the middle of the machine.
- The shop marks each machine with an icon and label: "Desk machine" (sits on a bench) or "Standalone machine" (own table), on cards and product pages.
- Live panel screen: the touch screen on a powered machine's 3D panel now shows the running smoothie-control interface for that machine's board, refreshed about twice a second from a hidden page (at most four machines at once); before the board runs it shows a static picture. smoothie-control gained a `snapshot=1` embed mode that posts bitmaps of itself to the workshop.
- Machine travel stops with sparks, a motor buzz and a shake on impact. Steppers lose position. Servo drives raise a fault input on the simulated Smoothieboard.
- The turn buttons on a machine (and any loose item) now turn 5 degrees per click, Shift+click turns an eighth of a turn (45 degrees), and a new compass button turns it back to face the front.
- Pick up the height gauge to see the sampling map and active probe windows on the workpiece.
- On live stock, click two points with the calipers to see an approximate span and its axis components. New simulated probe contacts leave short-lived marks.
- Copy the board’s own connection addresses from Machine control. The program drawing shows travel distances, centre-offset arcs in all three planes and a shortcut to the first skipped line.
- In a machine close-up, pick up its linked pendant from the tray, watch stock change through the simulator’s adaptive tile feed and point to a cut to read the local coordinates, sample pitch and probe coverage.
- Download unsaved programs from the laptop after a machine powers off or its board disconnects.
- On the laptop, choose a machine, tile two windows, create a program, keep drafts per board while the page stays open, download or save a copy, and inspect moves from above, in front or from the side. Click a segment to find its source line.
- Drag the control screen bezel to resize it. The browser remembers the width per machine and the open workshop screen.
- On mills and routers the control box and the spindle drive now hang on a backer board on the wall behind the machine, beside it at eye level, with a conduit between them, instead of standing on the floor (Tormach PCNC 1100, Shapeoko 5 Pro, ShopBot PRSalpha, Onefinity Journeyman and the generic mills, routers and trunnion mill).
- Hovering a machine in the workshop outlines where a click goes: a dashed green rounded outline with a "Use machine" label around the work area and the tool (spindle, extruder, head), which step up to the machine, and a dashed amber one with a "Select machine" label around the frame, axes and control panel, which only select it. A click follows the same split. The zone under the pointer is tinted. The zones are sampled with the same rules a click uses, so they match what a click does; the floating name tag no longer takes clicks.
- Setup wizard: the side nozzle camera now becomes a camera aimed at the tool tip, instead of a drawn-only shape.
- Setup wizard: the spindle-inserted touch probe now becomes a working switch probe (placed as its own head tool).
- Setup wizard: dockable (klicky) and nozzle-contact probes now become working switch probes; the dock motion is not simulated.
- Setup wizard: a capacitive proximity probe now becomes a working probe that senses any material within its standoff.
- Setup wizard: asking for a trimmed head plate now cuts a rectangular plate around its tools, keeping a band along the machine-side edge; other plate shapes still show the full plate.
- A machine's front panel now shows a lit picture of the smoothie-control home screen on its touch screen (dark glass when the machine is off), and the shop no longer mounts its generic operator box over it on machines that have their own panel.


- Bench name plates are shop items (`name_plate`, Furniture, Signs). Every new workbench comes with one free, hung at the top middle of its pegboard (workshops saved before this get one per bench, once, named after the bench). A plate moves, goes to the trash and comes back like any wall item, can be bought in the shop (it arrives in a parcel and hangs on the first free pegboard place), and leaves with its bench when the bench is removed. Its text is the item's name and its look is stored on the item, so it is saved with the workshop (new command `set_plate_look`). Double clicking a plate in any room view opens a 3D workbench: a wooden desk seen in perspective where you type the name, take a 3D marker pen from the mug, press a stencil from the loose heap, or pull a blank panel from the overlapping pile; a look nobody has used yet joins the pile as a saved style (kept in the browser) so any other plate can take it with one click. Click the dark beyond the desk or press Enter to hang the plate back, Esc puts it back unchanged. The navigation bar lets clicks through between its buttons.
- Panel buttons act on the board (fan, bed and the pause hold/resume) or say they have no function; C closes or reopens the control dock and each machine reopens on its last screen size.
- Control screens run smoothie-control. Clicking the touch screen on a machine's front panel (in the workshop room or on the simulation page) opens the real smoothie-control web app in a dock on the right while the camera keeps the machine centred in the free space. The app connects to the machine's own simulated board through its WebSocket port, picks the interface set from what the machine does (printer, laser, plotter, cnc or universal) and the display from the screen size (5.0 inch, 3.49 inch bar, 2.41 inch), so jogging, homing, jobs and outputs on that screen move the machine. The panel's POWER button switches the machine on or off, Esc closes the dock, and a pop-out link opens the screen in its own tab. The bench serves the staged build under `/control/` (`tools/stage_control.sh` builds it through ni-build; `BENCH_CONTROL_DIR` overrides the folder). Panel screens and buttons are tagged `screen:control:<size>` and `button:<label>` in the machine models.
- A front control panel on all sixteen generic machines (printers, mills, routers, lasers, plotters, pick and place): a black sheet with a labelled POWER button on the left, labelled function buttons (vacuum, coolant, light, bed, air and so on) in the middle and a touch screen on the right. Each machine has the panel in its natural spot and the largest screen that fits, from a 2.41 inch display up to 10.1 inch. Built by `tools/machine_models/panel.py`.
- Thirteen real machines in the shop, each with a detailed working 3D model and a ready Smoothie configuration: Prusa MK4S, Prusa Core One and Ultimaker S5 printers; Glowforge Pro, Epilog Zing 24, Universal VLS6.60 Trotec Speedy 400 and Signstech 1060 (the class of laser the Robotseed RS-1060L is based on) laser cutters; Haas VF-2, Haas Mini Mill and Tormach PCNC 1100 mills; Shapeoko 5 Pro, Onefinity Journeyman and ShopBot PRSalpha 96-48 routers. The vertical mills move the table in X and Y under a head that only moves in Z.
- Shop pictures of the thirteen named machines are now studio renders of their detailed models (`tools/shop_thumbs/render_template.py`), not stand-in shapes.

### Changed
- A machine's power rocker is now dark when the machine is off and glows green when it is on, with a green power light above it that lights only while the machine is on.
- Laptops and tablets no longer have a power switch or an on/off state in the room: they are always on and can only be open or shut.
- Performance pass over the server, simulator, workpiece engine, wire decoder and web interface: 70 small CPU and memory improvements (fewer allocations and copies in per-record, per-sample and per-ray paths, cheaper declaration lookups, a decode thread that no longer spins) and a few bug fixes. No behaviour change intended.
- Zoom toward the pointer, pan with the middle button, and double click the machine body to restore the front view. Hold Shift to position stock more finely. The room shares board lookups across devices and uses lower-detail surface exports in overview.
- Each workshop machine updates independently. The laptop, pendant and dock share its readings. Motor sound follows changes in axis position.
- Simulation hold notices explain the cause and suggest what to do. The control dock tracks the selected machine, simulator session and board connection together.
- Machine view looks at the machine more from the front (about 26° down instead of 42°), and holding and dragging on it turns the camera around it in 3D. The other machines turn mostly see-through while one is in view (lamps and desk things stay as they are), and the surroundings now blur and darken progressively with their distance from the machine's outline, in every direction, much more strongly than before.
- Workshop machine view: the camera now fills the window with the machine as closely as it can without cutting any of it off, and centres it (it used the catalogue size; it now fits the drawn machine's real box), and the room around the machine is blurred and darkened while you are in the view, so the machine is what you look at. The effect eases in and clears when leaving the machine view.
- The generic router and the 5-axis trunnion mill (and so the hybrid mill with extruder) lose some control-panel button labels so their definitions fit the 170 kB limit for handing a machine to the simulator.
- The sixteen machines that were already supported now carry "Generic" in their names (the ids did not change), to tell them from machines of a real make and model.
- Every shop product (all 780, including distinct Haas, Tormach, Prusa and laser-cutter brand machines) now has its own detailed 3D model instead of one of 12 generic shapes: pendants, keyboards and laptops, end mills and holders, vises and clamps, filament spools, hand tools, measuring tools, machines, lathes, stock material and more. The shop thumbnails are re-rendered from those models with an auto-framing camera.
- Many models move: vise screws drive their jaws, calipers slide, hammers and saws hinge, spools and chucks spin, pendant keys press and selectors click between positions, machine axes slide.

### Fixed
- Machine visits start centred on the machine’s front, even after a previous pan or a tray move. Home restores the front view. The camera follows dock resizing and arcs back from rear views.
- Temporary machine transparency and blur are confined to close-up drawing. Background machines no longer catch clicks or interfere with tray drops. The tray and tool rail follow the machine’s rotation.
- Play checks for changes to a listed or previewed card file and cancels if the controller closes or disconnects during the check.
- Replays no longer send panel presses to the workshop. The simulation page matches the live board as well as the machine definition.
- Fixed duplicate workpiece offsets, hidden blanks intercepting clicks, faded machine materials persisting after close-up, and front-panel presses lost to camera orbit.
- Cancel delayed jogs when the handwheel or link changes. Prevent late connection callbacks, card reads and simulator responses from changing another device. Check for external file changes and refuse lossy text edits. Separate closing a laptop lid from stepping back from its screen.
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


More unreleased entries in [1](CHANGELOG.1.md), [2](CHANGELOG.2.md), [3](CHANGELOG.3.md).
