"""Profile 86 (prints numbers): where the page's JavaScript time goes with a powered mill and its live screen, by function (top 25 by self time) and by script file."""
from golden63 import _wait_for_board_socket
from workshop import emit

SECONDS = 15


def run(w) -> None:
    w.order(["mill_desktop_3axis"])
    w.open_parcels()
    mill = w.item("mill_desktop_3axis")
    w.select(mill)
    w.page.click("[data-testid=item-power]")
    w.wait("the mill to run", lambda: w.session() and w.get(f"/sessions/{w.session()}")["state"] == "running", 600)
    _wait_for_board_socket(w)
    w.wait("a live picture of the screen", lambda: any(r[0] == mill and r[1] >= 3 for r in w.page.evaluate("() => window.__panel_frames()")), 600)
    w.page.wait_for_timeout(5000)
    cdp = w.page.context.new_cdp_session(w.page)
    cdp.send("Profiler.enable")
    cdp.send("Profiler.setSamplingInterval", {"interval": 500})
    cdp.send("Profiler.start")
    w.page.wait_for_timeout(SECONDS * 1000)
    profile = cdp.send("Profiler.stop")["profile"]
    nodes = {node["id"]: node for node in profile["nodes"]}
    deltas = profile["timeDeltas"]
    self_us: dict[int, float] = {}
    for sample, delta in zip(profile["samples"], deltas):
        self_us[sample] = self_us.get(sample, 0.0) + delta
    total = sum(self_us.values())
    by_function: dict[str, float] = {}
    by_file: dict[str, float] = {}
    for node_id, micros in self_us.items():
        frame = nodes[node_id]["callFrame"]
        name = frame["functionName"] or "(anonymous)"
        url = frame["url"].rsplit("/", 1)[-1][:60] or frame["url"] or "(native)"
        by_function[f"{name} [{url}:{frame['lineNumber']}]"] = by_function.get(f"{name} [{url}:{frame['lineNumber']}]", 0.0) + micros
        by_file[url] = by_file.get(url, 0.0) + micros
    emit("result", profile_seconds=SECONDS, sampled_s=round(total / 1e6, 2),
         top_functions=[[key, round(value / 1e6 / SECONDS, 4)] for key, value in sorted(by_function.items(), key=lambda item: -item[1])[:25]],
         top_files=[[key, round(value / 1e6 / SECONDS, 4)] for key, value in sorted(by_file.items(), key=lambda item: -item[1])[:12]])
    w.check(total > 0, "the profiler sampled the page")
