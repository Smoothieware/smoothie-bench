# Camera rendering

smoothie-bench renders the published state of a running machine into colour, metric depth, segmentation and
camera-space normal images. Captures use the same machine pose and shared tri-dexel workpiece as the Simulation
page. The Simulation camera panel provides a live preview, a PNG download and calibration. In Configuration,
the camera preview sends the unsaved definition and uses the active machine's pose.

## Configure a camera

Choose a world, machine, part, tool-carrier, link or orbit mount in Configuration. A mounted camera follows
its frame as the machine moves. All positions are in millimetres and rotations in degrees. Tool-carrier and
link offsets look down local negative Z, with local positive Y up. A camera with calibrated intrinsics uses
the focal lengths, principal point and skew at its configured image size. An orthographic camera keeps a
constant horizontal span at every distance. This example looks straight down and covers 160 mm:

```toml
[[cameras]]
id = "inspection"
name = "Inspection"
mount = { kind = "world", position_mm = [50.0, 40.0, 160.0], look_at_mm = [50.0, 40.0, 0.0], up = [0.0, 1.0, 0.0] }
lens = { kind = "orthographic", width_mm = 160.0, near_mm = 1.0, far_mm = 5000.0 }
image = { width = 640, height = 480 }
```

Legacy machine files with `camera_id`, `attached_to`, `offset` and `fov_deg` still load. The camera API
returns the current nested definition.

Start a machine session before requesting images. `--render auto` selects an available Vulkan device.
`--render software` selects the Mesa software Vulkan driver, which can run without a graphics card.
`--render gpu` requires a hardware adapter. `--render off` disables camera images. Use `--render-workers 2`
to allow two independent captures to render concurrently. Check `/api/v1/version` for the active adapter.

## Capture over HTTP

Point `BENCH_URL` at your running server. These examples use its mill template and the overview camera.

```sh
export BENCH_URL=http://127.0.0.1:19000
export CAMERA="$BENCH_URL/api/v1/machines/mill_3axis_300/cameras/overview"
curl --fail "$CAMERA/render.png?size=640x480" -o camera.png
curl --fail "$CAMERA/info" -o calibration.json
curl --fail --no-buffer "$CAMERA/stream.mjpg?fps=2&size=640x480" -o camera.mjpg
```

An image is 16 to 4096 pixels per side and at most 16 777 216 pixels. A `size`, `width` or `height` outside that gets `400 invalid_query` before any rendering starts.

| Method and suffix | Response |
| --- | --- |
| `GET /render.png` | Colour PNG |
| `GET /render.jpg?quality=85` | Colour JPEG |
| `GET /depth.pfm` | Little-endian float32 depth in metres, stored bottom row first. Background is positive infinity. |
| `GET /depth.png?near=1&far=5000` | 16-bit grayscale depth mapped linearly across the provided millimetre interval. Background is 65535. |
| `GET /segmentation.u32` | Two little-endian uint32 dimensions, width followed by height, then one little-endian ID per pixel in row order |
| `GET /segmentation.png` | RGB bytes encode class, instance high byte, and instance low byte. ID zero represents background. |
| `GET /normals.png` | Camera-space XYZ normal components mapped from `[-1, 1]` to `[0, 255]` in RGB |
| `GET /info` | Calibration and image dimensions |
| `GET /stream.mjpg?fps=2` | Multipart JPEG stream, with a requested rate between 1 and 30 frames per second |
| `POST /batch` | Multipart colour PNG, depth PFM and raw segmentation from one capture. An optional JSON `passes` array can select `color`, `depth`, `segmentation` and `normals`. |
| `POST /render` | Single image with optional JSON `output`, `size`, `pose_offset`, `effects`, `noise_seed`, `lighting` and `material_colors` overrides |

`GET /api/v1/machines/{machine}/scene.json` returns named scene geometry and transforms. The cameras collection
supports `GET` and `POST`. An individual camera supports `GET`, `PUT` and `DELETE`. For write operations,
`?persist=true` updates the machine definition. Edits without it last until the server restarts.
`POST /api/v1/machines/{machine}/cameras/preview` takes a camera definition and returns a PNG without saving it.

