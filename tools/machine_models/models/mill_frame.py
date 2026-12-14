"""Gantry mills. The spindle tip is at (x, 0, z - 40) with Z from `-z_travel` to 0; work sits `table_z` below zero.
`moving_table` machines move the table in +Y under a fixed gantry; the others move the gantry in -Y over a fixed bed."""
import parts as p
import panel

TIP_Z = -40.0


def z_slide(spindle: list, width: float = 90.0, accent: tuple = p.RED) -> list:
    """The Z plate with its motor, screw and spindle clamps, travelling with the tool."""
    out = p.box((width, 14, 250), (0, 48, 130), p.ALU)
    out += p.motor((0, 48, 292), shaft="z", direction=-1, size=56, length=56, pulley=False)
    out += p.box((64, 40, 8), (0, 48, 260), p.ALU_DARK) + p.coupler("z", (0, 48, 266))
    for z in (62, 160):
        out += p.box((width * 0.9, 30, 28), (0, 28, z), accent) + p.box((width * 0.9, 12, 28), (0, -30, z), accent)
        out += p.screws([(sx * width * 0.38, -36.5, z) for sx in (-1, 1)], axis="y")
    out += p.cable_chain([(width / 2 + 14, 56, 120), (width / 2 + 14, 56, 290)])
    return out + spindle


def x_carriage(beam_y: float, beam_z: float) -> list:
    """The saddle running on the beam, holding the Z rails and screw."""
    out = p.box((120, 14, 150), (0, beam_y - 22, beam_z), p.ALU_DARK)
    for x in (-38, 38):
        out += p.rail("z", 220, (x, beam_y - 32, beam_z + 20), face="y", width=15)
    out += p.lead_screw("z", 210, (0, beam_y - 34, beam_z + 20), radius=6, tag="turn:joint_z:72")
    for dz in (-52, 52):
        for dx in (-34, 34):
            out += p.box((30, 14, 30), (dx, beam_y - 16, beam_z + dz), p.STEEL)
    return out


def beam(x0: float, x1: float, y: float, z: float, height: float = 110.0) -> list:
    """The X beam: a heavy extrusion with two rails and the ball screw on its front face."""
    length, mid = x1 - x0, (x0 + x1) / 2
    out = p.extrusion("x", length, (mid, y + 20, z), section=(50, height), color=p.ALU)
    for dz in (-height * 0.36, height * 0.36):
        out += p.rail("x", length - 30, (mid, y - 9, z + dz), face="y", width=15)
    out += p.lead_screw("x", length - 50, (mid, y - 12, z), radius=7, tag="turn:joint_x:72")
    out += p.bearing_block((x0 + 12, y - 12, z), axis="x", size=34)
    out += p.motor((x1 + 8, y - 12, z), shaft="x", direction=-1, size=56, length=60, pulley=False)
    out += p.switch((x0 + 30, y - 14, z + height * 0.36 + 14))
    out += p.cable_chain([(x0 + length * 0.25, y + 30, z + height / 2 + 8), (x1 - 40, y + 30, z + height / 2 + 8)])
    return out


def columns(x0: float, x1: float, y: float, bottom: float, top: float, color: tuple = p.ALU_DARK) -> list:
    out = []
    for x, side in ((x0, -1), (x1, 1)):
        out += p.box((22, 130, top - bottom), (x + side * 8, y + 25, (top + bottom) / 2), color)
        out += p.box((40, 170, 16), (x + side * 8, y + 25, bottom + 8), color)
        out += p.screws([(x + side * 20, y + 25 + dy, z) for dy in (-40, 40) for z in (bottom + 50, top - 30)], axis="x", radius=5)
    return out


