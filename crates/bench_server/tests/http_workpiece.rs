//! Workpiece routes of the M3 API slice (spec 06 6.14 and 6.15): a real tile store written by the engine's
//! `StoreWriter` is announced to the session's `TileAccess` exactly as the bridge does, then read through the
//! routes (tile list, `SBTL` records with entity tags, `SBHF` heightfields, journal, stats); create, reset and
//! delete forward simulator commands; the estimate needs no session; `workpiece_changes` pushes journal batches
//! over the WebSocket.
#![allow(clippy::float_cmp)] // tests assert exact values of a deterministic computation
mod common;

use axum::body::{to_bytes, Body};
use axum::http::{header, Method, Request, StatusCode};
use axum::response::Response;
use bench_server::http::{router, serve};
use bench_server::tiles::TileAccess;
use bench_types::api::{ClientMessage, ListPage, ServerMessage, Topic};
use bench_types::resolution::{CellId, CellLevel, ResolutionMode, ResolutionStats};
use bench_types::snapshot::{ControlCommand, Snapshot};
use bench_types::workpiece::{TileList, WorkpieceChangeEntry, WorkpieceJournal, WorkpieceSummary};
use bench_wire::ipc::{JournalBatch, TileStoreAnnounce};
use bench_workpiece::export::encode_sbwp;
use bench_workpiece::materials::MaterialView;
use bench_workpiece::ops::{InitialShape, WorkpieceConfig};
use bench_workpiece::shm::map::dup_fd;
use bench_workpiece::shm::record::{
    decode_header, decode_record, encode_record, RecordGeometry, FLAG_F16, FLAG_UNIFORM,
};
use bench_workpiece::shm::store_writer::{StoreWriter, TileUpdate};
use bench_workpiece::shm::surface::Heightfield;
use bench_workpiece::tile::TileView;
use bench_workpiece::types::MaterialId;
use bench_workpiece::{Axis, TriDexelWorkpiece};
use common::{fixture, snapshot, Fixture};
use futures_util::{SinkExt, StreamExt};
use glam::DVec3;
use serde::de::DeserializeOwned;
use std::os::fd::IntoRawFd;
use std::sync::Arc;
use std::time::Duration;
use tokio_tungstenite::tungstenite::Message;
use tower::ServiceExt;
#[path = "http_workpiece/inspection.rs"]
mod inspection;
#[path = "http_workpiece/part.rs"]
mod part;

const BASE: &str = "/api/v1/sessions/live_mill/workpieces";

async fn call(fx: &Fixture, method: Method, uri: &str, body: &str, headers: &[(&str, &str)]) -> Response {
    let mut request = Request::builder().method(method).uri(uri);
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    if !body.is_empty() {
        request = request.header(header::CONTENT_TYPE, "application/json");
    }
    router(Arc::clone(&fx.state)).oneshot(request.body(Body::from(body.to_owned())).unwrap()).await.unwrap()
}

async fn bytes(response: Response) -> Vec<u8> {
    to_bytes(response.into_body(), 1 << 26).await.unwrap().to_vec()
}

async fn json<T: DeserializeOwned>(response: Response) -> T {
    let body = bytes(response).await;
    serde_json::from_slice(&body).unwrap_or_else(|e| panic!("{e}: {}", String::from_utf8_lossy(&body)))
}

fn stock() -> TriDexelWorkpiece {
    let mut config =
        WorkpieceConfig::new("stock", DVec3::ZERO, DVec3::new(20.0, 20.0, 10.0), 0.25, InitialShape::Empty);
    let material = config.materials.by_name("aluminum_6061").expect("material").id;
    config.initial = InitialShape::Block { material };
    TriDexelWorkpiece::create(config, 1).expect("workpiece")
}

