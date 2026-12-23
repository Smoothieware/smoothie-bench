//! Milling checks of spec 05 5.4.3: collisions of the non-cutting parts of a tool, direction, plunge, material,
//! chip load, full slot and wear, each raised once.
use bench_machine::{SegmentKind, ToolMotionSegment};
use bench_processes::mill::holder::FixtureBox;
use bench_processes::{Dispatcher, MillParams, MillProcess, ToolLibrary};
use bench_types::resolution::ResolutionMode;
use bench_types::{Isometry3, SimTime, ToolId};
use bench_workpiece::journal::ChangeSource;
use bench_workpiece::ops::{EditOp, InitialShape, WorkpieceConfig};
use bench_workpiece::types::{MaterialId, TagId};
use bench_workpiece::TriDexelWorkpiece;
use glam::{DQuat, DVec3};

const TOOLS: &str = r#"
[[tool]]
id = "em"
kind = "endmill"
diameter_mm = 6.0
flute_length_mm = 5.0
length_mm = 12.0
shank_diameter_mm = 6.0
chip_load_mm_per_tooth = [0.01, 0.08]
spindle_direction = "clockwise"
plunge_feed_limit_mm_min = 100.0
holder_diameter_mm = 16.0
holder_length_mm = 10.0

[[tool]]
id = "small"
kind = "endmill"
diameter_mm = 2.0
flute_length_mm = 8.0
length_mm = 20.0
center_cutting = false
"#;

fn block() -> TriDexelWorkpiece {
    block_in(ResolutionMode::Full)
}

fn block_in(mode: ResolutionMode) -> TriDexelWorkpiece {
    let mut cfg =
        WorkpieceConfig::new("stock", DVec3::ZERO, DVec3::new(40.0, 40.0, 30.0), 0.2, InitialShape::Empty);
    cfg.resolution_mode = mode;
    let mut wp = TriDexelWorkpiece::create(cfg, 1).expect("workpiece");
    let source = ChangeSource::Process("test".into());
    // Aluminium (the default material id of stock) up to Z 20.
    wp.apply(
        &EditOp::AddBox {
            min: DVec3::ZERO,
            max: DVec3::new(40.0, 40.0, 20.0),
            material: MaterialId(1),
            tag: TagId(0),
        },
        SimTime(0),
        &source,
    )
    .expect("stock");
    wp
}

fn mill(adjust: impl FnOnce(&mut MillParams)) -> Dispatcher {
    let mut params = MillParams { spindle_spin_up_s: 0.0, ..MillParams::default() };
    adjust(&mut params);
    let mut d = Dispatcher::default();
    d.add(Box::new(MillProcess::new(ToolLibrary::parse(TOOLS).expect("tools"), params)));
    d
}

struct Move {
    tool: &'static str,
    from: [f64; 3],
    to: [f64; 3],
    micros: u64,
    counterclockwise: bool,
}

impl Move {
    fn new(tool: &'static str, from: [f64; 3], to: [f64; 3]) -> Self {
        Self { tool, from, to, micros: 1_000_000, counterclockwise: false }
    }

    fn segment(&self) -> ToolMotionSegment {
        let at = |p: [f64; 3]| Isometry3 { rotation: DQuat::IDENTITY, translation: DVec3::from_array(p) };
        ToolMotionSegment {
            id: 1,
            t0: SimTime(0),
            t1: SimTime(self.micros),
            from: at(self.from),
            to: at(self.to),
            from_machine: at(self.from),
            to_machine: at(self.to),
            kind: SegmentKind::Feed,
            tool: Some(ToolId::new(self.tool)),
            assembly_id: None,
            spindle_rpm: 10_000.0,
            spindle_target_rpm: 10_000.0,
            spindle_turns: [0.0; 2],
            spindle_command_time: SimTime(0),
            spindle_counterclockwise: self.counterclockwise,
            extruder_rate_mm_s: empty(),
            laser_power: 0.0,
            pen_down: None,
            extruder_delta_mm: empty(),
            hotend_c: empty(),
            bed_c: None,
            max_deviation_mm: 0.0,
        }
    }

    fn run(&self, d: &mut Dispatcher, wp: &mut TriDexelWorkpiece) -> (Vec<String>, bool) {
        let result = d.on_segment(&self.segment(), Some(wp));
        (result.warnings.into_iter().map(|w| w.code).collect(), result.pause)
    }
}

fn has(codes: &[String], code: &str) -> bool {
    codes.iter().any(|c| c == code)
}

