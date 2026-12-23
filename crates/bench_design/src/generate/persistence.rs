//! Preserve expert edits when regenerating a saved wizard machine.
use bench_config::MachineDefinition;
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use ts_rs::TS;

/// One saved expert change that would otherwise be carried into the next revision.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export_to = "../../../shared-types/generated/")]
pub struct DesignMergeField {
    /// Stable generated provenance path, using IDs in generated lists.
    pub path: String,
    /// Saved JSON value, or absence when the expert removed it.
    pub saved_value: Option<String>,
    /// Generated JSON value, or absence when the generator removed it.
    pub wizard_value: Option<String>,
    /// Whether this path belongs to the generator and can be restored.
    pub can_use_wizard: bool,
}

const OWNED_FIELDS: &[&str] = &[
    "kinematics",
    "axes",
    "actuators",
    "tree",
    "tools",
    "peripherals",
    "endstops",
    "probes",
    "workholding",
    "power_on",
    "processes",
    "inputs",
];
const ID_FIELDS: &[&str] = &[
    "axis_id",
    "actuator",
    "link_id",
    "joint_id",
    "mount_id",
    "peripheral_id",
    "endstop_id",
    "probe_id",
    "workholding_id",
    "input_id",
    "process",
];

/// Keep saved field fingerprints stable when the wire format omits an unnamed
/// material. Otherwise an unchanged link looks like an expert modification.
fn provenance_value(definition: &MachineDefinition) -> Result<Value, serde_json::Error> {
    let mut value = serde_json::to_value(definition)?;
    if let Some(links) = value.pointer_mut("/tree/links").and_then(Value::as_array_mut) {
        for link in links {
            let Some(shapes) = link.get_mut("visual").and_then(Value::as_array_mut) else { continue };
            for shape in shapes.iter_mut().filter_map(Value::as_object_mut) {
                if !shape.contains_key("material_name") {
                    shape.insert("material_name".into(), Value::Null);
                }
            }
        }
    }
    Ok(value)
}

pub(super) fn record_generated_fields(definition: &mut MachineDefinition) {
    let Ok(value) = provenance_value(definition) else { return };
    let Some(design) = &mut definition.design else { return };
    for key in OWNED_FIELDS {
        if let Some(value) = value.get(key) {
            record(value, &format!("/{key}"), &mut design.generated_fields);
        }
    }
}

/// Merge generated values into the last saved definition, preserving manual modifications.
/// Use the ordinary definition validator after this operation.
///
/// # Errors
/// JSON conversion fails if the merged definition cannot be represented.
pub fn preserve_expert_edits(
    saved: &MachineDefinition,
    generated: MachineDefinition,
) -> Result<MachineDefinition, serde_json::Error> {
    review_expert_edits(saved, generated, &[]).map(|(definition, _)| definition)
}

/// Generates the merged copy and reports the manual changes that affect it.
///
/// # Errors
/// JSON conversion fails if the user's choices do not form a machine definition.
pub fn review_expert_edits(
    saved: &MachineDefinition,
    generated: MachineDefinition,
    use_wizard: &[String],
) -> Result<(MachineDefinition, Vec<DesignMergeField>), serde_json::Error> {
    let (candidate, fields) = merge_candidate(saved, generated, use_wizard)?;
    Ok((serde_json::from_value(candidate)?, fields))
}

/// Reports conflicts even when preserving all expert edits would produce an invalid definition.
///
/// # Errors
/// JSON encoding fails if the input definition cannot be represented.
pub fn preview_expert_edits(
    saved: &MachineDefinition,
    generated: MachineDefinition,
) -> Result<Vec<DesignMergeField>, serde_json::Error> {
    merge_candidate(saved, generated, &[]).map(|(_, fields)| fields)
}