fn summary(wp: &TriDexelWorkpiece, epoch: u32) -> WorkpieceSummary {
    WorkpieceSummary {
        id: "stock".into(),
        name: "Stock".into(),
        full_pitch_mm: 0.25,
        mode: "full".into(),
        bounds_min_mm: wp.config().bounds_min.to_array(),
        bounds_max_mm: wp.config().bounds_max.to_array(),
        origin_in_machine_mm: [0.0, 0.0, 0.0],
        cell_edge_mm: 64.0,
        tile_edge_nominal: 32,
        tile_count_allocated: wp.stats().tiles,
        memory_bytes: wp.stats().memory_bytes,
        materials_present: vec!["aluminium_6061".into()],
        epoch,
        version: wp.version(),
        volume_mm3: 4000.0,
        removed_mm3: 0.0,
        added_mm3: None,
        milling_removed_mm3: None,
        milling_tip_part_mm: None,
        checksum: format!("{:016x}", wp.checksum()),
        frame: "part".into(),
        notes: Vec::new(),
    }
}

fn publish(fx: &Fixture, id: u64, workpiece: Option<WorkpieceSummary>) {
    let snap = Snapshot { workpiece, ..snapshot(id, 0, 0) };
    fx.snapshots.send_replace(Some(Arc::new(snap)));
}

fn tiles(fx: &Fixture) -> Arc<TileAccess> {
    Arc::clone(&fx.state.sessions.get("live_mill").expect("session").tiles)
}

/// Publishes every tile of `wp` into a new store and announces it to the session as the bridge would.
fn announce(fx: &Fixture, wp: &TriDexelWorkpiece) -> (StoreWriter, Vec<TileUpdate>) {
    let store_id = (u64::from(std::process::id()) << 32) | 1;
    let mut writer = StoreWriter::create(store_id, 1, 1 << 20).expect("writer");
    let updates: Vec<TileUpdate> = wp
        .display_tile_ids()
        .map(|id| {
            let tile = wp.display_tile(&id).expect("announced display tile");
            let mut out = Vec::new();
            encode_record(tile.as_ref() as &dyn TileView, &RecordGeometry::of(wp.dims(), id), 1, &mut out);
            TileUpdate { id, version: tile.version, record: Some(out) }
        })
        .collect();
    writer.publish(&updates, wp.version()).expect("publish");
    let full = writer.full_announcement();
    let mut fds = vec![full.directory.expect("dir"), full.slots.expect("slots")];
    fds.extend(full.segments.iter().map(|(_, fd)| *fd));
    // The access closes what it receives, as it does with descriptors from the control channel: hand it copies.
    let copies: Vec<i32> = fds.iter().map(|fd| dup_fd(*fd).expect("dup").into_raw_fd()).collect();
    let message = TileStoreAnnounce {
        store_id,
        workpiece_epoch: 1,
        directory: true,
        slots: true,
        segments: full.segments.iter().map(|(i, _)| *i).collect(),
    };
    tiles(fx).announce(&message, &copies).expect("announce");
    (writer, updates)
}

fn edit(version: u64) -> WorkpieceChangeEntry {
    WorkpieceChangeEntry {
        version,
        kind: "edit".into(),
        tiles: vec!["z/0/0/0/0".into()],
        source: "mill".into(),
        sim_time_us: version * 10,
    }
}

