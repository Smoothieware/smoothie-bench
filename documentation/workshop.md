# Virtual workshop

`/workshop` is a 3D room with a row of benches. Everything you do is a command the server checks (`POST /api/v1/workshops/{id}/commands`), so a refusal always comes back as a sentence and a stable `workshop.*` code (HTTP 409).

## Deliveries and machine tables

A purchase brings the new parcel into close view. Press **Esc** to leave it sealed. Quick add and automatic unpacking still open deliveries as they arrive.

Drag a machine or table to orbit around it. A click on the frame selects the machine, and a click on the bed or tool enters it. To move the machine, drag its move handle or hold **Shift** while dragging. For a loose object, hold **Ctrl** or **Command** while dragging to orbit, or select it and drag the empty background. Dragging the object normally still picks it up.

Removing a machine leaves its table in place. Click the tabletop, leg or rail and press **Delete** or click **Delete table**. Empty the table first.

## Inspect a cut and edit a program

These changes await a live workshop check.

1. Click the bed or tool to look into the machine. Click its frame to select it. In the close view, drag to orbit, roll the wheel over a detail to move closer, and drag with the middle button to pan. See [Inspect a machine](#inspect-a-machine) for the camera controls.
2. Drag a blank by the point where you picked it up. Hold Shift to move it at one tenth of the pointer speed. The placement hint gives offsets in millimetres. Roll the wheel to turn the blank, or hold Shift while rolling for one degree at a time.
3. Pick up the linked pendant on the tray. You can turn its wheel and watch the machine beside it. With the keyboard, use N or P to select the pendant, then Enter to pick it up. Escape puts it down.
4. Point at the live surface to read stock coordinates and pitch in millimetres. Pick up the height gauge to colour the surface by sampling level. Green marks the finest level, red the coarsest. The outline shows the probe window. Click the machine to check tool height. You see the upper surface from the simulator's tiles in close-up. The overview uses occasional, coarser mesh exports and can lag behind a cut. With the calipers in hand, click one point on this surface, move the other jaw and click again to keep the reading. The next click starts a fresh span. Click the machine frame for overall dimensions. The two-point reading is approximate and uses the displayed mesh. A simulated probe contact leaves a marker on the moving part for a few seconds. Use the simulator's contact result for probing.
5. On the laptop, open Machine control and check **Controls**. Choose a specific machine to keep that link when another machine powers up. The nearest setting picks the closest machine along the bench row, whether or not it is switched on. Expand **Connect other software** to copy this board's HTTP address or WebSocket console address into a host program.
6. Choose **New program** or **Edit**. **Preview draft** draws your working text. Click a segment or move the slider, then choose **Select in editor** to jump to the line. Switch between top, front and side views to see depth changes. The drawing starts at zero and ignores work offsets. It shows centre-offset arcs and helices in the three principal planes. It omits radius-only arcs and expressions. Choose **Select skipped line** to inspect the first omission. The distances include only drawn moves. Only the firmware runs the file.
7. Save with Ctrl+S or Command+S. Play reads the card once more and starts the card file you saw, never your draft. Leaving the window during that check cancels Play.

**Bring a program in.** Drag one `.gcode`, `.gc`, `.gco`, `.nc` or `.ngc` file from your own desktop onto the open laptop screen, or choose **Open a file from this computer** in Machine control. The laptop names the machine it would go to. The file opens as a local draft with its drawing. It reaches the card when you press Save, and runs when you press Play. The editor takes text files up to 4 MiB; put larger ones on the card with **Upload to the card**. If the laptop cannot take a file, a message on its screen says why and stays until you close it. Some editors put an invisible byte order mark at the start of a file. The firmware skips a command placed right behind that mark, so the editor warns you when your program starts that way.

**Local drafts and card files.** The editor says which one you are looking at. A draft is kept in this browser about half a second after you stop typing, and comes back after a reload, even when the board is off. Wait for "Draft saved locally" before closing the browser. If the browser cannot store it, the editor says so and offers a download. Drafts belong to one board. Drafts for other boards, and files dropped while no machine was linked, wait under **Recovered and unsaved programs**, where you can send a copy to the current machine. Edits made to one draft in two tabs are kept as two drafts.

**When the card file changed.** Save and Delete apply only to the version you opened. If other software changed the file through the bench, or on disk before the check, the card keeps that version and your draft stays: view the card file, save a copy under another name, or download the draft. When the answer to a save is lost, the laptop reads the card to find out whether the save arrived. The firmware itself, or a program writing straight into the card folder, can still change a file in the instant between the check and the write.

## Moving tools

Grab a tool where you want to hold it. Roll the wheel to turn it in 15° steps. Hold **Shift** to move at a tenth of the usual speed and turn in 1° steps. Use **R** or **Shift+R** for a 15° turn in either direction.

Watch the outline on the bench. Short ticks show where edges or centres line up. Press **G** to switch to a 50 mm grid. Hold **Alt** to ignore the grid and guides while you drag. Drawer spacing and pegboard holes still apply. If you see a dashed outline and a cross, read the reason beside your hand and move to a clear spot.

Shift-click several things on one bench, then drag any of them to move the group. Turn the group around your grip with the wheel. Leave room for the whole group, including anything resting on it. If one item won't fit, the group stays where it was.

Press **Escape** or **Ctrl+Z** while carrying to put everything back. After a drop, use **Ctrl+Z** to undo and **Ctrl+Y** to redo. Hover over the curved arrows to see which action you'll undo or redo. You can undo a group move in one step. If another player changes the workshop first, check the updated positions before trying again. Saved locations survive a server restart. Undo history lasts until the server stops or a physical action clears it.

With a tool selected, press **M** and use the arrow keys to move it. **Page Up** takes it to the wall and **Page Down** to a drawer. Press **Enter** to keep the position or **Escape** to put it back.

## What works

- Move items by dragging: the thing itself follows the pointer and a light outline shows where it will come to rest. It lies on whatever is under it (a block on a closed laptop, boards on a pile), slides beside things that cannot carry it (machines, pointed or much smaller things), and what lies on it travels with it and falls when its support leaves. A red outline means it cannot go there and a release puts it back with the reason; Esc or a right click puts it back too. Switch a machine or computer off before moving it. Pointing at an item shows its name and small controls (move, turn left or right, info, more); double-click goes to it. Right-click opens a menu (open, move, turn, info, rename, order another, put away, pin this as its home, trash). Put away returns a thing to its pinned home when that is free, otherwise to free wall or drawer space. The trash keeps items until you restore them.
- A machine standing on its own table has an editable table (automatic height, or a typed height 300 to 1200 mm and profile 20 to 100 mm).
- Taking a part off a running machine, or switching the machine off, saves its shape; fitting it to a running machine again restores it. If saving fails, the part stays where it is. A shape is not saved when the server or the board dies first.
- Stock put on a running machine goes on the table under where the tool stood at power-on, or just beside it when the tool rests lower than the stock is tall, so homing does not start inside the material. "Check tool height" reads the gap to it from the simulator's model; there are no bed levelling knobs.
- After a server restart every machine shows as switched off.
- In the room, clicking the frame of a thing selects it; clicking the part you work with goes into it. A click opens a shut laptop; then the screen takes you to the computer and the rest of the laptop shuts it.
- Click a machine's work area (or "Open the machine view" in its panel) to look closely at it in the same room. Esc or Leave goes back. Drag blanks and workholding from the front tray to the bed, slide them where you want, drag them back to take them off. Keys: N and P pick a thing, arrows move it by 10 mm (Shift 1 mm), [ and ] turn it, Enter puts it on or takes it off. Ctrl+X halts every machine. The machine drawn there is the same detailed model as in the Simulation tab and moves with it.
- **Auto camera** (viewfinder button on the machine's nameplate, on by default) shows the whole machine while the setup still needs your hands (nothing mounted, a block not held, a clamp or the collet loose); after that it frames the workpiece, or the mounted blank, with the tool near it, as large as the window allows beside an open control screen or pendant. Rotating keeps it on. Panning, wheel zoom or inspecting a part pauses it for this visit; press the button to bring it back, or press it while it is on to turn it off for good. **Follow** (crosshair button or F) keeps the endmill or nozzle in the middle instead, useful on large workpieces.
- Order from the laptop's shop, open the parcel on the box itself as you would a real one (a 3D utility knife slits the tape along the seam and cuts machine-carton straps; a screwdriver backs out the screws of a sheet-stock crate; after the last cut the parcel opens by itself, the contents float out to their places and the empty box folds flat and floats away; a padded mailer opens by its tear strip and a tube by pulling an end cap; Enter opens it at once), switch the machine on (a board starts).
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
- The pendant has the keys of the XHC LHB04B-4: Reset (unlock after an alarm), Stop, Start/Pause, Feed+/- (steps of 10 percent, 10 to 1000), M-Home, Safe Z (a 20 mm lift), W-Home, S-ON/OFF, Probe-Z, Continuous and Step. Fn then a key runs one of ten macros, empty until you write one. Hold Feed to keep stepping. The default Spindle+/- keys are disabled because this firmware has no independent spindle override. "Edit keys" changes the command lines of any key; the changes stay in the browser, per machine. The wheel merges quick clicks, so at most two jogs wait. These key commands are synthetic defaults and the physical pendant's keys were never pressed during the investigation.
- While dragging, rest at the top or bottom of the view to switch surface, or at a side to reach the next bench.
- Shift+click, or drag a box over a bench top, to select several items and put them away or trash them together.
- H hides the on-screen controls.
- While dragging, the wheel turns the item (Shift: 1 degree). G snaps drops on bench tops to a 50 mm grid.
- "Whole row", or M with nothing selected, shows every bench side by side; click a bench or press Escape to return.
- The pencil button beside the bench name renames the bench.
- Name plates are shop items (Furniture, Signs). Every new workbench comes with one free, hung at the top middle of its pegboard. A plate moves, goes to the trash and comes back like any wall item, and you can buy more in the shop: one arrives in a parcel and hangs on the first free pegboard place. Removing a bench takes its plate with it. Double click a plate, in any room view, to open its workbench: a wooden desk seen in perspective. Type the name on the plate, take a marker pen from the mug (ink colour), press a stencil from the loose heap on the plate (lettering face) or pull a blank panel from the overlapping pile (material). A look nobody has used yet joins the pile as a saved style (kept in the browser), so any other plate can take it with one click. Click the dark beyond the desk or press Enter to hang the plate back; Esc puts it back unchanged. The name and look are saved with the workshop.
- A wireless pendant has a battery. It loses one percent for every 30 seconds its window is open (a synthetic rate); empty, it shows nothing and sends nothing until you press "Replace battery". Its radio receiver is not modelled.
- When the bench withholds time from a board (for example the simulation cannot keep up), the control program and the pendant say "Simulation held" with the cause; the board is not lost.
- A computer or pendant that is not pinned to a machine controls the nearest machine along the bench row, switched on or not.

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
- The status panel shows work position, feed, spindle or laser value, temperatures (outside grbl mode) and the progress of a played file, and explains an alarm. "Preview" draws a program file from above, from the front or from the side. Spindle, fan, coolant, vacuum and laser controls appear only when the board's config.ini declares them. A camera view can be opened under the controls.
- On printers the control program offers PLA, PETG, ABS and cool-down presets and draws the temperature history of each heater (dashed is the target). A tool panel names the loaded cutter and selects a tool number with T.
- A job setup list (stock held, tool loaded, work zero set) is advisory and never blocks a program. Coordinate systems G54 to G59 each keep their own zero, and probe routines (touch plate, edge, corner) are offered under the zero buttons.
- The console recalls the lines it sent with the Up and Down arrows; pressing Down past the newest, or Escape, returns your unfinished line. A line that could not be sent stays in the field and is never sent later by itself, not even when the board restarts. Scroll up to read, and the output holds still while a button counts newer replies. You can hide the routine "ok" replies, and there are Status and Stop jog buttons. A card file is deleted by pressing its delete button twice.
- When the connection fails, Machine control says which link is broken (no machine chosen, machine off, board not listed, waiting for the firmware, alarm), how old the last status is and when it tries again. If the connection drops while a program is being started, it asks you to check the machine and does not start it again.
- **Machine monitor** on the laptop lists every machine in the workshop with its state, job and the age of its data. A machine that stops reporting shows as no data. **Needs attention** keeps faults, cautions and silent machines, with the reason. The monitor opens no connection of its own: whether a job is paused or how far it is comes from a control app or pendant connected to that machine. Without one, a machine that does not move shows as standing still. Open a row to control that machine or walk to it.

- Stock, tools and holders can also be dragged straight onto a machine; the machine is outlined while you hover over it. Round bar stock becomes a cylinder in the simulator.
- Plotters offer an example drawing of a house. With a numpad on the bench, number keys 1 to 9 run your macros in the control app. An infrared thermometer reads the simulated hotend and bed temperatures.
- When nothing moves, the room redraws only a few times a second.
- Programs on the board's card can be edited in place (Edit, then Save replaces the version you opened).
- Settings has a Room light choice: follow the clock (full day 08:00 to 17:00, full night 21:00 to 05:00, smooth in between), always day or always night. Each machine has a stack light: green when switched on, amber with a warning, dark when off. Particles are not built.
- A laser switched on without an air-assist pump or compressor warns (WKS_NO_AIR); the pump does not change the simulated cut. It also warns without a key switch (`WKS_NO_KEY`) and, in an enclosure, without an interlock switch on the lid (`WKS_NO_INTERLOCK`); both are catalogue items only, the firmware has no input for them.
- Select a USB stick or SD card to copy a program file from your computer into the `gcode` folder of a machine's card.
- A flood coolant tank can be filled from an owned bottle of coolant concentrate (five fills per bottle, a made-up figure). Coolant is not simulated.
- The computer's desktop also has a Calculator (type a sum; Enter keeps it in a short log).
- The computer's desktop looks like an old pixel-art computer. Click an icon (or Tab to it and press Enter) to open its app in a window. Drag a window by its title bar, resize it from the bottom-right corner, and double-click the title bar or use the square button to fill the screen. The underscore button sends a window to the taskbar. A taskbar button brings its window to the front, or minimises it when it is already in front. Desktop minimises every window. Each laptop remembers its open windows, their places and their order in this browser, and shows them again after a reload without sending anything to a machine. On a smaller screen the windows move into reach, and the larger layout returns with the larger screen. The Bench button opens a start menu listing the same apps. Escape folds the menu first; inside a window it minimises that window; anywhere else it closes the computer.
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
- The machine card has a **Work light** switch. The light shines on the moving bed while the machine is powered. The switch setting survives a reload.
- Click a thing to select it; click it a second time (a machine on its frame) or use its info button to read its card; walking with N and P shows the card too.
- In the machine view the rail beside the machine holds tools. Click one to pick it up, click the block to hold it (again to release it), or click with the wrench to tighten the collet. Right click puts the tool back. The card's "Held by" list does the same from the keyboard. On a running machine the rail also holds the height gauge and, when you own them, the calipers and IR thermometer (printers also get a spatula to lift the print): pick one up and click the machine or the part. From the keyboard, U takes the next tool and Enter uses it; X presses the machine's red emergency stop. A laser's lid lifts with a click (no door interlock is simulated). The Simulation page is a developer tool: its tab appears with developer mode on.
- A running machine's head and gantry follow the simulator's positions (read four times a second). The drawing is schematic: positions are placed over the drawn bed and kept inside it.
- The header and the workshop menu are hidden until the pointer or keyboard focus reaches them.

## Inspect a machine

On your first visit you face the machine, even if you turned it sideways on the bench. Open the control screen with **C** and drag its edge to make more room for the machine or the controls.

- **Double-click a component** to frame it. For a point on the stock you get a 10 mm patch. You can also click a component and use the magnifier on the nameplate. With the keyboard, press **D** or **Shift+D** to choose a component and **Enter** to inspect it.
- **Roll the wheel** over the spot you want to keep under the pointer. At the closest setting you see 2 mm from top to bottom. To see the back of a cutter, orbit around it. On a keyboard use **J** and **L** to turn left and right, **I** and **K** to change elevation, and **+** and **−** to zoom at the centre. Hold **Shift** with the direction keys to pan. These keys also work while you hold a tool, so you can turn a part while you inspect it.
- **Press F** or click the crosshair to follow a running machine’s tool. You need a current tool position. Hover over the crosshair to see why it’s unavailable. Drag to stop following, or press F again. You can still zoom while following. Pausing holds the view still. If the board disconnects or stops reporting its position, the view stays where it was and the machine note tells you why tracking stopped.
- **Page Up** and **Page Down** take you to the previous and next machines in bench order. The arrows beside the machine name do the same thing. You can visit a machine with its power off.
- **Home**, the house on the nameplate, or a double-click on the plain frame clears the saved view and fits the whole machine. **Leave** returns to the bench.

Your browser remembers the last manual view for each machine, including the point you panned to. When you return to a detail, the camera stays where you left it. Press **F** to resume following. If browser storage is unavailable, you can still switch machines and return to the same view until you reload the page.

## Inspect a machined or printed part

Every inspection tool reads the simulation. The section gauge, starting-stock block, motion trace coil and calipers lie on the rail of a running machine that holds stock.

- **Section gauge.** Pick it up and touch a face of the stock. The plane cuts away the side the face points toward. Drag to slide the plane through the part, or roll the wheel or press an arrow key to move it one pitch (Shift moves a tenth of a pitch). The brass knob or **Enter** turns the plane to the next axis around the last point you touched. The silver toggle or **Space** flips the side that is cut away. The gauge body and plane show the coordinate in the part’s frame, so the reading follows a moving or rotating table. The plane shows pockets, voids, overhangs and material boundaries. The caption shows the sample spacing and labels a preview or an earlier surface while a fresh reading is pending. Putting the gauge back restores the live view.
- **Starting stock.** Press and hold on the part with the translucent block, or hold **B** anywhere in the close-up, to see the stock as it arrived (an imported shape included). Release to see the part again. Sampled surfaces and sections show copper where material was removed, blue where it was added and violet hatching where one material replaced another. Cutting and refilling with the same material shows no net change. A recording made before this feature says "Starting stock unavailable for this recording"; the other tools keep working.
- **Motion trace.** Click the part with the coil to draw the executed tool motion in part coordinates. Grey marks rapids, orange cutting, green extrusion, red laser and cyan probing. Shift-click colours it by average speed (blue 0, green 500, yellow 2000, red 5000+ mm/min, violet when a move took no simulated time). Alt-click or press **Alt+Left Arrow** with the coil in hand to load an earlier page of retained motion. Point at a line for its speed, state and time. “Cutting” describes the commanded state. “Earlier motion expired” marks motion dropped from the 65,536 most recent moves. “Earlier motion was not saved with this recording” marks a restored older checkpoint. The caption adds simulated time, part-relative travel and the removed, added and current volumes.
- **Collisions.** A shank, holder or table collision leaves a broken ring on the part, one per occurrence (the latest 16). Click it with an inspection tool to read the tool, the body it hit, the simulated time and whether the point is a verified contact or the tool position at detection. Alt-click centres the camera there. Shift-click dismisses the ring. The table and fixtures give a contact point. A shank or holder that touches the stock is only detected, so its ring sits at the tool position.
- **Calipers.** Jaws snap to an edge within 8 px (and stay snapped within 12 px), report an extremum of a face, or rest on the surface; hold **Alt** to place a jaw freely. On a section they snap to material boundaries. The reading names both contacts and shows the coarser sample spacing; values at 0.1 mm spacing or coarser are marked tentative, and a span that does not follow the first face's normal also shows the distance across that face. Jaws stay attached to the part when the table moves. When a cut removes the surface under a jaw, or the section it rested on moves, the witness line turns dashed and the reading is kept as "Earlier".

## Keys, Escape and recovery

- **One Escape, one step.** Each press undoes exactly one thing, innermost first: a drag or keyboard move in progress, the topmost menu or panel, the pendant or control dock, a held tool, tool following, component inspection, the laptop or machine view, the group, the selection, then one level up. Holding the key does not repeat a step.
- **Sweep milling chips.** When chips collect on a mill bed, pick up the brush from the tool rail and drag it over the bed. Press Enter with the brush selected to clear the tray, or Escape to put it away. The chips are illustrative and sweeping leaves the stock, measurements and job history intact.
- **Typing is never stolen.** While a text field, slider or other control has focus it keeps its keys; room shortcuts wait.
- **Drags cannot stick.** A mouse button released outside the page, a lost button, a window blur or a hidden tab cancels the drag and puts the thing back.
- **Closing returns focus.** A menu or panel hands focus back to what opened it.
- **Floating controls stay reachable.** Menus and rings stay at least 8 px inside the visible area and out from under the control dock.
- **A lost 3D view comes back.** If the graphics driver drops the view, the workshop says so, rebuilds when the driver returns it, and offers "Rebuild view" if it does not.
- **Machine reads are paced.** At most four machines are read at once, the one you are looking at first; a slow machine backs off (0.5, 1, 2, then 5 seconds).

## Sound

The browser remembers which bench you were viewing, which drawers were open and the settled pose of each desk lamp. Returning to the room restores these quietly.

Every sound is synthesized in the browser; there are no audio files.

- Running machines sound quieter across the room. Turn the workshop camera to change which side you hear them on. The sound follows stepper travel, spindle speed and running peripherals. These are synthesized cues for the simulated machine.
- Drawers, laptop lids and enclosure lids make a contact sound when they reach the stop. Reversing it before the stop cancels that contact. Wait for the laptop lid to open fully before using its screen.
- Handling things, buttons, the shop, parcels, the pendant, warnings and finished jobs make short sounds. The Simulation page also plays endstop, probe, tool change and relay events.
- The speaker button in the header mutes everything. Both the Settings panel of the workshop (gear button) and the Settings page have volume sliders: one for everything and one per kind of sound (motors; spindles and tools, meaning spindle, laser, extruder and vacuum; fans; hitting the frame; handling; buttons and screens; switches and relays; shop; warnings). They go from silent to 200 %, play a sample when released, and change machines that are already running. "Try every sound" lists them all. The workshop's Settings panel also turns all sounds off. Volumes are kept per browser.
- A browser plays nothing until the page has been clicked or a key pressed once.

## Operate a machine's panel

Use the power rocker with the laptop closed. Its bezel glows amber while the board starts or stops. The generic panel also has a Pause button and a Work light switch. The light uses the same setting as the machine card. It goes out when the machine loses power and remembers your choice for the next start.

- **Feed dial.** Rest the pointer on FEED until the board reports its value. Drag up to increase feed or down to decrease it. Hold Shift for finer control. Release to send one `M220` command. The solid mark shows the confirmed value. A thin mark shows your request. After two seconds without confirmation the dial reports the uncertainty and asks for a reading without repeating the command.
- **Keyboard.** Select the machine and Tab to Feed dial. Arrows change feed by one percentage point and Page Up or Page Down by five. Enter commits immediately. Escape cancels an unfinished edit. Home resets the focused dial to 100%. The dial displays readings outside 10–200% but requires a reset before editing them.
- **Spindle.** The outer mark shows measured speed and the inner mark shows the target when available. A stopped motor can still be coasting. The dial is read-only.
- **Signal tower.** Green means ready or moving. Amber indicates startup, a pause, a wait or a caution. Dim amber means live data is missing. Red means a fault. Reduced motion keeps the startup light steady.
- **Inspection.** In Machine View rest the pointer on a component for a quarter of a second. Click to pin its reading and press Escape to dismiss it. An axis shows physical position, firmware position and any difference greater than 0.01 mm. Positive error means the physical position is higher.
- **Pendant.** Drag the casing on the tray or open the pendant and use Alt with an arrow key. The workshop remembers the tray position for this machine and pendant. Moving the casing ends a continuous jog and leaves the pendant's bench location and link unchanged.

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
