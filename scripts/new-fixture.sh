#!/usr/bin/env bash
# Usage: new-fixture.sh NAME   Creates fixtures/NAME with a README stub (extended by later phases).
set -euo pipefail
d="$(dirname "$0")/../fixtures/$1"; mkdir -p "$d"; printf "# %s\n" "$1" > "$d/README.md"
