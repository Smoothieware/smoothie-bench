//! The board definition and port routes (spec 06 sections 6.6.1 to 6.6.3).
mod common;

use axum::http::{header, Method, StatusCode};
use common::api::{bytes, call, error};
use common::{fixture, Fixture};
use serde_json::{json, Value};

async fn body(response: axum::response::Response) -> Value {
    serde_json::from_slice(&bytes(response).await).unwrap()
}

async fn with_machine(name: &str) -> Fixture {
    // A random base so that the default ports are free on the test host.
    let base = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let base = base.clamp(20_000, 60_000);
    let fx = fixture(name, |config| config.board_port_base = base);
    let machine =
        json!({ "template_id": "mill_3axis_300", "create_board": false, "name": "Mill", "id": "mill" });
    let response = call(&fx, Method::POST, "/machines/from_template", Some(machine), None).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    fx
}

#[tokio::test]
async fn boards_are_created_changed_and_removed() {
    let fx = with_machine("boards_crud").await;
    let unknown = json!({ "machine_id": "nope", "name": "x" });
    let response = call(&fx, Method::POST, "/boards", Some(unknown), None).await;
    error(response, StatusCode::NOT_FOUND, "machine_not_found").await;

    let create = json!({ "machine_id": "mill", "name": "Controller" });
    let response = call(&fx, Method::POST, "/boards", Some(create.clone()), None).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    assert_eq!(response.headers()[header::LOCATION], "/api/v1/boards/board0");
    let view = body(response).await;
    assert_eq!(view["status"]["state"], "stopped");
    assert!(fx.data_dir.join("fleet/board0/sd/config.ini").is_file());
    let first_port = view["definition"]["ports"]["redirects"][0]["host_port"].as_u64().unwrap();

    let second = body(call(&fx, Method::POST, "/boards", Some(create), None).await).await;
    assert_eq!(second["definition"]["board_id"], "board1", "{second}");
    assert_eq!(second["definition"]["ports"]["redirects"][0]["host_port"], first_port + 2);

    let conflict = json!({ "board_id": "board1", "ports": view["definition"]["ports"] });
    let checked = body(call(&fx, Method::POST, "/boards/validate_ports", Some(conflict), None).await).await;
    assert_eq!(checked["is_ok"], false);
    assert_eq!(checked["issues"][0]["code"], "port_conflict_board", "{checked}");

    let lan = json!({ "ports": { "bind": "0.0.0.0", "redirects": [] } });
    let response = call(&fx, Method::PUT, "/boards/board1/ports", Some(lan), None).await;
    error(response, StatusCode::UNPROCESSABLE_ENTITY, "lan_bind_not_acknowledged").await;
    let taken = json!({ "ports": view["definition"]["ports"] });
    let response = call(&fx, Method::PUT, "/boards/board1/ports", Some(taken), None).await;
    error(response, StatusCode::UNPROCESSABLE_ENTITY, "validation_failed").await;

    let rename = json!({ "name": "Spare" });
    let response = call(&fx, Method::PATCH, "/boards/board1", Some(rename), None).await;
    error(response, StatusCode::PRECONDITION_FAILED, "stale_revision").await;
    let current = call(&fx, Method::GET, "/boards/board1", None, None).await;
    let tag = current.headers()[header::ETAG].to_str().unwrap().to_owned();
    let request = axum::http::Request::patch("/api/v1/boards/board1")
        .header(header::IF_MATCH, tag)
        .header(header::CONTENT_TYPE, "application/json")
        .body(axum::body::Body::from(json!({ "name": "Spare" }).to_string()))
        .unwrap();
    let router = bench_server::http::router(std::sync::Arc::clone(&fx.state));
    let renamed = tower::ServiceExt::oneshot(router, request).await.unwrap();
    assert_eq!(renamed.status(), StatusCode::OK);

    // Lifecycle refusals that need no firmware.
    let response = call(&fx, Method::POST, "/boards/board1/stop", None, None).await;
    error(response, StatusCode::CONFLICT, "board_state_conflict").await;
    let response = call(&fx, Method::POST, "/boards/board1/start", None, None).await;
    error(response, StatusCode::SERVICE_UNAVAILABLE, "firmware_missing").await;
    let log = body(call(&fx, Method::GET, "/boards/board1/firmware_log", None, None).await).await;
    assert_eq!(log["items"], json!([]));

    let response = call(&fx, Method::DELETE, "/boards/board1", None, None).await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    let kept: Vec<_> = std::fs::read_dir(fx.data_dir.join("fleet/removed")).unwrap().collect();
    assert_eq!(kept.len(), 1);
    let list = body(call(&fx, Method::GET, "/boards", None, None).await).await;
    assert_eq!(list["items"].as_array().unwrap().len(), 1);
    let response = call(&fx, Method::GET, "/boards/board1", None, None).await;
    error(response, StatusCode::NOT_FOUND, "board_not_found").await;
}

