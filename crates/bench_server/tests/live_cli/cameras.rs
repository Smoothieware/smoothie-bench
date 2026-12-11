//! Camera API checks through the real firmware, simulator and Mesa renderer processes.
use super::{
    board_clocks, free_ports, get_json, http_answers, request_method, signal_child_of, start, wait_for,
    ws_console,
};
use bench_config::definition::{CameraInfo, CameraScene};
use std::collections::{BTreeMap, BTreeSet};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::Path;
use std::time::{Duration, Instant};

const CAMERA: &str = "/api/v1/machines/mill_3axis_300/cameras/overview";
const STATE: &str = "/api/v1/sessions/live_mill_3axis_300/state";
const STOCK: &str = "/api/v1/sessions/live_mill_3axis_300/workpieces";

fn write_mill(data: &Path) {
    std::fs::create_dir_all(data.join("machines")).unwrap();
    std::fs::write(
        data.join("machines/mill_3axis_300.toml"),
        include_str!("../../../bench_config/templates/mill_3axis_300/machine.toml"),
    )
    .unwrap();
}

fn stock_publication(api: u16) {
    let path = "render.png?size=320x240&resolution=now";
    let (initial, reference) = image(api, path);
    let mut reused = false;
    for _ in 0..4 {
        let (headers, rendered) = image(api, path);
        assert_eq!(rendered, reference, "the unchanged scene must produce the same PNG");
        if headers["x-render-mesh-cache-hit"] == "true" {
            assert!(headers["x-render-tile-cache-hits"].parse::<u64>().unwrap() > 0);
            assert_eq!(headers["x-render-tile-bytes-copied"], "0");
            reused = true;
        }
    }
    assert!(reused, "an unchanged stock should be rendered from private chunks and records");
    let replace = r#"{"id":"stock","shape":{"kind":"box","size_mm":[36,32,9]},"origin_in_machine_mm":[90,-60,18],"material":"aluminium_6061","pitch_mm":1.0,"resolution_mode":"full"}"#;
    let response = request_method(api, STOCK, "POST", Some(replace)).unwrap();
    assert!(response.starts_with("HTTP/1.1 201 "), "{response}");
    let summary = get_json(api, &format!("{STOCK}/stock")).unwrap();
    let (updated, rendered) = image(api, path);
    assert_ne!(updated["x-workpiece-epoch"], initial["x-workpiece-epoch"]);
    assert_eq!(updated["x-workpiece-epoch"], summary["epoch"].to_string());
    assert_ne!(rendered, reference, "the first capture after a changed publication must show the new stock");
}

/// Plan 09 step 9.13: a capture reports unfinished detail, waits for refinement, and `full` reaches level 0.
fn live_camera_resolution(api: u16) {
    let replace = r#"{"id":"stock","shape":{"kind":"box","size_mm":[36,32,9]},"origin_in_machine_mm":[90,-60,18],"material":"aluminium_6061","pitch_mm":0.1,"resolution_mode":"optimized"}"#;
    let response = request_method(api, STOCK, "POST", Some(replace)).unwrap();
    assert!(response.starts_with("HTTP/1.1 201 "), "{response}");
    let capture = |query: &str| image(api, &format!("render.png?size=1920x1080&{query}")).0;
    let first = capture("resolution=now");
    let waited = capture("resolution=wait&timeout_ms=10000");
    // One request waits at most 10 s and then reports what it has, so full detail may take several.
    let deadline = Instant::now() + Duration::from_secs(90);
    let full = loop {
        let headers = capture("resolution=full&timeout_ms=10000");
        if headers["x-resolution-complete"] == "true" || Instant::now() >= deadline {
            break headers;
        }
    };
    for headers in [&first, &waited, &full] {
        eprintln!(
            "resolution levels {} to {}, complete {}",
            headers["x-level-min"], headers["x-level-max"], headers["x-resolution-complete"]
        );
    }
    assert_eq!(first["x-resolution-complete"], "false");
    assert_eq!(waited["x-resolution-complete"], "true");
    assert_eq!(full["x-resolution-complete"], "true");
    assert_eq!(full["x-level-max"], "0");
}