#[test]
fn a_clean_shallow_cut_raises_no_collision_or_direction_warning() {
    let (mut wp, mut d) = (block(), mill(|p| p.table = true));
    // 10 mm in 1 s at 10000 rpm and two flutes: 0.03 mm per tooth.
    let (codes, pause) = Move::new("em", [5.0, 10.0, 18.0], [15.0, 10.0, 18.0]).run(&mut d, &mut wp);
    assert!(codes.is_empty(), "{codes:?}");
    assert!(!pause);
}

#[test]
fn shank_and_holder_in_material_warn_and_pause_when_asked() {
    let (mut wp, mut d) = (block(), mill(|p| p.pause_on_crash = true));
    // 8 mm deep with 5 mm flutes: the 6 mm shank follows in the slot the flutes cut, 3 mm of wall above them.
    let (codes, pause) = Move::new("em", [-5.0, 10.0, 12.0], [10.0, 10.0, 12.0]).run(&mut d, &mut wp);
    assert!(has(&codes, "MILL_SHANK_COLLISION"), "{codes:?}");
    assert!(!has(&codes, "MILL_HOLDER_COLLISION"), "12 mm stick-out stays above: {codes:?}");
    assert!(pause);
    // 15 mm deep: the holder starts 3 mm under the surface.
    let (codes, _) = Move::new("em", [20.0, 30.0, 25.0], [20.0, 30.0, 5.0]).run(&mut d, &mut wp);
    assert!(has(&codes, "MILL_HOLDER_COLLISION"), "{codes:?}");
}

#[test]
fn each_collision_occurrence_carries_its_tool_body_and_detection_position() {
    use bench_types::warning::CollisionLocation;
    let (mut wp, mut d) = (block(), mill(|_| {}));
    let segment = Move::new("em", [-5.0, 10.0, 12.0], [10.0, 10.0, 12.0]);
    let run = |d: &mut Dispatcher, wp: &mut TriDexelWorkpiece| d.on_segment(&segment.segment(), Some(wp));
    let first = run(&mut d, &mut wp);
    assert_eq!(first.collisions.len(), 1, "{:?}", first.collisions);
    let evidence = &first.collisions[0];
    assert_eq!((evidence.tool_id.as_str(), evidence.tool_part.as_str()), ("em", "shank"));
    assert_eq!(evidence.body, "material");
    assert_eq!(evidence.segment_id, "1");
    assert_eq!(evidence.part_position_mm, Some([10.0, 10.0, 12.0]));
    // Only the tool position is known, so it is never presented as the contact point.
    assert_eq!(evidence.location, CollisionLocation::ToolTipAtDetection);
    // A latched (continuing) collision is the same occurrence: no new evidence.
    assert!(run(&mut d, &mut wp).collisions.is_empty());
}

#[test]
fn holder_table_and_fixture_collisions_name_the_body_they_hit() {
    use bench_types::warning::CollisionLocation;
    let mut wp = block();
    let vise = FixtureBox {
        id: "vise".into(),
        min: DVec3::new(50.0, 0.0, 0.0),
        max: DVec3::new(60.0, 40.0, 25.0),
    };
    use CollisionLocation::{Contact, ToolTipAtDetection};
    // The stock answers yes or no, so its marker is the tool tip. The table (Z 0) and the vise box (X 50 to 60)
    // give a point of their own surface that lies inside the tool.
    let cases = [
        ([20.0, 30.0, 25.0], [20.0, 30.0, 5.0], "holder", "material", [20.0, 30.0, 5.0], ToolTipAtDetection),
        ([-5.0, 10.0, -1.0], [2.0, 10.0, -1.0], "tool", "the table", [2.0, 10.0, 0.0], Contact),
        ([45.0, 10.0, 22.0], [48.0, 10.0, 22.0], "tool", "vise", [50.0, 10.0, 22.0], Contact),
    ];
    for (from, to, part, body, point, location) in cases {
        let mut d = mill(|p| p.table = body == "the table");
        d.set_fixtures(std::slice::from_ref(&vise));
        let found = d.on_segment(&Move::new("em", from, to).segment(), Some(&mut wp)).collisions;
        let evidence = found.iter().find(|e| e.tool_part == part && e.body == body);
        let evidence = evidence.unwrap_or_else(|| panic!("{part} against {body}: {found:?}"));
        assert_eq!((evidence.part_position_mm, evidence.location), (Some(point), location), "{body}");
    }
}

