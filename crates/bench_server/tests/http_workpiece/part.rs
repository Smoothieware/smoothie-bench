//! Part of `http_workpiece`, split out to keep each file readable.
#![allow(clippy::wildcard_imports)] // A child of one logical module: it shares the parent's names.

use super::*;

#[tokio::test]
pub(super) async fn tile_negotiates_compact_intervals_and_honors_a_byte_limit() {
    use bench_workpiece::shm::record::{decode_header, FLAG_F16};
    let fx = fixture("wp-tile-negotiation", |_| {});
    let wp = stock();
    publish(&fx, 1, Some(summary(&wp, 1)));
    let (_writer, updates) = announce(&fx, &wp);
    let update = updates.iter().find(|update| update.id.axis == Axis::Z).unwrap();
    let route = format!("{BASE}/stock/tiles/{}", update.id);
    let compact = "application/vnd.smoothie-bench.tile; intervals=f16";
    let response = call(&fx, Method::GET, &route, "", &[]).await;
    assert_eq!(response.status(), StatusCode::OK);
    let exact_tag = response.headers()[header::ETAG].to_str().unwrap().to_owned();
    let exact = bytes(response).await;
    assert_eq!(Some(&exact), update.record.as_ref());
    let response =
        call(&fx, Method::GET, &route, "", &[("accept", compact), ("if-none-match", &exact_tag)]).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()[header::CONTENT_TYPE], compact);
    assert_eq!(response.headers()[header::VARY], "Accept");
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-cache");
    let compact_tag = response.headers()[header::ETAG].to_str().unwrap().to_owned();
    assert_ne!(compact_tag, exact_tag);
    let payload = bytes(response).await;
    assert_ne!(decode_header(&payload).unwrap().flags & FLAG_F16, 0);
    assert!(payload.len() < exact.len());
    let response =
        call(&fx, Method::GET, &route, "", &[("accept", compact), ("if-none-match", &compact_tag)]).await;
    assert_eq!(response.status(), StatusCode::NOT_MODIFIED);
    let response = call(
        &fx,
        Method::GET,
        &route,
        "",
        &[("accept", "application/vnd.smoothie-bench.tile; max_bytes=10")],
    )
    .await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    let error: serde_json::Value = json(response).await;
    assert_eq!(error["code"], "tile_too_large");
    assert_eq!(error["details"]["suggest"], "use_heightfield_or_mesh");
}

