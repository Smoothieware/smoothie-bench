# Board emulation

smoothie-bench runs the real SmoothieV2 firmware compiled for x86-64 as one process per board. No virtual network interfaces, TAP devices or bridges are created: each firmware has a private user-space network (libslirp) and the bench redirects host TCP ports to it.

## What runs

- **Main process**: owns the fleet, SD cards, port redirects and the record channel to each board.
- **Firmware process, one per board**: confined with Landlock (reports a warning when the kernel cannot), with its SD folder as its only writable storage.
- **Simulator process, one per machine**: reads its boards' records, updates the machine model and sends grants and input overrides back to the boards.
- **Record channel**: a `SOCK_SEQPACKET` socket pair per board. The firmware sends records (HELLO, steps, pins, duty changes, pacing reports); the bench answers with time grants and input overrides.

## Live input overrides

`GET /api/v1/sessions/{session}/inputs` lists the physical pins driven by the machine model and reports their electrical level and source. Use `PUT /api/v1/sessions/{session}/inputs/{board}/{pin}` with a JSON body such as `{"level":1}` to force a readable pin. The machine reports a warning while the override is active. Send `PUT` to the pin's `/firmware_idle` subresource to let the board apply its configured idle level. The input reports `"source":"firmware"` and `"level":null` while the board owns it. Send `DELETE` to the pin to resume geometry-driven control. Replay sessions reject changes to input ownership.

Subscribe to the session's `inputs` WebSocket topic for the current electrical levels and each subsequent input write or release in order. The simulator keeps the latest 128 changes, including short pulses between snapshots. If a client falls behind, an `input_gap` frame reports how many transitions were missed before delivery continues. A simulator restart, replay seek or definition reload reports a gap with an unknown count and sends the new state. Reconnecting starts with a fresh current state.

During a normal board stop, the simulator drains pending input writes and returns each forced pin to firmware idle. It waits up to 1.5 seconds for the current firmware generation to confirm application before the server stops the board process. The board can still stop if the channel closes or the receipt times out. In that case the server reports the release as unconfirmed. A recording captures the final writes and any receipt. The strict input verifier rejects a recorded stop whose receipt is missing. Firmware module reads are reported separately.

On the pinned SmoothieV2 firmware, homing approaches and backoffs announce each move before it starts. Near a virtual switch, the simulator advances in grants of up to 50 µs and delivers the switch change at a held ceiling before granting more time. SmoothieV2 still samples homing inputs every 10 ms. With firmware debounce disabled, the physical stopping position can therefore differ from the switch position by one poll interval of travel, one grant window and one motor step. The reported firmware coordinate uses its homing offset.

The simulator can use longer grants away from a switch on a compatible Cartesian or CoreXY drive, and on vertical moves toward linear-delta tower switches. Uncertified kinematics use the smaller grant throughout. Firmware debounce adds a separate delay, rounded up to 10 ms samples. For example, `common.debounce_ms = 13` in the board's `[endstops]` section adds two sampling intervals after the initial active read.

Compatible firmware reports the sample count with each homing move. The simulator uses that count and the announced feed to allow the expected travel beyond a pressed switch. Travel that exceeds the allowance still raises a warning.

Run `$H` over the firmware console for a board configured in GRBL mode, or `G28` in Smoothie mode. Strict input replay verifies the exact held firmware event that released each captured homing edge.

To reproduce a hidden start pose, set `seeded_actuator_positions = { seed = 7, ranges = [[0, 2.0, 4.0]] }` under `[power_on]` in the machine definition. The range is in actuator units. Unlisted actuators keep their configured starts. Restarting the firmware preserves the current mechanical pose.

## Data directory layout

The fleet root must be a private directory (mode 0700):

```
<fleet root>/board0/board.toml      board definition
<fleet root>/board0/sd/config.ini   config in the SD working folder
<fleet root>/board0/sd.img          FAT32 image, present in image mode
<fleet root>/board0/state/          per-board state
<fleet root>/board1/...
```

With folder backing, the firmware reads and writes the SD folder directly. With image backing, the bench runs the board from a working folder and writes changes back to the FAT32 image periodically and at clean shutdown. At startup it recovers a newer working copy left by an interrupted run.

The API streams SD image downloads in their original FAT32 format even when the client offers HTTP compression.

In the interface, a board's SD card tab switches a stopped board between folder and image (convert, attach, download, back to folder), lists and uploads files (including drag and drop), and reads or edits small text files. config.ini is edited on its own tab.

## Offline SD images

Pack an existing SD card folder into a new FAT32 image or extract an image into a new folder.

```sh
smoothie-bench-cli sd create --size-mib 64 --from ./card-files --image ./card.img
smoothie-bench-cli sd extract --image ./card.img --to ./restored-card
```

The output paths must be new. Keep the output image outside the source folder so it cannot be included in itself.

## Board configuration

`board.toml` stores the board ID, machine ID, display name, SD backing, port map, optional MAC address and autostart setting.

`config.ini` is the Smoothie config; set `[network] enable = true`. `simulation.ini` accepts only a `[thermal]` section. Modules the emulation does not support (lathe, els, drilling cycles, display drivers, mpg, dro, button box) are rejected by `bench_config::module_support` with a stable warning code.

