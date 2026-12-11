//! The folded tree evaluation (plan 03 step 3.5) against plain isometry composition, and the incremental
//! evaluation against the full one. Seeded random trees cover every evaluation variant: constant-rotation
//! chains, revolute joints under constant and moving parents, principal (positive and negative) and skewed
//! axes, tilted and untilted origins, and a tilted root.
mod support;

use bench_config::definition::{JointDefinition, JointKind, JointValueSource, LinkDefinition, Transform};
use bench_config::MachineDefinition;
use bench_machine::tree::JointKind as RuntimeKind;
use bench_machine::{build_tree, KinematicTree, TreePose};
use bench_types::{Isometry3, JointId, LinkId};
use glam::{DQuat, DVec3};
use support::{template, Rng};

fn random_axis(rng: &mut Rng) -> [f64; 3] {
    let choice = rng.next_u64() % 4;
    let sign = if rng.next_u64().is_multiple_of(2) { 1.0 } else { -1.0 };
    match choice {
        0 => [sign, 0.0, 0.0],
        1 => [0.0, sign, 0.0],
        2 => [0.0, 0.0, sign],
        _ => [rng.range(-1.0, 1.0), rng.range(-1.0, 1.0), rng.range(0.2, 1.0)],
    }
}

fn random_origin(rng: &mut Rng) -> Transform {
    let tilted = rng.next_u64().is_multiple_of(2);
    let rotation = if tilted {
        [rng.range(-90.0, 90.0), rng.range(-90.0, 90.0), rng.range(-90.0, 90.0)]
    } else {
        [0.0; 3]
    };
    Transform {
        translation: [rng.range(-100.0, 100.0), rng.range(-100.0, 100.0), rng.range(-100.0, 100.0)],
        rotation_euler_deg: rotation,
    }
}

/// The mill template with a tilted root and `extra` random links hung under random existing links.
fn random_tree(seed: u64, extra: usize) -> MachineDefinition {
    let mut rng = Rng::new(seed);
    let mut def = template("mill_3axis_300");
    let root = def.tree.root.clone();
    if let Some(frame) = def.tree.links.iter_mut().find(|l| l.link_id == root) {
        frame.origin = random_origin(&mut rng);
    }
    for i in 0..extra {
        let parents: Vec<LinkId> = def.tree.links.iter().map(|l| l.link_id.clone()).collect();
        #[allow(clippy::cast_possible_truncation)]
        let parent = parents[(rng.next_u64() % parents.len() as u64) as usize].clone();
        let kind = match rng.next_u64() % 3 {
            0 => JointKind::Fixed,
            1 => JointKind::Prismatic,
            _ => JointKind::Revolute,
        };
        let name = format!("random_link_{i}");
        let joint = format!("{name}_joint");
        def.tree.joints.push(JointDefinition {
            joint_id: JointId::new(joint.as_str()),
            parent_link: parent,
            kind,
            axis_in_parent: random_axis(&mut rng),
            value_source: JointValueSource::Constant { value: 0.0 },
            limits: None,
            scale: 1.0,
            offset: 0.0,
        });
        def.tree.links.push(LinkDefinition {
            link_id: LinkId::new(name.as_str()),
            parent_joint: Some(JointId::new(joint.as_str())),
            origin: random_origin(&mut rng),
            visual: Vec::new(),
            collision: Vec::new(),
            attachments: Vec::new(),
        });
    }
    def
}

/// Reference: `world(child) = world(parent) ∘ parent_to_joint ∘ motion(value) ∘ origin(child)`, by repeated
/// passes until every link is known.
fn reference(tree: &KinematicTree, values: &[f64]) -> Vec<Isometry3> {
    let links = tree.links();
    let mut world: Vec<Option<Isometry3>> = vec![None; links.len()];
    world[0] = Some(links[0].origin);
    while world.iter().any(Option::is_none) {
        for (j, joint) in tree.joints().iter().enumerate() {
            let child = usize::from(joint.child.0);
            let Some(parent) = world[usize::from(joint.parent.0)] else { continue };
            if world[child].is_some() {
                continue;
            }
            let motion = match joint.kind {
                RuntimeKind::Fixed => Isometry3::IDENTITY,
                RuntimeKind::Prismatic { axis } => {
                    Isometry3 { rotation: DQuat::IDENTITY, translation: axis * values[j] }
                }
                RuntimeKind::Revolute { axis } => Isometry3 {
                    rotation: DQuat::from_axis_angle(axis.normalize(), values[j].to_radians()),
                    translation: DVec3::ZERO,
                },
            };
            world[child] =
                Some(parent.compose(&joint.parent_to_joint).compose(&motion).compose(&links[child].origin));
        }
    }
    world.into_iter().map(|w| w.unwrap_or(Isometry3::IDENTITY)).collect()
}

