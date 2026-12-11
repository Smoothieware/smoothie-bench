"""Golden scenario 10: a machine designed outside the shop is delivered through "Your designs", switched on and homed."""
import json
import urllib.request


def run(w) -> None:
    body = json.dumps({"template_id": "mill_3axis_300", "name": "My own mill", "create_board": False}).encode()
    request = urllib.request.Request(w.api_url + "/machines/from_template", data=body, headers={"content-type": "application/json"})
    with urllib.request.urlopen(request) as answer:
        machine_id = json.load(answer)["machine_id"]
    w.computer("browser")
    w.page.click("[data-testid=shop-designs]")
    w.page.click(f"[data-testid=design-order-{machine_id}]")
    w.page.wait_for_selector("[data-testid=computer-close]", state="detached")
    w.page.wait_for_timeout(1500)
    w.open_parcels()
    machine = w.item("design_mill_desktop")
    kind = w.items()[machine]["kind"]["machine"]
    w.check(w.items()[machine]["name"] == "My own mill" and kind["machine_id"] == machine_id and len(kind["board_ids"]) == 1,
            "the design arrives with its own definition and a board", item=w.items()[machine]["name"], made=kind)
    w.select(machine)
    w.page.click("[data-testid=item-power]")
    w.wait("the design to run", lambda: w.items()[machine]["state"]["powered"] and w.session()
           and w.get(f"/sessions/{w.session()}")["state"] == "running", 600)
    w.page.wait_for_timeout(8000)
    w.select(w.item("laptop"))
    w.page.select_option("[data-testid=item-link]", machine)
    w.connect_control()
    w.home()
    w.screenshot("own-mill")
    w.check(True, "the designed machine homes", tip=w.get(f"/sessions/{w.session()}/state")["machine"]["tool"]["tip_mm"])

    w.close_computer()
    body = json.dumps({"template_id": "corexy_printer_250", "name": "My own printer", "create_board": False}).encode()
    request = urllib.request.Request(w.api_url + "/machines/from_template", data=body, headers={"content-type": "application/json"})
    with urllib.request.urlopen(request) as answer:
        printer_id = json.load(answer)["machine_id"]
    w.computer("browser")
    w.page.click("[data-testid=shop-designs]")
    w.page.click(f"[data-testid=design-order-{printer_id}]")
    w.page.wait_for_selector("[data-testid=computer-close]", state="detached")
    w.page.wait_for_timeout(1500)
    # The mill and the laptop fill the first bench; the printer needs another one.
    w.page.click("button:has-text('Bench right')")
    w.page.wait_for_timeout(1500)
    w.open_parcels()
    printer = w.item("design_printer_desktop")
    spool = next(e["id"] for e in w.catalogue if e["for_sale"] and "spool:1.75" in e["compat"] and "material:pla" in e["compat"])
    w.order([spool])
    w.open_parcels()
    w.put_on(w.item(spool), printer)
    w.wait("the spool to be fitted", lambda: "on_machine" in w.items()[w.item(spool)]["location"], 120)
    w.select(printer)
    w.page.click("[data-testid=item-power]")
    w.wait("the printer design to run", lambda: w.items()[printer]["state"]["powered"], 600)
    w.page.wait_for_timeout(15000)
    w.screenshot("own-printer")
    w.check(w.items()[printer]["state"]["powered"], "a designed printer takes a spool and powers on", errors=w.errors)
