//! Writing machine definitions over HTTP (spec 06 section 6.12): revisions, conflicts and validation.
mod common;

use axum::http::{header, Method, StatusCode};
use axum::response::Response;
use bench_config::tool_library::{LibraryTool, ToolImport};
use bench_config::{DefinitionValidation, KinematicTreeDefinition, MachineDefinition, MACHINE_TEMPLATES};
use bench_types::api::{ListPage, MachineSummary, PinCatalog, TemplateSummary};
use bench_types::workpiece::WorkpieceSummary;
use bench_workpiece::materials::MaterialView;
use common::api::{bytes, call, error};
use common::{fixture, Fixture};
use serde_json::{json, Value};
use std::sync::Arc;

/// Asserts the status and returns the definition with the `ETag`.
async fn definition(response: Response, status: StatusCode) -> (MachineDefinition, String) {
    let got = response.status();
    let etag = response.headers().get(header::ETAG).map(|v| v.to_str().unwrap().to_owned());
    let body = bytes(response).await;
    assert_eq!(got, status, "{}", String::from_utf8_lossy(&body));
    (serde_json::from_slice(&body).unwrap(), etag.unwrap())
}

async fn create(fx: &Fixture, template: &str, name: &str) -> (MachineDefinition, String) {
    let body = json!({ "template_id": template, "create_board": false, "name": name });
    let response = call(fx, Method::POST, "/machines/from_template", Some(body), None).await;
    definition(response, StatusCode::CREATED).await
}

#[tokio::test]
async fn every_template_creates_a_stored_machine() {
    let fx = fixture("def_templates", |_| {});
    for template in MACHINE_TEMPLATES {
        let name = format!("Copy of {}", template.template_id);
        let (def, etag) = create(&fx, template.template_id, &name).await;
        assert_eq!(etag, "\"rev-1\"");
        assert_eq!(def.name, name);
        assert_eq!(def.machine_id.as_str(), format!("copy_of_{}", template.template_id));
    }
    let response = call(&fx, Method::GET, "/machines", None, None).await;
    let page: ListPage<MachineSummary> = serde_json::from_slice(&bytes(response).await).unwrap();
    assert_eq!(page.items.len(), MACHINE_TEMPLATES.len());
    for item in &page.items {
        assert_eq!((item.revision, item.error.as_deref()), (1, None), "{item:?}");
        assert!(item.template_of.is_some() && item.axis_count > 0 && item.updated_at.ends_with('Z'));
    }
}

#[tokio::test]
async fn create_refuses_taken_ids_unknown_templates_and_bad_ids() {
    let fx = fixture("def_create", |_| {});
    create(&fx, "mill_3axis_300", "Shop mill").await;
    let again = json!({ "template_id": "mill_3axis_300", "create_board": false, "name": "Shop mill" });
    let response = call(&fx, Method::POST, "/machines/from_template", Some(again), None).await;
    error(response, StatusCode::CONFLICT, "id_taken").await;
    let unknown = json!({ "template_id": "nope", "create_board": false, "name": "x" });
    let response = call(&fx, Method::POST, "/machines/from_template", Some(unknown), None).await;
    error(response, StatusCode::NOT_FOUND, "template_not_found").await;
    let bad = json!({ "template_id": "mill_3axis_300", "create_board": false, "name": "x", "id": "Bad-Id" });
    let response = call(&fx, Method::POST, "/machines/from_template", Some(bad), None).await;
    error(response, StatusCode::BAD_REQUEST, "invalid_id").await;
}

