"""Parts library for the machine models: every function returns visuals (the `visual` entries of a tree link), all in
millimetres in the machine frame at joint value zero (+x right, +y back, +z up). Colours are linear RGBA."""
import math

ALU = (0.55, 0.57, 0.60)
ALU_DARK = (0.30, 0.31, 0.34)
BLACK = (0.015, 0.015, 0.018)
CHARCOAL = (0.05, 0.055, 0.065)
STEEL = (0.68, 0.70, 0.73)
BRASS = (0.62, 0.42, 0.10)
COPPER = (0.70, 0.28, 0.12)
RED = (0.55, 0.02, 0.02)
ORANGE = (0.80, 0.22, 0.02)
GREEN_PCB = (0.01, 0.16, 0.06)
BLUE = (0.03, 0.12, 0.50)
YELLOW = (0.85, 0.55, 0.02)
WHITE = (0.80, 0.80, 0.78)
GLASS = (0.45, 0.60, 0.75, 0.13)
MDF = (0.35, 0.22, 0.11)
PEI = (0.42, 0.28, 0.04)

AXES = {"x": (1, 0, 0), "y": (0, 1, 0), "z": (0, 0, 1)}


def visual(shape, at, color, rot=(0, 0, 0), tag=None):
    rgba = list(color) + ([1.0] if len(color) == 3 else [])
    out = {"shape": shape, "offset": {"translation": [round(v, 3) for v in at]}, "color": [round(v, 3) for v in rgba]}
    if any(rot):
        out["offset"]["rotation_euler_deg"] = [round(v, 3) for v in rot]
    if tag:
        out["material_name"] = tag
    return out


def box(size, at, color, rot=(0, 0, 0), tag=None):
    return [visual({"box": {"size": [round(v, 3) for v in size]}}, at, color, rot, tag)]


def cyl(radius, height, at, color, axis="z", tag=None, rot=None):
    if rot is None:
        rot = {"z": (0, 0, 0), "x": (0, 90, 0), "y": (-90, 0, 0)}[axis]
    return [visual({"cylinder": {"radius": round(radius, 3), "height": round(height, 3)}}, at, color, rot, tag)]


def ball(radius, at, color, tag=None):
    return [visual({"sphere": {"radius": round(radius, 3)}}, at, color, tag=tag)]


def prism(side, height, at, color, rot=(0, 0, 0)):
    return [visual({"triangle_prism": {"side": side, "height": height}}, at, color, rot)]


def move(at, axis, distance):
    return tuple(c + AXES[axis][i] * distance for i, c in enumerate(at))


def along(axis, length, across, deep):
    """Box size for a bar of `length` along `axis` with cross-section `across` x `deep`."""
    return {"x": (length, across, deep), "y": (across, length, deep), "z": (across, deep, length)}[axis]


def extrusion(axis, length, at, section=(20, 20), color=ALU_DARK):
    """Slotted aluminium profile with dark slots on its four long faces and end caps."""
    a, b = section
    out = box(along(axis, length, a, b), at, color)
    others = [n for n in "xyz" if n != axis]
    sizes = dict(zip(others, (a, b)))
    for n in others:
        other = others[1] if n == others[0] else others[0]
        for side in (-1, 1):
            size = {axis: length - 2, n: 0.4, other: sizes[other] * 0.28}
            out += box(tuple(size[k] for k in "xyz"), move(at, n, side * (sizes[n] / 2 + 0.1)), BLACK)
    for side in (-1, 1):
        out += box(along(axis, 3, a + 1, b + 1), move(at, axis, side * (length / 2 + 1.5)), BLACK)
    return out


