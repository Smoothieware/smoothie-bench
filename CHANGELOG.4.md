# Changelog

## [Unreleased]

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


