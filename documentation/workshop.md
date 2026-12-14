# Virtual workshop

`/workshop` is a 3D room with a row of benches. Everything you do is a command the server checks (`POST /api/v1/workshops/{id}/commands`), so a refusal always comes back as a sentence and a stable `workshop.*` code (HTTP 409).

## What works

- Move items by dragging: the thing itself follows the pointer and a light outline shows where it will come to rest. It lies on whatever is under it (a block on a closed laptop, boards on a pile), slides beside things that cannot carry it (machines, pointed or much smaller things), and what lies on it travels with it and falls when its support leaves. A red outline means it cannot go there and a release puts it back with the reason; Esc or a right click puts it back too. Switch a machine or computer off before moving it. Pointing at an item shows its name and small controls (move, turn left or right, info, more); double-click goes to it. Right-click opens a menu (open, move, turn, info, rename, order another, put away, pin this as its home, trash). Put away returns a thing to its pinned home when that is free, otherwise to free wall or drawer space. The trash keeps items until you restore them.
- A machine standing on its own table has an editable table (automatic height, or a typed height 300 to 1200 mm and profile 20 to 100 mm).
- Taking a part off a running machine, or switching the machine off, saves its shape; fitting it to a running machine again restores it. If saving fails, the part stays where it is. A shape is not saved when the server or the board dies first.
- Stock put on a running machine goes on the table under where the tool stood at power-on, or just beside it when the tool rests lower than the stock is tall, so homing does not start inside the material. "Check tool height" reads the gap to it from the simulator's model; there are no bed levelling knobs.
- After a server restart every machine shows as switched off.
- In the room, clicking the frame of a thing selects it; clicking the part you work with goes into it. A click opens a shut laptop; then the screen takes you to the computer and the rest of the laptop shuts it.
- Click a machine's work area (or "Open the machine view" in its panel) to look closely at it in the same room. Esc or Leave goes back. Drag blanks and workholding from the front tray to the bed, slide them where you want, drag them back to take them off. Keys: N and P pick a thing, arrows move it by 10 mm (Shift 1 mm), [ and ] turn it, Enter puts it on or takes it off. Ctrl+X halts every machine. The machine drawn there is the same detailed model as in the Simulation tab and moves with it.
- Order from the laptop's shop, open the parcel on the box itself (slide the cutter along the tape, click the screws or straps; Enter opens it at once), switch the machine on (a board starts).
- The cutting tool fitted to a running mill is the one the simulator cuts with. Taking it off empties the spindle, and a running spindle refuses the change. Flat, ball, bull-nose, V, drill and face cutters are modelled from synthetic typical dimensions (special flute geometries cut as their plain shape). Cutters sold as visual only (tapered ball, taps, reamers, profile bits, knives, abrasives) leave the spindle empty and say so. A mill powered on with no cutter fitted has an empty spindle.
- The Simulation page of a machine that a pendant controls has a "Pendant" button; the pendant opens beside the 3D machine, which stays usable.
- "Your designs" in the shop lists machines made in the wizard that are not in the workshop yet; "Have it delivered" sends one in a parcel. In the room it takes a desktop (up to 550 x 550 x 700 mm) or standalone (up to 2000 x 1500 mm) size class, from an estimate of its axis travel plus 150 mm of frame.
- "Put away" hangs or files the loose things on the bench in view; what finds no free place stays, and Undo brings everything back.
- Fit stock, a vise or clamps, a tool, or a filament spool to a machine from the item panel (Put on a machine). Rules: one workpiece per work area, one tool per spindle, one spool per holder, a spool's diameter must match the printer. Holds: resting, glued and taped always; vised and clamped need the holder on the table; magnetic needs steel or iron; screwed, vacuum and chucked are refused for now.
- The control app's touch-off routine zeroes on the simulated stock. The desktop mill probes with a 1 mm radius ball, so enter 1 as the offset. The corner routine starts below the top, outside the corner and less than 10 mm from both faces.
- The control app can copy example programs to the board: a square and a circle that only move, a low-power engraving square on lasers, and a 0.5 mm deep milled square on mills and routers. Read the first line of each for where to start the head.
- "Save shape (STL)" in a running machine's panel downloads its workpiece as a mesh, at 4 times the simulation's cell size to keep the file manageable. The Simulation page exports full detail.
- A pick-and-place switched on without a compressor in the workshop shows a warning. Owning one is enough; hoses are not modelled.
- Selecting a power strip or main switch offers "Switch the strip off", which switches off the running machines of the nearest bench. Wiring each machine to a particular strip is not modelled.
- With calipers in the workshop, a running machine's panel can measure the overall size of its workpiece.
- On a running machine, stock can be shifted and turned with buttons and keys, or by typing X, Y and angle offsets from where the machine put it. Stock that only rests on a mill or router is marked loose.
- On a powered machine, fitted stock becomes a simulator workpiece (box of the catalogue size, its material when the simulator knows it, else aluminium 6061 with a note).

