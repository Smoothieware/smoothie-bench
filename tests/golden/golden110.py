"""Golden scenario 110: a program is dragged onto the laptop, edited, recovered after a reload without the card, saved, protected from
outside edits and lost answers, and started on purpose, on real firmware. Nothing is written before Save and nothing runs before Play."""
from laptop_steps import Traffic, board_of, card_bytes, card_names, drag_files, middle, open_laptop, outside_edit, reload, switch_on

PROGRAM = "\ufeff; part\r\nG91\r\n" + "G1 X5 F600\r\n" * 4 + "G90\r\n"
NOTICE = "[data-testid=computer-notice]"
STATUS = "[data-testid=control-editor-status]"


def run(w) -> None:
    page = w.page
    traffic = Traffic(page)
    w.order(["plotter_a3"])
    w.open_parcels()
    plotter, laptop = w.item("plotter_a3"), w.item("laptop")
    board = switch_on(w, plotter)
    text = lambda: page.input_value("[data-testid=control-editor-text]")
    editing = lambda: page.locator(STATUS).count() and page.inner_text(STATUS) or ""
    fill = lambda value: page.fill("[data-testid=control-editor-text]", value)
    save = lambda: page.click("[data-testid=control-editor-save]")
    saved_locally = lambda: "Draft saved locally" in editing()

    open_laptop(w, laptop)
    w.connect_control()
    w.wait("the card to be listed", lambda: page.locator("[data-testid=control-files]").get_attribute("aria-busy") != "true", 120)

    # Refused offers, dropped for real on the laptop's glass.
    folder = w.folder / "offers"
    (folder / "a-folder").mkdir(parents=True)
    (folder / "invalid.gcode").write_bytes(b"G0 X1\n\xff\xfe\n")
    (folder / "big.gcode").write_bytes(b"; padding\n" * 419_431)  # 4 194 310 bytes: 6 over the limit
    (folder / "limit.gcode").write_bytes(b"; padding\n" * 419_430 + b"G90\n")  # 4 194 304 bytes
    (folder / "part.gcode").write_bytes(PROGRAM.encode())
    x, y = middle(w, "[data-testid=desktop]")
    for name, words in (("a-folder", "folder"), ("invalid.gcode", "UTF-8"), ("big.gcode", "4 MiB")):
        drag_files(w, [folder / name], x, y)
        w.wait(f"{name} to be refused", lambda: page.locator(NOTICE).count() and words in page.inner_text(NOTICE), 40)
        w.screenshot(f"refused-{name}")
        w.check(page.locator(STATUS).count() == 0, "a refused file opens nothing", file=name)

    # Over an embedded page: it must not swallow the drop.
    page.click("[data-testid=minimise-control]")
    page.click("[data-testid=icon-builder]")
    page.wait_for_timeout(5000)
    page.click("[data-testid=maximise-builder]")
    x, y = middle(w, "[data-testid=window-builder]")
    shown = []
    drag_files(w, [folder / "part.gcode"], x, y, lambda: (shown.extend(page.locator("[data-testid=computer-drop]").all_inner_texts()), w.screenshot("drop-over-page")))
    w.check(len(shown) == 1, "the laptop shows where the program goes", label=shown)
    w.wait("the dropped program to open", lambda: "part.gcode" in editing(), 30)
    page.click("[data-testid=close-builder]")
    w.check("\r" not in text() and text().startswith("; part\nG91\nG1"), "the editor shows the program", status=editing())
    w.check(_still(page), "the laptop stayed where it was")
    w.check("Local draft" in page.inner_text("[data-testid=preview-kind]"), "its drawing is marked as a local draft")
    w.wait("the draft to be kept", saved_locally, 30)
    w.check(traffic.writes == [] and traffic.starts() == [], "importing wrote and started nothing")

    # Edited, then the page goes away while the card cannot be reached.
    edited = text().replace("G1 X5", "G1 X6", 1)
    fill(edited)
    w.wait("the edit to be kept", saved_locally, 30)
    w.screenshot("draft-kept")
    page.route("**/sd/**", lambda route: route.abort())
    seen = len(w.errors)
    reload(w)
    open_laptop(w, laptop)
    w.wait("the control window to come back by itself", lambda: page.locator("[data-testid=window-control]").count() == 1, 60)
    page.wait_for_timeout(3000)
    w.check(traffic.writes == [] and traffic.starts() == [], "coming back sent nothing")
    page.locator("[data-testid=control-drafts] button", has_text="part.gcode").first.click()
    w.wait("the draft to open without the card", lambda: "part.gcode" in editing(), 60)
    w.check(text() == edited, "the edit came back without the card", status=editing())
    # A packaged browser may keep its downloads where this script cannot look, so the bytes are read as they are handed over.
    page.evaluate("""() => { const make = URL.createObjectURL; URL.createObjectURL = blob => {
        window.__bytes = blob.arrayBuffer().then(b => [...new Uint8Array(b)]); return make.call(URL, blob); }; }""")
    with page.expect_download() as download:
        page.click("[data-testid=control-editor-download]")
    w.check(download.value.suggested_filename == "part.gcode" and bytes(page.evaluate("() => window.__bytes")) == PROGRAM.replace("G1 X5", "G1 X6", 1).encode(), "the download has the exact bytes, mark and line endings included")
    page.unroute("**/sd/**")
    w.errors[seen:] = [e for e in w.errors[seen:] if "ERR_FAILED" not in e]  # the aborts asked for above

    save()
    w.wait("the program to be on the card", lambda: "part.gcode" in card_names(w, board), 60)
    w.check(card_bytes(w, board, "part.gcode") == PROGRAM.replace("G1 X5", "G1 X6", 1).encode(), "the card holds the exact bytes", writes=traffic.writes)
    w.check(len(traffic.writes) == 1 and traffic.starts() == [], "one save is one write and no start")

    # The same name again never replaces the file.
    page.click("[data-testid=control-editor-close]")
    drag_files(w, [folder / "part.gcode"], *middle(w, "[data-testid=desktop]"))
    w.wait("the name conflict", lambda: page.locator("[data-testid=control-conflict]").count() == 1, 30)
    if page.is_enabled("[data-testid=control-editor-save]"):
        save()
        page.wait_for_timeout(2000)
    w.check(b"G1 X6" in card_bytes(w, board, "part.gcode"), "a dropped duplicate does not replace the card file", says=page.inner_text("[data-testid=control-conflict]"))
    w.screenshot("duplicate")
    page.fill("[data-testid=control-copy-name]", "copy.gcode")
    page.click("[data-testid=control-copy]")
    w.wait("the copy to be on the card", lambda: "copy.gcode" in card_names(w, board), 60)
    w.check(card_bytes(w, board, "copy.gcode") == PROGRAM.encode(), "the copy has the dropped bytes")

    # An outside edit of the same length and time, before a save and before a delete.
    w.wait("the editor to follow the copy", lambda: "copy.gcode" in editing(), 30)
    fill(text().replace("X5", "X7", 1))
    outside = PROGRAM.replace("X5", "X9", 1).encode()
    outside_edit(w, "copy.gcode", outside)
    seen = len(w.errors)
    save()
    w.wait("the conflict", lambda: page.locator("[data-testid=control-conflict]").count() == 1, 60)
    w.check(card_bytes(w, board, "copy.gcode") == outside and "X7" in text(), "both versions survive a conflicting save", says=page.inner_text("[data-testid=control-conflict]"))
    w.screenshot("conflict")
    page.click("[data-testid=control-editor-discard]")
    page.click("[data-testid=control-editor-discard]")
    page.wait_for_timeout(1000)
    page.click('[data-testid="delete-copy.gcode"]')
    w.wait("the question", lambda: "Really" in page.inner_text('[data-testid="delete-copy.gcode"]'), 30)
    changed = PROGRAM.replace("X5", "X8", 1).encode()
    outside_edit(w, "copy.gcode", changed)
    page.click('[data-testid="delete-copy.gcode"]')
    page.wait_for_timeout(3000)
    w.check(card_bytes(w, board, "copy.gcode") == changed, "a file changed after the question is not deleted")
    w.errors[seen:] = [e for e in w.errors[seen:] if "412" not in e]  # the refusals asked for above

    # The card takes a save and the answer is lost.
    page.click('[data-testid="edit-part.gcode"]')
    w.wait("the card file to open", lambda: "part.gcode" in editing() and text() == edited, 60)
    fill(edited.replace("G1 X6", "G1 X4", 1))

    def lose_answer(route) -> None:
        if route.request.method != "PUT":
            route.continue_()
            return
        route.fetch()
        route.abort()

    page.route("**/sd/**", lose_answer)
    seen, before = len(w.errors), len(traffic.writes)
    save()
    w.wait("the save to be recognised", lambda: page.is_disabled("[data-testid=control-editor-save]") and "Same as the card" in editing(), 60)
    page.unroute("**/sd/**")
    w.errors[seen:] = [e for e in w.errors[seen:] if "ERR_FAILED" not in e]
    w.check(b"G1 X4" in card_bytes(w, board, "part.gcode") and len(traffic.writes) == before + 1, "a lost answer is checked on the card, not written again")

    # The browser refuses to store: the text stays and nothing claims to be saved.
    page.evaluate("""() => { const put = IDBObjectStore.prototype.put; window.__allow = () => { IDBObjectStore.prototype.put = put; };
        IDBObjectStore.prototype.put = function () { throw new DOMException('full', 'QuotaExceededError'); }; }""")
    fill(text() + "; one more line\n")
    page.wait_for_timeout(2500)
    w.check(not saved_locally() and "one more line" in text(), "a full browser store is admitted", status=editing())
    w.screenshot("store-full")
    page.evaluate("() => window.__allow()")
    fill(text() + "; and another\n")
    w.wait("the draft to be kept again", saved_locally, 30)

    # Two tabs change one draft.
    with page.expect_popup() as popup:
        page.evaluate("() => { window.open(location.href); }")
    other = popup.value
    other.wait_for_function("() => window.__workshop !== undefined", timeout=300_000)
    other.wait_for_timeout(4000)
    other.evaluate("id => window.__workshop.open_computer(id)", laptop)
    other.wait_for_selector("[data-testid=control-files]")
    if not other.locator("[data-testid=control-editor-text]").count():
        other.locator("[data-testid=control-drafts] button", has_text="part.gcode").first.click()
    other.wait_for_selector("[data-testid=control-editor-text]")
    both = text()
    other.fill("[data-testid=control-editor-text]", both + "; from the other tab\n")
    other.wait_for_timeout(2500)
    fill(both + "; from this tab\n")
    page.wait_for_timeout(2500)
    other.close()
    reload(w)
    open_laptop(w, laptop)
    page.wait_for_selector("[data-testid=control-drafts]")
    kept = []
    count = page.locator("[data-testid=control-drafts] button").count()
    for index in range(count):
        page.locator("[data-testid=control-drafts] button").nth(index).click()
        page.wait_for_selector("[data-testid=control-editor-text]")
        page.wait_for_timeout(1500)
        kept.append(text())
        page.click("[data-testid=control-editor-close]")
        page.wait_for_timeout(500)
    w.check(any("from the other tab" in t for t in kept) and any("from this tab" in t for t in kept), "both tabs' texts are kept", drafts=count)
    for _ in range(count):
        page.locator("[data-testid=control-drafts] button").first.click()
        page.wait_for_selector("[data-testid=control-editor-discard]")
        page.click("[data-testid=control-editor-discard]")
        page.click("[data-testid=control-editor-discard]")
        page.wait_for_timeout(800)

    # Only the Play button starts it, once, on this board.
    w.check(traffic.starts() == [], "nothing has started so far")
    play = '[data-testid="play-part.gcode"]'
    w.wait("the machine to be ready", lambda: page.is_enabled(play), 600)
    tip = lambda: w.get(f"/sessions/{w.session()}/state")["machine"]["tool"]["tip_mm"]
    start = tip()
    page.dblclick(play)
    w.wait("the plotter to draw the saved program", lambda: tip()[0] > start[0] + 18.5, 60)
    w.settle(5)
    ws = next(u["url"] for u in board_of(w, plotter)["urls"] if u["url"].startswith("ws"))
    w.check(len(traffic.starts()) == 1 and traffic.starts()[0][0].startswith(ws.rstrip("/")), "one start reached this board", starts=traffic.starts())
    w.check(abs(tip()[0] - start[0] - 19) < 0.2, "the machine moved as the saved text says", moved=tip()[0] - start[0])
    page.locator("[data-testid=control-recent] summary").click()
    w.check("part.gcode" in page.inner_text("[data-testid=control-recent]"), "the program is among the recent ones")
    w.screenshot("played")

    # A first command behind a byte order mark is lost on the board, so the editor says so.
    (folder / "mark.gcode").write_bytes(b"\xef\xbb\xbfG91\nG1 X2 F600\nG1 X2\nG90\n")
    x, y = middle(w, "[data-testid=desktop]")
    drag_files(w, [folder / "mark.gcode"], x, y)
    w.wait("the warning about the mark", lambda: page.is_visible("[data-testid=control-mark]"), 40)
    w.screenshot("mark")
    fill("; start\n" + text())
    w.wait("the warning to go", lambda: page.locator("[data-testid=control-mark]").count() == 0, 20)
    w.wait("the page to be still", lambda: _still(page), 20)
    w.check(_still(page), "the laptop never left its place")

    # The outages were made on purpose.
    w.errors[:] = [e for e in w.errors if "Failed to fetch" not in e and "ERR_FAILED" not in e and "ERR_INTERNET_DISCONNECTED" not in e]


def _still(page) -> bool:
    return page.locator("[data-testid=computer]").evaluate("e => { let y = 0; for (let p = e; p; p = p.parentElement) y += p.scrollTop; return y; }") == 0
