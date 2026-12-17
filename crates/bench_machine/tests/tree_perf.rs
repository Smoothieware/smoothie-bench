//! Tree evaluation speed (plan 03 step 3.5): one million evaluations of a 12-link tree in under 200 ms, and no
//! allocation per evaluation. Run with `cargo test --release -p bench_machine --test tree_perf -- --nocapture`;
//! debug builds run a tenth of the evaluations and do not check the time.
//!
//! The gated tree is a 12-link five-axis trunnion mill: three linear axes, trunnion A and rotary C, an ATC
//! carousel joint, and fixed links (spindle nose, tool, probe, fixture plate, camera arm), several of them
//! tilted. A stress tree (8 extra links, all tilted, four revolute joints in one chain) is measured and printed
//! for information. Each figure is the best of five runs; a counting allocator checks that evaluation does
//! not allocate.
#![allow(unsafe_code)]
mod support;

use bench_config::definition::{
    Attachment, JointDefinition, JointKind, JointValueSource, LinkDefinition, Transform,
};
use bench_config::MachineDefinition;
use bench_machine::{build_tree, KinematicTree};
use bench_types::{JointId, LinkId};
use std::alloc::{GlobalAlloc, Layout, System};
use std::hint::black_box;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};
use support::template;

struct Counting;
static ALLOCS: AtomicU64 = AtomicU64::new(0);
// SAFETY: forwards to the system allocator, only counting.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        ALLOCS.fetch_add(1, Ordering::Relaxed);
        // SAFETY: same contract as the caller's.
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        // SAFETY: same contract as the caller's.
        unsafe { System.dealloc(p, l) }
    }
}
#[global_allocator]
static A: Counting = Counting;

fn add(
    def: &mut MachineDefinition,
    parent: &str,
    name: &str,
    kind: JointKind,
    axis: [f64; 3],
    origin: Transform,
) {
    let joint = format!("{name}_joint");
    def.tree.joints.push(JointDefinition {
        joint_id: JointId::new(joint.as_str()),
        parent_link: LinkId::new(parent),
        kind,
        axis_in_parent: axis,
        value_source: JointValueSource::Constant { value: 0.0 },
        limits: None,
        scale: 1.0,
        offset: 0.0,
    });
    def.tree.links.push(LinkDefinition {
        link_id: LinkId::new(name),
        parent_joint: Some(JointId::new(joint.as_str())),
        origin,
        visual: Vec::new(),
        collision: Vec::new(),
        attachments: Vec::new(),
    });
}

fn at(translation: [f64; 3], rotation_euler_deg: [f64; 3]) -> Transform {
    Transform { translation, rotation_euler_deg }
}

/// Keep both benchmark inputs at the specified twelve links. The workshop
/// wall panel is a separate fixed assembly outside the motion fixture.
fn motion_fixture() -> MachineDefinition {
    let mut def = template("mill_3axis_300");
    def.tree.links.retain(|link| link.link_id.as_str() != "wall_equipment");
    def.tree.joints.retain(|joint| joint.joint_id.as_str() != "wall_mount");
    def
}

/// Five-axis trunnion mill, 12 links: the mill template's frame, y table, x gantry and z slide, plus 8 links.
fn five_axis_mill() -> MachineDefinition {
    let mut def = motion_fixture();
    add(
        &mut def,
        "z_slide",
        "spindle_nose",
        JointKind::Fixed,
        [0.0, 0.0, 1.0],
        at([0.0, 0.0, -30.0], [0.0; 3]),
    );
    add(&mut def, "spindle_nose", "tool", JointKind::Fixed, [0.0, 0.0, 1.0], at([0.0, 0.0, -50.0], [0.0; 3]));
    add(
        &mut def,
        "z_slide",
        "probe_arm",
        JointKind::Fixed,
        [0.0, 0.0, 1.0],
        at([40.0, 0.0, -20.0], [0.0, 15.0, 0.0]),
    );
    add(
        &mut def,
        "y_carriage",
        "trunnion_a",
        JointKind::Revolute,
        [1.0, 0.0, 0.0],
        at([150.0, 150.0, -60.0], [0.0; 3]),
    );
    add(
        &mut def,
        "trunnion_a",
        "rotary_c",
        JointKind::Revolute,
        [0.0, 0.0, 1.0],
        at([0.0, 0.0, 20.0], [0.0; 3]),
    );
    add(
        &mut def,
        "rotary_c",
        "fixture",
        JointKind::Fixed,
        [0.0, 0.0, 1.0],
        at([0.0, 0.0, 15.0], [0.0, 0.0, 30.0]),
    );
    add(
        &mut def,
        "frame",
        "atc_carousel",
        JointKind::Revolute,
        [0.0, 0.0, 1.0],
        at([-80.0, 300.0, 0.0], [0.0; 3]),
    );
    add(
        &mut def,
        "x_gantry",
        "camera_arm",
        JointKind::Fixed,
        [0.0, 0.0, 1.0],
        at([0.0, -60.0, 80.0], [-60.0, 0.0, 10.0]),
    );
    def
}