fn assert_pose_close(fast: &TreePose, expected: &[Isometry3], context: &str) {
    for (link, want) in expected.iter().enumerate() {
        #[allow(clippy::cast_possible_truncation)]
        let got = fast.link_affine(bench_machine::tree::LinkIndex(link as u16));
        let want = want.to_affine();
        let rotation_error =
            (got.matrix3 - want.matrix3).to_cols_array().iter().fold(0.0_f64, |m, v| m.max(v.abs()));
        let translation_error = (got.translation - want.translation).abs().max_element();
        assert!(
            rotation_error < 1e-12 && translation_error < 1e-9,
            "{context}: link {link} differs (rotation {rotation_error:e}, translation {translation_error:e})"
        );
    }
}

#[test]
fn folded_evaluation_equals_isometry_composition_on_random_trees() {
    let outputs = vec!["x".to_owned(), "y".to_owned(), "z".to_owned()];
    for seed in 0..40 {
        let tree = build_tree(&random_tree(seed, 14), &outputs).unwrap();
        let mut rng = Rng::new(seed ^ 0xA5A5);
        let mut pose = tree.new_pose();
        for round in 0..20 {
            let values: Vec<f64> = (0..tree.joints().len()).map(|_| rng.range(-200.0, 200.0)).collect();
            tree.evaluate(&values, &mut pose);
            assert_pose_close(&pose, &reference(&tree, &values), &format!("seed {seed} round {round}"));
        }
    }
}

#[test]
fn incremental_evaluation_is_bit_identical_to_full_evaluation() {
    let outputs = vec!["x".to_owned(), "y".to_owned(), "z".to_owned()];
    for seed in 0..20 {
        let tree = build_tree(&random_tree(seed, 10), &outputs).unwrap();
        let joints = tree.joints().len();
        let mut rng = Rng::new(seed ^ 0x5A5A);
        let mut values: Vec<f64> = (0..joints).map(|_| rng.range(-50.0, 50.0)).collect();
        let mut incremental = tree.new_pose();
        let mut full = tree.new_pose();
        for round in 0..200 {
            // Change zero, one or a few joints, as the simulator does between pose updates.
            #[allow(clippy::cast_possible_truncation)]
            let changes = (rng.next_u64() % 4) as usize;
            for _ in 0..changes {
                #[allow(clippy::cast_possible_truncation)]
                let joint = (rng.next_u64() % joints as u64) as usize;
                values[joint] = rng.range(-50.0, 50.0);
            }
            tree.evaluate_incremental(&values, &mut incremental);
            tree.evaluate(&values, &mut full);
            for link in 0..tree.links().len() {
                #[allow(clippy::cast_possible_truncation)]
                let index = bench_machine::tree::LinkIndex(link as u16);
                assert_eq!(
                    incremental.link_affine(index),
                    full.link_affine(index),
                    "seed {seed} round {round} link {link}"
                );
            }
        }
    }
}

#[test]
fn one_pose_buffer_shared_by_two_trees_stays_correct() {
    // Evaluation writes constant rotations once per buffer; a buffer used alternately by two trees of the same
    // size must still get each tree's constants.
    let outputs = vec!["x".to_owned(), "y".to_owned(), "z".to_owned()];
    let first = build_tree(&random_tree(7, 12), &outputs).unwrap();
    let second = build_tree(&random_tree(8, 12), &outputs).unwrap();
    assert_eq!(first.links().len(), second.links().len());
    let mut rng = Rng::new(99);
    let mut shared = first.new_pose();
    for round in 0..10 {
        for tree in [&first, &second] {
            let values: Vec<f64> = (0..tree.joints().len()).map(|_| rng.range(-90.0, 90.0)).collect();
            tree.evaluate(&values, &mut shared);
            assert_pose_close(&shared, &reference(tree, &values), &format!("round {round}"));
        }
    }
}
