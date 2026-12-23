"""Verify settled X sections through the two synthetic six-fork mill grooves."""

import argparse
import base64
import json
import math
from pathlib import Path


def surface(section):
    """Return the height of the highest occupied sample face at each table Y."""
    assert section["axis"] == "x" and section["coordinate_mm"] == 150
    assert section["exact"] and section["quality"] == "settled"
    assert math.isclose(section["spacing_mm"], 0.1)
    data = base64.b64decode(section["material_ids_b64"], validate=True)
    width = section["width"]
    assert len(data) == width * section["height"]
    origin = section["first_center_mm"]
    du, dv = section["step_u_mm"], section["step_v_mm"]
    heights = {}
    for index, material in enumerate(data):
        if not material:
            continue
        v, u = divmod(index, width)
        y, z = (origin[k] + u * du[k] + v * dv[k] for k in (1, 2))
        y = round(y, 6)
        heights[y] = max(heights.get(y, -math.inf), z + 0.05)
    return heights


def expected(y, ball, top):
    # Stock rays use [min, max) at the vertical walls (engine/ray_edit.rs).
    if -147.5 <= y < -144.5:
        return top - 1
    offset = abs(y + 154)
    if ball and offset < 2:
        return top + 1.5 - math.sqrt(2.5**2 - offset**2)
    return top


def swept_volume(slot, depth):
    """A 12 mm sweep plus the two semicircular ends of the plunge."""
    if slot == 3:
        return (12 * 3 + math.pi * 1.5**2) * depth
    radius = 2.5
    distance = radius - depth
    half_width = math.sqrt(radius**2 - distance**2)
    segment = radius**2 * math.acos(distance / radius) - distance * half_width
    cap = math.pi * depth**2 * (radius - depth / 3)
    return 12 * segment + cap


def verify(folder):
    previous = None
    removed = 0
    for slot in (3, 2):
        path = folder / f"section{slot}.json"
        section = json.loads(path.read_text())
        assert section["piece_id"] == "fork_stock"
        top = section["bounds_max_mm"][2]
        assert top in (4, 20)
        if previous:
            assert section["epoch"] == previous["epoch"]
            assert section["version"] > previous["version"]
        previous = section
        heights = surface(section)
        # Compare the entire interior, including uncut stock on both sides.
        points = sorted(y for y in heights if -159.5 <= y < -140.5)
        assert len(points) == 190 and all(math.isclose(b - a, 0.1) for a, b in zip(points, points[1:]))
        error, worst = max((abs(heights[y] - expected(y, slot == 2, top)), y) for y in points)
        stock = json.loads((folder / f"stats{slot}.json").read_text())["workpiece"]
        assert stock["version"] == section["version"] and stock["epoch"] == section["epoch"]
        volume = stock["milling_removed_mm3"] - removed
        removed += volume
        depth = heights[-150] - heights[-146 if slot == 3 else -154]
        reference = swept_volume(slot, depth)
        print(
            json.dumps(
                dict(
                    type="result",
                    path=str(path),
                    max_error_mm=error,
                    worst_y_mm=worst,
                    samples=len(points),
                    tolerance_mm=0.1,
                    depth_mm=depth,
                    removed_mm3=volume,
                    analytic_mm3=reference,
                    difference_mm3=volume - reference,
                )
            )
        )
        assert error <= 0.1 + 1e-6, (worst, heights[worst], expected(worst, slot == 2, top))
        # Bound the volume by sweeps one stock pitch above and below nominal.
        assert swept_volume(slot, 0.9) <= volume <= swept_volume(slot, 1.1), volume


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path)
    verify(parser.parse_args().folder)
