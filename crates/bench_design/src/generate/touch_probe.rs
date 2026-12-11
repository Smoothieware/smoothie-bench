//! A fixed 3D touch probe with the prototype's catalogue tip and one firmware input.
use super::{blocking, electronics, DesignFinding, ResolvedTool};
use bench_config::definition::design::{HeadDesign, PlateSide};
use bench_config::definition::{
    Attachment, InputDefinition, InputId, InputKind, ProbeDefinition, ProbeKind, ProbeTip, Shape,
};
use bench_config::MachineDefinition;

pub(super) const CATALOGUE_ID: &str = "probe_touch_3d";

pub(super) fn add(
    head: &HeadDesign,
    probe: &ResolvedTool<'_>,
    wiring: &electronics::DesignWiring,
    definition: &mut MachineDefinition,
    findings: &mut Vec<DesignFinding>,
) {
    let id = &probe.choice.tool_instance_id;
    let adjustable = head
        .heights
        .iter()
        .find(|row| row.tool_instance_id == *id)
        .is_some_and(|row| row.lifter.is_some() || row.offset_mm != 0.0);
    if adjustable {
        findings.push(blocking(
            "WIZ_FIXED_PROBE_HEIGHT",
            "heights",
            id,
            "The touch probe has a fixed height.",
        ));
        return;
    }
    if head.placements.iter().any(|row| row.tool_instance_id == *id && row.side == PlateSide::Inside) {
        findings.push(blocking(
            "WIZ_MOUNT_SIDE_UNSUPPORTED",
            "layout",
            id,
            "Mount the touch probe on the front face.",
        ));
        return;
    }
    let Some((tip, radius)) = probe.part.visuals.iter().find_map(|visual| {
        if let Shape::Sphere { radius } = visual.shape {
            Some((visual, radius))
        } else {
            None
        }
    }) else {
        findings.push(blocking(
            "WIZ_PROBE_TIP_MISSING",
            "tools",
            id,
            "The touch probe needs its catalogue tip geometry.",
        ));
        return;
    };
    let Some(link) = definition.tree.links.iter_mut().find(|link| link.link_id.as_str() == "head") else {
        return;
    };
    let mounting = crate::layout::tool_transform(head, probe);
    link.visual.extend(probe.part.visuals.iter().map(|visual| crate::layout::place_visual(visual, mounting)));
    link.attachments.push(Attachment::ProbeTip {
        probe_id: id.clone(),
        offset: crate::layout::place_visual(tip, mounting).offset,
    });
    let Some(pin) = wiring.pin_assignments.get(&electronics::spindle_key(probe.choice, "trigger")) else {
        return;
    };
    let input_id = InputId::new(format!("{id}_trigger"));
    definition.inputs.push(InputDefinition {
        input_id: input_id.clone(),
        pin: pin.clone(),
        active_level: true,
        latency_us: None,
        kind: InputKind::Probe { probe_id: id.clone() },
    });
    definition.probes.push(ProbeDefinition {
        probe_id: id.clone(),
        kind: ProbeKind::Mechanical,
        input: input_id,
        tip: ProbeTip::Sphere { radius },
        attached_to: id.clone(),
        tool_length_gauge_offset_mm: None,
        trigger_travel_mm: 0.0,
        deploy_pin: None,
        repeatability_mm: 0.0,
        overtravel_mm: 2.0,
        debounce_us: 0,
    });
}
