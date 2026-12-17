# Control screens

A machine's front panel can carry a touch "control screen". In the workshop room or on the simulation page, click it and the real
[smoothie-control](https://github.com/Smoothieware) web app opens in a dock on the right of the window while the machine stays centred in what is left.
The screen talks to the machine's simulated board over the board's own WebSocket port, exactly as a physical panel or a browser tab on the network would,
so a jog or home pressed on the screen moves the simulated machine.

## Using it

- Click the screen on the panel (the cursor turns into a pointer over it). Click a panel button to press it: the power button switches the machine on or off.
- The dock header shows `connecting` until the board answers and `connected` after. A board takes a while to bring its network up after power-on; the screen keeps retrying by itself.
- The pop-out icon opens the same screen in its own browser tab. Esc or the close button closes the dock.
- Panel buttons: fan, bed and pause switch the matching output (`M106`/`M107`, `M140`, `!` hold and `~` resume) on the board; other buttons say they have no function on the simulated board.
- Press C to open the focused machine's screen or close the dock. Without a focused machine, C reopens the last dock. Keyboard shortcuts stay out of text fields.
- Drag the left edge to resize. You can also focus the edge and use the left and right arrows. Double click the grip or press Home to reset the width. The browser stores a width for each machine and remembers the last open workshop screen.
- Check the bezel for the connection state. A simulation hold includes the reason when available. Switch to another machine by clicking its panel. These changes still need a live check.
- The interface shown follows the machine: printer, laser, plotter, CNC or universal.

## Installing the screen software

The bench serves a staged build of smoothie-control under `/control/`. Stage it with `tools/stage_control.sh` (builds through ni-build, needs the smoothie-control
checkout beside this repository). It writes `third_party/smoothie-control-dist/`, which the server finds by itself (or set `BENCH_CONTROL_DIR`). When it is missing, the dock
says so and gives the command.

## How it works

The dock is an iframe of `/control/?embed=1&display=…&interface=…&ws=ws://127.0.0.1:PORT/command&axes=XYZ&outputs=…`. The embed mode of smoothie-control starts the chosen
interface set, builds the board profile (axes, outputs and documented capabilities) from those parameters, connects, keeps reconnecting, and tells the dock how the link is doing.
Nothing of smoothie-control is reimplemented: the dock only runs its web build.

## Live screen on the machine

The screen on the 3D panel of a powered machine is live: the workshop keeps one hidden smoothie-control page for the machine you are looking at (the selected, powered machine), connected to that machine's board, and draws its picture on the panel when the page changed, at most twice a second. Until the board runs, the panel shows a static home-screen picture. Clicking the screen still opens the full interface in the dock.