- Pick and place feeders: a feeder mounted in a lane is added to the machine's definition when the machine is switched on, as a feeder holding 20 parts at a fixed pick point for that lane (synthetic values). Taking it off removes it at the next power-on. Reels are not modelled.
- Pens clip into a plotter's holder, nozzles into a printer's hot end, feeders into lanes 0 to 7 of a pick and place machine; a cutting tool is refused on machines without a spindle. Switching on a laser with no fume extractor owned shows `WKS_NO_EXTRACTION`, and with no laser goggles it says to wear some.
- Every shop machine unboxes into a machine definition and a board from its template. Outside control software connects to that board's WebSocket port and uses `/command` like on a real Smoothieboard.

- Parcels go to the floor when the benches are full; the basket can deliver to a chosen bench.
- A workbench is a closed cabinet: solid sides and full-width drawers across the whole front, thin ones high up and taller ones near the bottom. A drawer takes things of any height. Every drawer starts shut. Click a shut drawer front to slide it out (the view looks down into it), click the front of the open drawer, press its Drawer button again, or press Escape at the drawer level to push it back in; a thing you put away or move into a drawer pulls it out. One drawer per bench is out at a time, and what lies in a shut drawer is hidden until it opens. Drag things from the bench top into an open drawer and out again, as on the pegboard. Machine tables keep their open legs. Benches can be moved left and right.
- Work can be held by glue, tape, clamps, a vise, a magnet (steel or iron), a spoilboard (screwed), or vacuum pods with a pump.

- A powered printer gets an empty build plate the size of its travel, and the plate is saved across power cycles. "Remove the print" turns what was printed into a part item on the bench, with its measured size, which fits other machines (for example a mill) with its real shape. If its shape cannot be saved, the print stays on the plate.
- The pendant has the keys of the XHC LHB04B-4: Reset (unlock after an alarm), Stop, Start/Pause, Feed+/- and Spindle+/- (steps of 10 percent, 10 to 1000), M-Home, Safe Z (a 20 mm lift), W-Home, S-ON/OFF, Probe-Z, Continuous and Step. Fn then a key runs one of ten macros, empty until you write one. Holding Feed or Spindle keeps stepping. "Edit keys" changes the command lines of any key; the changes stay in the browser, per machine. The wheel merges quick clicks, so at most two jogs wait. These key commands are synthetic defaults and the physical pendant's keys were never pressed during the investigation.
- While dragging, rest at the top or bottom of the view to switch surface, or at a side to reach the next bench.
- Shift+click, or drag a box over a bench top, to select several items and put them away or trash them together.
- H hides the on-screen controls.
- While dragging, the wheel turns the item (Shift: 1 degree). G snaps drops on bench tops to a 50 mm grid.
- "Whole row", or M with nothing selected, shows every bench side by side; click a bench or press Escape to return.
- The pencil button beside the bench name renames the bench; the name is shown on a plate above its pegboard.
- A wireless pendant has a battery. It loses one percent for every 30 seconds its window is open (a synthetic rate); empty, it shows nothing and sends nothing until you press "Replace battery". Its radio receiver is not modelled.
- When the bench withholds time from a board (for example the simulation cannot keep up), the control program and the pendant say "Simulation held" with the cause; the board is not lost.
- A computer or pendant that is not pinned to a machine controls the nearest one that is switched on.

