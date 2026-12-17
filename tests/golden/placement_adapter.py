"""Test-only access for injecting changes during live pointer gestures."""


def capture_room(page):
    page.evaluate("""async () => {
        const url = performance.getEntriesByType('resource').find(e => e.name.includes('/three/workshop/WorkshopScene.ts')).name;
        const {WorkshopScene} = await import(url);
        const sample = WorkshopScene.prototype.placement_sample;
        try {
            WorkshopScene.prototype.placement_sample = function() { window.testRoom = this; return sample.call(this); };
            window.__workshop.placement();
        } finally { WorkshopScene.prototype.placement_sample = sample; }
    }""")



def verify_contact(w, item, preview, pointer, writes):
    page = w.page
    page.wait_for_timeout(650)
    assert len(writes) == 1, writes
    grip = page.evaluate("""([id,preview,px,py]) => {
        const node = testRoom.item_meshes.get(id);
        const point = node.localToWorld(originalContact.clone());
        const error_mm = 1000 * Math.hypot(point.x - preview[0], point.z - preview[2]);
        const world_mm = point.toArray().map(n => 1000*n);
        const screen = point.project(testRoom.eye.camera);
        const rect = testRoom.canvas.getBoundingClientRect();
        const correction_px = Math.hypot(rect.left + rect.width * (1+screen.x)/2 - px,
                                         rect.top + rect.height * (1-screen.y)/2 - py);
        return {world_mm, error_mm, correction_px};
    }""", [item, preview["grip"], *pointer])
    w.check(grip["error_mm"] <= 0.1 and grip["correction_px"] <= 24,
            "original contact lands on the preview", receiver=preview["proposal"]["receiver"],
            proposal=preview["proposal"]["serial"], revision=w.get("/workshops/default")["revision"], commands=len(writes), grip=grip)
