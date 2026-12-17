"""Golden scenario 113: parcels opened by hand, with real pointer gestures on the parcel itself.

A small accessory comes in a carton (knife along the taped seam, then one lift opens the top), a desktop mill in a strapped
machine carton (cut both straps first), an end mill in a padded mailer (pull the tear strip), long thin stock in a
tube (pull off an end cap), bulky stock in a screwed crate (hold the screwdriver on every screw, then lift the lid) and
a standalone router on a pallet (cut the straps, then lift the carton off).
"""


def _canvas(w):
    return w.page.locator("canvas").first.bounding_box()


def _where(w, name: str, item_id: str):
    at = w.page.evaluate("([n, id]) => window.__workshop.where(n, id)", [name, item_id])
    if at is None:
        return None
    corner = _canvas(w)
    return corner["x"] + at["x"], corner["y"] + at["y"]


def _drag(w, start, end, steps: int = 40) -> None:
    mouse = w.page.mouse
    mouse.move(*start)
    w.page.wait_for_timeout(150)
    mouse.down()
    for index in range(1, steps + 1):
        t = index / steps
        mouse.move(start[0] + (end[0] - start[0]) * t, start[1] + (end[1] - start[1]) * t)
        w.page.wait_for_timeout(16)
    mouse.up()
    w.page.wait_for_timeout(400)


def _enter(w, item_id: str) -> None:
    for _ in range(6):
        if w.page.locator("[data-testid=unbox]").count():
            break
        at = w.page.evaluate("id => window.__workshop.screen_position(id)", item_id)
        corner = _canvas(w)
        w.page.mouse.click(corner["x"] + at["x"], corner["y"] + at["y"])
        w.page.wait_for_timeout(2500)
    w.check(w.page.locator("[data-testid=unbox]").count() > 0, "clicking the parcel goes to it", parcel=item_id)
    w.page.wait_for_timeout(1500)  # the camera glides in


def _cut_straps(w, item_id: str) -> None:
    index = 0
    while (band := _where(w, f"strap:{index}:top", item_id)) is not None:
        _drag(w, (band[0] - 40, band[1] + 6), (band[0] + 40, band[1] + 6), 12)
        index += 1
    w.check(index >= 2, "straps to cut", straps=index)


def _lift(w, item_id: str, part: str) -> None:
    at = _where(w, part, item_id)
    w.check(at is not None, "something to lift off", part=part)
    w.page.mouse.click(*at)


def _back_out_screws(w, item_id: str) -> None:
    index = 0
    while (head := _where(w, f"screw:{index}", item_id)) is not None:
        w.page.mouse.move(*head)
        w.page.wait_for_timeout(150)
        w.page.mouse.down()
        w.page.wait_for_timeout(700)  # 650 ms of turning backs a screw out
        height = lambda: float(w.page.evaluate("([n, id]) => window.__workshop.node_pose(n, id)", [f"screw:{index}", item_id])["position"][1])
        w.wait(f"screw {index} to come up out of the lid while the driver is held on it", lambda: height() > 0.02, 5)
        w.page.mouse.up()
        index += 1
    w.check(index >= 4, "screws to back out", screws=index)


def _pull_cap(w, item_id: str) -> None:
    cap, body = _where(w, "cap_shell", item_id), _where(w, "body", item_id)  # the white cap itself (the first is the right one)
    w.check(None not in (cap, body), "a cap at the end of the tube")
    _drag(w, cap, (cap[0] + (cap[0] - body[0]) * 0.4, cap[1] + (cap[1] - body[1]) * 0.4), 30)
    pose = w.page.evaluate("([n, id]) => window.__workshop.node_pose(n, id)", ["cap:right", item_id])
    # None: the cap came off so early in the drag that the look inside is over and the tube already unpacked.
    w.check(pose is None or abs(float(pose["rotation"][2])) > 1.0, "the cap pops off and lies on the bench", pose=pose)


def _slit_seam(w, item_id: str) -> None:
    right, left = _where(w, "tape:tab:right", item_id), _where(w, "tape:tab:left", item_id)
    front, back = _where(w, "tape:flap:front", item_id), _where(w, "tape:flap:back", item_id)
    w.check(None not in (right, left, front, back), "tape on top and down both ends of the seam")
    # Along the tape on top: through the middle of the seam, in the direction of the two end tabs (which hang lower,
    # down the sides, so a straight line between them would cross the top in front of the seam).
    middle = ((front[0] + back[0]) / 2, (front[1] + back[1]) / 2)
    half = ((right[0] - left[0]) * 0.7, (right[1] - left[1]) * 0.7)
    start, end = (middle[0] + half[0], middle[1] + half[1]), (middle[0] - half[0], middle[1] - half[1])
    w.page.mouse.move(*middle)
    w.page.wait_for_timeout(300)
    w.check(w.page.evaluate("() => document.querySelector('canvas').style.cursor") == "none", "the 3D knife replaces the pointer over the box")
    _drag(w, start, end, 60)


