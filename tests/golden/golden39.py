"""Golden scenario 39: order and unbox with the system asking for reduced motion."""


def run(w) -> None:
    w.page.emulate_media(reduced_motion="reduce")
    w.page.reload()
    w.page.wait_for_selector("[data-testid=workshop-page]", timeout=300_000)
    w.page.wait_for_timeout(2000)
    w.check(w.page.evaluate("() => matchMedia('(prefers-reduced-motion: reduce)').matches"), "the page sees the reduced motion preference")
    w.order(["caliper_150"])
    w.open_parcels()
    w.check(any(i["catalogue_id"] == "caliper_150" for i in w.items().values()), "the parcel opens and the calipers are out")
    w.screenshot("reduced-motion")
