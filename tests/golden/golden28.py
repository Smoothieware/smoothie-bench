"""Golden scenario 28: with the board's client slots taken, the control app says why it cannot connect."""


def run(w) -> None:
    w.order(["mill_desktop_3axis"])
    w.open_parcels()
    w.select(w.item("mill_desktop_3axis"))
    w.page.click("[data-testid=item-power]")
    w.wait("the mill to run", lambda: w.session() and w.get(f"/sessions/{w.session()}")["state"] == "running", 600)
    w.page.wait_for_timeout(5000)
    board = w.get("/boards")["items"][0]
    # The firmware serves its control socket at /command on the WebSocket redirect port.
    redirect = board["urls"][1]["url"]
    url = "ws://" + redirect.split("://", 1)[1].rstrip("/") + "/command"
    # Outside software holding every slot the board has.
    # Chromium connects to one host one socket at a time, and a booting board answers late: add them one by one.
    w.page.evaluate("() => { window.__others = []; }")
    add = """url => new Promise(resolve => {
        const socket = new WebSocket(url);
        window.__others.push(socket);
        socket.onopen = () => resolve('open');
        socket.onclose = event => resolve(`closed ${event.code}`);
        setTimeout(() => resolve('no answer'), 30000);
    })"""
    w.wait("the board to accept a client", lambda: w.page.evaluate(add, url) == "open", 600)
    answers = [w.page.evaluate(add, url) for _ in range(13)]
    held = w.page.evaluate("() => window.__others.filter(socket => socket.readyState === 1).length")
    w.check(held < 14 and answers[-1] != "open", "the board refuses some of fourteen clients", open=held, answers=answers)
    w.computer("control")
    w.wait("the explanation", lambda: "at most 12 network clients" in w.page.inner_text("[data-testid=control-trouble]") if w.page.query_selector("[data-testid=control-trouble]") else False, 300)
    w.check(True, "a full board is explained in the control app")
    w.screenshot("board-busy")
    w.page.evaluate("() => window.__others.forEach(socket => socket.close())")
    # Refused connections are the thing under test.
    w.errors[:] = [line for line in w.errors if "WebSocket" not in line]