#[tokio::test]
async fn replace_and_patch_follow_the_revision() {
    let fx = fixture("def_replace", |_| {});
    let (mut def, _) = create(&fx, "mill_3axis_300", "mill a").await;
    def.description = "edited".into();
    let body = serde_json::to_value(&def).unwrap();
    let uri = "/machines/mill_a";
    let response = call(&fx, Method::PUT, uri, Some(body.clone()), None).await;
    error(response, StatusCode::PRECONDITION_FAILED, "stale_revision").await;
    let response = call(&fx, Method::PUT, uri, Some(body.clone()), Some(1)).await;
    let (stored, etag) = definition(response, StatusCode::OK).await;
    assert_eq!((stored.description.as_str(), etag.as_str()), ("edited", "\"rev-2\""));
    let response = call(&fx, Method::PUT, uri, Some(body), Some(1)).await;
    let refused = error(response, StatusCode::PRECONDITION_FAILED, "stale_revision").await;
    assert_eq!(refused.details["revision"], 2);
    let response = call(&fx, Method::PATCH, uri, Some(json!({ "description": "patched" })), Some(2)).await;
    let (stored, etag) = definition(response, StatusCode::OK).await;
    assert_eq!((stored.description.as_str(), etag.as_str()), ("patched", "\"rev-3\""));
    for field in ["revision", "id", "machine_id", "schema_version"] {
        let response = call(&fx, Method::PATCH, uri, Some(json!({ field: 9 })), Some(3)).await;
        let refused = error(response, StatusCode::UNPROCESSABLE_ENTITY, "validation_failed").await;
        assert_eq!(refused.details["violations"][0]["pointer"], format!("/{field}"));
    }
}

#[tokio::test]
async fn an_edit_on_disk_moves_the_revision() {
    let fx = fixture("def_disk", |_| {});
    create(&fx, "mill_3axis_300", "mill a").await;
    let path = fx.data_dir.join("machines/mill_a.toml");
    let text = std::fs::read_to_string(&path).unwrap();
    std::fs::write(&path, format!("{text}\n# edited by hand\n")).unwrap();
    let response = call(&fx, Method::GET, "/machines/mill_a", None, None).await;
    let (_, etag) = definition(response, StatusCode::OK).await;
    assert_eq!(etag, "\"rev-2\"");
}

#[tokio::test]
async fn invalid_definitions_are_reported_and_not_stored() {
    let fx = fixture("def_invalid", |_| {});
    let (mut def, _) = create(&fx, "mill_3axis_300", "mill a").await;
    let axis = &mut def.axes[0];
    std::mem::swap(&mut axis.min, &mut axis.max);
    let body = serde_json::to_value(&def).unwrap();
    let response = call(&fx, Method::POST, "/machines/validate", Some(body.clone()), None).await;
    assert_eq!(response.status(), StatusCode::OK);
    let report: DefinitionValidation = serde_json::from_slice(&bytes(response).await).unwrap();
    assert!(report.errors.iter().any(|f| f.code == "def.limit_order"), "{report:?}");
    let response = call(&fx, Method::PUT, "/machines/mill_a", Some(body), Some(1)).await;
    let refused = error(response, StatusCode::UNPROCESSABLE_ENTITY, "validation_failed").await;
    assert_eq!(refused.details["violations"][0]["code"], "def.limit_order");
    let response = call(&fx, Method::GET, "/machines/mill_a", None, None).await;
    assert_eq!(definition(response, StatusCode::OK).await.1, "\"rev-1\"");
    let response = call(&fx, Method::POST, "/machines", Some(json!({ "name": "x" })), None).await;
    error(response, StatusCode::UNPROCESSABLE_ENTITY, "validation_failed").await;
}

