# Workshop golden scenarios

Browser runs of the scenarios in `docs/plan/20` section 20.9 against the real firmware.

    python3 tests/golden/run.py --bench <path>/smoothie-bench --out <scratch folder>

Needs Python with `playwright`, a Chromium binary (`--chromium`), `bunx` with the UI dependencies installed, and the
built firmware under `out/firmware/`. Scenario 6 also needs the Python `websockets` package. Every scenario starts its own server and UI on free ports with an empty data folder.

| File | Scenario | Not covered because the bench does not model it |
| --- | --- | --- |
| `golden1.py` | mill: clamp, zero, cut a slot, swap to a V-bit, loosen the part (warning), remove it | |
| `golden2.py`, `golden2b.py` | print on a bed or delta printer, remove the print, mill it; `golden2.py` also surveys the print (added material, extruding trace) and the milled part against its imported printed starting shape | |
| `golden3.py` | laser: engrave and cut cardboard at the default resolution | door interlock |
| `golden4.py` | pen plotter: paper and a marker | ink running out |
| `golden5.py` | pick and place: feeder, board and nozzle mounted, one part moved | reels and nozzles do not change the simulated machine; lane feeders hold a synthetic 20 parts |
| `golden6.py` | two machines, two computers, a pendant relinked, an outside client | |
| `golden7.py` | browser reload and server restart during a milling job | |
| `golden8.py` | a block interrupted on one mill, machined on another and brought back | |
| `golden9.py` | every other simulated machine in the shop: unpack, switch on, home | |
| `golden10.py` | a machine designed outside the shop: delivered from "Your designs", switched on, homed | footprint is a size class |
| `golden11.py` | the camera viewer on the computer shows a render of a running machine (software renderer) | |
| `golden12.py` | rename a machine, keyboard move and menu, hover controls, put away, hold-to-jog, single-axis home, status panel, program drawing, job progress, outputs, coordinate systems, setup list, "Stop all machines" and unlock | a wired emergency stop (this is a software halt) |
| `golden13.py` | a machine whose board was deleted explains itself when switched on (`WKS_MISSING_DEFINITION`) | |
| `golden14.py` | a pendant on a mill: display, Feed+, wheel mode keys, held Feed+, M-Home, Safe Z, an edited Fn macro, a picture of the cable | the physical pendant (buttons never pressed on the real unit) |
| `golden15.py` | rename a bench, drag and turn an item, row view with wheel, M and Escape, grid key | |
| `golden16.py` | carry an item to another bench with edge switching; zoom and reset view | |
| `golden17.py` | box selection of several items and a group action | |
| `golden18.py` | shop tour: typo search, sorting, product page, basket, wishlist, orders, wizard | |
| `golden19.py` | frame times of a 12-bench workshop (WebGL runs on the graphics card; set `GOLDEN_GL_ARGS` to replace the Chromium GL flags, e.g. the swiftshader CPU renderer) | |
| `golden20.py` | copy and remove benches, refusal for a used bench | |
| `golden21.py` | parcels open by themselves when the setting is on | |
| `golden22.py` | an example program is copied to the card and played | |
| `golden23.py` | the stop box halts the machine on its bench | |
| `golden24.py` | the older pages open without console errors | |
| `golden25.py` | the A3 pen plotter powers on | |
| `golden26.py` | the touch plate routine zeroes Z on stock | |
| `golden27.py` | the 3D room comes back after a lost graphics context | |
| `golden28.py` | a board with every client slot taken is explained in the control app | the loopback-only explanation (needs a second computer) |
| `golden29.py` | hands stay out while the spindle turns | |
| `golden30.py` | a webcam on a stand shows the running machine | |
| `golden31.py` | every computer sold opens its desktop | their individual looks |
| `golden32.py` | a paused simulation is explained in the control app and clears on resume | other hold causes |
| `golden34.py` | emulated browser touch: tap, long press, drag | a real touch screen, two-finger camera gestures |
| `golden35.py` | keyboard-only run: open the laptop, order, unbox, delete, undo | machines and the control app by keys only |
| `golden36.py` | round bar stock on a mill is a cylinder in the simulator (volume check) | how it looks when machined |
| `golden37.py` | macro keypad: numeric key runs a control app macro | other keys |
| `golden38.py` | computer feeds and speeds calculator and notes pad | order history, manuals |
| `golden39.py` | order and unbox under a reduced motion preference | how long animations last |
| `golden40.py` | IR thermometer reads a running printer | a heated nozzle, other meters |
| `golden41.py` | Escape closes one layer at a time | camera position after each level |
| `golden42.py` | whole starter flow by keyboard: order, unbox, load stock, power, home | cutting a job |
| `golden43.py` | older pages open with no console errors | using them |
| `golden44.py` | drag stock with the pointer onto a machine | tools and holders by drag |
| `golden45.py` | keyboard-fill a drawer, then tidy it | drawer auto-arrange |
| `golden46.py` | tool put away: pegboard with hanger | wall hanger drawing |
| `golden47.py` | printing example from the Files list | sample G-code for printers |
| `golden48.py` | tube stock on a mill | hollow cylinder workpiece, volume about 20735 mm3 |
| `golden49.py` | pick-and-place example program | plays without an alarm; parts placed is reported, not asserted (the example does not move to the tray) |
| `golden50.py` | calculator app | answers a sum, keeps it in a log, refuses division by zero in words |
| `golden51.py` | file editor in the control app | opens a card file, edits it, saves over it, reads the change back |
| `golden52.py` | room light setting | night is darker than day on the canvas; the choice survives a reload |
| `golden53.py` | USB stick file copy | a USB stick copies a program file to the machine's card |
| `golden54.py` | coolant tank | the tank is filled from a bottle of concentrate |
| `golden55.py` | bench order | dragging the bench name sideways swaps it with its neighbour |
| `golden61.py` | desk lamps | all four lamps are in the shop, arrive as parcels, open into lamps, and a dragged head saves its pose |
| `golden85.py` | a bench name plate is a shop item: free with each workbench, rewritten on the 3D plate workbench (from the bench and the whole row), moved, deleted and bought | |
| `golden65.py`, `golden66.py` | the 13 named machines (printers and lasers; mills and routers) are unpacked, switched on and homed | |
| `golden84.py` | hovering a mill draws the select and use zones over it and clears them when the pointer leaves | the exact outline shape (checked by eye) |
| `golden110.py` | refused and accepted program drops on the laptop, the draft kept over a reload without the card, byte-exact save, outside edits and lost answers never overwrite, two tabs, one deliberate start | a drag by a real pointer from a real file manager (the browser's own drag events are sent instead) |
| `golden111.py` | two laptops restore their own desktops at several sizes and scales, copied addresses drive the machine, the console over a board restart, each job on its own board, the monitor (paused, running, off) without extra requests, closing the lid ends a held jog | |
| `golden112.py` | the browser is closed completely and started again on the same profile: windows and unsaved program come back and the program is saved without starting | a crash of the browser in the half second before a draft is kept |
| `golden113.py` | parcels opened by hand with pointer gestures: a carton (knife along the seam, the top then opens by itself), a strapped machine carton (straps first), a padded mailer (tear strip), a tube (end cap pulled off), a crate (screwdriver held on every screw, the lid lifts off by itself) and a pallet (straps cut); after each, the contents float out and the empty box folds and floats away | touch gestures (a touch hold on a screw is covered by a unit test) |
| `golden114.py` | Settings → Board emulation switches a running mill to the fast board (boards table, control app homes it) and back to the firmware | |
| `golden115.py` | machining inspection on a real-firmware mill: API sections (pocket air, solid floor, starting stock) in both resolution modes, starting-stock geometry, stale refusal and part trace at 600 mm/min; section gauge, keys, hold B, motion trace and calipers in the machine view; frame timing once the machine's panel page has loaded (gauge steps against turning the camera in the same scene, no frame over 1 s; the panel load itself is recorded, not limited), heap and section request rate during 60 fast gauge steps; no inspection traffic after leaving; a burst of queries at rest leaves the stock bit-equal; the same pocket cut four times on reset stock (two controls, viewed, inspected) removes the same volume within 0.2 mm³ (or twice that run's control spread) and ends at the same firmware position | probe outcomes (simulator test `a_probe_contact_is_the_same_with_inspection_on_and_off`); bit-exact live reproducibility (live firmware runs differ by up to about 0.10 mm³, so the exact on/off proof is the replay test `inspection_on_and_off_leave_the_replayed_stock_identical`) |
| `golden116.py` | machining inspection on a moving bed: a bed slinger prints an L; the section shows added material over an empty plate and the extruding part trace draws both legs in part coordinates over the deposit | |
| `golden117.py` | machining inspection on a rotary fixture: turning the C table of a 5-axis trunnion mill sweeps the trace on the part while XYZ, the section and the material stay unchanged | cutting while rotating |