- A laser engraves (a dose map) and cuts sheet stock on its table. There is no door interlock and no enclosure model; a laser switched on without fume extraction only warns. The head focuses 20 mm below the nozzle, so a 3 mm sheet is in focus at Z23.

- Fitting a hot-end nozzle puts its diameter into the printer's machine definition; fitting a PLA, PETG or ABS spool puts the filament material there. A switched-on printer takes either at its next power-on. A spool keeps what is left on it when the printer is switched off or the spool is taken off.
- A pen plotter draws with the pen clipped into its holder; "Save the drawing (PNG)" downloads what is on the sheet. Ink does not run out, and homing Z raises the sheet to the pen, so a pen homed outside the sheet reports `PLOT_OFF_SHEET`.

- Pick and place: reel, nozzle and board items are placed for looks and do not change the simulation. Lane feeders do (see above), at pick points nobody has yet picked from in a browser run.
- Switching a machine off saves the shape of what is on it. If the server stops while a machine is running, the next power-on recovers that run from the simulator's journal.

- While a parcel is sealed the bar above the room shows **Open parcels**; heavy machines arrive on a pallet on the floor, which the bench views do not show.
- The Camera viewer program on the computer shows live renders from machines whose definition declares a camera; the machine must be switched on and the bench renderer running.
- "Stop all machines" in the top bar sends Ctrl+X to every switched-on board. It is a software halt, not a wired emergency stop; unlock each machine in the machine control program afterwards.
- The machine control program sets the work zero of the first coordinate system (G54) and rapids back to X0 Y0 at the present height. Any item can be renamed in its side panel.
- Stock set to "resting" is loose: the first cut into it raises `WKS_PART_NOT_HELD`. The part does not move; the warning marks what a real one would risk. A vise or clamp holds only once it is tightened: stock held that way but not yet tightened (use the wrench on it in the machine view) raises `WKS_LOOSE_WORK`. A vise has a named jaw width (for example 100 mm) and refuses stock wider than that.
- A long press on a touch screen opens the item menu. [ and ] switch benches, I lists everything you own, and while moving with M, Page Up and Page Down carry the item between drawer, bench top and pegboard.
- Settings include high-contrast outlines and the size of panels and text.
- Keyboard: Menu key or Shift+F10 for an item's actions; M then arrows to move it, Enter to keep, Escape to put it back.
- Stock on a running machine has shift and "Turn 90" buttons; with one focused, arrows shift 1 mm (Shift 0.1, Ctrl 10) and R turns 15 degrees (Shift 1). The simulator allows this before any motion or while paused, and refuses to turn machined stock. The server remembers the placement across a page reload and switching the machine off and on, until the stock leaves the machine.
- The control program offers a speed override (M220), hot end and bed targets on printers (M104, M140) and macro buttons saved in the browser.
- Jogging: a short press on a jog button moves one step; holding it moves until you let go. With the jog pad focused, the arrow keys step X and Y and Page Up and Page Down step Z. You can home all axes or one, and lift Z by 20 mm.
- The status panel shows work position, feed, spindle or laser value, temperatures (outside grbl mode) and the progress of a played file, and explains an alarm. "Preview" draws a program file from above (lines and arcs, nothing is run). Spindle, fan, coolant, vacuum and laser controls appear only when the board's config.ini declares them. A camera view can be opened under the controls.
- On printers the control program offers PLA, PETG, ABS and cool-down presets and draws the temperature history of each heater (dashed is the target). A tool panel names the loaded cutter and selects a tool number with T.
- A job setup list (stock held, tool loaded, work zero set) is advisory and never blocks a program. Coordinate systems G54 to G59 each keep their own zero, and probe routines (touch plate, edge, corner) are offered under the zero buttons.
- The console keeps what you typed (Up and Down arrows), can hide the routine "ok" replies, and has Status and Stop jog buttons. A card file is deleted by pressing its delete button twice.

