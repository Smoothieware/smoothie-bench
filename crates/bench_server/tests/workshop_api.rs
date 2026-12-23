//! The workshop routes (plan 20 section 20.7): creation, commands, refusals, revisions and undo.
mod common;

use axum::http::{Method, StatusCode};
use common::api::{bytes, call, error};
use common::fixture;
use serde_json::{json, Value};

async fn send(fx: &common::Fixture, method: Method, uri: &str, body: Option<Value>) -> (StatusCode, Value) {
    let response = call(fx, method, uri, body, None).await;
    let status = response.status();
    let body = bytes(response).await;
    (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
}

#[tokio::test]
async fn default_workshop_order_unpack_refusal_undo_and_persistence() {
    let fx = fixture("workshop_api", |_| {});

    let (status, shop) = send(&fx, Method::GET, "/workshops/default", None).await;
    assert_eq!(status, StatusCode::OK, "{shop}");
    assert_eq!(shop["revision"], 0);
    assert_eq!(shop["slots"].as_array().unwrap().len(), 1);
    let (_, listed) = send(&fx, Method::GET, "/workshops", None).await;
    assert_eq!(listed["items"], json!(["default"]));

    let order = json!({ "command_id": "c1", "commands": [
        { "place_order": { "lines": [{ "catalogue_id": "caliper_150", "quantity": 2 }], "slot_id": null } } ] });
    let (status, outcome) = send(&fx, Method::POST, "/workshops/default/commands", Some(order.clone())).await;
    assert_eq!(status, StatusCode::OK, "{outcome}");
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        // Keep the original inode alive across a possible atomic replacement.
        let path = fx.data_dir.join("workshops/default.toml");
        let saved = std::fs::File::open(&path).unwrap();
        let retry = send(&fx, Method::POST, "/workshops/default/commands", Some(order)).await;
        assert_eq!(retry, (status, outcome.clone()));
        assert_eq!(saved.metadata().unwrap().ino(), std::fs::metadata(path).unwrap().ino());
    }
    let parcel = outcome["changed"][0].as_str().unwrap().to_owned();
    let unpack = json!({ "command_id": "c2", "commands": [ { "unpack_parcel": { "item_id": parcel } } ] });
    let (_, outcome) = send(&fx, Method::POST, "/workshops/default/commands", Some(unpack)).await;
    let first = outcome["changed"][0].as_str().unwrap().to_owned();
    let second = outcome["changed"][1].as_str().unwrap().to_owned();

    let hang = |id: &str, name: &str, column: u32| {
        json!({ "command_id": name, "commands": [ { "move_item": { "item_id": id,
            "to": { "wall": { "slot": "slot_1", "column": column, "row": 3 } } } } ] })
    };
    let (status, _) =
        send(&fx, Method::POST, "/workshops/default/commands", Some(hang(&first, "c3", 8))).await;
    assert_eq!(status, StatusCode::OK);
    let response =
        call(&fx, Method::POST, "/workshops/default/commands", Some(hang(&second, "c4", 10)), None).await;
    let body = error(response, StatusCode::CONFLICT, "workshop.wall_cells_taken").await;
    assert_eq!(body.details["item_ids"][0], first);

    let (status, undone) = send(&fx, Method::POST, "/workshops/default/undo", None).await;
    assert_eq!(status, StatusCode::OK, "{undone}");

    // A fresh service over the same folder sees the saved state.
    let on_disk = std::fs::read_to_string(fx.data_dir.join("workshops/default.toml")).unwrap();
    assert!(on_disk.contains("revision = 4"), "{on_disk}");

    let (status, _) = send(&fx, Method::DELETE, "/workshops/default", None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let response = call(&fx, Method::GET, "/workshops/other", None, None).await;
    error(response, StatusCode::NOT_FOUND, "workshop_not_found").await;

    let (status, catalogue) = send(&fx, Method::GET, "/shop/catalogue", None).await;
    assert_eq!(status, StatusCode::OK);
    assert!(catalogue["items"].as_array().unwrap().iter().any(|e| e["id"] == "mill_desktop_3axis"));
}

#[tokio::test]
async fn saved_parts_answer_clearly_and_leave_with_their_workshop() {
    let fx = fixture("workshop_parts", |_| {});
    send(&fx, Method::GET, "/workshops/default", None).await;
    let response = call(
        &fx,
        Method::POST,
        "/workshops/default/parts/item_9/restore?session=none",
        Some(json!({ "origin_in_machine_mm": [0.0, 0.0, 0.0] })),
        None,
    )
    .await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    let response =
        call(&fx, Method::POST, "/workshops/default/parts/..%2Fx/restore?session=none", None, None).await;
    assert!(response.status().is_client_error());

    let saved = fx.data_dir.join("workshop_parts/default");
    std::fs::create_dir_all(&saved).unwrap();
    std::fs::write(saved.join("item_9.sbwp"), b"x").unwrap();
    let (status, _) = send(&fx, Method::DELETE, "/workshops/default", None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert!(!saved.exists(), "a new workshop with this id must not inherit shapes");
}

#[test]
fn every_catalogue_cutter_model_exists_in_the_tool_library() {
    let library = bench_config::tool_library::ToolLibrary::builtin();
    let modelled: Vec<_> =
        bench_workshop::catalogue::entries().iter().filter_map(|e| e.sim_tool.as_deref()).collect();
    assert!(modelled.len() >= 6, "{modelled:?}");
    for id in modelled {
        assert!(library.get(&bench_types::ToolId::new(id)).is_some(), "{id}");
    }
}

#[test]
fn every_cutter_sold_as_simulated_has_a_library_model() {
    let library = bench_config::tool_library::ToolLibrary::builtin();
    let missing: Vec<&str> = bench_workshop::catalogue::entries()
        .iter()
        .filter(|entry| {
            entry.category == "cutting_tools" && entry.kind == bench_workshop::catalogue::EntryKind::Tool
        })
        .filter(|entry| {
            matches!(
                entry.support,
                bench_workshop::catalogue::Support::Simulated | bench_workshop::catalogue::Support::Partial
            )
        })
        .filter(|entry| {
            entry.sim_tool.as_deref().is_none_or(|id| library.get(&bench_types::ToolId::new(id)).is_none())
        })
        .map(|entry| entry.id.as_str())
        .collect();
    assert!(missing.is_empty(), "sold as simulated but cut nothing: {missing:?}");
}

#[test]
fn the_catalogue_says_which_machines_print_as_their_templates_do() {
    for entry in bench_workshop::catalogue::entries() {
        let Some(machine) = &entry.machine else { continue };
        let template = bench_config::machine_template(&machine.template).expect("a shipped template");
        let definition = template.definition().expect("a valid template");
        let prints = definition
            .peripherals
            .iter()
            .any(|p| matches!(p, bench_config::definition::PeripheralDefinition::Extruder(_)));
        assert_eq!(machine.has_extruder, prints, "{}", entry.id);
    }
}

#[test]
fn everything_for_sale_can_be_unpacked_somewhere() {
    let stuck: Vec<&str> = bench_workshop::catalogue::entries()
        .iter()
        .filter(|entry| entry.for_sale)
        .filter(|entry| {
            let places = &entry.allowed;
            !(places.surface || places.floor || places.wall || places.drawer)
        })
        .map(|entry| entry.id.as_str())
        .collect();
    assert!(stuck.is_empty(), "no place for these once their parcel is opened: {stuck:?}");
}

#[test]
fn every_pen_for_sale_draws_with_a_library_pen() {
    let library = bench_config::tool_library::ToolLibrary::builtin();
    let blank: Vec<&str> = bench_workshop::catalogue::entries()
        .iter()
        .filter(|entry| entry.for_sale && entry.compat.iter().any(|tag| tag == "holder:pen"))
        .filter(|entry| {
            entry
                .sim_tool
                .as_deref()
                .and_then(|id| library.get(&bench_types::ToolId::new(id)))
                .is_none_or(|tool| tool.kind != bench_config::definition::tools::ToolKind::Pen)
        })
        .map(|entry| entry.id.as_str())
        .collect();
    assert!(blank.is_empty(), "these pens would draw nothing or cut: {blank:?}");
}

#[test]
fn every_simulated_stock_is_made_of_a_library_material() {
    let materials = bench_workpiece::materials::MaterialTable::builtin();
    let unknown: Vec<(&str, &str)> = bench_workshop::catalogue::entries()
        .iter()
        .filter(|entry| {
            entry.for_sale
                && entry.support == bench_workshop::catalogue::Support::Simulated
                && entry.kind == bench_workshop::catalogue::EntryKind::Stock
        })
        .map(|entry| (entry.id.as_str(), entry.material.as_deref().unwrap_or("(none)")))
        .filter(|(_, material)| materials.by_name(material).is_none())
        .collect();
    assert!(unknown.is_empty(), "these stocks would be silently machined as another material: {unknown:?}");
}

#[test]
fn every_simulated_tool_for_sale_has_a_spindle_model_or_bed_sensor() {
    let library = bench_config::tool_library::ToolLibrary::builtin();
    let missing: Vec<&str> = bench_workshop::catalogue::entries()
        .iter()
        .filter(|entry| {
            entry.for_sale
                && entry.support == bench_workshop::catalogue::Support::Simulated
                && entry.kind == bench_workshop::catalogue::EntryKind::Tool
        })
        .filter(|entry| {
            // The bed setter supplies a probe input. It cannot occupy the spindle.
            if entry.tags.iter().any(|tag| tag == "tool_setter") {
                assert_eq!(entry.id, "tool_height_sensor");
                assert!(entry.sim_tool.is_none());
                assert_eq!(entry.size_mm, [40.0; 3]);
                return false;
            }
            entry.sim_tool.as_deref().is_none_or(|id| library.get(&bench_types::ToolId::new(id)).is_none())
        })
        .map(|entry| entry.id.as_str())
        .collect();
    assert!(
        missing.is_empty(),
        "{} tools claim simulation without a library tool: {missing:?}",
        missing.len()
    );
}

#[tokio::test]
async fn moving_a_cutter_to_the_spindle_vacates_its_saved_pocket() {
    async fn command(fx: &common::Fixture, id: &str, action: Value) -> Value {
        let batch = json!({"command_id": id, "commands": [action]});
        let (status, reply) = send(fx, Method::POST, "/workshops/default/commands", Some(batch)).await;
        assert_eq!(status, StatusCode::OK, "{reply}");
        reply["changed"][0].clone()
    }

    async fn unpack(fx: &common::Fixture, name: &str) -> Value {
        let order = json!({"place_order": {
            "lines": [{"catalogue_id": name, "quantity": 1}], "slot_id": null
        }});
        let parcel = command(fx, name, order).await;
        command(fx, &format!("open-{name}"), json!({"unpack_parcel": {"item_id": parcel}})).await
    }

    let fx = fixture("fork_api", |_| {});
    send(&fx, Method::GET, "/workshops/default", None).await;
    let host = unpack(&fx, "mill_atc_300").await;
    let body = json!({"template_id":"mill_atc_300","id":"freshmill","name":"freshmill","create_board":false});
    let (status, result) = send(&fx, Method::POST, "/machines/from_template", Some(body)).await;
    assert!(status.is_success(), "{result}");
    let attach = json!({"attach_machine":{"item_id":host,"machine_id":"freshmill","board_ids":[]}});
    command(&fx, "attach", attach).await;
    let cutter = unpack(&fx, "endmill_3mm").await;
    let move_to = |mount: Value| {
        json!({"move_item":{"item_id":cutter,"to":{"on_machine":{"machine":host,"mount":mount}}}})
    };
    let seat = json!({"changer_slot":{"n":3}});
    for (action, occupied) in [("seat", true), ("load", false), ("undo", true), ("redo", false)] {
        match action {
            "seat" => { command(&fx, action, move_to(seat.clone())).await; }
            "load" => { command(&fx, action, move_to(json!("tool_mount"))).await; }
            _ => {
                let route = format!("/workshops/default/{action}");
                let (status, reply) = send(&fx, Method::POST, &route, None).await;
                assert_eq!(status, StatusCode::OK, "{reply}");
            }
        }
        let (_, definition) = send(&fx, Method::GET, "/machines/freshmill", None).await;
        let rack = definition["peripherals"].as_array().unwrap().iter()
            .find(|p| p["type"] == "tool_changer").unwrap();
        let pocket = &rack["slots"][2];
        assert_eq!(pocket["occupied"], occupied, "{action}");
        assert_eq!(pocket["workshop_item_id"], json!(occupied.then_some(&cutter)), "{action}");
        let assembly = format!("assembly:{}", cutter.as_str().unwrap());
        assert_eq!(pocket["assembly_id"], json!(occupied.then_some(assembly)), "{action}");
        assert_eq!(pocket["tool_id"], json!(occupied.then_some("endmill_3mm_2f")), "{action}");
        let (_, shop) = send(&fx, Method::GET, "/workshops/default", None).await;
        let mount = &shop["items"][cutter.as_str().unwrap()]["location"]["on_machine"]["mount"];
        assert_eq!(mount, &if occupied { seat.clone() } else { json!("tool_mount") });
    }
}