#[tokio::test]
pub(super) async fn create_reset_delete_forward_commands_and_estimate_needs_no_session() {
    let fx = fixture("wp-commands", |_| {});
    let wp = stock();
    let body = r#"{"id":"stock","shape":{"kind":"box","size_mm":[20,20,10]},"pitch_mm":0.25}"#;
    let publisher = publish_after_command(&fx, summary(&wp, 1));
    let response = call(&fx, Method::POST, BASE, body, &[]).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let created: WorkpieceSummary = json(response).await;
    publisher.await.unwrap();
    assert_eq!((created.id.as_str(), created.epoch), ("stock", 1));
    let commands = fx.sink.commands.lock().unwrap().clone();
    assert!(matches!(&commands[..], [ControlCommand::CreateWorkpiece(json)] if json.contains("\"stock\"")));

    let listed: ListPage<WorkpieceSummary> = json(call(&fx, Method::GET, BASE, "", &[]).await).await;
    assert_eq!(listed.items.len(), 1);
    let invalid =
        call(&fx, Method::POST, BASE, r#"{"id":"a b","shape":{"kind":"box","size_mm":[1,1,1]}}"#, &[]).await;
    assert_eq!(invalid.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let garbage = call(&fx, Method::POST, BASE, "{", &[]).await;
    assert_eq!(garbage.status(), StatusCode::BAD_REQUEST);

    let seed = r#"{"seed_mm":[1.0,1.0,1.0]}"#;
    let removed = call(&fx, Method::POST, &format!("{BASE}/stock/remove_body"), seed, &[]).await;
    assert_eq!(removed.status(), StatusCode::NO_CONTENT);
    assert!(
        matches!(fx.sink.commands.lock().unwrap().last(), Some(ControlCommand::RemoveBody { id, .. }) if id == "stock")
    );
    let deleted = call(&fx, Method::DELETE, &format!("{BASE}/stock"), "", &[]).await;
    assert_eq!(deleted.status(), StatusCode::NO_CONTENT);
    assert!(
        matches!(fx.sink.commands.lock().unwrap().last(), Some(ControlCommand::DeleteWorkpiece { id }) if id == "stock")
    );

    let estimate: serde_json::Value = json(
        call(
            &fx,
            Method::POST,
            "/api/v1/workpieces/estimate",
            r#"{"shape":{"kind":"box","size_mm":[100,100,50]},"pitch_mm":0.1}"#,
            &[],
        )
        .await,
    )
    .await;
    // Rays: 1001 x 1001 (Z) + 1001 x 501 (X) + 1001 x 501 (Y).
    assert_eq!(estimate["rays_total"].as_u64(), Some(1001 * 1001 + 2 * 1001 * 501));
    // Cells of 256 rays (25.6 mm): ceil(100 / 25.6) = 4, 4, ceil(50 / 25.6) = 2.
    assert_eq!(estimate["cells"].as_u64(), Some(32));
    assert!(estimate["suggested_pitch_mm"].as_f64().unwrap() >= 0.1);
}

#[tokio::test]
pub(super) async fn workpiece_changes_are_pushed_over_the_websocket() {
    let fx = fixture("wp-ws", |_| {});
    publish(&fx, 1, Some(summary(&stock(), 1)));
    let access = tiles(&fx);
    access.journal_batch(JournalBatch { workpiece_id: "stock".into(), epoch: 1, changes: vec![edit(2)] });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let state = Arc::clone(&fx.state);
    let (_stop, stopped) = tokio::sync::oneshot::channel::<()>();
    tokio::spawn(async move {
        let _ = serve(listener, state, async move {
            let _ = stopped.await;
        })
        .await;
    });
    let (mut client, _) =
        tokio_tungstenite::connect_async(format!("ws://{address}/api/v1/ws")).await.unwrap();
    let hello = ClientMessage::Hello { client: "test".into(), api_version: 1 };
    client.send(Message::Text(serde_json::to_string(&hello).unwrap())).await.unwrap();
    let topic = Topic::WorkpieceChanges {
        session_id: "live_mill".into(),
        workpiece_id: "stock".into(),
        since: Some(0),
    };
    let subscribe = ClientMessage::Subscribe { id: "wp".into(), topics: vec![topic] };
    client.send(Message::Text(serde_json::to_string(&subscribe).unwrap())).await.unwrap();
    let mut versions = Vec::new();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    while versions.len() < 2 && tokio::time::Instant::now() < deadline {
        let frame =
            tokio::time::timeout(Duration::from_secs(5), client.next()).await.unwrap().unwrap().unwrap();
        let Message::Text(text) = frame else { continue };
        match serde_json::from_str::<ServerMessage>(&text).unwrap() {
            ServerMessage::Subscribed { .. } => {
                access.journal_batch(JournalBatch {
                    workpiece_id: "stock".into(),
                    epoch: 1,
                    changes: vec![edit(3)],
                });
            }
            ServerMessage::WorkpieceChanges { workpiece_id, epoch, changes, .. } => {
                assert_eq!((workpiece_id.as_str(), epoch), ("stock", 1));
                versions.extend(changes.iter().map(|c| c.version));
            }
            _ => {}
        }
    }
    assert_eq!(versions, vec![2, 3], "the retained entry after `since`, then the live batch");
}

#[tokio::test]
pub(super) async fn the_material_table_lists_the_tile_bytes_with_their_colours() {
    let fx = fixture("materials", |_| {});
    let response = call(&fx, Method::GET, "/api/v1/materials", "", &[]).await;
    assert_eq!(response.status(), StatusCode::OK);
    let page: ListPage<MaterialView> = json(response).await;
    let first = &page.items[0];
    assert_eq!((first.id.as_str(), first.material_index), ("aluminum_6061", 1));
    assert_eq!(first.color_srgb, [190, 196, 204]);
    assert!(page.items.iter().all(|m| m.material_index != 0), "air is not listed");
    let one: MaterialView = json(call(&fx, Method::GET, "/api/v1/materials/pla", "", &[]).await).await;
    assert!(one.print.is_some());
    let missing = call(&fx, Method::GET, "/api/v1/materials/unobtainium", "", &[]).await;
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
}

/// A multipart stock request: the `request` JSON and the mesh file.
/// Publishes the snapshot describing `described` once the server has sent its command, however slow the host
/// is: published earlier, the server would take it for the state before the command.
pub(super) fn publish_after_command(
    fx: &Fixture,
    described: WorkpieceSummary,
) -> tokio::task::JoinHandle<()> {
    let (snapshots, sink) = (fx.snapshots.clone(), Arc::clone(&fx.sink));
    tokio::spawn(async move {
        while sink.commands.lock().unwrap().is_empty() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        let snap = Snapshot { workpiece: Some(described), ..snapshot(2, 0, 0) };
        snapshots.send_replace(Some(Arc::new(snap)));
    })
}

pub(super) async fn form(fx: &Fixture, uri: &str, request: &str, file: &[u8]) -> Response {
    let mut body = format!(
        "--b\r\nContent-Disposition: form-data; name=\"request\"\r\n\r\n{request}\r\n\
         --b\r\nContent-Disposition: form-data; name=\"file\"; filename=\"s\"\r\n\r\n"
    )
    .into_bytes();
    body.extend_from_slice(file);
    body.extend_from_slice(b"\r\n--b--\r\n");
    let request = Request::builder()
        .method(Method::POST)
        .uri(uri)
        .header(header::CONTENT_TYPE, "multipart/form-data; boundary=b");
    router(Arc::clone(&fx.state)).oneshot(request.body(Body::from(body)).unwrap()).await.unwrap()
}

#[tokio::test]
pub(super) async fn mesh_stock_is_measured_and_an_open_mesh_refused() {
    let fx = fixture("mesh-stock", |_| {});
    // A tetrahedron with legs of 4, 6 and 2 mm.
    let closed = "v 0 0 0\nv 4 0 0\nv 0 6 0\nv 0 0 2\nf 1 3 2\nf 1 2 4\nf 1 4 3\nf 2 3 4\n";
    let request = r#"{"shape":{"kind":"import_mesh","file":"/etc/hostname"},"pitch_mm":0.1}"#;
    let estimate: serde_json::Value =
        json(form(&fx, "/api/v1/workpieces/estimate", request, closed.as_bytes()).await).await;
    assert_eq!(estimate["rays_total"].as_u64(), Some(41 * 61 + 61 * 21 + 41 * 21));
    let open = closed.replace("f 2 3 4\n", "");
    let refused = form(&fx, "/api/v1/workpieces/estimate", request, open.as_bytes()).await;
    assert_eq!(refused.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let problem: serde_json::Value = json(refused).await;
    assert!(problem.to_string().contains("mesh_not_closed"), "{problem}");
    // Without the file the shape is refused, whatever path the client names.
    let missing = call(&fx, Method::POST, "/api/v1/workpieces/estimate", request, &[]).await;
    assert_eq!(missing.status(), StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
pub(super) async fn a_saved_workpiece_brings_its_size_and_pitch() {
    let fx = fixture("saved-stock", |_| {});
    let block = InitialShape::Block { material: MaterialId(1) };
    let config = WorkpieceConfig::new("old", DVec3::ZERO, DVec3::new(4.0, 6.0, 2.0), 0.1, block);
    let saved = encode_sbwp(&TriDexelWorkpiece::create(config, 1).unwrap());
    // The pitch asked for is replaced by the file's.
    let request = r#"{"shape":{"kind":"from_sbwp"},"pitch_mm":0.5}"#;
    let estimate: serde_json::Value =
        json(form(&fx, "/api/v1/workpieces/estimate", request, &saved).await).await;
    assert_eq!(estimate["rays_total"].as_u64(), Some(41 * 61 + 61 * 21 + 41 * 21));
    let refused = form(&fx, "/api/v1/workpieces/estimate", request, &saved[..saved.len() - 1]).await;
    assert_eq!(refused.status(), StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
pub(super) async fn creating_mesh_stock_keeps_the_file_and_names_it_to_the_simulator() {
    let fx = fixture("mesh-create", |_| {});
    let mesh = "v 0 0 0\nv 4 0 0\nv 0 6 0\nv 0 0 2\nf 1 3 2\nf 1 2 4\nf 1 4 3\nf 2 3 4\n";
    let request = r#"{"id":"stock","shape":{"kind":"import_mesh","file":"/etc/hostname"},"pitch_mm":0.25}"#;
    let publisher = publish_after_command(&fx, summary(&stock(), 1));
    let response = form(&fx, BASE, request, mesh.as_bytes()).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    publisher.await.unwrap();
    let commands = fx.sink.commands.lock().unwrap().clone();
    let [ControlCommand::CreateWorkpiece(json)] = &commands[..] else { panic!("{commands:?}") };
    let sent: serde_json::Value = serde_json::from_str(json).unwrap();
    let file = std::path::PathBuf::from(sent["shape"]["file"].as_str().unwrap());
    let kept = std::path::absolute(&fx.data_dir).unwrap().join("stock_files");
    assert!(file.starts_with(kept), "{file:?}");
    assert_eq!(std::fs::read(file).unwrap(), mesh.as_bytes());
}

impl bench_server::http::session::CommandSink for HeightmapWriter {
    fn send(
        &self,
        command: ControlCommand,
    ) -> tokio::sync::oneshot::Receiver<Result<(), bench_types::snapshot::CommandError>> {
        let ControlCommand::ExportWorkpiece { path, format, .. } = command else {
            panic!("expected an export request");
        };
        assert_eq!(format, "heightmap_png");
        std::fs::write(path, &self.0).unwrap();
        let (sender, receiver) = tokio::sync::oneshot::channel();
        sender.send(Ok(())).unwrap();
        receiver
    }
}

#[tokio::test]
pub(super) async fn png_export_bypasses_compression() {
    let fx = fixture("encoding-png", |_| {});
    let mut data = Vec::new();
    let mut encoder = png::Encoder::new(&mut data, 32, 32);
    encoder.set_compression(png::Compression::Fast);
    let mut random = 0x1234_5678u32;
    let pixels: Vec<_> = (0..1024)
        .map(|_| {
            random ^= random << 13;
            random ^= random >> 17;
            random ^= random << 5;
            random.to_be_bytes()[0]
        })
        .collect();
    encoder.write_header().unwrap().write_image_data(&pixels).unwrap();
    assert!(data.len() > 512, "PNG fixture must be larger than the compression threshold");
    let mut handle = fx.state.sessions.get("live_mill").unwrap();
    handle.commands = Arc::new(HeightmapWriter(data.clone()));
    fx.state.sessions.insert(handle);
    publish(&fx, 1, Some(summary(&stock(), 1)));
    let path = "/api/v1/sessions/live_mill/workpieces/stock/export?format=heightmap_png";
    let response = call(&fx, Method::GET, path, "", &[("accept-encoding", "zstd, gzip")]).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()[header::CONTENT_TYPE], "image/png");
    assert!(!response.headers().contains_key(header::CONTENT_ENCODING));
    assert_eq!(bytes(response).await, data);
}

impl bench_server::http::session::CommandSink for PlotterWriter {
    fn send(
        &self,
        command: ControlCommand,
    ) -> tokio::sync::oneshot::Receiver<Result<(), bench_types::snapshot::CommandError>> {
        let ControlCommand::ExportWorkpiece { path, format, .. } = command else {
            panic!("expected an export request");
        };
        std::fs::write(path, format).unwrap();
        let (sender, receiver) = tokio::sync::oneshot::channel();
        sender.send(Ok(())).unwrap();
        receiver
    }
}

#[tokio::test]
pub(super) async fn plotter_layer_route_asks_the_simulator_for_the_sheet() {
    let fx = fixture("plotter-layer", |_| {});
    let mut handle = fx.state.sessions.get("live_mill").unwrap();
    handle.commands = Arc::new(PlotterWriter);
    fx.state.sessions.insert(handle);
    publish(&fx, 1, Some(summary(&stock(), 1)));
    let base = "/api/v1/sessions/live_mill/workpieces/stock/layers/plotter";
    let response = call(&fx, Method::GET, &format!("{base}?sheet=2&format=svg"), "", &[]).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()[header::CONTENT_TYPE], "image/svg+xml");
    assert_eq!(bytes(response).await, b"plotter.2.svg");
    let response = call(&fx, Method::GET, base, "", &[]).await;
    assert_eq!(response.headers()[header::CONTENT_TYPE], "application/json");
    assert_eq!(bytes(response).await, b"plotter.0.json");
    let response = call(&fx, Method::GET, &format!("{base}?format=png"), "", &[]).await;
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let dose = "/api/v1/sessions/live_mill/workpieces/stock/layers/dose?mip=3";
    assert_eq!(bytes(call(&fx, Method::GET, dose, "", &[]).await).await, b"dose.3.sbhf");
    let marks = format!("{dose}&view=mark");
    assert_eq!(bytes(call(&fx, Method::GET, &marks, "", &[]).await).await, b"mark.3.sbhf");
    let part = format!("{dose}&region=1,2,3.5,4");
    assert_eq!(bytes(call(&fx, Method::GET, &part, "", &[]).await).await, b"dose.3@1,2,3.5,4.sbhf");
    let response = call(&fx, Method::GET, &format!("{dose}&region=3,2,1,4"), "", &[]).await;
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
pub(super) async fn committed_precision_window_serves_signed_surfaces_and_hides_replaced_base_tiles() {
    use bench_types::resolution::PrecisionWindowView;
    use bench_types::SimTime;
    use bench_workpiece::journal::ChangeSource;
    use bench_workpiece::ops::EditOp;
    use bench_workpiece::resolution::precision::PrecisionRequest;
    use bench_workpiece::types::Aabb;

    let fx = fixture("wp-precision-surface", |_| {});
    let mut stock = stock();
    stock
        .apply(
            &EditOp::SubtractBox { min: DVec3::new(5.5, 5.5, 0.0), max: DVec3::new(7.5, 7.5, 10.0) },
            SimTime(1),
            &ChangeSource::User,
        )
        .unwrap();
    let anchor = DVec3::new(6.25, 6.25, 5.0);
    let request = PrecisionRequest {
        anchor,
        bounds: Aabb { min: anchor, max: anchor },
        level: -4,
        ray_limit: 1_000_000,
    };
    let result = stock.prepare_precision_window(request).unwrap().unwrap().run(100_000_000).unwrap();
    let mut replaced_tiles: Vec<_> = result.plan().replaced().map(|id| id.to_string()).collect();
    replaced_tiles.sort_unstable();
    assert!(replaced_tiles.iter().any(|key| key == "z/0/0/0/0"));
    let view = PrecisionWindowView {
        bounds_min_mm: anchor.to_array(),
        bounds_max_mm: anchor.to_array(),
        level: -4,
        pitch_mm: 0.25 / 16.0,
        ray_capacity: result.plan().rays() as u64,
        tile_bytes: result.tile_bytes() as u64,
        replaced_tiles,
        regions: Vec::new(),
    };
    stock.finish_precision_window(result, SimTime(2)).unwrap();
    let (_writer, _) = announce(&fx, &stock);
    fx.snapshots.send_replace(Some(Arc::new(Snapshot {
        generation: 1,
        workpiece: Some(summary(&stock, 1)),
        resolution: Some(ResolutionStats {
            workpiece_id: "stock".into(),
            precision_window: Some(view),
            ..ResolutionStats::default()
        }),
        ..snapshot(1, 0, 0)
    })));
    let path = format!("{BASE}/stock/tiles/z/-4/12/12/0/heightfield");
    let response = call(&fx, Method::GET, &path, "", &[]).await;
    assert_eq!(response.status(), StatusCode::OK);
    let field = Heightfield::decode(&bytes(response).await).unwrap();
    assert_eq!(field.level, -4);
    assert_eq!((field.width, field.height), (32, 32));
    assert_eq!(field.version, stock.version());
    assert!(field.top.iter().all(|v| v.is_nan()));
    let path = format!("{BASE}/stock/tiles/z/-4/12/12/0/mesh");
    let response = call(&fx, Method::GET, &path, "", &[]).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(bytes(response).await.starts_with(b"SBMS"));
    let path = format!("{BASE}/stock/tiles/z/-4/20/20/0/mesh");
    let response = call(&fx, Method::GET, &path, "", &[]).await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    let response = call(&fx, Method::GET, &format!("{BASE}/stock/tiles/z/0/0/0/0"), "", &[]).await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    let details: serde_json::Value = json(response).await;
    assert_eq!(details["details"]["precision_level"], -4);
    let response = call(
        &fx,
        Method::POST,
        &format!("{BASE}/stock/tiles:batch"),
        r#"{"tiles":["z/-4/12/12/0","z/-4/20/20/0"],"representation":"heightfield"}"#,
        &[],
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let payload = bytes(response).await;
    assert!(payload.windows(4).any(|chunk| chunk == b"SBHF"));
    assert!(String::from_utf8_lossy(&payload).contains(r#""missing":["z/-4/20/20/0"]"#));
}