def rail(axis, length, at, face="z", width=12):
    """Linear rail lying on `face`, with its screw holes."""
    size = {axis: length, face: 8}
    third = next(n for n in "xyz" if n not in (axis, face))
    size[third] = width
    out = box(tuple(size[k] for k in "xyz"), at, STEEL)
    count = max(2, int(length // 60))
    for i in range(count):
        offset = -length / 2 + (i + 0.5) * length / count
        out += cyl(width * 0.2, 0.6, move(move(at, axis, offset), face, 4.2), BLACK, axis=face)
    return out


def rail_carriage(axis, at, face="z", width=27, length=34):
    size = {axis: length, face: 12}
    third = next(n for n in "xyz" if n not in (axis, face))
    size[third] = width
    out = box(tuple(size[k] for k in "xyz"), move(at, face, 3), STEEL)
    for side in (-1, 1):
        cap = dict(size)
        cap[axis] = 4
        cap[face] = 13
        out += box(tuple(cap[k] for k in "xyz"), move(move(at, face, 3), axis, side * (length / 2 + 1)), RED)
    return out


def motor(at, shaft="z", direction=1, size=42, length=40, pulley=True):
    """NEMA stepper: `at` is the centre of its front face, the shaft leaves along `direction` of `shaft`."""
    body_at = move(at, shaft, -direction * length / 2)
    out = box(along(shaft, length, size, size), body_at, BLACK)
    out += box(along(shaft, length * 0.45, size + 0.6, size + 0.6), body_at, CHARCOAL)
    out += box(along(shaft, 5, size + 0.4, size + 0.4), move(at, shaft, -direction * 2.5), ALU)
    out += cyl(size * 0.27, 2.5, move(at, shaft, direction * 1.2), ALU, axis=shaft)
    out += cyl(2.5, 24, move(at, shaft, direction * 12), STEEL, axis=shaft)
    if pulley:
        out += cyl(7.5, 9, move(at, shaft, direction * 16), STEEL, axis=shaft)
        out += cyl(10, 1.2, move(at, shaft, direction * 11), STEEL, axis=shaft)
        out += cyl(10, 1.2, move(at, shaft, direction * 21), STEEL, axis=shaft)
    # connector and cable lead at the back
    out += box(along(shaft, 8, 16, 10), move(move(at, shaft, -direction * (length + 3)), "z" if shaft != "z" else "x", -size * 0.2), WHITE)
    return out


def idler(at, axis="z", radius=9, width=9):
    out = cyl(radius * 0.7, width, at, STEEL, axis=axis)
    for side in (-1, 1):
        out += cyl(radius, 1.2, move(at, axis, side * width / 2), ALU, axis=axis)
    out += cyl(2.5, width + 8, at, BLACK, axis=axis)
    return out


def belt(points, width=6, thickness=1.6, color=BLACK, closed=False, plane="z"):
    """A toothed belt along a polyline lying in the plane normal to `plane`."""
    out = []
    pairs = list(zip(points, points[1:])) + ([(points[-1], points[0])] if closed else [])
    for a, b in pairs:
        delta = [b[i] - a[i] for i in range(3)]
        length = math.sqrt(sum(v * v for v in delta))
        if length < 0.5:
            continue
        mid = [(a[i] + b[i]) / 2 for i in range(3)]
        if plane == "z":
            if abs(delta[2]) > abs(delta[0]) + abs(delta[1]):
                out += box((thickness, width, length), mid, color)
            else:
                out += box((length, thickness, width), mid, color, rot=(0, 0, math.degrees(math.atan2(delta[1], delta[0]))))
        elif plane == "x":
            out += box((width, length, thickness), mid, color, rot=(math.degrees(math.atan2(delta[2], delta[1])), 0, 0))
        else:
            out += box((length, width, thickness), mid, color, rot=(0, -math.degrees(math.atan2(delta[2], delta[0])), 0))
    return out


def lead_screw(axis, length, at, radius=4, tag=None):
    """A trapezoidal screw with thread ridges (the ridge discs make rotation visible)."""
    out = cyl(radius, length, at, STEEL, axis=axis)
    count = min(int(length // 8), 40)  # capped: the definition must fit one control message
    for i in range(count):
        offset = -length / 2 + (i + 0.5) * length / count
        out += cyl(radius + 0.9, 1.4, move(at, axis, offset), ALU, axis=axis)
    return out


def coupler(axis, at):
    return cyl(8, 24, at, ALU, axis=axis) + cyl(8.6, 3, move(at, axis, 7), BLACK, axis=axis) + cyl(8.6, 3, move(at, axis, -7), BLACK, axis=axis)


def bearing_block(at, axis="z", size=26):
    return box(along(axis, 10, size, size), at, ALU) + cyl(8, 11, at, STEEL, axis=axis) + cyl(4, 11.6, at, BLACK, axis=axis)


def switch(at, axis="x"):
    """A microswitch endstop on a small carrier board."""
    return (box(along(axis, 20, 6, 10), at, BLACK) + box((14, 1.4, 14), move(at, "z", -4), GREEN_PCB)
            + box(along(axis, 17, 1, 0.8), move(at, "z", 6), STEEL, rot=(0, 0, 0)) + ball(2, move(move(at, "z", 6.5), axis, 7), RED))


def cable_chain(points, link=14, width=18, height=10):
    """Drag chain following a polyline, one segment per link."""
    out = []
    for a, b in zip(points, points[1:]):
        delta = [b[i] - a[i] for i in range(3)]
        length = math.sqrt(sum(v * v for v in delta))
        count = max(1, int(length // link))
        dominant = max(range(3), key=lambda i: abs(delta[i]))
        for n in range(count):
            at = [a[i] + delta[i] * (n + 0.5) / count for i in range(3)]
            size = [width, width, height]
            size[dominant] = length / count * 0.82
            out += box(size, at, BLACK)
    return out


def screws(positions, axis="z", radius=2.6):
    out = []
    for at in positions:
        out += cyl(radius, 2, at, STEEL, axis=axis) + cyl(radius * 0.45, 0.4, move(at, axis, 1.1), BLACK, axis=axis)
    return out


def smoothieboard(at, rot_z=0):
    """The Smoothieboard V2 Prime in the electronics bay: PCB, MCU, drivers, terminals, USB and Ethernet."""
    x, y, z = at
    c, s = math.cos(math.radians(rot_z)), math.sin(math.radians(rot_z))

    def p(dx, dy, dz=0.0):
        return (x + dx * c - dy * s, y + dx * s + dy * c, z + dz)

    r = (0, 0, rot_z)
    out = box((130, 100, 1.6), p(0, 0), GREEN_PCB, rot=r)
    out += box((20, 20, 2), p(-10, 5, 1.8), BLACK, rot=r)
    for i in range(5):
        out += box((10, 12, 2), p(-45 + i * 20, -20, 1.8), BLACK, rot=r)
        out += box((14, 8, 9), p(-45 + i * 20, -44, 5), (0.01, 0.25, 0.05), rot=r)
        for screw in (-3.5, 0, 3.5):
            out += cyl(1.2, 0.5, p(-45 + i * 20 + screw, -44, 9.8), STEEL)
    out += box((16, 16, 11), p(55, 25, 6.4), STEEL, rot=r) + box((9, 8, 4), p(58, -2, 2.8), STEEL, rot=r)
    out += box((12, 8, 4), p(-55, 38, 2.8), STEEL, rot=r) + ball(1.3, p(-35, 38, 1.8), (0.1, 0.9, 0.2), tag="glow:power")
    out += ball(1.3, p(-30, 38, 1.8), (0.1, 0.4, 0.9), tag="glow:power")
    for dx in (-61, 61):
        for dy in (-46, 46):
            out += screws([p(dx, dy, 1.2)])
    return out


def psu(at, size=(110, 215, 50)):
    w, d, h = size
    out = box(size, at, STEEL) + box((w * 0.8, d * 0.5, 0.6), move(at, "z", h / 2 + 0.2), CHARCOAL)
    for i in range(-3, 4):
        out += box((w * 0.7, 3, 0.4), (at[0], at[1] + i * 9, at[2] + h / 2 + 0.7), BLACK)
    out += box((w * 0.9, 12, h * 0.4), (at[0], at[1] - d / 2 - 6, at[2] - h * 0.2), BLACK)
    return out + screws([(at[0] + sx * (w / 2 - 8), at[1] + sy * (d / 2 - 8), at[2] + h / 2 + 0.5) for sx in (-1, 1) for sy in (-1, 1)])


def estop(at):
    return (box((54, 40, 54), at, YELLOW) + cyl(16, 8, move(at, "y", -23), BLACK, axis="y") + cyl(19, 12, move(at, "y", -32), RED, axis="y")
            + ball(17, move(at, "y", -37), RED))


def display(at, size=(110, 8, 66), glow="glow:power"):
    w, d, h = size
    return box((w + 12, d, h + 12), at, CHARCOAL) + box((w, 1, h), move(at, "y", -d / 2 - 0.2), (0.02, 0.10, 0.28), tag=glow) + \
        box((w * 0.7, 0.4, 4), (at[0] - w * 0.1, at[1] - d / 2 - 0.9, at[2] + h * 0.2), (0.2, 0.7, 0.9), tag=glow) + \
        box((w * 0.45, 0.4, 4), (at[0] - w * 0.22, at[1] - d / 2 - 0.9, at[2]), (0.7, 0.7, 0.7), tag=glow) + \
        cyl(8, 10, (at[0] + w / 2 + 18, at[1] - d / 2, at[2] - h * 0.2), ALU, axis="y")


def foot(at):
    return cyl(14, 14, at, BLACK) + cyl(11, 3, move(at, "z", 8), ALU)


def fan(at, axis="y", size=30, tag=None):
    """Axial fan: square frame, hub and blades (tagged to spin)."""
    thickness = 10
    out = box(along(axis, thickness, size, size), at, BLACK)
    front = move(at, axis, -thickness / 2 - 0.3)
    out += cyl(size * 0.43, 0.4, front, CHARCOAL, axis=axis)
    out += cyl(size * 0.13, 1.6, front, ALU_DARK, axis=axis, tag=tag)
    for i in range(5):
        angle = math.radians(i * 72)
        u, v = size * 0.25 * math.cos(angle), size * 0.25 * math.sin(angle)
        pos = {"y": (front[0] + u, front[1] - 0.6, front[2] + v), "x": (front[0] - 0.6, front[1] + u, front[2] + v),
               "z": (front[0] + u, front[1] + v, front[2] - 0.6)}[axis]
        rot = {"y": (0, -i * 72, 0), "x": (i * 72, 0, 0), "z": (0, 0, i * 72)}[axis]
        dims = {"y": (size * 0.26, 0.5, size * 0.11), "x": (0.5, size * 0.26, size * 0.11), "z": (size * 0.26, size * 0.11, 0.5)}[axis]
        out += box(dims, pos, ALU, rot=rot, tag=tag)
    return out


def hotend(tip, fan_tag="spin:part_fan"):
    """Nozzle, heater block, heat break, finned heatsink and cooling fans; `tip` is the nozzle tip."""
    x, y, z = tip
    out = cyl(0.5, 1.2, (x, y, z + 0.6), BRASS) + cyl(1.6, 1.2, (x, y, z + 1.8), BRASS) + cyl(3.5, 3, (x, y, z + 4), BRASS)
    out += box((16, 20, 11), (x, y + 3, z + 11), STEEL) + box((17, 21, 5), (x, y + 3, z + 11), (0.45, 0.05, 0.03), tag="glow:hotend")
    out += cyl(3, 16, (x, y + 10, z + 11), COPPER, axis="y") + cyl(2, 8, (x, y, z + 20), STEEL)
    for i in range(10):
        out += cyl(11, 1.4, (x, y, z + 24 + i * 2.6), ALU)
    out += cyl(5, 28, (x, y, z + 36), ALU_DARK) + cyl(4, 8, (x, y, z + 52), BRASS) + cyl(2, 20, (x, y, z + 62), WHITE)
    out += fan((x - 17, y, z + 36), axis="x", size=26, tag="spin:hotend_fan")
    out += box((22, 10, 16), (x, y - 16, z + 14), BLACK, rot=(-18, 0, 0)) + fan((x, y - 23, z + 30), axis="y", size=30, tag=fan_tag)
    return out


def socket_wall(tip, lower, upper, bore, outer, color):
    """Faceted annulus with the specified minimum internal radius in mm."""
    x, y, z = tip
    radius = (outer + bore) / 2
    width = 2 * outer * math.tan(math.pi / 24)
    out = []
    for angle in range(0, 360, 15):
        a = math.radians(angle)
        centre = (x + radius * math.cos(a), y + radius * math.sin(a), z + (lower + upper) / 2)
        out += box((outer - bore, width, upper - lower), centre, color,
                   rot=(0, 0, angle), tag="socket:drawbar")
    return out


def spindle(tip, body_radius=32, body_height=150, tag="spin:spindle", cutter=True, color=ALU, removable_holder=False):
    """A router/spindle motor: body, cooling collar, nose, ER collet nut and a mounted end mill whose tip is `tip`."""
    x, y, z = tip
    out = []
    if cutter:
        out += cyl(3, 22, (x, y, z + 11), STEEL, tag=tag)
        for i in range(8):
            out += box((6.2, 1.1, 2.2), (x, y, z + 2 + i * 2.4), ALU_DARK, rot=(0, 0, i * 38), tag=tag)
    if not removable_holder:
        out += cyl(9.5, 14, (x, y, z + 29), STEEL, tag=tag) + cyl(11, 6, (x, y, z + 38), ALU_DARK, tag=tag)
        out += box((2, 23, 3), (x, y, z + 38), BLACK, tag=tag) + cyl(5, 12, (x, y, z + 46), STEEL, tag=tag)
    if removable_holder:
        # The flange ends at 51 mm, the taper at 80 and the pull stud at 99.
        out += socket_wall(tip, 51, 60, 13.3, 16, STEEL)
        out += socket_wall(tip, 60, 68, 12.1, 16, ALU_DARK)
        out += socket_wall(tip, 68, 80, 11, body_radius, color)
        out += socket_wall(tip, 80, 101, 9.3, body_radius, color)
        out += cyl(body_radius, body_height - 33, (x, y, z + 101 + (body_height - 33) / 2), color)
        for i in range(4):
            out += cyl(body_radius + 0.8, 3, (x, y, z + 104 + i * 8), ALU_DARK)
    else:
        out += cyl(body_radius * 0.55, 18, (x, y, z + 60), ALU_DARK)
        out += cyl(body_radius, body_height, (x, y, z + 68 + body_height / 2), color)
        for i in range(4):
            out += cyl(body_radius + 0.8, 3, (x, y, z + 84 + i * 8), ALU_DARK)
    top = z + 68 + body_height
    out += cyl(body_radius * 0.92, 22, (x, y, top + 11), BLACK) + cyl(body_radius * 0.6, 3, (x, y, top + 23), ALU_DARK, tag=tag)
    for i in range(6):
        out += box((body_radius * 1.1, 2, 1), (x, y, top + 25), CHARCOAL, rot=(0, 0, i * 30), tag=tag)
    out += cyl(5, 18, (x, y, top + 34), BLACK)
    return out


def spool(at, axis="x", radius=100, width=65, color=BLUE, tag=None):
    out = []
    for side in (-1, 1):
        out += cyl(radius, 5, move(at, axis, side * width / 2), CHARCOAL, axis=axis, tag=tag)
        out += cyl(radius * 0.28, 6, move(at, axis, side * width / 2), BLACK, axis=axis)
    out += cyl(radius * 0.82, width - 6, at, color, axis=axis, tag=tag) + cyl(radius * 0.3, width + 4, at, BLACK, axis=axis)
    return out


def dust_shoe(at, radius=52):
    """A translucent brush skirt around a spindle nose; `at` is the bottom of the bristles."""
    x, y, z = at
    out = cyl(radius, 14, (x, y, z + 34), (0.03, 0.03, 0.04, 0.9))
    for i in range(40):
        a = i / 40 * math.tau
        out += box((2.6, 2.6, 28), (x + radius * 0.96 * math.cos(a), y + radius * 0.96 * math.sin(a), z + 14), (0.02, 0.02, 0.02, 0.55))
    out += cyl(17, 60, (x, y + radius + 18, z + 42), (0.35, 0.38, 0.42, 0.8), axis="y")
    return out


def panel(size, at, color=GLASS):
    return box(size, at, color)


def t_slot_table(size, at, color=ALU, slots_along="y", pitch=50):
    """A machined table with T slots."""
    w, d, h = size
    out = box(size, at, color)
    span = w if slots_along == "y" else d
    count = max(1, int(span // pitch))
    for i in range(count):
        offset = -span / 2 + (i + 0.5) * span / count
        if slots_along == "y":
            out += box((8, d, 1), (at[0] + offset, at[1], at[2] + h / 2 + 0.1), BLACK)
        else:
            out += box((w, 8, 1), (at[0], at[1] + offset, at[2] + h / 2 + 0.1), BLACK)
    return out
