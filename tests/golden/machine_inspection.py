"""Live mill, handwheel release, actual travel and component labels."""
from machine_operation import prepare, capture_room, emit, casing
from golden109 import override_of
from websockets.sync.client import connect


def carriage(w):
    page = w.page
    point = page.evaluate("""() => {
        const r=testRoom, rect=r.canvas.getBoundingClientRect(), spots=[];
        for (const root of r.stage.targets) root.traverseVisible(n=>{
            if(n.userData.instrument?.axis_id!=='x')return;
            n.traverseVisible(mesh=>{
                if(!mesh.isMesh)return;
                mesh.geometry.computeBoundingBox();
                const p=mesh.localToWorld(mesh.geometry.boundingBox.getCenter(mesh.position.clone())).project(r.eye.camera);
                spots.push([rect.left+(1+p.x)*rect.width/2,rect.top+(1-p.y)*rect.height/2]);
            });
        });
        return spots.find(([clientX,clientY])=>{
            r.set_ray({clientX,clientY});return r.pick()?.node?.userData.instrument?.axis_id==='x';
        });
    }""")
    w.check(bool(point), "X carriage visible", point=point)
    return point


def run(w):
    page = w.page
    page.add_init_script("performance.setResourceTimingBufferSize(5000)")
    writes = []
    page.on("websocket", lambda socket: socket.on("framesent", lambda data: writes.append(data.strip()) if isinstance(data,str) and data.strip().startswith(("$J", "\x18", "\x19", "M220", "M221", "M106", "M107", "M140", "!", "~")) else None))
    mill, printer, hand = prepare(w)
    page.reload()
    page.wait_for_function("() => !!window.__workshop?.camera")
    capture_room(page)
    page.wait_for_timeout(2500)
    w.select(mill)
    page.click("[data-testid=item-power]")
    board_id = w.items()[mill]["kind"]["machine"]["board_ids"][0]

    def board():
        return next(b for b in w.get("/boards")["items"] if b["definition"]["board_id"] == board_id)

    session = w.wait("mill startup", lambda: board()["session_id"], 90)
    state = lambda: w.get(f"/sessions/{session}/state")
    w.wait("real motion session", lambda: state()["session"]["state"] == "running")
    page.wait_for_timeout(4000)
    emit("progress", phase=page.evaluate("id=>testRoom.towers.phases.get(id)", mill),
         item=w.items()[mill]["state"], axes=state()["machine"]["axes"], warnings=[v["code"] for v in state()["warnings"]][:10])
    page.click("[data-testid=item-machine-view]")
    page.wait_for_function("() => !!(window.__workshop.camera().ready && testRoom.tray.tray)", timeout=30000)
    page.wait_for_timeout(1200)
    reduced = page.evaluate("matchMedia('(prefers-reduced-motion: reduce)').matches")
    w.check(page.evaluate("testRoom.eye.is_reduced_motion") == reduced, "scene motion preference", reduced=reduced)
    w.screenshot("stage")
    emit("progress", targets=page.evaluate("""() => {
        const data = {};
        for(const root of testRoom.stage.targets) root.traverseVisible(n=>{
            if(n.userData.instrument) data[n.name || n.uuid]=n.userData.instrument;
        });
        return Object.entries(data).slice(0,14)
    }"""))
    grip = casing(page)
    w.check(bool(grip), "handwheel casing", grip=grip)
    w.check(override_of(w, mill) == 100, "mill command socket ready")
    grip = casing(page)
    page.mouse.click(*grip)
    page.wait_for_function("""()=>document.querySelector('[data-testid=pendant-state]')?.innerText==='connected'""", timeout=120000)
    page.wait_for_function("""()=>document.querySelector('[data-testid=pendant-home]')?.disabled===false""", timeout=90000)
    page.click('[data-testid=pendant-step-1]')
    old = state()["machine"]["axes"][0]["position"]
    page.locator('[data-testid=pendant-wheel]').press("ArrowRight")
    page.wait_for_timeout(2000)
    emit("progress", writes=writes, jog=state()["machine"]["axes"][0], display=page.inner_text("[data-testid=pendant-display]"))
    w.wait("X jog", lambda: abs(state()["machine"]["axes"][0]["position"]-old-1)<.01, 30)
    w.check(not w.items()[printer]["state"]["powered"], "one mill jog only", x=old+1)
    w.screenshot("jog")
    page.keyboard.press("Escape")
    point = carriage(w)
    page.mouse.move(*point)
    page.wait_for_function("value=>document.querySelector('[data-testid=room-hint]')?.innerText.includes(value)",
                           arg=f"Physical: {old+1:.2f} mm", timeout=10000)
    w.screenshot("jog-reading")
    prior = list(writes)
    page.mouse.dblclick(*point)
    page.wait_for_timeout(800)
    w.check(writes == prior and not page.evaluate("id=>testRoom.work_lights.get(id)", mill)
            and w.items()[mill]["state"]["powered"], "inspection double click leaves controls alone")
    # A detail camera may now own the view. Return to the machine framing.
    w.leave_machine_view()
    w.select(mill)
    page.click("[data-testid=item-machine-view]")
    page.wait_for_function("() => !!(window.__workshop.camera().ready && testRoom.tray.tray)")
    port = next(r["host_port"] for r in board()["status"]["ports"]["redirects"] if r["name"] == "ws")
    with connect(f"ws://127.0.0.1:{port}/command", open_timeout=90, ping_interval=None) as socket:
        motor = lambda: next(v for v in state()["machine"]["peripherals"] if v["kind"]=="spindle")
        socket.send("M3 S50\n")
        w.wait("spindle running",lambda: motor()["value"]>0,60)
        indexes=page.wait_for_function("""id=>{
            const values=[];
            testRoom.item_meshes.get(id).traverse(n=>{if(n.userData.speed_key)values.push(n.userData.speed_key)});
            return values.some(v=>Number(v.split('/')[0])>0 && Number(v.split('/')[1])>0) && values
        }""",arg=mill,timeout=30000).json_value()
        speed=motor()
        w.check(speed["spindle"]["target_rpm"]>0 and indexes and float(indexes[0].split('/')[0])>0, "live spindle indices", spindle=speed, indices=indexes)
        w.screenshot("turning")
        socket.send("M5\n")
        w.wait("motor off", lambda: not motor()["is_on"],60)
        coast=motor()
        w.check(coast["value"]>0 and coast["spindle"]["target_rpm"]==0, "coasting after M5", rpm=coast["value"])
        w.wait("coast below one displayed revolution per minute", lambda: abs(motor()["value"])<1,180)
        emit("progress", stopped=motor()["value"])
        for line in ["G91", "G1 X-160 F3000", "G90"]:
            socket.send(line+"\n")
        page.wait_for_function("id=>testRoom.towers.phases.get(id)==='running'", arg=mill, timeout=30000)
        w.screenshot("motion")
        def at_stop():
            x=state()["machine"]["axes"][0]
            return x["position"] < .01 and abs(x["firmware_position"]+159) < .01
        w.wait("travel stop and completed firmware travel", at_stop, 120)
    page.wait_for_timeout(2000)
    axis = state()["machine"]["axes"][0]
    w.check(abs(axis["firmware_position"]-axis["position"])>.01, "physical and firmware positions diverged", axis=axis)
    point = carriage(w)
    page.mouse.move(*point)
    page.wait_for_timeout(600)
    page.mouse.click(*point)
    page.mouse.move(8,8)
    error = axis["position"]-axis["firmware_position"]
    text = page.wait_for_function("""expected=>{
        const text=document.querySelector('[data-testid=room-hint]')?.innerText;
        return text?.includes(expected) && text;
    }""",arg=f"{error:+.2f} mm".replace("-", "−"),timeout=30000).json_value()
    w.check(f"{error:+.2f} mm".replace("-", "−") in text and "Physical" in text and "Firmware" in text, "pinned discrepancy", text=text)
    w.screenshot("travel-stop")
    page.keyboard.press("Escape")
    grip = casing(page)
    page.mouse.click(*grip)
    page.wait_for_function("""()=>document.querySelector('[data-testid=pendant-home]')?.disabled===false""", timeout=90000)
    before = page.evaluate("testRoom.tray.tray.group.position.toArray()")
    page.locator("[data-testid=pendant-wheel]").press("Alt+ArrowRight")
    w.check(page.evaluate("testRoom.tray.tray.group.position.toArray()") != before, "keyboard tray move")
    page.locator("[data-testid=pendant-wheel]").press("Alt+ArrowLeft")
    w.check(sum(line.startswith("$J") for line in writes)==1, "tray keys did not jog", writes=writes)
    page.click("[data-testid=pendant-key-continuous]")
    page.locator("[data-testid=pendant-wheel]").press("ArrowRight")
    page.mouse.move(*grip)
    page.mouse.down()
    page.mouse.move(grip[0]+300,grip[1]+40,steps=6)
    page.mouse.up()
    page.wait_for_timeout(1000)
    w.check(writes.count("\x19")==1, "continuous jog released once", writes=writes)
    if not page.locator("[data-testid=pendant-stop]").count():
        w.leave_machine_view()
        w.select(hand)
        page.click("[data-testid=item-use-pendant]")
        page.wait_for_function("""()=>document.querySelector('[data-testid=pendant-home]')?.disabled===false""", timeout=90000)
    page.click("[data-testid=pendant-stop]")
    page.wait_for_function("id=>testRoom.towers.phases.get(id)==='fault'", arg=mill, timeout=30000)
    page.wait_for_timeout(1000)
    w.check(page.evaluate("id=>testRoom.towers.phases.get(id)",mill)=="fault", "alarm persists", writes=writes)
    w.screenshot("fault")
