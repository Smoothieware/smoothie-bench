# Machine builder

The Configuration pages of the web interface edit machine definitions. The format of a definition is described in [Machine definitions](machine-definitions.md). The interface is not bundled into the `smoothie-bench` executable yet.

## Working on a machine

The Machines page lists saved machines and templates. **New machine** offers the guided wizard, a template, or an empty expert definition. You can also duplicate a saved machine. Each template shows a rendered preview when the camera renderer runs; the first request draws it and later ones reuse the cached image. The name, description, processes, capabilities and a setup checklist are on the Overview page.

Edits are collected in a working copy with undo and redo (Ctrl/Cmd+Z, Shift+Ctrl/Cmd+Z), saved with Ctrl/Cmd+S. The command palette (Ctrl/Cmd+K) goes to a page, switches machine, opens a board's configuration or adds a spindle, laser or extruder.

## Guided router

The wizard configures a Cartesian moving-gantry router, a fixed-bridge mill with a Y-moving table, or a C-frame column mill with a table that moves in X and Y. Each uses one head-mounted tool (a spindle, a laser, an FDM extruder with hot end, or a servo pen-lift plotter pen), an optional 3D touch probe with a dedicated trigger input, and one Smoothieboard Prime. It covers the intended part, tooling, head plate, spindle height, frame, travel, and wiring. The three-dimensional preview responds to edits and lets you move the schematic axes. The plate and height steps can suggest placements and offsets for you to apply. In **Travel**, compare drives by their pulse spacing and firmware pulse ceiling. Apply a calibration to keep the group's travel and homing while changing the drive and motor settings, or pick the drive, guide, motor and end switch of each axis directly. The **Accessories** step places accessories that only have a shape (filters, screens, chillers and similar) on the frame, table or head; accessories with a device behaviour are listed but cannot be written yet.

The **Frame** and **Travel** steps show design estimates. Open **Show the math** to see the formula, inputs, assumptions and sources. Travel accounts for the intended part mass on axes that move the table. The tipping estimate assumes an unclamped uniform block with enough friction to prevent sliding. Frame charts the gantry beam stiffness and the beam load at the target deflection, both across spans. The beam model applies to the two gantry designs. The wizard shows what data are missing for physical speed limits, cutting force and whole-machine deflection.

Select **Linear delta, moving tool** in the Frame step for a spindle above a fixed table. Set the tower radius and link length. In **Travel**, set the Cartesian spans, Z home height and shared carriage stroke, then compare calibration for all three carriages together. They home on their upper switches. The Frame chart shows the reachable radius at each height and marks the intended part height. The carriage speed ratio describes horizontal moves in the ideal linkage. The wizard blocks creation if the intended part exceeds the workspace modeled with both carriage limits. **Inverted linear delta, moving part** remains an analysis draft because it has no qualified firmware arm solution.

In **Head layout**, select the triangular plate before choosing the frame, or choose a moving-tool delta to switch to it. Drag the apex or enter the side length. The dashed boundary reserves a nominal 8 mm for hinges along each side. The centre dot shows the firmware motion datum. If you move a tool away from it, set the corresponding tool offset in your controller workflow. On linear delta, resizing keeps the effective tower radius and moves the physical tower pivots in the schematic.

Select **Rotary delta, moving tool** in **Frame** for three pivoting upper arms and a fixed table. Enter the base triangle, the vertical shoulder-to-wrist gap at Z zero, the arm lengths and the angle limits. Changing the head triangle moves the wrist hinges and changes reach. In **Travel**, set the Cartesian work spans, shared steps per degree and shared switch angle. During homing the tool rises until each shoulder reaches its switch, and the firmware uses those angles to set its position. The reach chart samples the ideal linkage at different work heights. Drive load and machine stiffness require measurements. The moving-part rotary variant requires a qualified firmware mapping.

Rotary delta homing uses 50 µs simulation windows to deliver the switches in order. The simulator handles each firmware report as it arrives. A full-travel homing can take about 15 minutes of wall time because the firmware's host timer processes grants on its own tick.

