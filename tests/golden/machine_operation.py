"""Two independent operator panels, using the real simulated firmware and the room's pointer."""
import json
import urllib.request
import uuid

from golden109 import dial_xy, override_of
from placement_adapter import capture_room
from workshop import emit


def post(w, path, body):
    request = urllib.request.Request(w.api_url + path, data=json.dumps(body).encode(), headers={"Content-Type": "application/json"})
    with urllib.request.urlopen(request) as response:
        payload = response.read()
        return json.loads(payload) if payload else None


def prepare(w):
    def command(name, **args):
        return post(w, "/workshops/default/commands", {"command_id": str(uuid.uuid4()), "commands": [{name: args}]})

    pendant = next(e["id"] for e in w.catalogue if e["name"].startswith("Wired pendant"))
    names = ["mill_desktop_3axis", "printer_corexy_250"]
    command("add_slot", side="right", spec=None)
    slots = w.get("/workshops/default")["slots"]
    spool = next(e["id"] for e in w.catalogue if e.get("for_sale") and e["kind"] == "consumable" and "spool:1.75" in e.get("compat", []))
    for index, name in enumerate(names + [pendant, spool, "endmill_3mm"]):
        command("place_order", lines=[{"catalogue_id": name, "quantity": 1}], slot_id=slots[index % 2]["slot_id"])
        for parcel in w.sealed_parcels():
            command("unpack_parcel", item_id=parcel)
    for name in names:
        template = next(e["machine"]["template"] for e in w.catalogue if e["id"] == name)
        machine = post(w, "/machines/from_template", {"template_id": template, "name": name, "create_board": True})["machine_id"]
        board = next(b["definition"]["board_id"] for b in w.get("/boards")["items"] if b["definition"]["machine_id"] == machine)
        command("attach_machine", item_id=w.item(name), machine_id=machine, board_ids=[board])
    mill, printer = map(w.item, names)
    for item, host, mount in [(spool, printer, "spool"), ("endmill_3mm", mill, "tool_mount")]:
        command("move_item", item_id=w.item(item), to={"on_machine": {"machine": host, "mount": mount}})
    hand = w.item(pendant)
    command("link_device", device=hand, target=mill, mode="pinned")
    return mill, printer, hand


def casing(page):
    return page.evaluate("""() => {
        const r=testRoom, g=r.tray.tray.group, rect=r.canvas.getBoundingClientRect();
        for (const z of [-.08,-.06,-.04,0,.04,.06,.08]) for (let x=-.05;x<=.05;x+=.003) {
            const point=g.localToWorld(g.position.clone().set(x,.01,z)).project(r.eye.camera);
            const clientX=Math.round(rect.left+(1+point.x)*rect.width/2), clientY=Math.round(rect.top+(1-point.y)*rect.height/2);
            r.set_ray({clientX,clientY}); const hit=r.pick();
            if(hit?.id===g.userData.item_id && ['face','body'].includes(hit.mesh)) return [clientX,clientY];
        }
    }""")


