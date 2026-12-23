"""Use the single-rail example as a pinned STEP part in a mixed assembly."""
import argparse
from hashlib import sha256
import json
from pathlib import Path


def prepare(rail, destination):
    data = rail.read_bytes()
    pin = sha256(data).hexdigest()
    destination.mkdir()
    models = destination / 'models'
    models.mkdir()
    (models / (pin + '.step')).write_bytes(data)
    recipe = destination / 'geometry.toml'
    recipe.write_text(f'''schema_version = 1

[[parts]]
id = "guide"
operation = "import_step"
sha256 = "{pin}"

[[parts]]
id = "plate"
operation = "box"
size = [40, 30, 5]

[[occurrences]]
id = "rail"
part = "guide"
link = "frame"

[[occurrences]]
id = "carriage"
part = "plate"
link = "slide"
translation = [0, 40, 12.5]
''')
    return recipe


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('rail', type=Path)
    parser.add_argument('destination', type=Path)
    args = parser.parse_args()
    print(json.dumps(dict(type='artifact', path=str(prepare(args.rail, args.destination)))))
