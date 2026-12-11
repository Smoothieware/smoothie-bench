# Recordings, replay and the ingest layer

smoothie-bench reads what a simulated board does through one layer, `bench_ingest`. It decodes the firmware's record
stream into typed events, can record that stream to a file, and can replay a file to get the same events again.

## What the layer does

- One reader per board takes packets from the record channel and one decoder thread turns them into events (steps,
  pin changes, duty, temperatures, state keyframes, pacing reports, tool and input changes).
- Every keyframe the firmware sends is compared with the totals the decoder computed itself. A mismatch is reported as a
  diverged keyframe, never hidden.
- When the firmware says records were dropped, the layer asks it to announce itself again (HELLO) so the declarations
  are known again, and pace grants go back to the board through the return writer.
- Events of several boards are merged by simulated time, up to the slowest board's watermark.

## The `.sbrec` file

A recording starts with the magic `SBREC`, a version and a JSON header (machine, bench version, note), then entries
(firmware packets, packets sent to the firmware, input source-event positions, generation start and end, operator markers, notes, checkpoints and hold annotations) and a footer
index. A file cut off in the middle (a crash) is still read up to its last whole entry and reported as truncated.
Files compressed with zstd are detected by their magic and read transparently.

The playback timeline places a hold at its simulated timestamp and gives its duration in elapsed wall time.
Replay preserves the original measurements. A hold that was still active when recording stopped is shown with
the elapsed time observed at the cutoff. If only the start survived a crash, the timeline marks the interruption
with wall time unavailable. Older recordings without hold annotations still replay their firmware records.


## Commands

```
smoothie-bench-cli record-inspect FILE [--events] [--limit N]   header, counts, generations, truncation, footer
smoothie-bench-cli record-log FILE [--out PATH]                 step-resolution log
smoothie-bench-cli replay FILE [--mode fast|realtime|stepped]   summary: counts, keyframes, event hash
smoothie-bench-cli hash FILE                                    only the event hash
smoothie-bench-cli record-compress FILE [--out PATH]            zstd
smoothie-bench-cli convert RAWREC SBREC                         old fixture format to .sbrec
```

Exit codes: 0 success, 1 recoverable problem (for example a truncated file), 2 usage error, 3 unreadable file.

## Determinism

The event hash covers the decoded events in order. Replaying the same file in any mode (fast, realtime, stepped) gives
the same hash. A recording marked lossy (the recorder fell behind) cannot be used as a determinism reference.

### Verify recorded input answers

Run the simulator's offline verifier on a completed, lossless bench recording with captured input answers.

```sh
smoothie-bench-sim verify-inputs mill_test_1.sbrec --data-dir bench-data --stock initial-stock.json
```

Use the data directory with the same tool and material definitions and fixture meshes. Pass the same initial workpiece creation JSON with `--stock` for a stock probe. Omit it for a fixed setter on an empty table. Begin the recording before the probe cycle, with the probe clear. The recording embeds the machine definition and starting motion state. Workpiece edits from before the recording, manual input overrides and conditioning from past contacts are outside the verifier's reconstruction.

The verifier compares electrical transitions by generation, board and pin. Recordings made with the ordered return channel also verify each board generation’s order across pins and retain a source event for each transition in the packet. It ignores writes that reassert the same level. Each recomputed transition must match the recorded level and effective time to within 1 µs. For transitions with a captured source event, the verifier also requires the same firmware board, generation and decoded event ordinal consumed by the simulator. A checkpoint preserves the ordinal when a recording starts mid-generation. Older recordings and writes without a source event use the decoded return-packet position as an upper bound. Use `--strict-packet-position` to compare the exact packet position in captures with controlled decoder read-ahead. For held homing edges, the verifier compares the exact held firmware event that released the edge and checks that the return packet follows that event. Keep the same probe pacing mode throughout the capture because verification uses the mode recorded at its start. Pacing grants are excluded. Exit status 1 reports `ANSWER_MISMATCH` for pin differences or `ANSWER_ORDER_MISMATCH` when the board's edge order differs. Exit status 2 indicates a reference the verifier could not use, including recordings made before input-answer capture.

To check held homing edges, start recording before homing and stop after the firmware reports completion, before jogging off the switches. For a recording that includes the later jog, verify it without `--strict-packet-position`. The usual check still compares the switch releases against their source events and simulated times. How many records the live decoder read before the return write can vary.

The recording keeps application and first-read observations emitted by compatible firmware. In the decoded events export, `InputObservation` carries the pin, level, firmware-generation command identifier, modelled effective time and observed hardware timer time. Application and first-read observations for the same command share its identifier. An operator's release to firmware idle is stored as level 2 with an application receipt. Like a manual force, it is outside motion-based recomputation. The verifier counts the observations and checks their chronological consistency. The firmware's pin reads are evidence from the original run.

On firmware restart, the replacement receives each input's current level before motion resumes. Outstanding transitions belong to the stopped generation. Its recording entries may show writes with no corresponding observation if the firmware stopped before applying or reading them. The recording marks the replacement generation before recording its first return packet.

The verifier carries the last physical pin level across firmware generations. A reassertion of the same level is present in the recording and does not add a transition to the verification count. Subsequent level changes must still match the generation, simulated time and source event.