#[tokio::test]
async fn tiles_heightfields_journal_and_stats_come_from_the_store() {
    let fx = fixture("wp-tiles", |_| {});
    let wp = stock();
    let response = call(&fx, Method::GET, &format!("{BASE}/stock/tiles"), "", &[]).await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND, "no workpiece yet");
    publish(&fx, 1, Some(summary(&wp, 1)));
    let response = call(&fx, Method::GET, &format!("{BASE}/stock/tiles"), "", &[]).await;
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE, "no store announced yet");
    let (_writer, updates) = announce(&fx, &wp);

    let list: TileList =
        json(call(&fx, Method::GET, &format!("{BASE}/stock/tiles?axis=z"), "", &[]).await).await;
    let z: Vec<_> = updates.iter().filter(|u| u.id.axis == Axis::Z).collect();
    assert_eq!((list.epoch, list.items.len()), (1, z.len()));
    let all: TileList = json(call(&fx, Method::GET, &format!("{BASE}/stock/tiles"), "", &[]).await).await;
    assert_eq!(all.items.len(), updates.len());

    let first = z[0];
    let path = format!("{BASE}/stock/tiles/{}", first.id);
    let response = call(&fx, Method::GET, &path, "", &[]).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()[header::CONTENT_TYPE], "application/vnd.smoothie-bench.tile");
    let etag = response.headers()[header::ETAG].to_str().unwrap().to_owned();
    assert_eq!(etag, format!("\"e1-v{}-l0\"", first.version));
    assert_eq!(Some(bytes(response).await), first.record);
    let cached = call(&fx, Method::GET, &path, "", &[("if-none-match", &etag)]).await;
    assert_eq!(cached.status(), StatusCode::NOT_MODIFIED);
    let heightfield = format!("{path}/heightfield");
    let response = call(&fx, Method::GET, &heightfield, "", &[]).await;
    let raw_tag = response.headers()[header::ETAG].to_str().unwrap().to_owned();
    let raw_field = bytes(response).await;
    let response = call(&fx, Method::GET, &heightfield, "", &[("accept-encoding", "zstd")]).await;
    assert_eq!(response.headers()[header::CONTENT_ENCODING], "zstd");
    let compressed_tag = format!("W/{raw_tag}");
    assert_eq!(response.headers()[header::ETAG], compressed_tag);
    assert_eq!(response.headers().get_all(header::VARY).iter().count(), 2);
    let decoded = zstd::stream::decode_all(bytes(response).await.as_slice()).unwrap();
    assert_eq!(decoded, raw_field);
    let condition = format!("\"unrelated,tag\", {compressed_tag}");
    let headers = [("accept-encoding", "zstd"), ("if-none-match", condition.as_str())];
    let cached = call(&fx, Method::GET, &heightfield, "", &headers).await;
    assert_eq!(cached.status(), StatusCode::NOT_MODIFIED);
    assert_eq!(cached.headers()[header::ETAG], compressed_tag);
    assert!(!cached.headers().contains_key(header::CONTENT_ENCODING));
    assert_eq!(cached.headers().get_all(header::VARY).iter().count(), 2);
    assert!(bytes(cached).await.is_empty());

    let hf = Heightfield::decode(&raw_field).expect("SBHF");
    let filled: Vec<f32> = hf.top.iter().copied().filter(|t| !t.is_nan()).collect();
    assert!(!filled.is_empty());
    assert!(filled.iter().all(|t| (t - 10.0).abs() < 1e-3), "block top at 10 mm");
    let bad = call(&fx, Method::GET, &format!("{BASE}/stock/tiles/q/0/0/0/0"), "", &[]).await;
    assert_eq!(bad.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let missing = call(&fx, Method::GET, &format!("{BASE}/stock/tiles/z/0/999/999/0"), "", &[]).await;
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);

    let access = tiles(&fx);
    access.journal_batch(JournalBatch {
        workpiece_id: "stock".into(),
        epoch: 1,
        changes: vec![edit(2), edit(3)],
    });
    let journal: WorkpieceJournal =
        json(call(&fx, Method::GET, &format!("{BASE}/stock/journal?since=2"), "", &[]).await).await;
    assert_eq!((journal.version, journal.is_complete, journal.changes.len()), (3, true, 1));
    let limited: WorkpieceJournal =
        json(call(&fx, Method::GET, &format!("{BASE}/stock/journal?since=0&limit=1"), "", &[]).await).await;
    assert_eq!((limited.version, limited.is_complete, limited.reason.as_deref()), (2, false, Some("limit")));

    let stats: serde_json::Value =
        json(call(&fx, Method::GET, &format!("{BASE}/stock/stats"), "", &[]).await).await;
    assert_eq!(stats["store"]["live_tiles"].as_u64(), Some(updates.len() as u64));
    assert_eq!(stats["workpiece"]["id"], "stock");
    let other = call(&fx, Method::GET, &format!("{BASE}/other/stats"), "", &[]).await;
    assert_eq!(other.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn busy_directory_slots_are_distinct_from_absent_tiles_across_routes() {
    use bench_workpiece::shm::layout::{dir, entry, home_slot, key_bytes};
    use bench_workpiece::shm::map::Mapping;
    use std::sync::atomic::Ordering;

    let fx = fixture("wp-directory-busy", |_| {});
    let wp = stock();
    publish(&fx, 1, Some(summary(&wp, 1)));
    let (writer, updates) = announce(&fx, &wp);
    let tile = updates.iter().find(|update| update.id.axis == Axis::Z).unwrap();
    let directory = Mapping::new(writer.full_announcement().directory.unwrap(), true).unwrap();
    let capacity = directory.atomic_u32(dir::CAPACITY).load(Ordering::Acquire);
    let key = key_bytes(&tile.id);
    let base = (0..capacity)
        .map(|slot| dir::ENTRIES + slot as usize * dir::ENTRY)
        .find(|base| {
            let mut stored = [0; 16];
            directory.read(base + entry::STATE, &mut stored);
            stored[0] == entry::LIVE && stored[1..] == key
        })
        .unwrap();
    let sequence = directory.atomic_u32(base + entry::SEQ);
    let stable = sequence.load(Ordering::Acquire);
    assert_eq!(stable % 2, 0);
    sequence.store(stable | 1, Ordering::Release);

    let route = format!("{BASE}/stock/tiles/{}", tile.id);
    let list = format!("{BASE}/stock/tiles?axis=z");
    let batch = format!("{BASE}/stock/tiles:batch");
    let region = format!("{BASE}/stock/surface/heightfield?region=0,0,2,2");
    async fn assert_busy(response: Response, description: &str) {
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE, "{description}");
        assert_eq!(response.headers()[header::RETRY_AFTER], "0");
        let body: serde_json::Value = json(response).await;
        assert_eq!(body["code"], "tile_busy");
    }
    for path in [&route, &format!("{route}/heightfield"), &format!("{route}/mesh"), &list, &region] {
        assert_busy(call(&fx, Method::GET, path, "", &[]).await, path).await;
    }
    let missing = (999..1100)
        .map(|u| bench_workpiece::TileId { u, ..tile.id })
        .find(|id| {
            let home = dir::ENTRIES + home_slot(id, capacity) as usize * dir::ENTRY;
            let mut state = [0];
            directory.read(home + entry::STATE, &mut state);
            home != base && state[0] == entry::EMPTY
        })
        .unwrap()
        .to_string();
    let request = |representation| {
        serde_json::json!({
            "tiles": [tile.id.to_string(), &missing], "representation": representation,
        })
        .to_string()
    };
    for repr in ["intervals", "heightfield", "mesh"] {
        assert_busy(call(&fx, Method::POST, &batch, &request(repr), &[]).await, repr).await;
    }

    sequence.store(stable + 2, Ordering::Release);
    let stream = call(&fx, Method::POST, &batch, &request("intervals"), &[]).await;
    assert_eq!(stream.status(), StatusCode::OK);
    // The response was admitted but its body has not run yet.
    sequence.store(stable + 3, Ordering::Release);
    let body = bytes(stream).await;
    sequence.store(stable + 4, Ordering::Release);
    let body = String::from_utf8(body).unwrap();
    assert!(body.contains(&format!(r#""missing":["{missing}"],"busy":["{}"]"#, tile.id)), "{body}");
    for path in [&route, &list] {
        assert_eq!(call(&fx, Method::GET, path, "", &[]).await.status(), StatusCode::OK);
    }
    let response = call(&fx, Method::GET, &format!("{BASE}/stock/tiles/{missing}"), "", &[]).await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert!(!response.headers().contains_key(header::RETRY_AFTER));
    let body: serde_json::Value = json(response).await;
    assert_eq!(body["code"], "tile_not_found");
}

#[tokio::test]
async fn adaptive_misses_require_the_same_committed_directory_and_resolution_snapshot() {
    use bench_workpiece::shm::layout::dir;
    use bench_workpiece::shm::map::Mapping;
    use std::sync::atomic::Ordering;

    let fx = fixture("wp-adaptive-empty", |_| {});
    let mut config =
        WorkpieceConfig::new("stock", DVec3::ZERO, DVec3::new(70.0, 66.0, 65.0), 0.25, InitialShape::Empty);
    config.resolution_mode = ResolutionMode::Optimized;
    config.background_level = 4;
    let mut wp = TriDexelWorkpiece::create(config, 1).unwrap();
    let refined = CellId { x: 1, y: 0, z: 0 };
    wp.set_cell_level_now(refined, 0, bench_types::SimTime(0)).unwrap();
    let (mut writer, updates) = announce(&fx, &wp);
    assert!(updates.is_empty());
    let mut workpiece = summary(&wp, 1);
    let snapshot_for = |workpiece: &WorkpieceSummary, generation| Snapshot {
        generation,
        workpiece: Some(workpiece.clone()),
        resolution: Some(ResolutionStats {
            workpiece_id: workpiece.id.clone(),
            default_level: wp.cell_levels().default_level(),
            cells: vec![CellLevel { cell: refined, level: wp.cell_levels().level(refined) }],
            ..ResolutionStats::default()
        }),
        ..snapshot(1, 0, 0)
    };
    fx.snapshots.send_replace(Some(Arc::new(snapshot_for(&workpiece, 1))));

    let base = format!("{BASE}/stock/tiles");
    let coarse = format!("{base}/z/4/0/0/0");
    let response = call(&fx, Method::GET, &coarse, "", &[]).await;
    assert_eq!(response.status(), StatusCode::OK);
    let tag = response.headers()[header::ETAG].to_str().unwrap().to_owned();
    let body = bytes(response).await;
    assert_eq!(body.len(), 84);
    let record = decode_record(&body).unwrap();
    assert_eq!(record.header.flags, FLAG_UNIFORM);
    assert_eq!(record.header.rays, (16, 16));
    assert_eq!(record.header.version, workpiece.version);
    assert_eq!(record.ray(255), Some([].as_slice()));
    assert_eq!(
        call(&fx, Method::GET, &coarse, "", &[("if-none-match", &tag)]).await.status(),
        StatusCode::NOT_MODIFIED
    );
    let compact = call(
        &fx,
        Method::GET,
        &coarse,
        "",
        &[("accept", "application/vnd.smoothie-bench.tile; intervals=f16")],
    )
    .await;
    assert_eq!(compact.status(), StatusCode::OK);
    assert_ne!(compact.headers()[header::ETAG], tag);
    let compact_body = bytes(compact).await;
    assert_eq!(decode_header(&compact_body).unwrap().flags, FLAG_UNIFORM | FLAG_F16);
    let field = call(&fx, Method::GET, &format!("{coarse}/heightfield"), "", &[]).await;
    assert_eq!(field.status(), StatusCode::OK);
    assert!(Heightfield::decode(&bytes(field).await).unwrap().top.iter().all(|v| v.is_nan()));

    let edge = call(&fx, Method::GET, &format!("{base}/x/4/1/1/0"), "", &[]).await;
    assert_eq!(edge.status(), StatusCode::OK);
    let edge_body = bytes(edge).await;
    let edge_tile = decode_record(&edge_body).unwrap();
    assert_eq!(edge_tile.header.geometry.origin_u_mm, 64.0);
    assert_eq!(edge_tile.ray(0), Some([].as_slice()));
    assert_eq!(edge_tile.ray(1), None);
    let fine = call(&fx, Method::GET, &format!("{base}/z/0/8/0/0"), "", &[]).await;
    assert_eq!(fine.status(), StatusCode::OK);
    assert_eq!(decode_record(&bytes(fine).await).unwrap().header.rays, (32, 32));
    for (tile, level) in [
        ("z/0/0/0/0", Some(4)),
        ("z/4/1/0/0", Some(0)),
        ("z/-4/127/0/0", Some(4)),
        ("z/-4/128/0/0", Some(0)),
        ("y/-10/8192/0/0", Some(0)),
        ("z/-128/2147483647/0/0", Some(4)),
        ("z/4/2/0/0", None),
        ("z/-4/141/0/0", None),
        ("z/-4/0/0/2", None),
        ("x/-4/-1/0/0", None),
    ] {
        let accept = ("accept", "application/vnd.smoothie-bench.tile; intervals=f16");
        let response = call(&fx, Method::GET, &format!("{base}/{tile}"), "", &[accept]).await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND, "{tile}");
        let body: serde_json::Value = json(response).await;
        assert_eq!(body["code"], "tile_not_found");
        assert_eq!(body["details"]["cell_level"].as_i64(), level);
    }

    let request = r#"{"tiles":["z/4/0/0/0","z/-4/128/0/0","z/4/2/0/0"],"representation":"intervals"}"#;
    let missing = br#""missing":["z/-4/128/0/0","z/4/2/0/0"]"#;
    let batch = call(&fx, Method::POST, &format!("{base}:batch"), request, &[]).await;
    assert_eq!(batch.status(), StatusCode::OK);
    let batch_body = bytes(batch).await;
    assert!(batch_body.windows(body.len()).any(|payload| payload == body));
    assert!(batch_body.windows(missing.len()).any(|payload| payload == missing));

    let directory = Mapping::new(writer.full_announcement().directory.unwrap(), true).unwrap();
    let sequence = directory.atomic_u64(dir::PUBLICATION_SEQUENCE);
    sequence.fetch_or(1, Ordering::AcqRel);
    let response = call(&fx, Method::GET, &coarse, "", &[]).await;
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(response.headers()[header::RETRY_AFTER], "0");
    let negative = format!("{base}/z/-4/128/0/0");
    let response = call(&fx, Method::GET, &negative, "", &[]).await;
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(response.headers()[header::RETRY_AFTER], "0");
    writer.publish(&[], workpiece.version + 1).unwrap();
    let response = call(&fx, Method::GET, &coarse, "", &[]).await;
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(response.headers()[header::RETRY_AFTER], "0");

    workpiece.version += 1;
    fx.snapshots.send_replace(Some(Arc::new(snapshot_for(&workpiece, 2))));
    assert_eq!(call(&fx, Method::GET, &coarse, "", &[]).await.status(), StatusCode::SERVICE_UNAVAILABLE);
    fx.snapshots.send_replace(Some(Arc::new(snapshot_for(&workpiece, 1))));
    let changed = call(&fx, Method::GET, &coarse, "", &[("if-none-match", &tag)]).await;
    assert_eq!(changed.status(), StatusCode::OK);
    assert_ne!(changed.headers()[header::ETAG], tag);
    writer.set_workpiece_epoch(2);
    writer.publish(&[], 1).unwrap();
    assert_eq!(call(&fx, Method::GET, &coarse, "", &[]).await.status(), StatusCode::SERVICE_UNAVAILABLE);
    workpiece.epoch = 2;
    workpiece.version = 1;
    fx.snapshots.send_replace(Some(Arc::new(snapshot_for(&workpiece, 1))));
    let reset = call(&fx, Method::GET, &coarse, "", &[("if-none-match", &tag)]).await;
    assert_eq!(reset.status(), StatusCode::OK);
    assert_eq!(reset.headers()[header::ETAG], "\"e2-v1-l4\"");
    publish(&fx, 2, Some(workpiece));
    assert_eq!(call(&fx, Method::GET, &coarse, "", &[]).await.status(), StatusCode::SERVICE_UNAVAILABLE);
}

#[tokio::test]
async fn meshes_use_shared_records_and_support_conditional_requests() {
    let fx = fixture("wp-meshes", |_| {});
    let wp = stock();
    publish(&fx, 1, Some(summary(&wp, 1)));
    let region = format!("{BASE}/stock/surface/mesh?region=-1,-1,-1,21,21,11");
    let unavailable = call(&fx, Method::GET, &region, "", &[]).await;
    assert_eq!(unavailable.status(), StatusCode::SERVICE_UNAVAILABLE);
    let (_writer, updates) = announce(&fx, &wp);
    let z = updates.iter().find(|update| update.id.axis == Axis::Z).unwrap();
    let tile = format!("{BASE}/stock/tiles/{}/mesh", z.id);
    for path in [&region, &tile] {
        let response = call(&fx, Method::GET, path, "", &[]).await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()[header::CONTENT_TYPE], "application/vnd.smoothie-bench.mesh");
        let tag = response.headers()[header::ETAG].to_str().unwrap().to_owned();
        let payload = bytes(response).await;
        assert_eq!(&payload[..4], b"SBMS");
        assert!(u32::from_le_bytes(payload[8..12].try_into().unwrap()) > 0);
        let indices = u32::from_le_bytes(payload[12..16].try_into().unwrap());
        assert!(indices > 0 && indices % 3 == 0);
        assert_eq!(u32::from_le_bytes(payload[16..20].try_into().unwrap()), 1);
        let response = call(&fx, Method::GET, path, "", &[("if-none-match", &tag)]).await;
        assert_eq!(response.status(), StatusCode::NOT_MODIFIED);
        assert_eq!(response.headers()[header::ETAG], tag);
        assert!(bytes(response).await.is_empty());
    }
    let invalid = format!("{BASE}/stock/surface/mesh?region=1,1,1,0,0,0");
    let response = call(&fx, Method::GET, &invalid, "", &[]).await;
    assert!(response.status().is_client_error());
}

#[tokio::test]
async fn regional_heightfield_uses_the_requested_lattice_and_merges_stock() {
    let fx = fixture("wp-regional-heightfield", |_| {});
    let wp = stock();
    publish(&fx, 1, Some(summary(&wp, 1)));
    let (_writer, _updates) = announce(&fx, &wp);
    let base = format!("{BASE}/stock/surface/heightfield?region=1,2,2,3");
    for (query, level, side) in [("", 0, 5), ("&level=1", 1, 3)] {
        let path = format!("{base}{query}");
        let response = call(&fx, Method::GET, &path, "", &[]).await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()[header::CONTENT_TYPE], "application/vnd.smoothie-bench.heightfield");
        let tag = response.headers()[header::ETAG].to_str().unwrap().to_owned();
        let field = Heightfield::decode(&bytes(response).await).unwrap();
        assert_eq!((field.level, field.width, field.height), (level, side, side));
        assert_eq!((field.origin_x_mm, field.origin_y_mm), (1.0, 2.0));
        assert!(field.top.iter().all(|&z| (z - 10.0).abs() < 1e-5));
        assert!(field.bottom.iter().all(|&z| z.abs() < 1e-5));
        let response = call(&fx, Method::GET, &path, "", &[("if-none-match", &tag)]).await;
        assert_eq!(response.status(), StatusCode::NOT_MODIFIED);
    }
}