def run(w):
    page = w.page
    page.add_init_script("performance.setResourceTimingBufferSize(5000)")
    failures, writes = [], []
    page.on("response", lambda r: failures.append([r.status, r.url]) if r.status >= 400 else None)
    page.on("websocket", lambda socket: socket.on("framesent", lambda data: writes.append([socket.url, data.strip()])
            if isinstance(data, str) and data.strip().startswith(('M220', 'M221', 'M106', 'M107', 'M140', '$J', '\x18', '\x19')) else None))
    mill, printer, hand = prepare(w)

    def load():
        page.reload()
        page.wait_for_function("() => !!window.__workshop?.camera")
        capture_room(page)
        page.wait_for_timeout(3000)

    def board(item):
        identifier = w.items()[item]["kind"]["machine"]["board_ids"][0]
        return next(b for b in w.get("/boards")["items"] if b["definition"]["board_id"] == identifier)

    def phase(item):
        return page.evaluate("id => testRoom.towers.phases.get(id)", item)

    def expect(item, wanted, label):
        try:
            observed = page.wait_for_function("""([id,p])=>{
                const phase=testRoom.towers.phases.get(id);
                return phase===p && phase;
            }""", arg=[item, wanted], timeout=45000).json_value()
        except Exception:
            session = board(item)["session_id"]
            sample = w.get(f"/sessions/{session}/state") if session else {}
            emit("warning", phase=phase(item), wanted=wanted, state=w.items()[item]["state"],
                 session=sample.get("session", {}).get("state"), board=board(item)["status"]["state"],
                 warnings=[i["code"] for i in sample.get("warnings", []) if i["severity"] != "info"][:5])
            raise
        w.check(observed == wanted, label, board=board(item)["definition"]["board_id"], phase=observed)
        w.screenshot(label)

    def enter():
        w.select(mill)
        page.click("[data-testid=item-machine-view]")
        page.wait_for_function("() => !!(window.__workshop.camera().ready && testRoom.tray.tray)")
        page.wait_for_timeout(1500)

    load()
    gpu = page.evaluate("window.__workshop.camera().gpu")
    reduced = page.evaluate("matchMedia('(prefers-reduced-motion: reduce)').matches")
    w.check(page.evaluate("testRoom.eye.is_reduced_motion") == reduced, "scene motion preference", reduced=reduced)
    w.check(gpu and not any(s in gpu.lower() for s in ("swiftshader", "llvmpipe", "software")), "GPU workshop", renderer=gpu)
    w.check(not any(w.items()[id]["state"]["powered"] for id in (mill, printer)), "both machines off")
    w.screenshot("off")
    w.rocker_click(mill)
    w.wait("mill power", lambda: w.items()[mill]["state"]["powered"], 20)
    expect(mill, "ready", "idle")
    w.select(printer)
    page.click("[data-testid=item-power]")
    expect(printer, "caution", "printer")
    warnings = w.get(f"/sessions/{board(printer)['session_id']}/state")["warnings"]
    w.check(any(warning["code"] == "ATC_TOOL_LENGTH_UNKNOWN" for warning in warnings), "printer reports unknown tool length")
    page.click("[data-testid=item-work-light]")
    page.wait_for_function("id => testRoom.work_lights.fixtures.has(id)", arg=printer)
    w.check(not page.evaluate("id=>testRoom.work_lights.get(id)", mill), "independent work lights")
    page.keyboard.press("Escape")
    page.wait_for_timeout(2000)
    w.check(override_of(w, mill) == 100, "mill starts at 100 percent")
    w.select(mill)
    page.keyboard.press("Escape")
    page.wait_for_timeout(2500)
    x, y = dial_xy(w, mill, "dial:feed")
    emit("progress", dial=[x,y], hit=page.evaluate("""([clientX,clientY])=>{
        testRoom.set_ray({clientX,clientY});return [testRoom.pick()?.mesh,document.elementFromPoint(clientX,clientY)?.tagName]
    }""",[x,y]))
    w.screenshot("feed-start")
    light = dial_xy(w, mill, "work_light")
    w.check(bool(light), "work light key visible", point=light)
    for wanted in (True, False):
        point = page.evaluate("""([x,y,id])=>{
            const r=testRoom;
            for(const dx of [0,-1,1,-2,2]) for(const dy of [0,-1,1,-2,2]) {
                const clientX=Math.round(x)+dx, clientY=Math.round(y)+dy;
                r.set_ray({clientX,clientY});
                const hit=r.pick();
                if(hit?.id===id && hit.panel==='button:work_light')return [clientX,clientY];
            }
        }""",[*dial_xy(w, mill, "work_light"), mill])
        w.check(bool(point), "work light key under pointer", point=point)
        page.mouse.click(*point)
        page.wait_for_function("([id,on])=>testRoom.work_lights.get(id)===on",arg=[mill,wanted],timeout=6000)
        page.wait_for_timeout(450)
    w.check(not writes, "light does not issue board commands")
    for delta, wanted in [(45, 85), (-45, 100), (30, 100)]:
        page.mouse.move(x-1, y)
        page.mouse.move(x, y)
        page.wait_for_function("id=>performance.now()-testRoom.dials.seen_at.get(id)<1800",arg=mill,timeout=12000)
        page.mouse.down()
        page.mouse.move(x, y + delta, steps=6)
        emit("progress", edit=page.evaluate("id=>testRoom.dials.state(id)", mill))
        if delta == 30:
            page.keyboard.press("Escape")
        page.mouse.up()
        page.wait_for_timeout(3200)
        actual = override_of(w, mill)
        w.check(actual == wanted, "feed readback", expected=wanted, actual=actual, writes=writes)
    port = next(r["host_port"] for r in board(mill)["status"]["ports"]["redirects"] if r["name"]=="ws")
    w.check(all(f":{port}/" in dest for dest,line in writes if line.startswith("M220")), "only mill receives feed", port=port)
    w.check(override_of(w, printer) == 100, "printer feed unchanged")
    w.check([line for _, line in writes if line.startswith("M220")] == ["M220 S85", "M220 S100"], "one write per commit", writes=writes)
    session = board(mill)["session_id"]
    for paused in (True, False):
        post(w, f"/sessions/{session}/playback", {"is_paused": paused, "speed": None})
        expect(mill, "paused" if paused else "ready", "paused" if paused else "resumed")
    enter()
    location = w.items()[hand]["location"]
    pose = lambda: page.evaluate("testRoom.tray.tray.group.position.toArray()")
    before = pose()
    grip = casing(page)
    w.check(bool(grip), "pendant casing reachable", before=before)
    page.mouse.move(*grip)
    page.mouse.down()
    page.mouse.move(grip[0]+120, grip[1]+4, steps=12)
    page.mouse.up()
    page.wait_for_timeout(500)
    after = pose()
    w.check(after != before and location == w.items()[hand]["location"], "only tray pose changed", after=after)
    saved = page.evaluate("""async () => {
        const db=await new Promise((ok,fail)=>{const req=indexedDB.open('smoothie_bench_ui');req.onsuccess=()=>ok(req.result);req.onerror=fail});
        try {
            return await new Promise((ok,fail)=>{const req=db.transaction('tray_positions').objectStore('tray_positions').get(testRoom.tray.tray.key);req.onsuccess=()=>ok(req.result);req.onerror=fail});
        } finally {db.close()}
    }""")
    w.check(saved and len(saved)==2, "tray coordinates stored", saved=saved)
    w.screenshot("moved")
    load()
    enter()
    page.wait_for_function("p=>testRoom.tray.tray.group.position.toArray().every((v,i)=>Math.abs(v-p[i])<1e-6)",arg=after,timeout=30000)
    w.check(all(abs(x-y)<1e-6 for x,y in zip(after,pose())), "tray pose restored", actual=pose())
    w.check(page.evaluate("id=>testRoom.work_lights.get(id)", printer), "printer light preference restored")
    w.leave_machine_view()
    original = board(mill)["status"]["pid"]
    other = board(printer)["status"]["pid"]
    w.select(mill)
    page.click("[data-testid=item-power]")
    w.wait("mill off", lambda: not w.items()[mill]["state"]["powered"])
    w.wait("firmware stopped", lambda: board(mill)["status"]["state"] == "stopped")
    w.check(w.items()[printer]["state"]["powered"] and board(printer)["status"]["pid"] == other, "printer stayed on")
    w.screenshot("mill-off")
    w.select(mill)
    page.click("[data-testid=item-power]")
    w.wait("fresh firmware", lambda: board(mill)["status"]["state"] == "running" and board(mill)["status"]["pid"] != original)
    expect(mill, "ready", "recovery")
    w.check(board(mill)["status"]["pid"] != original, "fresh firmware process", previous=original, current=board(mill)["status"]["pid"], session=board(mill)["session_id"])
    w.check(override_of(w, mill) == 100, "fresh feed")
    keyboard(w, mill, writes)
    emit("progress", network_errors=failures, writes=writes)
    w.check(not failures, "no failed responses")