`render` and `batch` accept `material_colors` as a map from material names to three sRGB bytes, for
example `{"aluminum_6061":[15,80,30]}`. `noise_seed` replaces the seed in any active noise effect for
the capture. These overrides affect colour and are local to the request.

`info` returns row-major `K` intrinsics and `T_world_camera` with translation in metres. In calibrated camera
coordinates, X points right, Y down and Z forward. The pixel origin is the top left. Depth measures the camera's
Z coordinate. For orthographic cameras, the scale entries in `K` are pixels per millimetre. Perspective cameras
can include Brown–Conrady distortion coefficients in `info`. For captures with segmentation,
`X-Segmentation-Legend` contains a base64-encoded JSON map from IDs to scene names. Use `X-Snapshot-Id` and
`X-Sim-Time-Us` to identify the captured simulation state.

## Save aligned dataset samples

This Python example uses `requests` and `numpy`. `session` is the ID of an existing paused simulation. It advances
simulated time in equal increments and stores each batch with the simulation time reported by the camera.

```python
import os
from email import policy
from email.parser import BytesParser
from pathlib import Path
from time import monotonic, sleep

import numpy as np
import requests

base = os.environ["BENCH_URL"] + "/api/v1"
session = "live_mill_3axis_300"
camera = base + "/machines/mill_3axis_300/cameras/overview"
state_url = f"{base}/sessions/{session}/state"
def simulation_time():
    response = requests.get(state_url, timeout=10)
    response.raise_for_status()
    return response.json()["sim_time_us"]

for _ in range(10):
    target = simulation_time() + 100_000
    step = requests.post(f"{base}/sessions/{session}/playback",
                         json={"step": {"sim_time_us": 100_000}}, timeout=10)
    step.raise_for_status()
    deadline = monotonic() + 10
    while simulation_time() < target:
        if monotonic() >= deadline:
            raise TimeoutError("simulation has yet to publish the requested time")
        sleep(0.05)
    capture = requests.post(f"{camera}/batch", params={"resolution": "wait"}, timeout=15)
    capture.raise_for_status()
    content_type = capture.headers["Content-Type"]
    message = BytesParser(policy=policy.default).parsebytes(
        f"Content-Type: {content_type}\r\n\r\n".encode() + capture.content
    )
    sample = Path(capture.headers["X-Sim-Time-Us"])
    sample.mkdir(exist_ok=True)
    for part in message.iter_parts():
        data = part.get_payload(decode=True)
        name = part["Content-ID"]
        (sample / name).write_bytes(data)
        if name == "segmentation.u32":
            width, height = np.frombuffer(data[:8], dtype="<u4")
            ids = np.frombuffer(data[8:], dtype="<u4").reshape(height, width)
            np.save(sample / "labels.npy", ids)
```

A playback request and its snapshot can arrive at different times. Record camera calibration once per fixed
pose, or with each sample for a camera that rides on a moving link. Use a paused pose and a batch when the files
must align.

## Resolution and limits

`resolution=now` captures the currently published detail. `resolution=wait` allows time for the camera's view to
refine. `resolution=full` requests level 0 for visible stock. Check `X-Resolution-Complete` to detect cases where
the available time, workpiece budget or geometry extraction limit capped the detail. Workpiece captures also
report their epoch, tile version range and whether the store stayed stable while the renderer copied it.

Software rendering shares CPU time with simulation. Each renderer defaults to at most four software raster
threads. Lower the image size or preview rate when you need more time for simulation.
A full render queue returns HTTP 429 with `Retry-After: 1`. Renderer startup and recovery can return HTTP 503.
Check `/api/v1/metrics` for queued and in-flight requests, completed renderer jobs, latency percentiles over the
last 256 completions, copied tile bytes and mesh-cache hits. MJPEG parts identify their snapshot, capture time
and renderer worker with `X-Snapshot-Id`, `X-Sim-Time-Us` and `X-Render-Worker-Pid`.

Camera visuals can use geometric GLB and STL assets from the machine's mesh library. Camera lighting can use mounted point
lights, spotlights or a ring around the optical axis. Sensor effects apply to colour only. Noise uses the camera identifier,
the configured seed and the captured simulation time. Record those inputs, the camera configuration and the
graphics driver when regenerating datasets. Compare pixels with tolerances across drivers.