#[tokio::test]
async fn create_duplicate_export_and_delete() {
    let fx = fixture("def_delete", |_| {});
    let (def, _) = create(&fx, "mill_3axis_300", "mill a").await;
    let mut body = serde_json::to_value(&def).unwrap();
    body["name"] = "Posted one".into();
    body["machine_id"] = "".into();
    let response = call(&fx, Method::POST, "/machines", Some(body), None).await;
    assert_eq!(definition(response, StatusCode::CREATED).await.0.machine_id.as_str(), "posted_one");
    let copy = Some(json!({ "name": "2nd copy" }));
    let response = call(&fx, Method::POST, "/machines/mill_a/duplicate", copy, None).await;
    assert_eq!(definition(response, StatusCode::CREATED).await.0.machine_id.as_str(), "m_2nd_copy");
    let response = call(&fx, Method::GET, "/machines/mill_a/export", None, None).await;
    assert_eq!(response.headers()[header::CONTENT_TYPE], "application/toml");
    let text = String::from_utf8(bytes(response).await).unwrap();
    assert_eq!(bench_config::parse_definition(&text).unwrap(), def);
    // A board naming the machine, and a session running one, block deletion.
    let board = fx.data_dir.join("fleet/board0");
    std::fs::create_dir_all(&board).unwrap();
    let mut definition_of_board = bench_server::live_board::board_definition("mill_a", 40_000);
    definition_of_board.autostart = false;
    std::fs::write(board.join("board.toml"), definition_of_board.to_toml().unwrap()).unwrap();
    let response = call(&fx, Method::DELETE, "/machines/mill_a", None, None).await;
    error(response, StatusCode::CONFLICT, "in_use").await;
    std::fs::remove_file(board.join("board.toml")).unwrap();
    let response = call(&fx, Method::DELETE, "/machines/mill_a", None, None).await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    let response = call(&fx, Method::DELETE, "/machines/mill_a", None, None).await;
    error(response, StatusCode::NOT_FOUND, "machine_not_found").await;
    create(&fx, "mill_3axis_300", "mill").await;
    let response = call(&fx, Method::DELETE, "/machines/mill", None, None).await;
    error(response, StatusCode::CONFLICT, "in_use").await;
}

#[tokio::test]
async fn a_machine_saved_as_a_template_can_be_used_again() {
    let fx = fixture("def_user_template", |_| {});
    create(&fx, "mill_3axis_300", "mill a").await;
    let uri = "/machines/mill_a/save_as_template";
    let taken = json!({ "template_id": "router_1300", "name": "x" });
    let response = call(&fx, Method::POST, uri, Some(taken), None).await;
    error(response, StatusCode::CONFLICT, "id_taken").await;
    let body = json!({ "template_id": "my_mill", "name": "My mill", "tags": ["shop"] });
    let response = call(&fx, Method::POST, uri, Some(body.clone()), None).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let response = call(&fx, Method::POST, uri, Some(body), None).await;
    error(response, StatusCode::CONFLICT, "id_taken").await;
    let response = call(&fx, Method::GET, "/machines/templates", None, None).await;
    let page: ListPage<TemplateSummary> = serde_json::from_slice(&bytes(response).await).unwrap();
    let last = page.items.last().unwrap();
    assert_eq!((last.template_id.as_str(), last.is_user, last.tags.len()), ("my_mill", true, 1));
    let (def, _) = create(&fx, "my_mill", "From mine").await;
    assert_eq!(def.machine_id.as_str(), "from_mine");
    let uri = "/machines/templates/my_mill/thumbnail.png";
    let response = call(&fx, Method::GET, uri, None, None).await;
    error(response, StatusCode::SERVICE_UNAVAILABLE, "render_unavailable").await;
    let response = call(&fx, Method::GET, "/machines/templates/nope/thumbnail.png", None, None).await;
    error(response, StatusCode::NOT_FOUND, "template_not_found").await;
}

