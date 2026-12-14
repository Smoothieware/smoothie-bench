"""Front control panels for the generic machines: a sheet of (usually black) metal or plastic carrying a power button on
the left, labelled function buttons in the middle and a touch screen on the right.

Everything is built from the same primitives as the other parts (boxes and cylinders, millimetres, machine frame at
joint zero: +x right, +y back, +z up). The user stands at -y, so the panel faces -y; `at` is the centre of the sheet.
There is no text shape in a machine definition, so labels are raised letters made of small boxes in a 5 x 7 dot font.

Screens: only the standard smoothie-control displays (5.0 inch CrowPanel, 3.49 inch bar, 2.41 inch AMOLED); smoothie-control
defines no larger standard size. Outer sizes are bezel estimates, not datasheet values.
"""
import parts as p

# (name, active width, active height, outer width, outer height) in mm, largest first.
SCREENS = [
    ("5.0 inch", 108.0, 65.0, 121.0, 78.0),
    ("3.49 inch bar", 88.0, 24.0, 96.0, 32.0),
    ("2.41 inch", 49.0, 37.0, 56.0, 44.0),
]
BUTTON = 15.0        # button cap diameter
PITCH = 24.0         # centre distance between two buttons
POWER_WIDTH = 34.0   # room for the power button at the left
MARGIN = 7.0
LABEL_HEIGHT = 4.2
MIN_HEIGHT = 42.0

FONT = {
    "A": "01110 10001 10001 11111 10001 10001 10001", "B": "11110 10001 10001 11110 10001 10001 11110",
    "C": "01110 10001 10000 10000 10000 10001 01110", "D": "11110 10001 10001 10001 10001 10001 11110",
    "E": "11111 10000 10000 11110 10000 10000 11111", "F": "11111 10000 10000 11110 10000 10000 10000",
    "G": "01110 10001 10000 10111 10001 10001 01111", "H": "10001 10001 10001 11111 10001 10001 10001",
    "I": "01110 00100 00100 00100 00100 00100 01110", "J": "00111 00010 00010 00010 00010 10010 01100",
    "K": "10001 10010 10100 11000 10100 10010 10001", "L": "10000 10000 10000 10000 10000 10000 11111",
    "M": "10001 11011 10101 10101 10001 10001 10001", "N": "10001 11001 10101 10011 10001 10001 10001",
    "O": "01110 10001 10001 10001 10001 10001 01110", "P": "11110 10001 10001 11110 10000 10000 10000",
    "Q": "01110 10001 10001 10001 10101 10010 01101", "R": "11110 10001 10001 11110 10100 10010 10001",
    "S": "01111 10000 10000 01110 00001 00001 11110", "T": "11111 00100 00100 00100 00100 00100 00100",
    "U": "10001 10001 10001 10001 10001 10001 01110", "V": "10001 10001 10001 10001 10001 01010 00100",
    "W": "10001 10001 10001 10101 10101 11011 10001", "X": "10001 10001 01010 00100 01010 10001 10001",
    "Y": "10001 10001 01010 00100 00100 00100 00100", "Z": "11111 00001 00010 00100 01000 10000 11111",
    " ": "00000 00000 00000 00000 00000 00000 00000",
}


def label_width(text: str, height: float = LABEL_HEIGHT) -> float:
    pixel = height / 7
    return (6 * len(text) - 1) * pixel


def label(text: str, at, height: float = LABEL_HEIGHT, color=p.WHITE):
    """Raised letters facing -y, centred on `at`, the letter plane at `at[1]` (the boxes stand 0.5 mm proud, to -y)."""
    pixel = height / 7
    out = []
    left = at[0] - label_width(text, height) / 2
    for index, char in enumerate(text.upper()):
        rows = FONT[char].split()
        for row, bits in enumerate(rows):
            column = 0
            while column < 5:
                if bits[column] != "1":
                    column += 1
                    continue
                end = column
                while end < 5 and bits[end] == "1":
                    end += 1
                x = left + (6 * index + (column + end) / 2) * pixel
                z = at[2] + height / 2 - (row + 0.5) * pixel
                out += p.box(((end - column) * pixel, 0.5, pixel), (x, at[1] - 0.25, z), color)
                column = end
    return out