fn merge_candidate(
    saved: &MachineDefinition,
    mut generated: MachineDefinition,
    use_wizard: &[String],
) -> Result<(Value, Vec<DesignMergeField>), serde_json::Error> {
    let Some(previous) = &saved.design else {
        return Ok((serde_json::to_value(generated)?, Vec::new()));
    };
    let mut existing = provenance_value(saved)?;
    let incoming = provenance_value(&generated)?;
    let Some(target) = existing.as_object_mut() else { return Ok((incoming, Vec::new())) };
    let Some(next) = &mut generated.design else { return Ok((incoming, Vec::new())) };
    let mut baseline = std::borrow::Cow::Borrowed(&previous.generated_fields);
    if !baseline.contains_key("/probes") {
        // Earlier guided definitions generated no probes. An expert-added probe stays independent.
        baseline.to_mut().insert("/probes".into(), hash(&Value::Array(Vec::new())));
    }
    let mut review = MergeReview {
        baseline: &baseline,
        next_baseline: &mut next.generated_fields,
        use_wizard,
        fields: Vec::new(),
    };
    for key in OWNED_FIELDS {
        let path = format!("/{key}");
        let updated = merge(target.get(*key), incoming.get(*key), &path, &mut review);
        match updated {
            Some(updated) => {
                target.insert((*key).to_owned(), updated);
            }
            None => {
                target.remove(*key);
            }
        }
    }
    for (key, current) in target.iter() {
        if !OWNED_FIELDS.contains(&key.as_str())
            && !["design", "schema_version", "name", "machine_id"].contains(&key.as_str())
        {
            review.keep_or_replace(Some(current), incoming.get(key), &path_child("", key), false);
        }
    }
    let fields = review.fields;
    target.insert("design".into(), serde_json::to_value(next)?);
    target.insert("schema_version".into(), incoming["schema_version"].clone());
    target.insert("name".into(), incoming["name"].clone());
    Ok((existing, fields))
}

struct MergeReview<'a> {
    baseline: &'a BTreeMap<String, String>,
    next_baseline: &'a mut BTreeMap<String, String>,
    use_wizard: &'a [String],
    fields: Vec<DesignMergeField>,
}

impl MergeReview<'_> {
    fn children(&self, path: &str) -> BTreeSet<String> {
        let prefix = format!("{path}/");
        self.baseline
            .range(prefix.clone()..)
            .map_while(|(key, _)| key.strip_prefix(&prefix))
            .filter(|key| !key.contains('/'))
            .map(|key| key.replace("~1", "/").replace("~0", "~"))
            .collect()
    }

    fn retain_baseline(&mut self, path: &str) {
        let prefix = format!("{path}/");
        if let Some(hash) = self.baseline.get(path) {
            self.next_baseline.insert(path.to_owned(), hash.clone());
        }
        for (key, hash) in
            self.baseline.range(prefix.clone()..).take_while(|(key, _)| key.starts_with(&prefix))
        {
            self.next_baseline.insert(key.clone(), hash.clone());
        }
    }

    fn keep_or_replace(
        &mut self,
        current: Option<&Value>,
        new: Option<&Value>,
        path: &str,
        owned: bool,
    ) -> Option<Value> {
        let replace = owned && self.use_wizard.iter().any(|choice| choice == path);
        if owned && !replace && new.is_none() {
            // A manual deletion survives a revision that also omits the generated item.
            self.retain_baseline(path);
        }
        if current == new {
            return current.cloned();
        }
        self.fields.push(DesignMergeField {
            path: path.into(),
            saved_value: current.map(Value::to_string),
            wizard_value: new.map(Value::to_string),
            can_use_wizard: owned,
        });
        if replace {
            new.cloned()
        } else {
            current.cloned()
        }
    }
}

fn hash(value: &Value) -> String {
    format!("{:x}", Sha256::digest(value.to_string()))
}

fn path_child(path: &str, key: &str) -> String {
    format!("{path}/{}", key.replace('~', "~0").replace('/', "~1"))
}

fn identity(value: &Value) -> Option<String> {
    if let Some((board, actuator)) =
        value.get("board").filter(|board| !board.is_null()).zip(value.get("actuator"))
    {
        return Some(format!("@board={board},actuator={actuator}"));
    }
    if let Some(identity) = ID_FIELDS.iter().find_map(|key| value.get(*key).map(|id| format!("@{key}={id}")))
    {
        return Some(identity);
    }
    let (tag, id_field) = [
        ("tool_mount", "mount_id"),
        ("workpiece_mount", "mount_id"),
        ("camera_mount", "camera_id"),
        ("probe_tip", "probe_id"),
        ("marker", "name"),
    ]
    .into_iter()
    .find(|(tag, _)| value.get(*tag).is_some())?;
    let id = value.get(tag)?.get(id_field)?;
    Some(format!("@{tag}.{id_field}={id}"))
}