#[test]
fn wrong_direction_and_fast_plunge_warn() {
    let (mut wp, mut d) = (block(), mill(|_| {}));
    let mut plunge = Move::new("em", [10.0, 10.0, 21.0], [10.0, 10.0, 18.0]);
    plunge.counterclockwise = true;
    let (codes, _) = plunge.run(&mut d, &mut wp);
    assert!(has(&codes, "MILL_WRONG_SPINDLE_DIRECTION"), "{codes:?}");
    assert!(has(&codes, "MILL_PLUNGE_TOO_FAST"), "3 mm in 1 s is 180 mm/min: {codes:?}");
    let (again, _) = plunge.run(&mut d, &mut wp);
    assert!(!has(&again, "MILL_WRONG_SPINDLE_DIRECTION"), "latched: {again:?}");
}

#[test]
fn table_and_fixture_collisions_warn() {
    let (mut wp, mut d) = (block(), mill(|p| p.table = true));
    let (codes, _) = Move::new("em", [-5.0, 10.0, -1.0], [2.0, 10.0, -1.0]).run(&mut d, &mut wp);
    assert!(has(&codes, "MILL_TABLE_COLLISION"), "{codes:?}");
    let mut d = mill(|_| {});
    d.set_fixtures(&[FixtureBox {
        id: "vise".into(),
        min: DVec3::new(50.0, 0.0, 0.0),
        max: DVec3::new(60.0, 40.0, 25.0),
    }]);
    let (clear, _) = Move::new("em", [45.0, 10.0, 22.0], [46.0, 10.0, 22.0]).run(&mut d, &mut wp);
    assert!(!has(&clear, "MILL_TABLE_COLLISION"), "{clear:?}");
    let (codes, _) = Move::new("em", [45.0, 10.0, 22.0], [48.0, 10.0, 22.0]).run(&mut d, &mut wp);
    assert!(has(&codes, "MILL_TABLE_COLLISION"), "{codes:?}");
}

#[test]
fn chip_load_full_slot_and_non_center_plunge_warn() {
    let (mut wp, mut d) = (block(), mill(|_| {}));
    let mut fast = Move::new("em", [2.0, 10.0, 19.0], [32.0, 10.0, 19.0]);
    fast.micros = 500_000; // 3600 mm/min: 0.18 mm per tooth
    assert!(has(&fast.run(&mut d, &mut wp).0, "MILL_CHIP_LOAD_HIGH"));
    let mut slow = Move::new("em", [2.0, 20.0, 19.0], [2.5, 20.0, 19.0]);
    slow.micros = 10_000_000; // 3 mm/min: 0.00015 mm per tooth
    assert!(has(&slow.run(&mut d, &mut wp).0, "MILL_CHIP_LOAD_LOW"));
    let (codes, _) = Move::new("small", [5.0, 30.0, 19.0], [25.0, 30.0, 19.0]).run(&mut d, &mut wp);
    assert!(has(&codes, "MILL_FULL_SLOT"), "{codes:?}");
    let (codes, _) = Move::new("small", [30.0, 30.0, 21.0], [30.0, 30.0, 19.0]).run(&mut d, &mut wp);
    assert!(has(&codes, "MILL_PLUNGE_NON_CENTER_CUTTING"), "{codes:?}");
}

#[test]
fn mixed_material_and_wear_warn() {
    let mut wp = block();
    wp.apply(
        &EditOp::AddBox {
            min: DVec3::new(0.0, 0.0, 20.0),
            max: DVec3::new(40.0, 40.0, 22.0),
            material: MaterialId(9),
            tag: TagId(0),
        },
        SimTime(0),
        &ChangeSource::Process("test".into()),
    )
    .expect("plastic layer");
    let mut d = mill(|p| p.tool_life_mm3 = Some(100.0));
    let (codes, _) = Move::new("em", [2.0, 10.0, 19.0], [32.0, 10.0, 19.0]).run(&mut d, &mut wp);
    assert!(has(&codes, "MILL_MIXED_MATERIAL"), "{codes:?}");
    assert!(has(&codes, "MILL_TOOL_WORN"), "540 mm3 against a 100 mm3 life: {codes:?}");
}