fn live_camera_calibration(api: u16) {
    let original = get_json(api, CAMERA).unwrap();
    let mut camera = original.clone();
    camera["lens"] =
        serde_json::json!({"kind":"orthographic", "width_mm":180.0, "near_mm":1.0, "far_mm":5000.0});
    let put = |camera: &serde_json::Value| {
        let response = request_method(api, CAMERA, "PUT", Some(&camera.to_string())).unwrap();
        assert!(response.starts_with("HTTP/1.1 200 "), "{response}");
    };
    put(&camera);
    let info = get_json(api, &format!("{CAMERA}/info?size=360x200")).unwrap();
    assert_eq!(info["projection"]["kind"], "orthographic");
    assert_eq!(info["K"][0][0], 2.0);
    assert_eq!(info["projection"]["width_mm"], 180.0);
    put(&original);
}

fn assert_camera_queue_backpressure(port: u16) {
    let path = format!("{CAMERA}/render.png?size=320x240&resolution=now");
    let mut connections = Vec::new();
    for _ in 0..12 {
        let mut connection = TcpStream::connect(("127.0.0.1", port)).unwrap();
        connection.set_read_timeout(Some(Duration::from_millis(100))).unwrap();
        write!(connection, "GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n").unwrap();
        connections.push(BufReader::new(connection));
    }
    let mut backpressure = false;
    for mut connection in connections {
        let mut status = String::new();
        if connection.read_line(&mut status).is_err() {
            // Both renderer children are intentionally stopped, so queued requests are waiting.
            continue;
        }
        assert!(status.starts_with("HTTP/1.1 429 "), "{status}");
        let mut response = String::new();
        connection.read_to_string(&mut response).unwrap();
        assert!(response.to_ascii_lowercase().contains("retry-after: 1\r\n"), "{response}");
        assert!(response.contains("too_many_requests"), "{response}");
        backpressure = true;
    }
    assert!(backpressure, "a saturated camera queue must reject a request promptly");
    let metrics = get_json(port, "/api/v1/metrics").unwrap();
    assert!(metrics["render_queue_depth"].as_f64().unwrap() >= 2.0, "{metrics}");
}

fn request(port: u16, method: &str, path: &str) -> (String, BTreeMap<String, String>, BufReader<TcpStream>) {
    request_body(port, method, path, "")
}

fn request_body(
    port: u16,
    method: &str,
    path: &str,
    body: &str,
) -> (String, BTreeMap<String, String>, BufReader<TcpStream>) {
    let mut socket = TcpStream::connect(("127.0.0.1", port)).unwrap();
    socket.set_read_timeout(Some(Duration::from_secs(12))).unwrap();
    write!(
        socket,
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    )
    .unwrap();
    let mut socket = BufReader::new(socket);
    let mut status = String::new();
    socket.read_line(&mut status).unwrap();
    let mut headers = BTreeMap::new();
    loop {
        let mut line = String::new();
        assert!(socket.read_line(&mut line).unwrap() > 0);
        if line == "\r\n" {
            break;
        }
        let (key, value) = line.split_once(':').unwrap();
        headers.insert(key.to_ascii_lowercase(), value.trim().into());
    }
    (status, headers, socket)
}

/// A template thumbnail is a 320x240 render, cached and served unchanged afterwards.
fn live_template_thumbnail(api: u16, data: &Path) {
    let fetch = || {
        let path = "/api/v1/machines/templates/mill_3axis_300/thumbnail.png";
        let (status, headers, mut socket) = request(api, "GET", path);
        let mut body = Vec::new();
        socket.read_to_end(&mut body).unwrap();
        assert!(status.starts_with("HTTP/1.1 200 "), "{status} {}", String::from_utf8_lossy(&body));
        assert_eq!(headers["content-type"], "image/png");
        body
    };
    let first = fetch();
    assert_eq!(first[..8], *b"\x89PNG\r\n\x1a\n");
    assert_eq!(first[16..24], [0, 0, 1, 64, 0, 0, 0, 240]);
    assert!(first.len() > 1500, "the machine should be visible, not a flat background");
    assert_eq!(std::fs::read_dir(data.join("cache/thumbnails")).unwrap().count(), 1);
    assert_eq!(fetch(), first);
    std::fs::write(data.join("thumbnail.png"), first).unwrap();
}