#[tokio::test]
async fn sd_files_are_listed_written_and_protected() {
    let fx = with_machine("boards_sd").await;
    let create = json!({ "machine_id": "mill", "name": "Controller" });
    assert_eq!(call(&fx, Method::POST, "/boards", Some(create), None).await.status(), StatusCode::CREATED);
    let send = |method: Method, path: &str, text: &str, tag: Option<&str>| {
        let mut request =
            axum::http::Request::builder().method(method).uri(format!("/api/v1/boards/board0/sd/{path}"));
        if let Some(tag) = tag {
            request = request.header(header::IF_MATCH, tag);
        }
        let request = request.body(axum::body::Body::from(text.to_owned())).unwrap();
        let router = bench_server::http::router(std::sync::Arc::clone(&fx.state));
        async move { tower::ServiceExt::oneshot(router, request).await.unwrap() }
    };
    let written = send(Method::PUT, "files/gcode/jobs/a.nc", "G0 X1\n", None).await;
    assert_eq!(written.status(), StatusCode::NO_CONTENT);
    let tag = written.headers()[header::ETAG].to_str().unwrap().to_owned();
    let read = send(Method::GET, "files/gcode/jobs/a.nc?as_text=true", "", None).await;
    assert_eq!(read.headers()[header::ETAG], tag.as_str());
    assert_eq!(bytes(read).await, b"G0 X1\n");
    let stale = send(Method::PUT, "files/gcode/jobs/a.nc", "G0 X2\n", Some("\"sha256:0\"")).await;
    error(stale, StatusCode::PRECONDITION_FAILED, "stale_file").await;
    let fresh = send(Method::PUT, "files/gcode/jobs/a.nc", "G0 X2\n", Some(&tag)).await;
    assert_eq!(fresh.status(), StatusCode::NO_CONTENT);

    let root = body(send(Method::GET, "files", "", None).await).await;
    assert_eq!(root["items"][0]["name"], "gcode", "folders come first: {root}");
    let jobs = body(send(Method::GET, "files?path=gcode/jobs", "", None).await).await;
    assert_eq!(jobs["items"][0]["path"], "gcode/jobs/a.nc");
    assert_eq!(jobs["items"][0]["size_bytes"], 6);

    let full = send(Method::DELETE, "files/gcode", "", None).await;
    error(full, StatusCode::CONFLICT, "directory_not_empty").await;
    let config = send(Method::DELETE, "files/config.ini", "", None).await;
    error(config, StatusCode::CONFLICT, "protected_file").await;
    let forced = send(Method::DELETE, "files/config.ini?force=true", "", None).await;
    assert_eq!(forced.status(), StatusCode::NO_CONTENT);

    // Nothing leaves the card.
    for path in ["files/%2E%2E/board.toml", "files/gcode/%2E%2E/%2E%2E/board.toml", "files?path=/etc"] {
        error(send(Method::GET, path, "", None).await, StatusCode::BAD_REQUEST, "sd_path_invalid").await;
    }
    std::os::unix::fs::symlink("/etc", fx.data_dir.join("fleet/board0/sd/out")).unwrap();
    let link = send(Method::GET, "files/out/hostname", "", None).await;
    error(link, StatusCode::BAD_REQUEST, "sd_path_invalid").await;

    let made =
        call(&fx, Method::POST, "/boards/board0/sd/directories", Some(json!({ "path": "logs" })), None).await;
    assert_eq!(made.status(), StatusCode::CREATED);
    assert_eq!(send(Method::DELETE, "files/logs", "", None).await.status(), StatusCode::NO_CONTENT);
}