- Stock, tools and holders can also be dragged straight onto a machine; the machine is outlined while you hover over it. Round bar stock becomes a cylinder in the simulator.
- Plotters offer an example drawing of a house. With a numpad on the bench, number keys 1 to 9 run your macros in the control app. An infrared thermometer reads the simulated hotend and bed temperatures.
- When nothing moves, the room redraws only a few times a second.
- Programs on the board's card can be edited in place (Edit, then Save replaces the file).
- Settings has a Room light choice: follow the clock (full day 08:00 to 17:00, full night 21:00 to 05:00, smooth in between), always day or always night. Each machine has a stack light: green when switched on, amber with a warning, dark when off. Particles are not built.
- A laser switched on without an air-assist pump or compressor warns (WKS_NO_AIR); the pump does not change the simulated cut. It also warns without a key switch (`WKS_NO_KEY`) and, in an enclosure, without an interlock switch on the lid (`WKS_NO_INTERLOCK`); both are catalogue items only, the firmware has no input for them.
- Select a USB stick or SD card to copy a program file from your computer into the `gcode` folder of a machine's card.
- A flood coolant tank can be filled from an owned bottle of coolant concentrate (five fills per bottle, a made-up figure). Coolant is not simulated.
- The computer's desktop also has a Calculator (type a sum; Enter keeps it in a short log).
- The computer's desktop looks like an old pixel-art computer. Click an icon (or Tab to it and press Enter) to open its app in a window. Drag a window by its title bar, resize it from the bottom-right corner, and double-click the title bar or use the square button to fill the screen. The underscore button sends a window to the taskbar. A taskbar button brings its window to the front, or minimises it when it is already in front. Desktop minimises every window. The Bench button opens a start menu listing the same apps. Escape folds the menu first; inside a window it minimises that window; anywhere else it closes the computer.
- Drawers have a Tidy button (drawer level, key 3) that packs their contents. Items hung on the pegboard show a hanger drawn behind them (hook, shelf bracket, tool clip, bin, spool peg, magnetic strip or cable loop); the pegboard view leaves room under the toolbar.
- The control app's example list also offers a printing example (a 20 mm line, printers) and a pick-and-place example (pick here, place 20 mm along X; plays without an alarm in a browser, but it places no part unless the head is first moved over the feeder). When a played file finishes, the room shows a notice that it has ended; a refused play or an alarm never shows it.
- Switching on a plotter with no pen, a printer with no filament spool, or a mill or router with no cutter in the holder shows a warning in the item panel (WKS_NO_PEN, WKS_NO_FILAMENT, WKS_NO_TOOL); it clears when the missing item is fitted and returns if it is taken off. Whether the simulated machine still runs with a built-in default is only checked for the plotter's pen.
- Aluminium tube stock (25 mm outside, 19 mm bore, 100 mm long) is sold, drawn hollow (unit test checks the bore ring of the geometry; no screenshot), and becomes a tube-shaped workpiece (measured volume 6 % under the ideal, from the 0.1 mm grid).

## The room

- The first steps are the to-do note on the wall: click it (or press T) to read the list.
- To rename a thing, select it and press F2 (or choose Rename in its menu): a tag appears on it. Enter writes the name, Escape leaves it.
- Click the cat and it moves to another favourite place; click the mug for a sip. The trophy shelf on the left holds a cup for each achievement; click it to read them.