In **Frame**, open **Arm dimensions and stiffness inputs** to enter measured or supplier values. Rod diameter and hinge spacing enable sampled interference checks against the tool bodies. Rod section, axial modulus and hinge spacing enable arm-only lateral and yaw stiffness estimates at the centre, with the carriages locked. The estimate leaves unknown inputs visible. It does not account for bearings, the frame, cable clearance or loads during cutting. [MIT OpenCourseWare truss element](https://ocw.mit.edu/courses/res-2-002-finite-element-procedures-for-solids-and-structures-spring-2010/resources/lecture-8-1/)

For a virtual touch probe, add the spherical **3D touch probe** alongside the spindle and place it over a workpiece before probing. The generated board uses a separate probe input. With the pinned firmware, `G38.2 Z-10 F60` moves up to 10 mm down from the current point at 60 mm/min. A successful firmware reply ends in `:1]`. Simulation shows the probe result and contact position.

The review shows findings and the inputs behind them. A forceable finding stays acknowledged through a 5% change in each numerical input from the values you accepted. A larger change or a change to a choice used by the rule returns the finding with a reason. Older acknowledgements with no recorded baseline require an exact input match. Acknowledging a finding changes the review status while simulation and board compatibility continue to use the saved definition and configuration.

The wizard saves into the normal machine library. **Create machine and board** also creates a stopped board, generates its initial card files, and opens its configuration. Edit existing card files from the Board config page. The preview and capability estimates describe the model and its catalogue inputs. Physical clearances and machine ratings require independent measurements.

Use **Reopen in wizard** in the expert editor to return to the guided answers. On **Review**, expert edits keep their saved values by default. Choose **Use wizard value** on an individual row to restore its generated value or removal. Edits outside the wizard stay saved. If the machine changes during your review, **Reload saved revision** starts a draft from the current revision so you can review it again.

Use **Start wizard from this machine** on a saved expert definition to prepare a separate guided machine. The wizard fills answers it can infer, such as a recognized Cartesian topology and its travel spans, and lists the choices still to confirm. Saving creates a new entry and preserves the source machine.

On a guided machine, **Overview** shows the saved catalogue, tools with no simulation model, and the number of currently forced findings. Follow the count to **Compatibility** to review the saved wizard advice. **Force** keeps a warning visible and records acceptance of its current inputs. **Un-force** removes that acceptance. Expired acknowledgements stay visible when the relevant inputs change. Save or discard pending expert edits before changing an acknowledgement. These controls leave the board's files and running firmware process unchanged.

## Pages

| Page | What is edited |
| --- | --- |
| Overview | Name, description, capabilities, setup checklist, wizard provenance |
| Kinematics, Axes | Kinematic type and tree, axes, motors, endstops |
| Spindles, Lasers, Extruders, Heaters and fans | The devices and the pins that drive them |
| Probes and sensors, Tool changer, Grippers and outputs | Probes, tool mounts and slots, other outputs |
| Cameras, Fixtures | Camera placement and field of view, work holding |
| Stock | The workpiece of the running session |
| Tool library, Materials | Shared tool and material tables, with JSON export and import |
| Board config | The files on each board's card, generation and backups |
| Compatibility | Board file differences and saved wizard findings |
| Import and export | Definition files, bundles, templates |

## Tool changer

Start with the generic six-fork mill to test a host sequence. Under **Tool changer**, check which spindle the rack serves and which slots contain tools. Two pockets can hold cutters of the same type. Check the loaded pocket after each clamp, since the requested number alone cannot tell you which cutter moved.

The [fork coordinates and drawbar commands](tool-changes.md) apply to the table-mounted rack. Keep the rack on the moving table when changing the machine tree. A pocket layout in the designer does not guarantee a working exchange. The carousel, drawer, chain, turret and threaded collet mechanisms still need physical cycle tests.

## Board configuration

The compatibility check compares the definition with the files on the board's card. A finding can propose an edit of `config.ini`; it is shown before it is applied, the previous file is kept as a backup, and the board has to be restarted to load the change.

## Stock

The Stock page creates or resets the workpiece of a running session, which can be started with `--simulate <machine>` or by posting `{"kind":"live","machine_id":"<machine>"}` to `/api/v1/sessions`. The memory estimate works without a session. Stock is a box, a cylinder, a tube, an outline extruded along Z (its bounding box is moved to the stock origin), an empty build plate, a closed STL or OBJ mesh in millimetres (moved so that its bounding box starts at the stock origin), or a saved `.sbwp` workpiece, which brings its own material and pitch. Stock other than an empty plate or a saved workpiece can be turned about X, Y and Z. Tubes and turned cylinders approximate their round surfaces with polygons within 0.001 mm. See [Workpieces](workpieces.md).

## Not available yet

Camera preview images.
