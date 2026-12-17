"""Keep the control-mount test's dimensions in sync with all machine families.

The remote UI job receives tools/, ui/ and shared-types/ only.
"""
import argparse
import json
from pathlib import Path
import tomllib

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("--update", action="store_true", help="regenerate the UI fixture")
args = parser.parse_args()
root = Path(__file__).resolve().parents[1]
source = root / "crates/bench_workshop/catalogue/machines.toml"
fixture = root / "tools/mock_server/fixtures/machine_sizes.json"
families = tomllib.loads(source.read_text())["family"]
machines = [{"id": row["id"], "size": row["size_mm"]} for row in families if row["kind"] == "machine"]
if args.update:
    fixture.write_text("[\n" + ",\n".join("  " + json.dumps(row) for row in machines) + "\n]\n")
ok = fixture.is_file() and json.loads(fixture.read_text()) == machines
print(json.dumps({"type": "result" if ok else "error", "fixture": str(fixture), "machines": len(machines),
                  "ok": ok, "repair": None if ok else "python3 scripts/check-machine-sizes.py --update"}))
raise SystemExit(0 if ok else 1)