/// Shank, holder, near-miss and mixed-material moves report the same on a coarse Optimized stock as in Full mode
/// (spec 12: screen coarse, confirm exactly). Nothing refines the cells here, so every check meets coarse ones.
#[test]
fn collision_and_material_warnings_do_not_depend_on_the_resolution() {
    let run = |mode: ResolutionMode| {
        let mut wp = block_in(mode);
        wp.apply(
            &EditOp::AddBox {
                min: DVec3::new(0.0, 0.0, 20.0),
                max: DVec3::new(40.0, 40.0, 21.3),
                material: MaterialId(9),
                tag: TagId(0),
            },
            SimTime(0),
            &ChangeSource::Process("test".into()),
        )
        .expect("plastic layer");
        let coarse = wp.cell_levels().levels_in_use().all(|l| l > 0);
        // A fresh process per move, so no latch hides a later warning.
        let seen = [
            // The 12 mm stick-out leaves the holder 0.05 mm above the top: a near miss.
            ([20.0, 30.0, 23.0], [20.0, 30.0, 9.35]),
            // The holder 0.05 mm into the top, beside the first hole.
            ([33.0, 30.0, 23.0], [33.0, 30.0, 9.25]),
            // The shank below the flutes' depth, in a slot.
            ([-5.0, 10.0, 12.0], [10.0, 10.0, 12.0]),
            // A cut through the plastic layer into the aluminium under it.
            ([2.0, 20.0, 19.0], [30.0, 20.0, 19.0]),
        ]
        .map(|(from, to)| Move::new("em", from, to).run(&mut mill(|_| {}), &mut wp).0);
        (coarse, seen)
    };
    let (_, full) = run(ResolutionMode::Full);
    let (coarse, optimized) = run(ResolutionMode::Optimized);
    assert!(coarse, "the Optimized stock is coarse");
    assert!(!has(&full[0], "MILL_HOLDER_COLLISION"), "{full:?}");
    assert!(has(&full[1], "MILL_HOLDER_COLLISION"), "{full:?}");
    assert!(has(&full[2], "MILL_SHANK_COLLISION"), "{full:?}");
    assert!(has(&full[3], "MILL_MIXED_MATERIAL"), "{full:?}");
    assert_eq!(optimized, full);
}

/// An empty per-extruder list, whatever its type.
fn empty<T: Default>() -> T {
    T::default()
}

#[test]
fn a_worn_cutter_cuts_a_narrower_slot() {
    let volume = |loss: f64| {
        let mut wp = block();
        let tools = TOOLS.replacen(
            "id = \"em\"",
            &format!("id = \"em\"\nlife_mm3 = 1.0\nworn_radius_loss_mm = {loss:?}"),
            1,
        );
        let mut d = Dispatcher::default();
        let params = MillParams { spindle_spin_up_s: 0.0, ..MillParams::default() };
        d.add(Box::new(MillProcess::new(ToolLibrary::parse(&tools).expect("tools"), params)));
        // The first slot wears the tool out; the second is cut with what is left of it.
        let (codes, _) = Move::new("em", [2.0, 10.0, 18.0], [32.0, 10.0, 18.0]).run(&mut d, &mut wp);
        assert!(has(&codes, "MILL_TOOL_WORN"), "{codes:?}");
        let before = wp.volume().total_mm3;
        Move::new("em", [2.0, 25.0, 18.0], [32.0, 25.0, 18.0]).run(&mut d, &mut wp);
        let used = d.consumables();
        assert_eq!((used[0].id.as_str(), used[0].kind.as_str(), used[0].limit), ("em", "cutter", Some(1.0)));
        assert!(used[0].used > 1.0, "{used:?}");
        before - wp.volume().total_mm3
    };
    let (fresh, worn) = (volume(0.0), volume(0.5));
    assert!(worn < fresh - 20.0, "fresh {fresh}, worn {worn}");
}

#[test]
fn wear_carried_from_an_earlier_session_thins_the_cutter_at_once() {
    let slot = |used: f64| {
        let mut wp = block();
        let tools = TOOLS.replacen(
            "id = \"em\"",
            &format!("id = \"em\"\nlife_mm3 = 1.0\nworn_radius_loss_mm = 0.5\nused_mm3 = {used:?}"),
            1,
        );
        let mut d = Dispatcher::default();
        let params = MillParams { spindle_spin_up_s: 0.0, ..MillParams::default() };
        d.add(Box::new(MillProcess::new(ToolLibrary::parse(&tools).expect("tools"), params)));
        let before = wp.volume().total_mm3;
        Move::new("em", [2.0, 10.0, 18.0], [32.0, 10.0, 18.0]).run(&mut d, &mut wp);
        assert!(d.consumables()[0].used >= used);
        before - wp.volume().total_mm3
    };
    let (fresh, worn) = (slot(0.0), slot(1.0));
    assert!(worn < fresh - 20.0, "fresh {fresh}, worn {worn}");
}
