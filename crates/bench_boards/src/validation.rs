//! Fleet definition validation (port of `fleet_validation.cpp`).

use crate::mac::parse_local_mac;
use crate::paths::{contains_path, lexically_normal};
use std::collections::BTreeSet;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InstanceDefinition {
    pub id: String,
    pub sd_root: String,
    pub tap_name: String,
    pub mac: String,
}

fn valid_name(name: &str, limit: usize) -> bool {
    !name.is_empty()
        && name.len() <= limit
        && name != "."
        && name != ".."
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

fn validate(instances: &[InstanceDefinition], check_mac: bool) -> Vec<String> {
    let mut errors = Vec::new();
    let mut ids = BTreeSet::new();
    let mut taps = BTreeSet::new();
    let mut macs = BTreeSet::new();
    let mut roots: Vec<String> = Vec::new();
    if instances.is_empty() {
        errors.push("fleet must contain at least one instance".to_string());
    }
    for instance in instances {
        if !valid_name(&instance.id, 64) || !ids.insert(instance.id.clone()) {
            errors.push(format!("invalid or duplicate instance ID: {}", instance.id));
        }
        if !valid_name(&instance.tap_name, 15) || !taps.insert(instance.tap_name.clone()) {
            errors.push(format!("invalid or duplicate TAP name: {}", instance.tap_name));
        }
        if check_mac {
            match parse_local_mac(&instance.mac) {
                Some(mac) if macs.insert(mac) => {}
                _ => errors
                    .push(format!("invalid or duplicate locally administered unicast MAC: {}", instance.mac)),
            }
        }
        if instance.sd_root.contains('\0')
            || !instance.sd_root.starts_with('/')
            || lexically_normal(&instance.sd_root) == "/"
        {
            errors.push(format!("SD root must be a non-root absolute path: {}", instance.sd_root));
            continue;
        }
        let root = lexically_normal(&instance.sd_root);
        if roots.iter().any(|other| contains_path(&root, other) || contains_path(other, &root)) {
            errors.push(format!("overlapping SD roots: {}", instance.sd_root));
        }
        roots.push(root);
    }
    errors
}

/// Everything except MAC addresses (used before identities exist).
pub fn validate_fleet_structure(instances: &[InstanceDefinition]) -> Vec<String> {
    validate(instances, false)
}

pub fn validate_fleet(instances: &[InstanceDefinition]) -> Vec<String> {
    validate(instances, true)
}
