//! Upgrade only recognised six-post or early fork layouts. The library keeps
//! the original bytes until an ordinary revision-checked save.
use crate::definition::{
    PeripheralDefinition, ToolChangeSequence, ToolChangerDefinition, VisualDefinition,
};
use crate::{machine_template, MachineDefinition};

#[derive(serde::Deserialize)]
struct Legacy {
    y_carriage: Vec<VisualDefinition>,
    z_slide: Vec<VisualDefinition>,
    solid_nose: Vec<VisualDefinition>,
}

fn rack(def: &MachineDefinition) -> Option<&ToolChangerDefinition> {
    def.peripherals.iter().find_map(|device| match device {
        PeripheralDefinition::ToolChanger(rack) if rack.peripheral_id == "atc" => Some(rack),
        _ => None,
    })
}

fn visual(def: &MachineDefinition, id: &str) -> Option<usize> {
    def.tree.links.iter().position(|link| link.link_id.as_str() == id)
}

/// Apply the built-in rack revision in memory. An unrecognised layout is
/// left intact, including its original selection behaviour.
pub fn upgrade(def: &mut MachineDefinition, origin: Option<&str>) -> bool {
    if origin != Some("mill_atc_300") {
        return false;
    }
    let Some(old) = rack(def) else { return false };
    let carrier = old.attached_to.as_ref().map(|link| link.as_str());
    let original = old.sequence_hint == ToolChangeSequence::ToolChangeRecord && carrier == Some("frame");
    let early = old.sequence_hint == ToolChangeSequence::DrawbarCycle
        && carrier == Some("y_carriage") && old.fork.is_none();
    if !original && !early {
        return false;
    }
    let Some(current) = machine_template("mill_atc_300").and_then(|t| t.definition().ok()) else {
        return false;
    };
    let Some(new) = rack(&current) else { return false };
    let Some(first) = old.slots.first() else { return false };
    let posts = first.position_mm[2] == -12.0;
    if old.slots.len() != new.slots.len() || old.drawbar_pin != new.drawbar_pin || old.spindle != new.spindle {
        return false;
    }
    let mut updated = old.clone();
    for (slot, target) in updated.slots.iter_mut().zip(&new.slots) {
        let mut expected = target.position_mm;
        if posts {
            expected[2] = -12.0;
        }
        if slot.slot_id != target.slot_id || slot.position_mm != expected {
            return false;
        }
        slot.position_mm = target.position_mm;
    }
    let Ok(previous) = toml::from_str::<Legacy>(include_str!("legacy_rack.toml")) else {
        return false;
    };
    let mut replacements = Vec::new();
    for (id, before, after, obsolete) in [
        ("y_carriage", 20, 0, previous.y_carriage),
        ("z_slide", 35, 4, previous.z_slide),
    ] {
        let (Some(i), Some(j)) = (visual(def, id), visual(&current, id)) else { return false };
        let source = &current.tree.links[j].visual;
        let Some(revised) = source.get(before..source.len().saturating_sub(after)) else { return false };
        let original = if posts {
            obsolete.as_slice()
        } else if id == "z_slide" {
            &previous.solid_nose
        } else {
            revised
        };
        let range = before..before + original.len();
        if def.tree.links[i].visual.get(range.clone()) != Some(original) {
            return false;
        }
        replacements.push((i, range, revised));
    }
    for (index, range, replacement) in replacements {
        def.tree.links[index].visual.splice(range, replacement.iter().cloned());
    }
    updated.attached_to.clone_from(&new.attached_to);
    updated.sequence_hint = new.sequence_hint;
    updated.fork = new.fork;
    if updated.selection.is_none() {
        updated.selection.clone_from(&new.selection);
    }
    updated.slot_tolerance_mm = updated.slot_tolerance_mm.or(new.slot_tolerance_mm);
    for device in &mut def.peripherals {
        if let PeripheralDefinition::ToolChanger(changer) = device {
            if changer.peripheral_id == updated.peripheral_id {
                *changer = updated;
                break;
            }
        }
    }
    for mount in &mut def.tools {
        if original && mount.mount_id == "spindle"
            && mount.default_tool.as_ref().is_some_and(|id| id.as_str() == "endmill_6mm_2f")
        {
            mount.default_tool = None;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solid_nose_upgrade_preserves_fork_inventory_and_is_idempotent() {
        let origin = Some("mill_atc_300");
        let mut def = machine_template("mill_atc_300").unwrap().definition().unwrap();
        let old: Legacy = toml::from_str(include_str!("legacy_rack.toml")).unwrap();
        let z = visual(&def, "z_slide").unwrap();
        let end = def.tree.links[z].visual.len() - 4;
        def.tree.links[z].visual.splice(35..end, old.solid_nose);
        for device in &mut def.peripherals {
            if let PeripheralDefinition::ToolChanger(rack) = device {
                rack.fork = None;
                rack.slots[1].occupied = true;
                rack.slots[1].tool_id = Some(bench_types::ToolId::new("ball_5mm_2f"));
            }
        }
        assert!(upgrade(&mut def, origin));
        assert!(rack(&def).unwrap().fork.is_some());
        assert!(rack(&def).unwrap().slots[1].occupied);
        assert!(!upgrade(&mut def, origin));
    }

    #[test]
    fn post_upgrade_is_idempotent_and_preserves_fitted_tools() {
        let origin = Some("mill_atc_300");
        let mut def = machine_template("mill_atc_300").unwrap().definition().unwrap();
        let old: Legacy = toml::from_str(include_str!("legacy_rack.toml")).unwrap();
        let y = visual(&def, "y_carriage").unwrap();
        let z = visual(&def, "z_slide").unwrap();
        def.tree.links[y].visual.splice(20..45, old.y_carriage);
        let end = def.tree.links[z].visual.len() - 4;
        def.tree.links[z].visual.splice(35..end, old.z_slide);
        let custom = def.tree.links[y].visual[0].clone();
        def.tree.links[y].visual.push(custom.clone());
        for device in &mut def.peripherals {
            if let PeripheralDefinition::ToolChanger(rack) = device {
                rack.sequence_hint = ToolChangeSequence::ToolChangeRecord;
                rack.attached_to = Some(bench_types::LinkId::new("frame"));
                for slot in &mut rack.slots {
                    slot.position_mm[2] = -12.0;
                }
                rack.slots[2].occupied = true;
                rack.slots[2].tool_id = Some(bench_types::ToolId::new("endmill_3mm_2f"));
            }
        }
        let mut modified = def.clone();
        modified.tree.links[z].visual[35].color[0] = 0.123;
        let saved = modified.clone();
        assert!(!upgrade(&mut modified, origin));
        assert_eq!(modified, saved);
        assert!(!upgrade(&mut def, None));
        assert!(upgrade(&mut def, origin));
        assert_eq!(def.tree.links[y].visual.last(), Some(&custom));
        let slot = &rack(&def).unwrap().slots[2];
        assert_eq!(slot.tool_id.as_ref().unwrap().as_str(), "endmill_3mm_2f");
        assert!(slot.occupied);
        let mut reloaded = crate::parse_definition(&crate::to_toml(&def).unwrap()).unwrap();
        assert!(!upgrade(&mut reloaded, origin));
        assert_eq!(reloaded, def);
    }
}
