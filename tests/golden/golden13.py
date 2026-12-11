"""Golden scenario 13: a machine whose board was deleted behind the workshop's back explains itself when switched on."""


def run(w) -> None:
    mill_id = next(e["id"] for e in w.catalogue if e["id"].startswith("mill_desktop_3axis"))
    w.order([mill_id])
    w.open_parcels()
    mill = w.item(mill_id)
    board_id = w.items()[mill]["kind"]["machine"]["board_ids"][0]
    w.delete(f"/boards/{board_id}")
    w.select(mill)
    w.page.click("[data-testid=item-power]")
    w.wait("the explanation", lambda: w.page.locator("[data-testid=workshop-problem]").count() == 1, 120)
    message = w.page.inner_text("[data-testid=workshop-problem]")
    w.screenshot("missing-definition")
    w.check("WKS_MISSING_DEFINITION" in message, "a machine without its board explains what happened and what to do", message=message)
    # The message shows before the switch-off that follows it has been saved.
    w.wait("the machine to be left switched off", lambda: not w.items()[mill]["state"]["powered"], 120)
    w.check(True, "the machine is left switched off")
    # The browser logs the refused start itself as a failed request: that one console line is the thing under test.
    expected = [line for line in w.errors if "/start" in line and "404" in line]
    w.check(len(expected) == 1, "the refused start is the only console error", errors=w.errors)
    w.errors[:] = [line for line in w.errors if line not in expected]
