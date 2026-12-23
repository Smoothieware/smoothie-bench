//! `GET /api/v1/openapi.json` (spec 06 section 6.23): an OpenAPI 3.1 document of every route.
//!
//! The document is read from the route table in `mod.rs` itself (`ROUTER_SOURCE`), so a route added there
//! appears here with its methods and path parameters and the two cannot drift. Request and response
//! schemas come from `openapi_schemas.json`, produced by `tools/openapi_schemas.py` from the generated
//! contracts in `shared-types/` and the typed `Json<..>` and `Query<..>` of each handler; an operation whose
//! handler returns an untyped value keeps the generic response and points to the spec.
use axum::body::Bytes;
use axum::http::header;
use axum::response::IntoResponse;
use serde_json::{json, Map, Value};

const ROUTER_SOURCE: &str = include_str!("mod.rs");
const SCHEMAS: &str = include_str!("openapi_schemas.json");
const METHODS: [&str; 5] = ["get", "post", "put", "patch", "delete"];

/// `(path, methods)` for every `.route(` call in the router source, in source order.
fn routes(source: &str) -> Vec<(String, Vec<&'static str>)> {
    let mut found = Vec::new();
    for (start, _) in source.match_indices(".route(") {
        let rest = &source[start + ".route(".len()..];
        let mut depth = 1_usize;
        let mut end = rest.len();
        for (index, character) in rest.char_indices() {
            match character {
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    if depth == 0 {
                        end = index;
                        break;
                    }
                }
                _ => {}
            }
        }
        let call = &rest[..end];
        let Some(open) = call.find('"') else { continue };
        let Some(close) = call[open + 1..].find('"') else { continue };
        let path = call[open + 1..open + 1 + close].to_owned();
        let handlers = &call[open + close + 2..];
        let methods: Vec<&'static str> = METHODS
            .into_iter()
            .filter(|method| {
                handlers.match_indices(&format!("{method}(")).any(|(at, _)| {
                    !handlers[..at].chars().next_back().is_some_and(|c| c.is_alphanumeric() || c == '_')
                })
            })
            .collect();
        if !methods.is_empty() {
            found.push((path, methods));
        }
    }
    found
}

fn document() -> Value {
    let schemas: Value = serde_json::from_str(SCHEMAS).expect("openapi_schemas.json is valid JSON");
    let mut paths = Map::new();
    for (path, methods) in routes(ROUTER_SOURCE) {
        let parameters: Vec<Value> = path
            .split('/')
            .filter_map(|part| part.strip_prefix(':'))
            .map(|name| json!({"name": name, "in": "path", "required": true, "schema": {"type": "string"}}))
            .collect();
        let templated: Vec<String> = path
            .split('/')
            .map(|part| part.strip_prefix(':').map_or_else(|| part.to_owned(), |name| format!("{{{name}}}")))
            .collect();
        let item = paths.entry(templated.join("/")).or_insert_with(|| json!({}));
        for method in methods {
            let typed = schemas["operations"].get(format!("{method} {path}"));
            let mut operation_parameters = parameters.clone();
            if let Some(query) = typed.and_then(|t| t.get("query")) {
                operation_parameters.push(json!({"name": "query", "in": "query", "style": "form", "explode": true, "schema": query}));
            }
            item[method] = json!({
                "operationId": format!("{method}_{}", path.trim_matches('/').replace(['/', ':'], "_")),
                "parameters": operation_parameters,
                "responses": {
                    "200": match typed.and_then(|t| t.get("response")) {
                        Some(schema) => json!({"description": "Success.", "content": {"application/json": {"schema": schema}}}),
                        None => json!({"description": "Success; the body is the contract named in docs/spec/06-api.md."}),
                    },
                    "default": {"description": "A stable error body with code, message and detail (spec 06 section 6.3)."}
                },
                "externalDocs": {"url": "docs/spec/06-api.md"},
            });
            if let Some(request) = typed.and_then(|t| t.get("request")) {
                item[method]["requestBody"] = json!({"content": {"application/json": {"schema": request}}});
            }
        }
    }
    json!({
        "openapi": "3.1.0",
        "info": {"title": "smoothie-bench API", "version": bench_types::api::API_VERSION},
        "servers": [{"url": "/api/v1"}],
        "paths": paths,
        "components": {"schemas": schemas["components"]},
    })
}

/// `GET /openapi.json`.
pub async fn serve() -> impl IntoResponse {
    // All inputs are compiled in. Keep only the encoded document and share its bytes across requests.
    static DOCUMENT: std::sync::OnceLock<Bytes> = std::sync::OnceLock::new();
    let body = DOCUMENT.get_or_init(|| Bytes::from(serde_json::to_vec(&document()).expect("JSON value")));
    ([(header::CONTENT_TYPE, "application/json")], body.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_route_of_the_router_is_documented_with_its_methods() {
        let doc = document();
        let paths = doc["paths"].as_object().expect("paths");
        let operations: usize = paths.values().map(|item| item.as_object().map_or(0, Map::len)).sum();
        assert!(operations >= 150, "{operations} operations");
        assert!(paths["/health"].get("get").is_some());
        assert!(paths["/recordings/{id}"].get("patch").is_some());
        assert!(paths["/recordings/{id}"].get("delete").is_some());
        assert_eq!(paths["/recordings/{id}"]["get"]["parameters"][0]["name"], "id");
        assert!(paths.contains_key("/openapi.json"));
    }

    fn collect_refs(value: &Value, found: &mut Vec<String>) {
        match value {
            Value::Object(map) => {
                for (key, inner) in map {
                    match (key.as_str(), inner) {
                        ("$ref", Value::String(target)) => found.push(target.clone()),
                        _ => collect_refs(inner, found),
                    }
                }
            }
            Value::Array(items) => items.iter().for_each(|item| collect_refs(item, found)),
            _ => {}
        }
    }

    #[test]
    fn typed_operations_carry_schemas_whose_references_resolve() {
        let doc = document();
        let schemas = doc["components"]["schemas"].as_object().expect("components");
        assert!(schemas.len() >= 400, "{} schemas", schemas.len());
        assert!(schemas.contains_key("BoardView"));
        let mut refs = Vec::new();
        collect_refs(&doc, &mut refs);
        assert!(refs.len() > 500, "{} references", refs.len());
        for target in refs {
            let name = target.strip_prefix("#/components/schemas/").expect("local reference");
            assert!(schemas.contains_key(name), "dangling reference {target}");
        }
        let typed = doc["paths"]
            .as_object()
            .expect("paths")
            .values()
            .flat_map(|item| item.as_object().into_iter().flat_map(Map::values))
            .filter(|operation| {
                operation.get("requestBody").is_some()
                    || operation["responses"]["200"].get("content").is_some()
            })
            .count();
        assert!(typed >= 80, "{typed} typed operations");
        assert!(doc["paths"]["/boards"]["post"].get("requestBody").is_some());
    }
}