In **Settings**, enable **Hold on a blocking compatibility finding** to hold a new live session
when the board configuration conflicts with its machine definition. The setting is saved as
`strict_compatibility = true` under `[session]` in the bench configuration. The firmware
HTTP interface remains available while simulated time waits. Correct the card configuration
and restart the board to release the hold. The session compatibility endpoint lists findings per
board. Acknowledging a warning there also applies to the board's compatibility report.

## Ports

For board number N, the default host ports are 9014+2N for HTTP and 9015+2N for WebSocket. Change the bind address and host ports in the board's Ports tab.

## Restart and crash behavior

A firmware process that exits is restarted up to a limit per time window, then reported as a crash loop. A crashed or killed child never leaves orphans (parent-death signal and process groups). The restarted process gets a new record channel: input commands still queued for the old one are discarded, and the currently active input overrides are sent again.

If a simulator process exits, the bench starts a replacement and reconnects it to the running firmware. The firmware can advance only as far as its last grant while the simulator is unavailable.

## Pacing

The bench is the clock master and grants simulated time. When it cannot keep up (the record ring is 75 % full), the firmware's hardware timer stops until more time is granted; there are no Hold/Resume messages.

Live playback runs from 0.1× to 1× wall-clock speed. The firmware timer and the simulator's grant policy both enforce the live cap. Recorded replay can run faster.

To advance a paused live session by 100 ms, send `{"step":{"sim_time_us":100000}}` to `POST /api/v1/sessions/{id}/playback`. The simulator accepts the request after every board has reached its previous grant limit. Each board stops at its new limit and the session stays paused. Stepping by event count is available in replay.

## Stop the server

Press Ctrl+C or send `SIGTERM` for a graceful shutdown. The server stops accepting connections and gives active HTTP requests up to two seconds to drain. Connected API WebSocket clients receive close code `1001` (`server_shutdown`), including clients that have yet to send `hello`.

The simulator stops granting time, releases board inputs, and drains firmware data while the board stops. The simulator then finishes its journal and closes any active recording. The server stops the renderer last.

To enable shutdown through the API, set `api.allow_shutdown_endpoint = true` in the server configuration before starting the server. `POST /api/v1/server/shutdown` returns `202 Accepted` and starts the same shutdown. The route is absent by default. `shutdown.board_ms` and `shutdown.simulator_ms` define how long each firmware or simulator process has to stop before the server kills it. They default to 3000 ms and 5000 ms. The settings endpoint shows the effective values and their sources.

Another termination signal during shutdown skips the remaining deadlines, kills the server's children, and exits with status `130`. The data directory lock prevents a second server from using the same data while the first one runs.

A clean firmware exit updates `fleet/<board>/state/clean-stop` with the generation, wall time, and observed exit status after SD image write-back. A forced exit leaves the last clean marker intact. A live simulator writes `journals/<machine>/checkpoint-final.sbck` after synchronizing its journal. The checkpoint records the final snapshot, operation count, and journal offset. Startup rebuilds the machine and stock from the journal, including after a forced exit that left no new checkpoint.

## Server metrics

Fetch `GET /api/v1/metrics` for JSON or add `?format=prometheus` for Prometheus text.

| Metric | Measurement |
|---|---|
| `bench_records_total{board}` | Decoded wire records from live firmware. The board counter keeps observed totals across firmware and simulator restarts and session removal. `/sessions/{id}/stream` instead reports wire records for the current firmware generation. |
| `bench_records_dropped_total{board}` | Capture-ring losses reported by live firmware and pending records evicted by the simulator. The session-labelled series remains available. |
| `bench_pace_held_seconds_total{session,cause}` | Wall time spent in the Held state with that cause active. Overlapping causes accrue time concurrently. A resumed session keeps its elapsed total until it is removed. |
| `bench_tiles_by_level{session,level}` | Published engine tiles in the three ray sets, counted by signed level. A scrape skips this family for a session while its shared directory is unstable or unavailable. |
| `bench_refine_jobs{session}` | Queued and running workpiece refinement jobs, including the precision-window worker. |
| `bench_ws_dropped_messages_total{topic}` | Outbound subscription messages discarded from full queues and known losses from topic buffers, such as a quantified input history gap. An unknown history reset does not add a number. |

The simulator publishes cumulative samples about every 250 ms. A hard crash can lose activity after the last received sample. Replay does not contribute to live board wire counts. Renderer job metrics require completed render-job reports and are currently absent.

## Known limits

- Pacing stops the hardware timer, not the operating-system tick: periodic reports and network timeouts continue while a board is held.
- A paced board is frozen at simulated time 0 until the first grant.

## Checking it

- `smoothie-bench-cli board-smoke --firmware <binary> --root <fleet root> --http-port P --ws-port Q` boots one board whose `config.ini` already exists.
- `smoothie-bench-cli fleet-check --firmware <binary> --root <fleet root> --boards N --port-base P --wait SECONDS` writes the configs, boots N boards and reports whether each answers HTTP.

The Boards page lists each board address with a copy button and, for web addresses, an "open" link. "How the board addresses work" on that page, the ports card and the first-run flow explains the forwarding.

## What a board restart does to the workpiece

The setting `session.on_board_restart` (settings page, or `PATCH /api/v1/settings`) applies to live sessions started after the change:

- `keep_workpiece` (default): the part stays in the machine.
- `reset_workpiece`: the initial stock is restored.
- `ask`: the part is kept and the session state reports `is_answer_required`. The interface shows a banner; `POST /api/v1/sessions/{id}/keep_workpiece` keeps the part and `POST /api/v1/sessions/{id}/reset` restores the stock.
