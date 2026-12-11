#!/usr/bin/env bash
# Usage: check-layers.sh   Asserts the crate dependency rules of spec 00 section 0.5.
set -euo pipefail
cd "$(dirname "$0")/.."
exec bun scripts/check-layers.ts
