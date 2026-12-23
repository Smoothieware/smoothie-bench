"""Lose focus and change the target of a live continuous jog."""
from machine_operation import capture_room, override_of, prepare


def run(w):
    page = w.page
    writes = []
    def listen(socket):
        def sent(data):
            if isinstance(data, str) and data.strip().startswith(("$J", "\x19", "\x18", "M220", "M221")):
                writes.append((socket.url, data.strip()))
        socket.on("framesent", sent)
    page.on("websocket", listen)
    mill, printer, hand = prepare(w)
    page.reload()
    page.wait_for_function("() => !!window.__workshop?.camera")
    capture_room(page)
    page.wait_for_timeout(3000)
    boards = {}
    for item in (mill, printer):
        w.select(item)
        page.click("[data-testid=item-power]")
        identifier = w.items()[item]["kind"]["machine"]["board_ids"][0]
        def running():
            return next((b for b in w.get("/boards")["items"]
                         if b["definition"]["board_id"] == identifier and b["status"]["state"] == "running"), None)
        boards[item] = w.wait("powered board", running, 90)
        w.check(override_of(w, item) == 100, "board ready", item=item)
    def positions():
        session = boards[printer]["session_id"]
        return [a["position"] for a in w.get(f"/sessions/{session}/state")["machine"]["axes"]]
    before = positions()
    port = next(p["host_port"] for p in boards[mill]["status"]["ports"]["redirects"] if p["name"] == "ws")
    w.select(hand)
    page.click("[data-testid=item-use-pendant]")
    ready = "()=>document.querySelector('[data-testid=pendant-home]')?.disabled===false"
    page.wait_for_function(ready, timeout=120000)
    page.click("[data-testid=pendant-key-continuous]")
    for target in (None, printer):
        page.locator("[data-testid=pendant-wheel]").evaluate("""(wheel, target)=>{
            wheel.dispatchEvent(new KeyboardEvent('keydown',{key:'ArrowRight',bubbles:true,cancelable:true}));
            if (!target) return window.dispatchEvent(new Event('blur'));
            const link=document.querySelector('[data-testid=item-link]');
            link.value=target;
            link.dispatchEvent(new Event('change',{bubbles:true}));
        }""", target)
        if target:
            page.wait_for_function("id=>document.querySelector('[data-testid=item-link]')?.value===id", arg=target)
        page.wait_for_timeout(1200)
        page.wait_for_function(ready, timeout=120000)
        count = 2 if target else 1
        w.check(len(writes) == 2*count and all(f":{port}/" in url and
                (data == "\x19" if i%2 else data.startswith("$J")) for i,(url,data) in enumerate(writes)),
                "release once on original mill", target=target, writes=writes)
    w.check(before == positions(), "printer remained still after reconnect", axes=before)
    w.screenshot("relinked")
