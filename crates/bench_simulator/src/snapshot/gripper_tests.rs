//! What the snapshot shows for a pick-and-place gripper.

use super::gripper_detail;
use bench_machine::pnp::{PartsState, PlacedPart};
use bench_types::SimTime;

#[test]
fn a_gripper_reports_what_it_holds_and_the_last_release() {
    let mut parts = PartsState::default();
    assert_eq!(gripper_detail("nozzle", &parts), "held=none placed=0");
    parts.held.push(("nozzle".to_owned(), "tape".to_owned()));
    parts.placed.push(PlacedPart {
        feeder_id: "tray".to_owned(),
        position_mm: [1.0, 2.0, 3.0].into(),
        yaw_deg: 90.0,
        at: SimTime(5),
    });
    let wanted = "held=tape placed=1 last=tray@1.000,2.000,3.000 yaw=90.00";
    assert_eq!(gripper_detail("nozzle", &parts), wanted);
}
