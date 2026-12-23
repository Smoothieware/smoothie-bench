//! Identified fork assemblies in camera images. Snapshot ownership overrides
//! both the saved workshop location and the slot's initial occupancy.
use super::{add_cutter, MachineDefinition, Node, Shape, ToolId, ToolKind, ToolLibrary, ToolView};
use bench_config::definition::PeripheralDefinition;
use bench_machine::tool_changer::carrier_signs;
use bench_types::snapshot::AssemblyOwner;
use glam::{DAffine3, DQuat, DVec3};

/// Return true when this inventory already provided the spindle cutter.
pub(super) fn draw(
    nodes: &mut Vec<Node>,
    definition: &MachineDefinition,
    view: &ToolView,
    library: &ToolLibrary,
    part: DAffine3,
    resolve_link: impl Fn(&str) -> Result<DAffine3, String>,
) -> Result<bool, String> {
    let mut loaded = false;
    for assembly in &view.assemblies {
        let rack = definition.peripherals.iter().find_map(|device| match device {
            PeripheralDefinition::ToolChanger(rack) if rack.peripheral_id == assembly.changer_id => Some(rack),
            _ => None,
        }).ok_or_else(|| format!("unknown assembly carrier {}", assembly.changer_id))?;
        if rack.fork.is_none() {
            continue;
        }
        let (tip, axis) = match assembly.owner {
            AssemblyOwner::Spindle => {
                if loaded || view.active_tool.as_ref() != Some(&assembly.tool_id) {
                    return Err(format!("inconsistent spindle inventory for {}", assembly.assembly_id));
                }
                loaded = true;
                (DVec3::from_array(view.tip_mm), part.transform_vector3(DVec3::from_array(view.axis)))
            }
            AssemblyOwner::Dropped(point) => (DVec3::from_array(point), DVec3::NEG_Z),
            AssemblyOwner::Pocket => {
                let slot = rack.slots.iter().find(|slot| slot.slot_id == assembly.slot_id)
                    .ok_or_else(|| format!("unknown home pocket {}", assembly.slot_id))?;
                let frame = match &rack.attached_to {
                    Some(link) => resolve_link(link.as_str())?,
                    None => DAffine3::IDENTITY,
                };
                let signs = carrier_signs(definition, rack).ok_or("invalid pocket carrier")?;
                (frame.transform_point3(DVec3::from_array(slot.position_mm) * signs),
                 frame.transform_vector3(DVec3::NEG_Z))
            }
        };
        let direction = axis.try_normalize().ok_or("invalid assembly axis")?;
        let id = assembly.assembly_id.as_str();
        let tool = library.get(&ToolId::new(&assembly.tool_id))
            .ok_or_else(|| format!("unknown fitted tool {}", assembly.tool_id))?;
        let probe = tool.kind == ToolKind::ProbeTip;
        if !probe {
            add_cutter(nodes, &assembly.tool_id, id, library, tip, direction);
        }
        let rotation = DQuat::from_rotation_arc(DVec3::Z, direction);
        let mut add = |name: &str, shape, axial, color| {
            nodes.push(Node {
                id: format!("tool/{id}/{name}"),
                label: 2 << 16,
                shape,
                color,
                transform: DAffine3::from_rotation_translation(rotation, tip - direction * axial).to_cols_array(),
            });
        };
        if probe {
            add("ruby", Shape::Sphere { radius: tool.diameter_mm / 2.0 }, 0.0, [0.75, 0.01, 0.06, 1.0]);
        }
        // Camera primitives approximate the turned profile in models/probing.ts.
        // Axial limits are measured from the cutting end or the ruby centre.
        let mut cylinder = |name: &str, radius, lo: f64, hi: f64, dark| {
            let color = if dark { [0.08, 0.09, 0.11, 1.0] } else { [0.55, 0.57, 0.60, 1.0] };
            add(name, Shape::Cylinder { radius, height: hi - lo }, lo.midpoint(hi), color);
        };
        if probe {
            cylinder("stylus", 0.55, 0.9, 12.0, false);
            cylinder("socket", 3.0, 12.0, 15.0, false);
            cylinder("body", 15.0, 15.0, 18.0, false);
            cylinder("receiver", 16.0, 18.0, 24.0, true);
            cylinder("cap", 15.0, 24.0, 27.0, false);
            cylinder("stem", 6.0, 27.0, 30.0, false);
        }
        cylinder("nut", 14.0, 30.0, 39.0, true);
        cylinder("lower_flange", 19.0, 39.0, 43.8, false);
        cylinder("groove", 14.0, 43.8, 48.2, false);
        cylinder("upper_flange", 19.0, 48.2, 50.8, false);
        for i in 0..16 {
            let t = f64::from(i) / 16.0;
            let lo = 51.0 + 29.0 * t;
            cylinder(&format!("taper{i}"), 13.0 - 4.0 * t, if i == 0 { 50.8 } else { lo }, lo + 29.0 / 16.0, false);
        }
        cylinder("stud_base", 7.0, 80.0, 84.0, true);
        cylinder("stud_neck", 4.0, 84.0, 93.0, true);
        cylinder("stud_head", 7.0, 93.0, 99.0, true);
    }
    Ok(loaded)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bench_types::snapshot::ToolAssemblyView;

    #[test]
    fn camera_tracks_one_probe_through_table_motion_clamp_and_drop() {
        let def = bench_config::machine_template("mill_atc_300").unwrap().definition().unwrap();
        let library = ToolLibrary::builtin();
        let mut joints = vec![0.0; def.tree.joints.len()];
        let mut view = ToolView {
            axis: [0.0, 0.0, -1.0],
            tip_mm: [40.0, 0.0, -92.0],
            tip_part_mm: [40.0, -285.0, 8.0],
            rest_tip_part_mm: [0.0; 3],
            active_tool: None,
            loaded_slot: None,
            selected_tool_number: Some(1),
            assemblies: vec![ToolAssemblyView {
                assembly_id: "probe-a".into(),
                workshop_item_id: None,
                tool_id: "probe_tip_2mm".into(),
                slot_id: "t1".into(),
                changer_id: "atc".into(),
                spindle_id: "spindle".into(),
                owner: AssemblyOwner::Pocket,
            }],
        };
        let draw = |view: &ToolView, joints: &[f64]| {
            let (scene, _) = crate::scene::resolve(&def, joints, None, None, Some((view, &library))).unwrap();
            let mut matching = scene.nodes.iter().filter(|n| n.id == "tool/probe-a/ruby");
            let tip = DAffine3::from_cols_array(&matching.next().unwrap().transform).translation;
            assert!(matching.next().is_none());
            assert!(!scene.nodes.iter().any(|n| n.id.starts_with("tool/probe_tip_2mm/")));
            let groove = scene.nodes.iter().find(|n| n.id == "tool/probe-a/groove").unwrap();
            assert_eq!(DAffine3::from_cols_array(&groove.transform).translation, tip + DVec3::Z * 46.0);
            tip.to_array()
        };
        for y in [0.0, 300.0, 285.0] {
            joints[0] = y;
            assert_eq!(draw(&view, &joints), [40.0, y - 285.0, -92.0]);
        }
        view.assemblies[0].owner = AssemblyOwner::Spindle;
        view.active_tool = Some("probe_tip_2mm".into());
        view.loaded_slot = Some(1);
        assert_eq!(draw(&view, &joints), view.tip_mm);
        joints[0] = 0.0;
        assert_eq!(draw(&view, &joints), view.tip_mm);
        view.active_tool = None;
        view.loaded_slot = None;
        view.assemblies[0].owner = AssemblyOwner::Dropped([30.0, 10.0, -99.0]);
        assert_eq!(draw(&view, &joints), [30.0, 10.0, -99.0]);
    }
}