def keyboard(w, mill, writes):
    page = w.page
    w.select(mill)
    page.click("[data-testid=item-machine-view]")
    page.wait_for_function("() => !!(window.__workshop.camera().ready && testRoom.tray.tray)")
    page.wait_for_timeout(1500)
    if page.locator("[data-testid=control-dock]").count():
        page.click("[data-testid=control-dock-close]")
    w.check(not page.locator("[data-testid=control-dock]").count(), "operate with dock closed")
    page.mouse.move(400,310)
    page.mouse.down()
    page.mouse.move(800,310,steps=14)
    page.mouse.up()
    page.wait_for_timeout(800)
    camera = lambda: page.evaluate("window.__workshop.camera().eye")
    rear = camera()
    dial = page.locator("[data-testid=feed-focus]")
    # Dispatch in the browser as soon as the reading arrives. The driver can
    # otherwise spend the whole two-second freshness window recording frames.
    start = len(writes)
    dial.focus()
    def when_fresh(value, keys):
        page.wait_for_function("""([id,value,keys])=>{
            const button=document.activeElement, d=testRoom.dials;
            if(button.dataset.testid!=='feed-focus' || d.state(id).kind!=='idle'
                || d.state(id).confirmed!==value || performance.now()-d.seen_at.get(id)>=2000)return false;
            for(const key of keys)button.dispatchEvent(new KeyboardEvent('keydown',{key,bubbles:true,cancelable:true}));
            return true;
        }""",arg=[mill,value,keys],timeout=12000)
    from playwright.sync_api import TimeoutError as BrowserTimeout
    try:
        when_fresh(100, ['PageUp','Enter'])
    except BrowserTimeout:
        # A cold command socket may close without a status. Re-focus for
        # one read only, and never retry a write.
        w.check(len(writes)==start and page.evaluate("id=>testRoom.dials.state(id).kind==='idle'", mill),
                "no command on missing readback")
        dial.blur()
        dial.focus()
        when_fresh(100, ['PageUp','Enter'])
    if page.evaluate("testRoom.eye.is_reduced_motion"):
        # Exercise the stale Home read in addition to the direct reset.
        when_fresh(105, [])
        page.wait_for_function("id=>performance.now()-testRoom.dials.seen_at.get(id)>2100", arg=mill, timeout=12000)
        dial.press("Home")
    when_fresh(105, ['Home'])
    when_fresh(100, ['ArrowRight','Escape'])
    w.check([line for _,line in writes[start:]] == ["M220 S105", "M220 S100"], "one write per keyboard change")
    w.check(camera()==rear, "dial Home leaves the orbit unchanged", eye=camera())
    w.check(page.evaluate("id=>testRoom.dials.state(id).kind",mill)=="idle", "keyboard edit cancelled")
    page.keyboard.press("Home")
    page.wait_for_timeout(1800)
    w.check(camera()!=rear,"room Home restores the camera", eye=camera())
    dial.focus()
    w.screenshot("keyboard")
    w.check(override_of(w, mill)==100 and not any(line.startswith("$J") for _,line in writes), "keyboard recovery without motion")