/// An external host swaps the content for other bytes of the same length and time: only the content tag notices.
#[tokio::test]
async fn sd_preconditions_protect_external_edits_on_folder_and_image_cards() {
    for is_image in [false, true] {
        let fx = with_machine(if is_image { "boards_sd_tag_image" } else { "boards_sd_tag_folder" }).await;
        let create = json!({ "machine_id": "mill", "name": "Controller" });
        assert_eq!(call(&fx, Method::POST, "/boards", Some(create), None).await.status(), StatusCode::CREATED);
        if is_image {
            let path = "/boards/board0/sd/image";
            let job = call(&fx, Method::POST, path, Some(json!({ "size_mib": 64 })), None).await;
            finished_job(&fx, job).await;
        }
        let send = |method: Method, text: &str, tag: Option<&[u8]>| {
            let mut request = axum::http::Request::builder()
                .method(method)
                .uri("/api/v1/boards/board0/sd/files/gcode/b%20c.nc");
            if let Some(tag) = tag {
                request = request.header(header::IF_MATCH, header::HeaderValue::from_bytes(tag).unwrap());
            }
            let request = request.body(axum::body::Body::from(text.to_owned())).unwrap();
            let router = bench_server::http::router(std::sync::Arc::clone(&fx.state));
            async move { tower::ServiceExt::oneshot(router, request).await.unwrap() }
        };
        let file = fx.data_dir.join("fleet/board0/sd/gcode/b c.nc");
        let original = "\u{feff}; \"caf\u{e9}\" \\ end\r\nG0 X1\n\n";
        let written = send(Method::PUT, original, None).await;
        assert_eq!(written.status(), StatusCode::NO_CONTENT);
        let tag = written.headers()[header::ETAG].as_bytes().to_vec();
        assert_eq!(std::fs::read(&file).unwrap(), original.as_bytes());

        let modified = std::fs::metadata(&file).unwrap().modified().unwrap();
        let external = original.replace("X1", "X9");
        assert_eq!(external.len(), original.len());
        std::fs::write(&file, &external).unwrap();
        std::fs::File::options().write(true).open(&file).unwrap().set_modified(modified).unwrap();
        for method in [Method::PUT, Method::DELETE] {
            let stale = send(method, "mine", Some(&tag)).await;
            error(stale, StatusCode::PRECONDITION_FAILED, "stale_file").await;
            assert_eq!(std::fs::read(&file).unwrap(), external.as_bytes());
        }

        // A malformed condition is refused, never read as no condition.
        for bad in [&b"sha256:0"[..], b"*", b"\"\"", b"\"a\", \"b\"", b"W/\"a\"", b"\"\xff\""] {
            for method in [Method::PUT, Method::DELETE] {
                let refused = send(method, "mine", Some(bad)).await;
                error(refused, StatusCode::BAD_REQUEST, "invalid_precondition").await;
            }
        }
        assert_eq!(std::fs::read(&file).unwrap(), external.as_bytes());

        let tag = send(Method::GET, "", None).await.headers()[header::ETAG].as_bytes().to_vec();
        assert_eq!(send(Method::DELETE, "", Some(&tag)).await.status(), StatusCode::NO_CONTENT);
        assert!(!file.exists());
        for method in [Method::PUT, Method::DELETE] {
            error(send(method, "mine", Some(&tag)).await, StatusCode::PRECONDITION_FAILED, "stale_file").await;
        }
        assert!(!file.exists(), "a conditional write must not recreate a deleted file");
        // Clients that send no condition keep the old behavior.
        assert_eq!(send(Method::PUT, "new", None).await.status(), StatusCode::NO_CONTENT);
        assert_eq!(send(Method::DELETE, "", None).await.status(), StatusCode::NO_CONTENT);
    }
}

