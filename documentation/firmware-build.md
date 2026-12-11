# Building the firmware

smoothie-bench runs the real SmoothieV2 firmware compiled for x86-64. It is built from pinned inputs, on the remote build host, never on your machine.

## Prerequisites

- `git`, `python3` and the `ni-build` dispatcher with access to the build host (all compilation runs there).
- A scratch folder on the build disk, for example `/media/arthur/build/<your folder>`.

## Commands

All commands are subcommands of `smoothie-bench-cli`:

| Command | What it does |
| --- | --- |
| `firmware-fetch` | Clones SmoothieV2 and FreeRTOS-Kernel into `third_party/` and checks out the commits in `firmware.lock`. |
| `firmware-build --scratch <folder>` | Stages the sources (`firmware/tools/stage_v2_build.py`), compiles on the build host through ni-build and writes `out/firmware/smoothie-bench-firmware` and `out/firmware/build.json`. |
| `firmware-verify` | Checks the clones are at the pinned commits and unmodified, that `firmware.lock` digests match the repository (`closure.txt`, build recipe, `provenance.json`) and the build record, and that the binary digest matches the lock. A mismatch names the field. |
| `firmware-info` | Prints the pins and the last build record. |

Typical walkthrough: `firmware-fetch`, then `firmware-build --scratch <folder>`, then `firmware-verify`.

The build recipe fixes the compiler's build-date macros and remaps the build job's absolute path in debug information. Separate jobs using the same inputs and toolchain produce the same binary digest.

## What `firmware.lock` pins and why

- The two git repositories (URL and commit), so every build reads the same upstream sources.
- `inputs.closure_sha256`: the list of files the compiler really reads (`firmware/closure.txt`, derived from the build's dependency files by `scripts/derive-closure.py`).
- `inputs.recipe_sha256`: the build script and `Makefile.v2`.
- `inputs.copied_sha256`: `firmware/provenance.json`, the record of every file copied from smoothie-server, lib-smoothie and smoothie-sim.
- `smoothiev2.staged_inventory_sha256`: the staged file inventory the build compiled.
- `gate`: the binary digest, toolchain and boot check of the build that last passed the gate.

## Moving a pin

A pin moves only as its own step: change the commit in `firmware.lock`, run `firmware-fetch` and `firmware-build`, re-derive the closure (`scripts/derive-closure.py --write`), refresh provenance (`scripts/check-provenance.py --update`), run the fleet gate, then update the digests and gate section. The server refuses to start a board with a firmware whose build record does not match `firmware.lock`. For development only, `smoothie-bench --allow-unpinned-firmware` starts it anyway; the CLI has no such flag.

## Build record

`out/firmware/build.json` holds the SmoothieV2 commit, the binary digest, the toolchain text, the ni-build job id and the staged inventory digest.

Origin of the copied files: see `NOTICE.md` and `firmware/provenance.json`.