## Fixtures

`fixtures/streams/` holds seven real-firmware captures. `fixtures/expected/fw_*.events.json` holds the reviewed event
counts, keyframe verdicts and hash of each; the test `expected_events_match_the_reviewed_files` compares them. After a
reviewed decoder change, print the new values through ni-build and rewrite the files with
`scripts/refresh-event-expectations.sh LOGFILE`.

## Recording a running session

The Recordings page of the web interface does all of the following except starting a replay.

Use **Start recording** and **Stop recording** in the Simulation transport to record the
selected live session. Stopped recordings appear on the Recordings page. Replay sessions
cannot be recorded.

```text
POST /api/v1/sessions/{id}/recording   {"action": "start", "name": "mill_test_1"}
GET  /api/v1/sessions/{id}/recording   whether it is recording, with records and bytes so far
POST /api/v1/sessions/{id}/recording   {"action": "stop"}
```

`name` is optional (letters, digits, `_`, `.`, `-`); without it the name is the time and the machine. A recording may start while the board is already running: it begins with the board's current declarations and state. Restarting the simulator ends the recording; the file is kept.

Each recorded firmware generation includes the `config.ini` and `simulation.ini` texts and
SHA-256 hashes captured from the board's card at launch. Restarting the firmware during a
recording adds another generation. A later card edit only appears in a recording after the
firmware starts with that edit.

If the recording writer falls behind, the simulation keeps running. The session reports a
`recording.lossy` warning and the completed file is marked lossy.

Files are in `recordings/` in the data folder.

| Route | Does |
|---|---|
| `GET /api/v1/recordings` | lists recordings, marking truncated or lossy ones |
| `GET /api/v1/recordings/{id}` | header, machine definition, board card files, markers |
| `PATCH /api/v1/recordings/{id}` | renames (`{"name": "..."}`) |
| `GET /api/v1/recordings/{id}/download` | the `.sbrec` file |
| `GET /api/v1/recordings/{id}/events.jsonl` | decoded events, one JSON object per line |
| `POST /api/v1/recordings?name=...` | uploads a `.sbrec` file sent as the request body |
| `DELETE /api/v1/recordings/{id}` | deletes it |

## Markers

While a session records, type a text beside the recording button and press **Add marker**, or send
`POST /api/v1/sessions/{id}/recording` with `{"action": "marker", "label": "first cut"}`. The recording's
details list its markers; **Replay from here** starts a replay and moves it to the marker's simulated time.

## Replay a recording through the API

Send `POST /api/v1/sessions` with `{"kind":"replay","recording_id":"mill_test_1","speed":1.0}`.
The simulator uses the embedded machine definition. Include `machine_id` to use a definition from the
current library. The replay has its own simulator and journal. Renaming the library recording does
not interrupt an active replay or prevent a simulator restart. Stop the replay with
`DELETE /api/v1/sessions/{id}` using the returned replay ID. Send `POST /api/v1/sessions/{id}/playback` with `is_paused`, a numeric
`speed` between 0.1 and 100, or both to control a running replay.

`GET /api/v1/sessions/{id}/stream` shows each board's generation, declarations, drop count and
receive times. Live and replay rates use successive simulator reports and measure activity per
wall second. Replay counts bytes from captured firmware packets as playback consumes their
events. A rate is `null` until two samples from the same generation and playback position
series are available. Seeking starts a new series.

## Record every session automatically

Put this in the configuration file (`~/.config/smoothie-bench/smoothie-bench.toml`, or the file given with `--config`):

```toml
[recorder]
auto_start = true
```

The setting can also be changed while the server runs, which saves the file:

```sh
curl -X PATCH -H 'content-type: application/json' -d '{"recorder":{"auto_start":true}}' http://127.0.0.1:<port>/api/v1/settings
```

The environment variable `SMOOTHIE_BENCH__RECORDER__AUTO_START` overrides the file. A change
applies to live sessions started afterwards. The recorder opens before the first firmware board
attaches, so it captures the board's startup packets.

The session API can run up to four replays at once. Deleting a replay frees its slot and leaves
the source recording in the library.

During replay, the Simulation speed selector offers paced rates from 0.1× to 100× and a
**Maximum** setting. Send `{"speed":"max"}` to `POST /api/v1/sessions/{id}/playback` for
the same setting through the API. The simulator keeps the selected speed during recovery.

While paused, send `{"step":{"events":500}}` or `{"step":{"sim_time_us":100000}}` to the
playback endpoint. A time step consumes events through the target and the reported position
remains at the last event consumed. Playback stays paused after either step.

Select a replay on the Simulation page and use **Replay position** to move through the recording. The same operation is available through `POST /api/v1/sessions/{id}/playback` with `{"seek_sim_time_us":29000000}`. Seeking rebuilds the state through the requested time from the beginning of the recording and pauses at the rebuilt position. The session journal retains the sought position and the selected playback speed across simulator recovery.

The Simulation timeline shows event density in live and replay sessions. Hover over a marker to
read its warning, tool change or board restart, or over a shaded interval to read its hold cause.
Open **Timeline markers** to read the same references and times with the keyboard.

In the interface, open a recording on the Recordings page and press "Replay" to start a replay session. A recording without a machine definition first asks for the machine to replay on.