async fn finished_job(fx: &common::Fixture, response: axum::response::Response) -> serde_json::Value {
    assert_eq!(response.status(), StatusCode::ACCEPTED);
    let id = body(response).await["job_id"].as_str().unwrap().to_owned();
    for _ in 0..600 {
        let job = body(call(fx, Method::GET, &format!("/jobs/{id}"), None, None).await).await;
        if job["state"] != "running" {
            assert_eq!(job["state"], "done", "{job}");
            return job;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    panic!("job {id} never finished");
}

#[tokio::test]
async fn sd_images_are_created_uploaded_downloaded_and_extracted() {
    let fx = with_machine("boards_image").await;
    let create = json!({ "machine_id": "mill", "name": "Controller" });
    assert_eq!(call(&fx, Method::POST, "/boards", Some(create), None).await.status(), StatusCode::CREATED);
    let part = |name: &str, content: &[u8]| {
        let mut data =
            format!("--XX\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{name}\"\r\n\r\n")
                .into_bytes();
        data.extend_from_slice(content);
        data.extend_from_slice(b"\r\n--XX--\r\n");
        data
    };
    let post = |path: &str, data: Vec<u8>| {
        let request = axum::http::Request::builder()
            .method(Method::POST)
            .uri(format!("/api/v1/boards/board0/sd/{path}"))
            .header(header::CONTENT_TYPE, "multipart/form-data; boundary=XX")
            .body(axum::body::Body::from(data))
            .unwrap();
        let router = bench_server::http::router(std::sync::Arc::clone(&fx.state));
        async move { tower::ServiceExt::oneshot(router, request).await.unwrap() }
    };
    let up = post("upload?dir=gcode", part("a.nc", b"G0 X1\n")).await;
    assert_eq!(up.status(), StatusCode::CREATED);
    assert_eq!(body(up).await["items"][0]["path"], "gcode/a.nc");
    error(post("upload?dir=gcode", part("a.nc", b"x")).await, StatusCode::CONFLICT, "file_exists").await;
    assert_eq!(
        post("upload?dir=gcode&overwrite=true", part("a.nc", b"G0 X2\n")).await.status(),
        StatusCode::CREATED
    );
    error(post("upload", part("../x", b"x")).await, StatusCode::BAD_REQUEST, "sd_path_invalid").await;

    let image = "/boards/board0/sd/image";
    let refused =
        call(&fx, Method::POST, &format!("{image}/extract"), Some(json!({ "switch_to_folder": true })), None)
            .await;
    error(refused, StatusCode::CONFLICT, "not_image_backed").await;
    finished_job(&fx, call(&fx, Method::POST, image, Some(json!({ "size_mib": 64 })), None).await).await;
    let info = body(call(&fx, Method::GET, image, None, None).await).await;
    assert_eq!(info["backing"], json!({ "kind": "image", "size_mib": 64 }), "{info}");
    assert_eq!(info["is_recovery_pending"], false);

    // A file written while stopped reaches the image at the next download.
    assert_eq!(post("upload", part("late.txt", b"late")).await.status(), StatusCode::CREATED);
    assert_eq!(body(call(&fx, Method::GET, image, None, None).await).await["is_recovery_pending"], true);
    let download = {
        let request = axum::http::Request::builder()
            .uri(format!("/api/v1{image}/download"))
            .header(header::ACCEPT_ENCODING, "zstd, gzip")
            .body(axum::body::Body::empty())
            .unwrap();
        let router = bench_server::http::router(std::sync::Arc::clone(&fx.state));
        tower::ServiceExt::oneshot(router, request).await.unwrap()
    };
    assert_eq!(download.status(), StatusCode::OK);
    assert!(!download.headers().contains_key(header::CONTENT_ENCODING));
    assert_eq!(download.headers()[header::CONTENT_LENGTH], (64 << 20).to_string());
    assert!(download.headers().contains_key("x-writeback-at"));
    let card = axum::body::to_bytes(download.into_body(), usize::MAX).await.unwrap().to_vec();
    assert_eq!(card.len(), 64 << 20);

    let extracted =
        call(&fx, Method::POST, &format!("{image}/extract"), Some(json!({ "switch_to_folder": true })), None)
            .await;
    finished_job(&fx, extracted).await;
    let sd = fx.data_dir.join("fleet/board0/sd");
    assert_eq!(std::fs::read(sd.join("late.txt")).unwrap(), b"late");
    assert_eq!(std::fs::read(sd.join("gcode/a.nc")).unwrap(), b"G0 X2\n");

    // Attaching the downloaded image replaces the card and keeps the previous folder.
    std::fs::remove_file(sd.join("late.txt")).unwrap();
    assert_eq!(post("image/attach", part("card.img", &card)).await.status(), StatusCode::OK);
    assert_eq!(std::fs::read(sd.join("late.txt")).unwrap(), b"late");
    let kept = std::fs::read_dir(fx.data_dir.join("fleet/board0"))
        .unwrap()
        .filter(|e| e.as_ref().unwrap().file_name().to_string_lossy().starts_with("sd.before-attach"))
        .count();
    assert_eq!(kept, 1);
    let bad = post("image/attach", part("bad.img", &vec![0u8; 64 << 20])).await;
    error(bad, StatusCode::UNPROCESSABLE_ENTITY, "image_invalid").await;
    let outside =
        call(&fx, Method::POST, &format!("{image}/attach"), Some(json!({ "data_path": "../x.img" })), None)
            .await;
    assert_eq!(outside.status(), StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn a_machine_is_imported_from_a_board_config() {
    let fx = with_machine("boards_import").await;
    let create = json!({ "machine_id": "mill", "name": "Controller" });
    assert_eq!(call(&fx, Method::POST, "/boards", Some(create), None).await.status(), StatusCode::CREATED);
    let request = json!({ "board_id": "board0", "name": "From card" });
    let imported = body(call(&fx, Method::POST, "/machines/from_config", Some(request), None).await).await;
    assert_eq!(imported["machine_id"], "from_card", "{imported}");
    assert_eq!(imported["endstops"].as_array().unwrap().len(), 3);
    // Nothing is stored; the skeleton can be created as it is.
    let created = call(&fx, Method::POST, "/machines", Some(imported), None).await;
    assert_eq!(created.status(), StatusCode::CREATED);
    for bad in [json!({}), json!({ "board_id": "board0", "config_text": "" })] {
        let response = call(&fx, Method::POST, "/machines/from_config", Some(bad), None).await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    }
}

#[tokio::test]
async fn jobs_are_filtered_and_the_firmware_is_described() {
    let fx = with_machine("boards_jobs").await;
    fx.state.jobs.put(bench_types::resolution::JobView {
        job_id: "a".into(),
        kind: "sd_image_create".into(),
        session_id: String::new(),
        board_id: Some("board0".into()),
        state: bench_types::resolution::JobState::Done,
        progress: 1.0,
        message: String::new(),
    });
    for (query, count) in [
        ("", 1),
        ("?board_id=board0&kind=sd_image_create&state=done", 1),
        ("?board_id=board1", 0),
        ("?kind=resample", 0),
        ("?state=running", 0),
    ] {
        let page = body(call(&fx, Method::GET, &format!("/jobs{query}"), None, None).await).await;
        assert_eq!(page["items"].as_array().unwrap().len(), count, "{query}");
    }
    let firmware = body(call(&fx, Method::GET, "/firmware", None, None).await).await;
    assert_eq!(firmware["state"], "missing", "{firmware}");
}