def push_button(at, tint, ring, tag=None):
    """A round push button seen from -y: dark socket, coloured ring, cap. `at` is the centre on the panel face."""
    x, y, z = at
    return (p.cyl(BUTTON / 2 + 1.5, 1.0, (x, y - 0.5, z), p.BLACK, axis="y")
            + p.cyl(BUTTON / 2, 2.0, (x, y - 1.4, z), ring, axis="y")
            + p.cyl(BUTTON / 2 - 2.0, 3.0, (x, y - 2.0, z), tint, axis="y", tag=tag))


def slot_width(buttons: list) -> float:
    """Width of one button slot: the standard pitch, or wider when the longest label needs it."""
    return max([PITCH] + [label_width(text) + 3 for text in buttons])


def pick_screen(width: float, height: float, buttons: list):
    """The largest screen whose bezel fits the panel height and still leaves room for the power button and buttons."""
    need = POWER_WIDTH + len(buttons) * slot_width(buttons) + 2 * MARGIN
    for screen in SCREENS:
        if screen[4] + 2 * 4 <= height and need + screen[3] <= width:
            return screen
    raise ValueError(f"panel {width} x {height} mm cannot hold even the smallest screen with {buttons} buttons")


def control_panel(at, width: float, height: float, buttons: list, depth: float = 12.0, color=p.BLACK):
    """A panel sheet `width` x `height` mm (x by z) centred on `at`: power button at the left, `buttons` (labels) in the
    middle and the largest fitting touch screen at the right. Returns the visuals."""
    if height < MIN_HEIGHT:
        raise ValueError(f"panel height {height} mm is below the {MIN_HEIGHT} mm needed for buttons and labels")
    cx, cy, cz = at
    front = cy - depth / 2
    out = p.box((width, depth, height), at, color)
    # thin lighter bezel line around the sheet so the edge reads against dark frames
    out += p.box((width - 4, 0.3, 0.8), (cx, front - 0.1, cz + height / 2 - 2.4), p.CHARCOAL)
    left = cx - width / 2
    button_z = cz + 3.5
    label_z = cz - height / 2 + MARGIN + 1.0
    # power button, left
    px = left + MARGIN + BUTTON / 2 + 2
    out += push_button((px, front, button_z), (0.05, 0.55, 0.12), p.STEEL, tag="button:power")
    out += label("POWER", (px, front, label_z))
    # screen, right
    name, aw, ah, ow, oh = pick_screen(width, height, buttons)
    sx = cx + width / 2 - MARGIN - ow / 2
    out += p.box((ow, 3.0, oh), (sx, front - 1.0, cz), p.CHARCOAL)
    kind = name.split()[0]
    # The touch screen: the click target that opens the smoothie-control dock (`screen:control:<size in inches>`).
    out += p.box((aw, 0.8, ah), (sx, front - 2.6, cz), (0.02, 0.10, 0.28), tag=f"screen:control:{kind}")
    out += p.box((aw * 0.7, 0.4, ah * 0.08), (sx - aw * 0.1, front - 3.2, cz + ah * 0.28), (0.2, 0.7, 0.9), tag="glow:power")
    out += p.box((aw * 0.45, 0.4, ah * 0.08), (sx - aw * 0.22, front - 3.2, cz + ah * 0.05), (0.7, 0.7, 0.7), tag="glow:power")
    # function buttons, spread evenly between the power button and the screen
    start = px + BUTTON / 2 + MARGIN
    stop = sx - ow / 2 - MARGIN
    if buttons:
        slot = (stop - start) / len(buttons)
        assert slot >= slot_width(buttons) - 0.01, "buttons do not fit between the power button and the screen"
        for index, text in enumerate(buttons):
            bx = start + slot * (index + 0.5)
            out += push_button((bx, front, button_z), (0.75, 0.75, 0.72), p.ALU_DARK, tag="button:" + text.lower().replace(" ", "_"))
            out += label(text, (bx, front, label_z))
    out += p.screws([(cx + sx_ * (width / 2 - 3.5), front - 0.2, cz + sz * (height / 2 - 3.5)) for sx_ in (-1, 1) for sz in (-1, 1)], axis="y", radius=1.2)
    return out