fn same_object_variant(
    path: &str,
    current: &serde_json::Map<String, Value>,
    new: &serde_json::Map<String, Value>,
) -> bool {
    if current.get("type") != new.get("type") {
        return false;
    }
    // Externally tagged schema fields can change as a whole. A partial replacement
    // would leave two tags in a slot that accepts exactly one.
    let field = path.rsplit('/').next().unwrap_or_default();
    !matches!(field, "value_source" | "role" | "kind" | "tip" | "shape" | "footprint")
        || current.keys().eq(new.keys())
}

fn index(list: &[Value]) -> Option<BTreeMap<String, &Value>> {
    let items =
        list.iter().map(|value| identity(value).map(|id| (id, value))).collect::<Option<BTreeMap<_, _>>>()?;
    (items.len() == list.len()).then_some(items)
}

fn record(value: &Value, path: &str, hashes: &mut BTreeMap<String, String>) {
    hashes.insert(path.to_owned(), hash(value));
    match value {
        Value::Object(object) => {
            for (key, value) in object {
                record(value, &path_child(path, key), hashes);
            }
        }
        Value::Array(values) => {
            if let Some(items) = index(values) {
                for (id, value) in items {
                    record(value, &path_child(path, &id), hashes);
                }
            }
        }
        _ => {}
    }
}

fn merge(
    current: Option<&Value>,
    new: Option<&Value>,
    path: &str,
    review: &mut MergeReview<'_>,
) -> Option<Value> {
    let owned = review.baseline.contains_key(path);
    // Hashing serialises the whole subtree, so only the arms that need it pay for it.
    let baseline = review.baseline;
    let unchanged =
        || current.is_some_and(|current| baseline.get(path).is_some_and(|previous| *previous == hash(current)));
    match (current, new) {
        (None, other) if !owned => other.cloned(),
        (Some(Value::Object(current)), Some(Value::Object(new)))
            if owned && same_object_variant(path, current, new) =>
        {
            let mut keys = review.children(path);
            keys.extend(current.keys().chain(new.keys()).cloned());
            Some(Value::Object(
                keys.into_iter()
                    .filter_map(|key| {
                        let merged =
                            merge(current.get(&key), new.get(&key), &path_child(path, &key), review)?;
                        Some((key, merged))
                    })
                    .collect(),
            ))
        }
        (Some(Value::Array(current_list)), Some(Value::Array(new_list))) if owned => {
            let unchanged = unchanged();
            if unchanged && review.children(path).is_empty() {
                return new.cloned();
            }
            let (Some(existing), Some(incoming)) = (index(current_list), index(new_list)) else {
                return review.keep_or_replace(current, new, path, owned);
            };
            let children = review.children(path);
            if children.is_empty() && review.baseline.get(path) != Some(&hash(&Value::Array(Vec::new()))) {
                // Older definitions recorded only the list hash for tagged attachments.
                // Keep that whole list until the expert selects the generated replacement.
                if current != new && !review.use_wizard.iter().any(|choice| choice == path) {
                    let prefix = format!("{path}/");
                    review.next_baseline.retain(|key, _| !key.starts_with(&prefix));
                    review.retain_baseline(path);
                }
                return review.keep_or_replace(current, new, path, owned);
            }
            for id in children.iter().filter(|id| !existing.contains_key(*id) && !incoming.contains_key(*id))
            {
                review.retain_baseline(&path_child(path, id));
            }
            let mut ids = BTreeSet::new();
            let (first, second) = if unchanged { (new_list, current_list) } else { (current_list, new_list) };
            let merged = first
                .iter()
                .chain(second)
                .filter_map(identity)
                .filter_map(|id| {
                    if !ids.insert(id.clone()) {
                        return None;
                    }
                    merge(
                        existing.get(&id).copied(),
                        incoming.get(&id).copied(),
                        &path_child(path, &id),
                        review,
                    )
                })
                .collect();
            Some(Value::Array(merged))
        }
        (_, other) if unchanged() => other.cloned(),
        _ => review.keep_or_replace(current, new, path, owned),
    }
}