fn image(port: u16, name: &str) -> (BTreeMap<String, String>, Vec<u8>) {
    let (status, headers, mut socket) = request(port, "GET", &format!("{CAMERA}/{name}"));
    let mut body = Vec::new();
    socket.read_to_end(&mut body).unwrap();
    assert!(status.starts_with("HTTP/1.1 200 "), "{name}: {status} {}", String::from_utf8_lossy(&body));
    assert_eq!(headers["x-render-backend"], "software");
    (headers, body)
}

fn live_camera_overrides(api: u16, original: &BTreeMap<String, Vec<u8>>) {
    let path = format!("{CAMERA}/batch?size=320x240&resolution=now");
    let capture = |body: &str| {
        let (status, headers, mut socket) = request_body(api, "POST", &path, body);
        let mut payload = Vec::new();
        socket.read_to_end(&mut payload).unwrap();
        assert!(status.starts_with("HTTP/1.1 200 "), "{status} {}", String::from_utf8_lossy(&payload));
        batch_files(&headers["content-type"], &payload)
    };
    let colored = capture(r#"{"material_colors":{"aluminum_6061":[15,80,30]}}"#);
    assert_ne!(colored["render.png"], original["render.png"]);
    for pass in ["depth.pfm", "segmentation.u32"] {
        assert_eq!(colored[pass], original[pass], "{pass} must ignore material colours");
    }

    let with_noise = |seed| {
        capture(&format!(
            r#"{{"effects":[{{"kind":"noise","shot":0.0,"read":0.05,"seed":0}}],"noise_seed":{seed}}}"#
        ))
    };
    assert_ne!(with_noise(17)["render.png"], with_noise(18)["render.png"]);
    let (status, _, _) = request_body(api, "POST", &path, r#"{"material_colors":{"typo":[1,2,3]}}"#);
    assert!(status.starts_with("HTTP/1.1 400 "), "unknown material: {status}");
}

fn live_camera_pool_survives_one_crash(server: &std::process::Child, api: u16) {
    let path = "/api/v1/processes/renderer";
    let stopped = get_json(api, path).unwrap()["pid"].as_u64().unwrap();
    let survivor = get_json(api, "/api/v1/processes/renderer_1").unwrap()["pid"].to_string();
    signal_child_of(server, stopped, libc::SIGSTOP);
    let requests = (0..4)
        .map(|_| {
            std::thread::spawn(move || {
                let (status, headers, mut socket) =
                    request(api, "GET", &format!("{CAMERA}/render.png?size=320x240&resolution=now"));
                let mut body = Vec::new();
                socket.read_to_end(&mut body).unwrap();
                (status, headers, body)
            })
        })
        .collect::<Vec<_>>();
    std::thread::sleep(Duration::from_millis(250));
    signal_child_of(server, stopped, libc::SIGKILL);
    let mut restarted = 0;
    let mut served = 0;
    for (status, headers, body) in requests.into_iter().map(|request| request.join().unwrap()) {
        if status.starts_with("HTTP/1.1 503 ") {
            assert!(String::from_utf8_lossy(&body).contains("render_restarting"));
            restarted += 1;
        } else {
            assert!(status.starts_with("HTTP/1.1 200 "), "{status}");
            assert_eq!(headers["x-render-worker-pid"], survivor);
            assert!(body.starts_with(b"\x89PNG\r\n\x1a\n"));
            served += 1;
        }
    }
    assert_eq!((restarted, served), (1, 3));
    wait_for("the camera worker replaced after the pool crash", Duration::from_secs(10), || {
        get_json(api, path).is_some_and(|row| row["state"] == "running" && row["pid"] != stopped)
    });
}

fn live_camera_reopens_recovered_store(server: &std::process::Child, api: u16) {
    let sim_path = "/api/v1/processes/sim_mill_3axis_300";
    let prior = get_json(api, sim_path).unwrap()["pid"].as_u64().unwrap();
    let state = get_json(api, STATE).unwrap();
    let checksum = state["workpiece"]["checksum"].clone();
    let last_snapshot = state["snapshot_id"].clone();
    let capture = "render.png?size=320x240&resolution=now";
    let mut warm = BTreeSet::new();
    for _ in 0..8 {
        let (headers, _) = image(api, capture);
        if headers["x-render-mesh-cache-hit"] == "true" {
            warm.insert(headers["x-render-worker-pid"].clone());
        }
    }
    assert!(!warm.is_empty(), "at least one renderer must cache the old store");
    let (old_headers, old_image) = image(api, capture);
    let renderers = ["renderer", "renderer_1"].map(|worker| {
        get_json(api, &format!("/api/v1/processes/{worker}")).unwrap()["pid"].as_u64().unwrap()
    });
    for pid in renderers {
        signal_child_of(server, pid, libc::SIGSTOP);
    }
    let pending = std::thread::spawn(move || image(api, capture));
    let recovery = std::panic::catch_unwind(|| {
        wait_for("camera request queued with the old store", Duration::from_secs(2), || {
            get_json(api, "/api/v1/metrics")
                .is_some_and(|row| row["render_queue_depth"].as_f64().unwrap_or_default() >= 1.0)
        });
        signal_child_of(server, prior, libc::SIGKILL);
        wait_for("the simulator to recover the stock journal", Duration::from_secs(6), || {
            get_json(api, sim_path).is_some_and(|row| row["state"] == "running" && row["pid"] != prior)
                && get_json(api, STATE).is_some_and(|row| {
                    row["snapshot_id"] != last_snapshot && row["workpiece"]["checksum"] == checksum
                })
        });
    });
    for pid in renderers {
        signal_child_of(server, pid, libc::SIGCONT);
    }
    recovery.unwrap();
    let (queued_headers, queued_image) = pending.join().unwrap();
    assert_eq!(queued_headers["x-workpiece-epoch"], old_headers["x-workpiece-epoch"]);
    assert_eq!(queued_image, old_image, "a request accepted before restart uses the original store");
    let (headers, _) = image(api, capture);
    assert_eq!(headers["x-render-mesh-cache-hit"], "false");
    assert!(headers["x-render-tile-bytes-copied"].parse::<u64>().unwrap() > 0);
    println!(
        "Camera reopened the replacement simulator's tile store after recovering stock checksum {checksum}"
    );
}

fn batch_files(content_type: &str, mut payload: &[u8]) -> BTreeMap<String, Vec<u8>> {
    let delimiter = format!("--{}", content_type.split_once("boundary=").unwrap().1);
    let mut files = BTreeMap::new();
    while payload.starts_with(format!("{delimiter}\r\n").as_bytes()) {
        payload = &payload[delimiter.len() + 2..];
        let split = payload.windows(4).position(|bytes| bytes == b"\r\n\r\n").unwrap();
        let headers = std::str::from_utf8(&payload[..split]).unwrap();
        let field = |key| headers.split("\r\n").find_map(|line| line.strip_prefix(key)).unwrap();
        let len = field("Content-Length: ").parse::<usize>().unwrap();
        let name = field("Content-ID: ").to_owned();
        payload = &payload[split + 4..];
        files.insert(name, payload[..len].to_vec());
        assert_eq!(&payload[len..len + 2], b"\r\n");
        payload = &payload[len + 2..];
    }
    assert_eq!(payload, format!("{delimiter}--\r\n").as_bytes());
    files
}

fn jpeg_part(socket: &mut BufReader<TcpStream>) -> Vec<u8> {
    let mut frame_size = String::new();
    socket.read_line(&mut frame_size).unwrap();
    let mut frame = vec![0; usize::from_str_radix(frame_size.trim(), 16).unwrap()];
    socket.read_exact(&mut frame).unwrap();
    let mut end = [0; 2];
    socket.read_exact(&mut end).unwrap();
    assert_eq!(&end, b"\r\n");
    assert!(frame.windows(2).any(|bytes| bytes == b"\xff\xd8"));
    frame
}

fn clock_speed(api: u16) -> f64 {
    let start = Instant::now();
    let (before, _) = board_clocks(api, STATE);
    std::thread::sleep(Duration::from_secs(12));
    let (after, _) = board_clocks(api, STATE);
    u32::try_from(after - before).map(f64::from).unwrap() / 1e6 / start.elapsed().as_secs_f64()
}

fn stream_impact(api: u16) {
    use std::sync::atomic::{AtomicBool, Ordering};

    let baseline = clock_speed(api);
    assert!(baseline > 0.9, "baseline firmware clock was already stalled: {baseline:.3}");
    let (status, _, mut stream) =
        request(api, "GET", &format!("{CAMERA}/stream.mjpg?size=640x480&fps=5&resolution=now"));
    assert!(status.starts_with("HTTP/1.1 200 "));
    jpeg_part(&mut stream);
    let done = AtomicBool::new(false);
    let (streamed, frames) = std::thread::scope(|scope| {
        let reader = scope.spawn(|| {
            let mut frames = 0;
            while !done.load(Ordering::Acquire) {
                jpeg_part(&mut stream);
                frames += 1;
            }
            frames
        });
        let streamed = clock_speed(api);
        done.store(true, Ordering::Release);
        (streamed, reader.join().unwrap())
    });
    println!("Pinned firmware clock at 640x480 5 fps: no stream {baseline:.4}×, stream {streamed:.4}× over 12 s, {frames} frames");
    assert!(frames >= 20, "too few delivered frames to measure renderer load");
    assert!(streamed / baseline >= 0.98, "camera preview slowed firmware by more than two percent");
    drop(stream);
    let render_jobs =
        || get_json(api, "/api/v1/metrics").unwrap()["bench_render_jobs_total"].as_f64().unwrap();
    std::thread::sleep(Duration::from_millis(400));
    let last = render_jobs();
    std::thread::sleep(Duration::from_millis(400));
    assert!(
        last >= f64::from(frames) && (render_jobs() - last).abs() < f64::EPSILON,
        "no camera work should be admitted after the streaming client disconnects"
    );
}

#[test]
fn camera_backend_off_disables_rendering_and_capability() {
    let data = std::env::temp_dir().join(format!("sb-camera-off-{}", std::process::id()));
    write_mill(&data);
    let api = free_ports(1, 0x464);
    let server =
        start(&data, api, &["--simulate".into(), "mill_3axis_300".into(), "--render".into(), "off".into()]);
    wait_for("simulator snapshot with rendering off", Duration::from_secs(30), || {
        get_json(api, STATE).is_some_and(|snapshot| snapshot["machine"].is_object())
    });
    let version = get_json(api, "/api/v1/version").unwrap();
    assert!(!version["features"].as_array().unwrap().iter().any(|entry| entry == "camera_rendering"));
    let (status, _, mut socket) = request(api, "GET", &format!("{CAMERA}/render.png"));
    let mut payload = String::new();
    socket.read_to_string(&mut payload).unwrap();
    assert!(
        status.starts_with("HTTP/1.1 503 ") && payload.contains("render_unavailable"),
        "{status} {payload}"
    );
    drop(server);
    std::fs::remove_dir_all(data).unwrap();
}

#[test]
#[ignore = "needs real firmware and Mesa lavapipe"]
fn camera_live_firmware_formats_motion_and_renderer_pool() {
    let stock = r#"{"id":"stock","shape":{"kind":"box","size_mm":[36,32,14]},"origin_in_machine_mm":[90,-60,18],"material":"aluminium_6061","pitch_mm":1.0,"resolution_mode":"full"}"#;
    let data = std::env::temp_dir().join(format!("sb-camera-live-{}", std::process::id()));
    write_mill(&data);
    std::fs::write(data.join("stock.json"), stock).unwrap();
    let (api, base) = (free_ports(1, 0x462), free_ports(2, 0x463));
    let server = start(
        &data,
        api,
        &[
            "--simulate".into(),
            "mill_3axis_300".into(),
            "--board".into(),
            "--board-port-base".into(),
            base.to_string(),
            "--render".into(),
            "software".into(),
            "--render-workers".into(),
            "2".into(),
            "--stock".into(),
            data.join("stock.json").display().to_string(),
        ],
    );
    wait_for("firmware HTTP and both Mesa render workers", Duration::from_secs(30), || {
        http_answers(base)
            && ["renderer", "renderer_1"].iter().all(|worker| {
                get_json(api, &format!("/api/v1/processes/{worker}"))
                    .is_some_and(|row| row["state"] == "running")
            })
            && get_json(api, STATE).is_some_and(|row| row["workpiece"].is_object())
    });
    let version = get_json(api, "/api/v1/version").unwrap();
    assert!(version["features"].as_array().unwrap().iter().any(|entry| entry == "camera_rendering"));
    assert_eq!(version["gpu"]["software_fallback"], true);
    live_template_thumbnail(api, &data);
    let info: CameraInfo =
        serde_json::from_value(get_json(api, &format!("{CAMERA}/info?size=320x240")).unwrap()).unwrap();
    assert_eq!(info.size, [320, 240]);
    assert!(info.k[0][0] > 0.0);
    let scene: CameraScene =
        serde_json::from_value(get_json(api, "/api/v1/machines/mill_3axis_300/scene.json").unwrap()).unwrap();
    assert!(!scene.nodes.is_empty());
    assert!(scene.part_transform.iter().all(|coordinate| coordinate.is_finite()));
    assert_eq!(scene.workpiece.unwrap().id, "stock");
    let (status, headers, mut socket) =
        request(api, "POST", &format!("{CAMERA}/batch?size=320x240&resolution=now"));
    let mut payload = Vec::new();
    socket.read_to_end(&mut payload).unwrap();
    assert!(status.starts_with("HTTP/1.1 200 "), "{status} {}", String::from_utf8_lossy(&payload));
    assert!(headers.contains_key("x-workpiece-epoch"));
    let files = batch_files(&headers["content-type"], &payload);
    assert!(files["render.png"].starts_with(b"\x89PNG\r\n\x1a\n"));
    let labels = &files["segmentation.u32"];
    assert_eq!(&labels[..8], &[64, 1, 0, 0, 240, 0, 0, 0]);
    let labels: Vec<_> =
        labels[8..].chunks_exact(4).map(|id| u32::from_le_bytes(id.try_into().unwrap())).collect();
    assert!(scene.nodes.iter().any(|node| node.label > 0 && labels.contains(&node.label)));
    let depths = files["depth.pfm"].strip_prefix(b"Pf\n320 240\n-1.0\n").unwrap();
    assert_eq!(depths.len(), 320 * 240 * 4);
    let mut stock_pixels = 0;
    for (depth, &id) in depths.chunks_exact(320 * 4).rev().flat_map(|row| row.chunks_exact(4)).zip(&labels) {
        let depth = f32::from_le_bytes(depth.try_into().unwrap());
        assert_eq!(depth.is_finite(), id != 0);
        if id >> 16 == 3 {
            stock_pixels += 1;
        }
    }
    assert!(stock_pixels > 0, "visible workpiece must come from the shared tri-dexel store");
    live_camera_overrides(api, &files);
    let (_, jpeg) = image(api, "render.jpg?size=320x240&resolution=now");
    assert!(jpeg.starts_with(b"\xff\xd8") && jpeg.ends_with(b"\xff\xd9"));
    let (status, headers, mut socket) =
        request(api, "GET", &format!("{CAMERA}/stream.mjpg?size=320x240&fps=2&resolution=now"));
    assert!(status.starts_with("HTTP/1.1 200 "));
    assert!(headers["content-type"].starts_with("multipart/x-mixed-replace; boundary="));
    let frame = jpeg_part(&mut socket);
    assert!(frame.windows(b"X-Snapshot-Id: ".len()).any(|bytes| bytes == b"X-Snapshot-Id: "));
    drop(socket);

    let barrier = std::sync::Barrier::new(4);
    let workers = std::thread::scope(|scope| {
        let jobs: Vec<_> = (0..4)
            .map(|_| {
                scope.spawn(|| {
                    barrier.wait();
                    image(api, "render.png?size=512x384&resolution=now").0["x-render-worker-pid"].clone()
                })
            })
            .collect();
        jobs.into_iter().map(|job| job.join().unwrap()).collect::<BTreeSet<_>>()
    });
    assert_eq!(workers.len(), 2, "parallel requests must be handled by both renderers");
    stock_publication(api);
    live_camera_calibration(api);

    let sim_path = "/api/v1/processes/sim_mill_3axis_300";
    let sim_pid = get_json(api, sim_path).unwrap()["pid"].clone();
    let latest = get_json(api, STATE).unwrap();
    let pids: Vec<_> = ["renderer", "renderer_1"]
        .iter()
        .map(|worker| {
            let path = format!("/api/v1/processes/{worker}");
            let pid = get_json(api, &path).unwrap()["pid"].as_u64().unwrap();
            signal_child_of(&server.0, pid, libc::SIGSTOP);
            (path, pid)
        })
        .collect();
    let interrupted = std::thread::spawn(move || {
        let (status, _, mut socket) =
            request(api, "GET", &format!("{CAMERA}/render.png?size=320x240&resolution=now"));
        let mut body = String::new();
        socket.read_to_string(&mut body).unwrap();
        assert!(status.starts_with("HTTP/1.1 503 ") && body.contains("render_restarting"), "{status} {body}");
    });
    std::thread::sleep(Duration::from_millis(250));
    assert_camera_queue_backpressure(api);
    for (_, pid) in &pids {
        signal_child_of(&server.0, *pid, libc::SIGKILL);
    }
    interrupted.join().unwrap();
    wait_for("both camera workers to restart independently of simulation", Duration::from_secs(10), || {
        pids.iter().all(|(path, pid)| {
            get_json(api, path).is_some_and(|row| {
                row["state"] == "running" && row["pid"].as_u64().is_some_and(|new| new != *pid)
            })
        })
    });
    assert_eq!(get_json(api, sim_path).unwrap()["pid"], sim_pid);
    let newer = get_json(api, STATE).unwrap();
    assert_eq!(newer["generation"], latest["generation"]);
    assert!(newer["sim_time_us"].as_u64().unwrap() > latest["sim_time_us"].as_u64().unwrap());

    let (_, before_motion) = image(api, "render.png?size=320x240&resolution=now");
    assert!(!ws_console(base + 1, &["G91", "G1 X25 F600"], Duration::from_secs(6))
        .to_ascii_lowercase()
        .contains("error"));
    let (_, after) = image(api, "render.png?size=320x240&resolution=now");
    assert_ne!(after, before_motion, "firmware movement must change camera pixels");
    println!("Camera API aligned 320x240 depth and segmentation with {stock_pixels} stock pixels, used both renderer workers, recovered from an interrupted capture, and changed pixels after firmware motion");
    stream_impact(api);
    live_camera_pool_survives_one_crash(&server.0, api);
    live_camera_reopens_recovered_store(&server.0, api);
    live_camera_resolution(api);
    drop(server);
    std::fs::remove_dir_all(data).unwrap();
}