#[tokio::test]
async fn batch_streams_single_tile_representations_and_a_summary() {
    let fx = fixture("wp-tile-batch", |_| {});
    let wp = stock();
    publish(&fx, 1, Some(summary(&wp, 1)));
    let (_writer, updates) = announce(&fx, &wp);
    let z: Vec<_> = updates.iter().filter(|update| update.id.axis == Axis::Z).take(2).collect();
    let changed = z[0].id.to_string();
    let unchanged = z[1].id.to_string();
    let missing = "z/0/999/0/0";
    for (representation, suffix, magic) in [
        ("intervals", "", &b"SBTL"[..]),
        ("heightfield", "/heightfield", &b"SBHF"[..]),
        ("mesh", "/mesh", &b"SBMS"[..]),
    ] {
        let route = format!("{BASE}/stock/tiles/{unchanged}{suffix}");
        let response = call(&fx, Method::GET, &route, "", &[("accept-encoding", "gzip")]).await;
        assert_eq!(response.status(), StatusCode::OK);
        let tag = response.headers()[header::ETAG].to_str().unwrap().to_owned();
        let request = serde_json::json!({
            "tiles": [&changed, &unchanged, missing],
            "representation": representation,
            "if_none_match": { (&unchanged): tag }
        });
        let response = call(
            &fx,
            Method::POST,
            &format!("{BASE}/stock/tiles:batch"),
            &request.to_string(),
            &[("accept-encoding", "zstd, gzip")],
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert!(!response.headers().contains_key(header::CONTENT_ENCODING));
        let media_type = response.headers()[header::CONTENT_TYPE].to_str().unwrap().to_owned();
        let boundary = media_type.strip_prefix("multipart/mixed; boundary=").unwrap();
        let data = bytes(response).await;
        assert!(data.windows(magic.len()).any(|part| part == magic));
        let text = String::from_utf8_lossy(&data);
        assert!(text.starts_with(&format!("--{boundary}\r\n")));
        assert!(text.contains(&format!("Content-Location: {BASE}/stock/tiles/{changed}{suffix}")));
        assert!(text.contains(&format!(r#""unchanged":["{unchanged}"],"missing":["{missing}"]"#)));
        assert!(text.ends_with(&format!("--{boundary}--\r\n")));
    }
    let request = serde_json::json!({ "tiles": vec![changed; 257], "representation": "intervals" });
    let response =
        call(&fx, Method::POST, &format!("{BASE}/stock/tiles:batch"), &request.to_string(), &[]).await;
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
}

struct HeightmapWriter(Vec<u8>);

struct PlotterWriter;
