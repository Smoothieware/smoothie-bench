//! Slot layout proposals stay inside the envelope.
use bench_config::definition::ToolChangerKind;
use bench_config::machine_templates::machine_template;
use bench_config::slot_layout::{suggest_slot_layout, LayoutError};

#[test]
fn rack_and_carousel_stay_inside_the_envelope() {
    let definition = machine_template("mill_3axis_300").unwrap().definition().unwrap();
    for kind in [
        ToolChangerKind::RackLinear,
        ToolChangerKind::Carousel,
        ToolChangerKind::Drawer,
        ToolChangerKind::Turret,
    ] {
        for count in [1, 6, 64] {
            let layout = suggest_slot_layout(&definition, kind, count).unwrap();
            assert_eq!(layout.slots.len(), count as usize);
            for slot in &layout.slots {
                for (axis, value) in definition.axes.iter().take(3).zip(slot.position_mm) {
                    assert!(value >= axis.min && value <= axis.max, "{kind:?} {count}: {value}");
                }
            }
        }
    }
    let crowded = suggest_slot_layout(&definition, ToolChangerKind::RackLinear, 64).unwrap();
    assert_eq!(crowded.warnings.len(), 2);
    let drawer = suggest_slot_layout(&definition, ToolChangerKind::Drawer, 4).unwrap();
    assert!(drawer.slots.iter().all(|slot| (slot.position_mm[0] - drawer.slots[0].position_mm[0]).abs() < 1e-9));
    assert!(drawer.slots.windows(2).all(|pair| pair[1].position_mm[1] > pair[0].position_mm[1]));
    let carousel = suggest_slot_layout(&definition, ToolChangerKind::Carousel, 6).unwrap();
    let turret = suggest_slot_layout(&definition, ToolChangerKind::Turret, 6).unwrap();
    let reach = |layout: &bench_config::machine_api::SlotLayout| {
        layout.slots.iter().map(|slot| slot.position_mm[0]).fold(f64::MIN, f64::max)
    };
    assert!(reach(&turret) < reach(&carousel), "a turret is more compact than a carousel");
    let manual = suggest_slot_layout(&definition, ToolChangerKind::ManualPause, 4).unwrap();
    assert!(manual.slots.is_empty());
    assert_eq!(suggest_slot_layout(&definition, ToolChangerKind::Carousel, 0), Err(LayoutError::Count));
}
