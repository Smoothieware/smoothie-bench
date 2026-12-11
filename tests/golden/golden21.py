"""Golden scenario 21: with "open parcels as they arrive", an order lands unpacked."""


def run(w) -> None:
    page = w.page
    page.click("[data-testid=workshop-settings-toggle]")
    page.check("[data-testid=setting-skip-unboxing]")
    page.click("[data-testid=workshop-settings-toggle]")
    w.order(["caliper_150"])
    w.wait("the parcel to open by itself",
           lambda: any(i["catalogue_id"] == "caliper_150" for i in w.items().values()), 120)
    page.wait_for_timeout(3000)
    w.check(page.locator("[data-testid=workshop-parcels]").count() == 0, "the order arrives unpacked")
    w.screenshot("unpacked-on-arrival")