/// Stress tree: 8 extra links in one chain under the z slide, every origin tilted, alternating revolute and
/// prismatic joints about a skewed axis.
fn stress_tree() -> MachineDefinition {
    let mut def = motion_fixture();
    let mut parent = "z_slide".to_owned();
    for i in 0..8 {
        let name = format!("extra_link_{i}");
        let kind = if i % 2 == 0 { JointKind::Revolute } else { JointKind::Prismatic };
        add(&mut def, &parent, &name, kind, [0.0, 1.0, 1.0], at([1.0, 2.0, 3.0], [5.0, 10.0, 15.0]));
        parent = name;
    }
    def
}

/// Best of five timed runs of `evaluations` evaluations (evaluation only), the allocations during the runs,
/// and a checksum of the tool tip.
fn time_evaluations(tree: &KinematicTree, evaluations: u32) -> (Duration, u64, f64) {
    let mut joints = vec![0.0; tree.joints().len()];
    let mut pose = tree.new_pose();
    let mut best = Duration::MAX;
    let before = ALLOCS.load(Ordering::Relaxed);
    for _ in 0..5 {
        let start = Instant::now();
        for i in 0..evaluations {
            joints.fill(f64::from(i % 1000) * 0.1);
            tree.evaluate(black_box(&joints), &mut pose);
            black_box(&pose);
        }
        best = best.min(start.elapsed());
    }
    let allocations = ALLOCS.load(Ordering::Relaxed) - before;
    (best, allocations, tree.tool_tip(&pose).translation.x)
}

#[test]
fn one_million_evaluations_of_a_12_link_tree() {
    let outputs = vec!["x".to_owned(), "y".to_owned(), "z".to_owned()];
    let mut mill = five_axis_mill();
    if let Some(link) = mill.tree.links.iter_mut().find(|l| l.link_id.as_str() == "fixture") {
        link.attachments.push(Attachment::Marker { name: "datum".into(), offset: Transform::default() });
    }
    let tree = build_tree(&mill, &outputs).unwrap();
    assert_eq!(tree.links().len(), 12);
    let stress = build_tree(&stress_tree(), &outputs).unwrap();
    assert_eq!(stress.links().len(), 12);
    let evaluations: u32 = if cfg!(debug_assertions) { 100_000 } else { 1_000_000 };
    let (elapsed, allocations, tip) = time_evaluations(&tree, evaluations);
    let (stress_elapsed, stress_allocations, stress_tip) = time_evaluations(&stress, evaluations);
    let mut pose = tree.new_pose();
    let start = Instant::now();
    let mut sum = 0.0;
    for _ in 0..evaluations {
        sum += tree.tool_tip(black_box(&pose)).translation.x;
        black_box(&mut pose);
    }
    let query = start.elapsed();
    println!("{evaluations} evaluations of the 12-link five-axis mill: best of 5 {elapsed:?}, {allocations} allocations (tool tip x {tip})");
    println!("{evaluations} evaluations of the 12-link stress chain: best of 5 {stress_elapsed:?}, {stress_allocations} allocations (tool tip x {stress_tip})");
    println!("{evaluations} tool-tip queries: {query:?} ({sum})");
    assert!(tip.is_finite() && stress_tip.is_finite());
    assert_eq!((allocations, stress_allocations), (0, 0), "evaluation must not allocate");
    if !cfg!(debug_assertions) {
        assert!(elapsed.as_millis() < 200, "{elapsed:?}");
    }
}