def control_box(at: tuple, screen: bool = True) -> list:
    """The open control enclosure beside the machine: Smoothieboard, power supply, fan, screen and stop button."""
    x, y, z = at
    out = p.box((170, 240, 6), (x, y, z), p.CHARCOAL)
    for dx in (-82, 82):
        out += p.box((6, 240, 70), (x + dx, y, z + 35), p.CHARCOAL)
    out += p.box((170, 6, 70), (x, y + 118, z + 35), p.CHARCOAL) + p.box((170, 6, 90), (x, y - 118, z + 45), p.ALU_DARK)
    out += p.smoothieboard((x, y - 40, z + 14)) + p.psu((x, y + 60, z + 28), size=(150, 90, 42))
    out += p.fan((x + 87, y + 40, z + 40), axis="x", size=50, tag="spin:power")
    if screen:
        out += p.display((x - 18, y - 124, z + 56), size=(90, 6, 44))
    out += p.estop((x + 55, y - 132, z + 34))
    return out


def vfd(at: tuple) -> list:
    x, y, z = at
    out = p.box((130, 120, 190), (x, y, z + 95), p.CHARCOAL) + p.box((100, 4, 60), (x, y - 62, z + 130), p.ALU_DARK)
    out += p.box((70, 2, 24), (x, y - 65, z + 142), (0.5, 0.02, 0.02), tag="glow:spindle") + p.cyl(13, 12, (x, y - 68, z + 108), p.BLACK, axis="y")
    for i in range(7):
        out += p.box((132, 6, 3), (x, y - 20 + i * 10, z + 190), p.BLACK)
    return out


def moving_table(table_z: float, wide: float, deep: float) -> list:
    """A T-slot table covering part Y from -deep to 0, on bearing blocks, with its screw nut."""
    out = p.t_slot_table((wide + 40, deep + 40, 20), (wide / 2, -deep / 2, table_z - 10), slots_along="x", pitch=50)
    for x in (wide * 0.14, wide * 0.86):
        for y in (-deep + 40, -40):
            out += p.rail_carriage("y", (x, y, table_z - 35), face="z", width=34, length=48)
    out += p.box((60, 60, 26), (wide / 2, -deep / 2, table_z - 33), p.BRASS)
    return out


def front_panel(table_z: float, wide: float, deep: float, buttons: list) -> list:
    """Control panel on the front of the base of a moving-table mill: a black sheet below the table, between the front
    legs and in front of the front cross member, sized for a 5 inch screen (the table slides above it)."""
    rail_z = table_z - 46
    z_top, height = rail_z - 57, 96.0
    return panel.control_panel((wide / 2, -deep - 20 - 6, z_top - height / 2), wide + 100, height, buttons)


def bed_frame(table_z: float, wide: float, deep: float, travel_y: float, accent: tuple) -> list:
    """The base under a moving table: side rails, cross members, Y rails, screw and motor."""
    y0, y1 = -deep - 20, travel_y + 20
    length, mid = y1 - y0, (y0 + y1) / 2
    rail_z = table_z - 46
    out = []
    for x in (wide * 0.14, wide * 0.86):
        out += p.extrusion("y", length, (x, mid, rail_z - 24), section=(40, 40), color=p.ALU)
        out += p.rail("y", length - 30, (x, mid, rail_z), face="z", width=20)
    for y in (y0 + 20, mid, y1 - 20):
        out += p.extrusion("x", wide + 190, (wide / 2, y, rail_z - 64), section=(40, 40))
    out += p.lead_screw("y", length - 60, (wide / 2, mid, rail_z - 10), radius=7, tag="turn:joint_y:72")
    out += p.bearing_block((wide / 2, y0 + 20, rail_z - 10), axis="y", size=36) + p.box((60, 14, 36), (wide / 2, y0 + 20, rail_z - 36), accent)
    out += p.box((70, 12, 70), (wide / 2, y1 - 8, rail_z - 12), accent)
    out += p.motor((wide / 2, y1 - 14, rail_z - 10), shaft="y", direction=-1, size=56, length=60, pulley=False)
    out += p.switch((wide * 0.14 + 22, y1 - 60, rail_z), axis="y")
    for x in (-60, wide + 60):
        for y in (y0 + 20, y1 - 20):
            out += p.extrusion("z", 100, (x if 0 < x < wide else min(max(x, -60), wide + 60), y, rail_z - 134), section=(40, 40))
            out += p.foot((min(max(x, -60), wide + 60), y, rail_z - 192))
    return out
