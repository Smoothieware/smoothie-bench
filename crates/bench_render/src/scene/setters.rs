//! The workshop setter sits on the table. Its attachment locates the pad centre.
use super::{to_affine, transform_to_isometry, Node, Shape};
use bench_config::definition::{Attachment, ProbeDefinition, ProbeKind, ProbeTip};
use glam::{DAffine3, DVec3};

pub(super) fn draw(
    nodes: &mut Vec<Node>,
    attachments: &[Attachment],
    probes: &[ProbeDefinition],
    link: DAffine3,
) {
    for attachment in attachments {
        let Attachment::ProbeTip { probe_id, offset } = attachment else { continue };
        let Some(probe) = probes.iter().find(|p| p.attached_to == *probe_id && p.kind == ProbeKind::ToolSetter)
        else { continue };
        let ProbeTip::Cylinder { radius, height } = probe.tip else { continue };
        let pad = link * to_affine(&transform_to_isometry(offset));
        let mut cylinder = |name: &str, radius, height, z, color| {
            nodes.push(Node {
                id: format!("fixture/setter/{probe_id}/{name}"),
                label: 4 << 16,
                shape: Shape::Cylinder { radius, height },
                color,
                transform: (pad * DAffine3::from_translation(DVec3::Z * z)).to_cols_array(),
            });
        };
        cylinder("pad", radius, height, 0.0, [0.74, 0.76, 0.8, 1.0]);
        // Only the catalogue setter has this body. A custom contact plane
        // or a built-in spherical sensor does not identify a workshop stand.
        if radius == 8.0 && height == 4.0 && attachments.iter().any(|a| {
            matches!(a, Attachment::WorkpieceMount { offset: bed, .. }
                if offset.translation[2] - bed.translation[2] == 38.0
                    && offset.rotation_euler_deg == [0.0; 3])
        }) {
            let oxide = [0.055, 0.06, 0.07, 1.0];
            cylinder("base", 20.0, 5.0, -35.5, oxide);
            cylinder("body", 16.0, 22.0, -22.0, oxide);
            cylinder("collar", 16.0, 4.0, -9.0, [0.78, 0.4, 0.02, 1.0]);
            cylinder("bellows", 12.0, 5.0, -4.5, oxide);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bench_config::definition::Transform;

    #[test]
    fn setter_stands_on_the_moving_table_and_only_the_pad_touches_the_tip() {
        let mut def = bench_config::machine_template("mill_atc_300").unwrap().definition().unwrap();
        let mut probe = def.probes[0].clone();
        probe.kind = ProbeKind::ToolSetter;
        probe.probe_id = "custom_id".into();
        probe.attached_to = probe.probe_id.clone();
        probe.tip = ProbeTip::Cylinder { radius: 8.0, height: 4.0 };
        let table = def.tree.links.iter_mut().find(|l| l.link_id.as_str() == "y_carriage").unwrap();
        table.attachments.push(Attachment::ProbeTip {
            probe_id: probe.probe_id.clone(),
            offset: Transform { translation: [22.0, -150.0, -62.0], rotation_euler_deg: [0.0; 3] },
        });
        def.probes.push(probe);
        let mut joints = vec![0.0; def.tree.joints.len()];
        for y in [0.0, 150.0, 300.0] {
            joints[0] = y;
            let (scene, _) = crate::scene::resolve(&def, &joints, None, None, None).unwrap();
            let mut pieces = 0;
            for node in scene.nodes.iter().filter(|n| n.id.starts_with("fixture/setter/")) {
                let Shape::Cylinder { height, .. } = node.shape else { panic!("unexpected setter shape") };
                let p = DAffine3::from_cols_array(&node.transform).translation;
                assert_eq!([p.x, p.y], [22.0, y - 150.0]);
                assert_eq!(p.z - height / 2.0 == -100.0, node.id.ends_with("/base"));
                assert_eq!(p.z + height / 2.0 == -60.0, node.id.ends_with("/pad"));
                pieces += 1;
            }
            assert_eq!(pieces, 5);
        }
    }
}