def _lift_top(w, item_id: str) -> None:
    at = _where(w, "flap:front:board", item_id)
    w.check(at is not None, "the top of the carton to lift")
    w.page.mouse.move(*at)
    w.page.wait_for_timeout(300)
    cursor = w.page.evaluate("() => document.querySelector('canvas').style.cursor")
    w.check(cursor not in ("none", ""), "with the tape cut the knife is put down and the hand comes back", cursor=cursor[:40])
    w.page.mouse.click(*at)
    # One lift opens the whole top. Waited for, not timed: a software-rendered page may stall compiling shaders.
    def is_open() -> bool:
        if item_id not in w.sealed_parcels():
            return True  # already looked inside and unpacked
        poses = [w.page.evaluate("([n, id]) => window.__workshop.node_pose(n, id)", [f"flap:{name}", item_id]) for name in ("front", "back", "left", "right")]
        return all(p is None or max(abs(float(a)) for a in p["rotation"]) > 1.0 for p in poses)
    w.wait("all four flaps to swing open from one lift", is_open, 10)


def _open_by_hand(w, item_id: str, catalogue_id: str) -> None:
    _enter(w, item_id)
    w.screenshot(f"sealed-{catalogue_id}")
    if catalogue_id == "parcel_envelope":
        tab, middle = _where(w, "tear_tab", item_id), _where(w, "tear_strip", item_id)
        _drag(w, tab, (2 * middle[0] - tab[0], 2 * middle[1] - tab[1]), 50)
    elif catalogue_id == "parcel_tube":
        _pull_cap(w, item_id)
    elif catalogue_id == "parcel_crate":
        _back_out_screws(w, item_id)
        w.screenshot("screws-out")
        _lift(w, item_id, "lid")
    elif catalogue_id == "parcel_pallet":
        _cut_straps(w, item_id)
        w.screenshot("pallet-straps-cut")
        _lift(w, item_id, "carton")
    else:
        if catalogue_id == "parcel_machine":
            _cut_straps(w, item_id)
            w.screenshot("straps-cut")
        _slit_seam(w, item_id)
        w.screenshot(f"seam-cut-{catalogue_id}")
        _lift_top(w, item_id)
        w.screenshot(f"top-open-{catalogue_id}")
    w.wait("the parcel to unpack itself after a look inside", lambda: item_id not in w.sealed_parcels(), 30)
    w.steady("the unpacking to finish", lambda: len(w.items()), quiet_s=6)


def _boxed_item(w) -> str:
    """A shop item too big for a mailer and too small for a crate: it comes in a plain carton."""
    for entry in w.catalogue:
        size = sorted(entry["size_mm"], reverse=True)
        if entry["kind"] not in ("parcel", "machine", "computer") and 150 < size[0] < 280 and size[2] > 80:
            return entry["id"]
    raise AssertionError("no carton-sized item in the shop")


def _long_item(w, thin: bool) -> str:
    """Stock longer than 600 mm: thin enough for a tube, or thick enough to need a crate."""
    for entry in w.catalogue:
        size = sorted(entry["size_mm"], reverse=True)
        if entry["kind"] not in ("parcel", "machine", "computer") and size[0] > 600 and (size[1] <= 110) == thin and size[1] < 700:
            return entry["id"]
    raise AssertionError(f"no {'tube' if thin else 'crate'}-sized item in the shop")


def run(w) -> None:
    orders = ((_boxed_item(w), None), ("mill_desktop_3axis", "parcel_machine"), ("endmill_3mm", "parcel_envelope"),
              (_long_item(w, True), "parcel_tube"), (_long_item(w, False), "parcel_crate"), ("router_1300", "parcel_pallet"))
    for wanted, parcel in orders:
        before = set(w.sealed_parcels())
        w.order([wanted])
        fresh = [i for i in w.sealed_parcels() if i not in before]
        w.check(len(fresh) == 1, "one new parcel", order=wanted)
        catalogue_id = w.items()[fresh[0]]["catalogue_id"]
        if parcel is not None:
            w.check(catalogue_id == parcel, "the expected parcel kind", order=wanted, parcel=catalogue_id)
        _open_by_hand(w, fresh[0], catalogue_id)
        w.check(any(i["catalogue_id"] == wanted for i in w.items().values()), "the contents are out", order=wanted)
    w.screenshot("unpacked")