#[tokio::test]
async fn preview_tree_and_pin_catalog() {
    let fx = fixture("def_builder", |_| {});
    let (def, _) = create(&fx, "mill_3axis_300", "mill a").await;
    let body = serde_json::to_value(&def).unwrap();
    let response = call(&fx, Method::POST, "/machines/preview/kinematic_tree", Some(body), None).await;
    let preview: KinematicTreeDefinition = serde_json::from_slice(&bytes(response).await).unwrap();
    let response = call(&fx, Method::GET, "/machines/mill_a/kinematic_tree", None, None).await;
    let stored: KinematicTreeDefinition = serde_json::from_slice(&bytes(response).await).unwrap();
    assert_eq!((&preview, &stored), (&def.tree, &def.tree));
    let response = call(&fx, Method::GET, "/machines/pin_catalog", None, None).await;
    let plain: PinCatalog = serde_json::from_slice(&bytes(response).await).unwrap();
    assert!(plain.pins.iter().any(|p| p.capability == "pwm") && plain.pins.iter().all(|p| p.uses.is_empty()));
    let response = call(&fx, Method::GET, "/machines/pin_catalog?board_id=board0", None, None).await;
    error(response, StatusCode::NOT_FOUND, "board_not_found").await;
    let sd = fx.data_dir.join("fleet/board0/sd");
    std::fs::create_dir_all(&sd).unwrap();
    let config = "[switch]\nspindle.enable = true\nspindle.output_pin = PWM1_1\n";
    std::fs::write(sd.join("config.ini"), config).unwrap();
    let response = call(&fx, Method::GET, "/machines/pin_catalog?board_id=board0", None, None).await;
    let used: PinCatalog = serde_json::from_slice(&bytes(response).await).unwrap();
    let channel = used.pins.iter().find(|p| p.name == "PWM1_1").unwrap();
    assert_eq!(channel.uses[0].section, "switch spindle");
    assert_eq!(channel.uses[0].key, "output_pin");
    if let Some(gpio) = channel.gpio.as_deref().and_then(|g| used.pins.iter().find(|p| p.name == g)) {
        assert_eq!(gpio.uses, channel.uses, "the channel's GPIO is used too");
    }
}

#[tokio::test]
async fn user_tools_are_checked_stored_and_protected() {
    let fx = fixture("def_tools", |_| {});
    let response = call(&fx, Method::GET, "/tools", None, None).await;
    let page: ListPage<LibraryTool> = serde_json::from_slice(&bytes(response).await).unwrap();
    assert!(page.items.iter().all(|t| t.is_builtin) && !page.items.is_empty());
    let builtin = page.items[0].tool.clone();
    let uri = format!("/tools/{}", builtin.id.as_str());
    let body = serde_json::to_value(&builtin).unwrap();
    let response = call(&fx, Method::PUT, &uri, Some(body.clone()), None).await;
    error(response, StatusCode::CONFLICT, "read_only").await;
    error(call(&fx, Method::DELETE, &uri, None, None).await, StatusCode::CONFLICT, "read_only").await;
    let mut mine = body;
    mine["id"] = "my_cutter".into();
    mine["diameter_mm"] = json!(-1);
    let response = call(&fx, Method::PUT, "/tools/my_cutter", Some(mine.clone()), None).await;
    let refused = error(response, StatusCode::UNPROCESSABLE_ENTITY, "validation_failed").await;
    assert_eq!(refused.details["violations"][0]["pointer"], "/diameter_mm");
    mine["diameter_mm"] = json!(builtin.diameter_mm);
    let response = call(&fx, Method::PUT, "/tools/my_cutter", Some(mine.clone()), None).await;
    assert_eq!(response.status(), StatusCode::OK);
    let response = call(&fx, Method::GET, "/tools/export", None, None).await;
    let file: Value = serde_json::from_slice(&bytes(response).await).unwrap();
    assert_eq!(file["tool"][0]["id"], "my_cutter");
    let response = call(&fx, Method::POST, "/tools/import", Some(file), None).await;
    let report: ToolImport = serde_json::from_slice(&bytes(response).await).unwrap();
    assert_eq!((report.imported.len(), report.collisions.len()), (0, 1));
    // A machine that mounts the tool blocks its deletion.
    let (mut def, _) = create(&fx, "mill_3axis_300", "mill a").await;
    def.tools[0].default_tool = Some(bench_types::ToolId::new("my_cutter"));
    let body = serde_json::to_value(&def).unwrap();
    let response = call(&fx, Method::PUT, "/machines/mill_a", Some(body), Some(1)).await;
    assert_eq!(response.status(), StatusCode::OK);
    let response = call(&fx, Method::DELETE, "/tools/my_cutter", None, None).await;
    error(response, StatusCode::CONFLICT, "in_use").await;
    let response = call(&fx, Method::GET, "/tools/my_cutter", None, None).await;
    let used: LibraryTool = serde_json::from_slice(&bytes(response).await).unwrap();
    assert_eq!(used.used_by, ["mill_a"]);
    call(&fx, Method::DELETE, "/machines/mill_a", None, None).await;
    let response = call(&fx, Method::DELETE, "/tools/my_cutter", None, None).await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    let response = call(&fx, Method::GET, "/tools/my_cutter", None, None).await;
    error(response, StatusCode::NOT_FOUND, "tool_not_found").await;
}