- Light switch: day or night. Radio: sound on or off. Red button: stops every running machine. Bin: opens the trash; drag a thing onto it to throw it away. To-do note: shows the first steps.
- Machines and the computer: the switch on the front powers them on and off. The side panel button does the same from the keyboard.
- Click a thing to select it; click it a second time (a machine on its frame) or use its info button to read its card; walking with N and P shows the card too.
- In the machine view the rail beside the machine holds tools. Click one to pick it up, click the block to hold it (again to release it), or click with the wrench to tighten the collet. Right click puts the tool back. The card's "Held by" list does the same from the keyboard. On a running machine the rail also holds the height gauge and, when you own them, the calipers and IR thermometer (printers also get a spatula to lift the print): pick one up and click the machine or the part. From the keyboard, U takes the next tool and Enter uses it; X presses the machine's red emergency stop. A laser's lid lifts with a click (no door interlock is simulated). The Simulation page is a developer tool: its tab appears with developer mode on.
- A running machine's head and gantry follow the simulator's positions (read four times a second). The drawing is schematic: positions are placed over the drawn bed and kept inside it.
- The header and the workshop menu are hidden until the pointer or keyboard focus reaches them.

## Sound

Every sound is synthesized in the browser; there are no audio files.

- Handling things, the computer, buttons, the shop, parcels, the pendant, warnings and finished jobs make short sounds. The Simulation page also plays running machines (motion, spindle, laser, fan, extruder, vacuum) and endstop, probe, tool change and relay events. There is no separate lamp item: the light on and off sounds play when the room lighting goes between day and night.
- The speaker button in the header mutes everything. Settings in the workshop turn workshop sounds off, set a volume for each group, and offer "Try every sound". All of this is kept per browser.
- A browser plays nothing until the page has been clicked or a key pressed once.

## Not built yet

Tool changers, the lathe as a simulated machine (it is look-only), dedicated 3D assets, and server-side orchestration of workpieces and spools (the page does it today).

## Measured

With 12 benches, headless Chromium with software rendering draws a frame in about 59 ms looking at one bench and 44 ms looking at the whole row (about 17 and 23 frames a second). Real GPU performance was not measured.

The pencil button beside the bench name renames the bench, adds an empty copy of it at the right end, or removes it. A bench that still holds something is not removed.

Turn on "Open parcels as they arrive" in the settings to skip unboxing.

The control app offers example programs, among them a 20 mm square and a 20 mm circle. They only move X and Y from where the head is.

Select the e-stop box or the feed-hold pedal to press it. Place it on a bench or its pegboard. It acts on the switched-on machines of the nearest bench that has one. It sends a software command and is not a safety circuit.

Select a webcam on its stand to see a rendered picture of the nearest running machine. It needs the bench's renderer (on by default; `--render off` disables it). While a spindle turns, putting things on that machine or taking them off is refused.

## Shop browser, collets, wear and ink

- The shop on the laptop (robosprout) is a plain storefront: search, category chips, a grid of product cards each with a pre-rendered studio picture, a product page with an Add to basket and Order button, the basket, Orders, Your designs and the machine wizard. It has no browser bar.
- A cutter fitted in a mill starts loose. Tighten it with the wrench of the machine view; starting the spindle from the workshop's control app while it is loose shows `WKS_TOOL_LOOSE`. A cutter whose collet size differs from the spindle's (the desktop mill takes ER11) is refused when you mount it. A program file or external software starting the spindle gives no warning.
- The Simulation page counts the material each cutter has removed and the ink each pen has drawn. Pen ink capacities are invented (about 1 km of line).
- Drag a bench's name sideways to move the bench along the row.
- Machines in the shop: desktop and tool-changing 3-axis mills, two 5-axis mills (trunnion and head), a 1300 x 900 router, a mill with an extruder, a delta with a spindle, CoreXY, bed-slinger and delta filament printers, diode and CO2 lasers, two pen plotters, and SCARA and gantry pick and place.
