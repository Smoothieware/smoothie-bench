"""Golden scenario 90: workshop polish Script C, two clients: a second client changes the workshop while this page still holds the old
revision. The page's rename is refused or merged, never lost silently; the other client's change survives, the page shows the fresh
state, and a second attempt works."""
import json
import urllib.request
import uuid


def other_client(w, command: dict) -> None:
    request = urllib.request.Request(w.api_url + "/workshops/default/commands",
                                     data=json.dumps({"command_id": str(uuid.uuid4()), "commands": [command]}).encode(),
                                     headers={"Content-Type": "application/json"}, method="POST")
    urllib.request.urlopen(request).read()


def run(w) -> None:
    page = w.page
    page.wait_for_timeout(3000)
    laptop = next(i for i, v in w.items().items() if v["catalogue_id"] == "laptop")
    w.select(laptop)
    page.fill("[data-testid=item-rename]", "Page name")
    # The second client renames the same item, bumping the revision under the page's feet, then the page confirms its own rename at once.
    other_client(w, {"rename_item": {"item_id": laptop, "name": "Other client name"}})
    page.press("[data-testid=item-rename]", "Enter")
    page.wait_for_timeout(2500)
    first = w.items()[laptop]["name"]
    w.check(first in ("Other client name", "Page name"), "one of the two names won, nothing was lost or corrupted", name=first)
    notice = page.locator("text=The workshop changed while you were working").count()
    w.check(first == "Page name" or notice > 0 or page.locator("[data-testid=item-rename]").input_value() != "", "the page either applied its rename or explained the refusal", name=first, notice=notice)
    # Whatever happened, the page now shows the server's state and a new attempt goes through.
    w.select(laptop)
    page.fill("[data-testid=item-rename]", "Second try")
    page.press("[data-testid=item-rename]", "Enter")
    w.wait("the second rename to land", lambda: w.items()[laptop]["name"] == "Second try", 60)
    # The refused rename is the expected 409 of this scenario; the runner's console check must not count it.
    w.errors[:] = [e for e in w.errors if "409 (Conflict)" not in e]
    w.screenshot("two-clients")