#[tokio::test]
async fn user_materials_keep_their_ids_and_builtins_are_read_only() {
    let fx = fixture("def_materials", |_| {});
    let response = call(&fx, Method::GET, "/materials", None, None).await;
    let before: ListPage<MaterialView> = serde_json::from_slice(&bytes(response).await).unwrap();
    assert!(before.items.iter().all(|m| m.is_builtin));
    let entry = |name: &str| json!({ "name": name, "category": "metal", "density_g_cm3": 8.9, "color_srgb": [1, 2, 3] });
    let builtin = before.items[0].name.clone();
    let uri = format!("/materials/{builtin}");
    let response = call(&fx, Method::PUT, &uri, Some(entry(&builtin)), None).await;
    error(response, StatusCode::CONFLICT, "read_only").await;
    error(call(&fx, Method::DELETE, &uri, None, None).await, StatusCode::CONFLICT, "read_only").await;
    let mut bad = entry("my_copper");
    bad["density_g_cm3"] = json!(0);
    let response = call(&fx, Method::PUT, "/materials/my_copper", Some(bad), None).await;
    error(response, StatusCode::UNPROCESSABLE_ENTITY, "validation_failed").await;
    let mut index = Vec::new();
    for name in ["my_copper", "my_brass"] {
        let uri = format!("/materials/{name}");
        let response = call(&fx, Method::PUT, &uri, Some(entry(name)), None).await;
        assert_eq!(response.status(), StatusCode::OK);
        let view: MaterialView = serde_json::from_slice(&bytes(response).await).unwrap();
        assert!(view.is_conductive && !view.is_builtin);
        index.push(view.material_index);
    }
    // A running session made of a material blocks its deletion.
    let mut running = common::snapshot(1, 0, 0);
    running.workpiece = Some(workpiece_of("my_copper"));
    fx.snapshots.send_replace(Some(Arc::new(running)));
    let response = call(&fx, Method::DELETE, "/materials/my_copper", None, None).await;
    error(response, StatusCode::CONFLICT, "in_use").await;
    fx.snapshots.send_replace(None);
    let response = call(&fx, Method::DELETE, "/materials/my_copper", None, None).await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    let response = call(&fx, Method::GET, "/materials/my_copper", None, None).await;
    error(response, StatusCode::NOT_FOUND, "not_found").await;
    // The later material keeps its id, and the deleted name gets its old one back.
    for (name, expected) in [("my_brass", index[1]), ("my_copper", index[0])] {
        let uri = format!("/materials/{name}");
        let response = call(&fx, Method::PUT, &uri, Some(entry(name)), None).await;
        let view: MaterialView = serde_json::from_slice(&bytes(response).await).unwrap();
        assert_eq!(view.material_index, expected, "{name}");
    }
}

fn workpiece_of(material: &str) -> WorkpieceSummary {
    WorkpieceSummary {
        id: "stock".into(),
        name: "Stock".into(),
        full_pitch_mm: 0.1,
        mode: "full".into(),
        bounds_min_mm: [0.0; 3],
        bounds_max_mm: [1.0; 3],
        origin_in_machine_mm: [0.0; 3],
        cell_edge_mm: 25.6,
        tile_edge_nominal: 32,
        tile_count_allocated: 1,
        memory_bytes: 1,
        materials_present: vec![material.into()],
        epoch: 1,
        version: 1,
        volume_mm3: 1.0,
        removed_mm3: 0.0,
        added_mm3: None,
        milling_removed_mm3: None,
        milling_tip_part_mm: None,
        checksum: "0".into(),
        frame: "part".into(),
        notes: Vec::new(),
    }
}
