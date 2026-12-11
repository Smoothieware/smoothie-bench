//! Invariant I6 on a real mill program (plan 12 AR-12): the face-mill and pocket recording of the real
//! firmware replayed through `Simulation` and `MillProcess` gives the same safety warnings, in the same order
//! with the same messages, in Full mode and in Optimized mode while the Optimized stock is coarse.
//!
//! The violation is planted by raising the stock (12 x 12 x 5 mm, placed like the M3 face-and-pocket stock) so
//! that its top is 0.5 mm above the tool tip at the start: the first rapid (`G0 X-4 Y-5`, 3 s after `M3`, while
//! the spindle is still spinning up) then moves through material, which raises `MILL_SPINDLE_NOT_AT_SPEED` at
//! that rapid. With the top 0.04 mm under the tip (a near miss far below the coarse ray spacing) the rapid is
//! clear, the plunge falls beside the stock, and the spindle is at speed when the tool first meets material: no
//! such warning. The warning is raised only when the exact collision query (`sweep_overlaps`) finds material, so
//! it tells the placements apart, and each placement must report the same in both modes. The resolution manager
//! never ticks during the replay (events are fed directly), so the Optimized cell keeps its coarse creation
//! level for every check (the worst case for screening: every check confirms at level 0 through the
//! confirmation cache); the test asserts it.
#[path = "support/mill_replay.rs"]
mod mill_replay;

use mill_replay::{events, not_at_speed, run};

#[test]
fn warnings_equal_in_full_and_optimized_with_a_planted_collision_and_a_near_miss() {
    let events = events();
    let full_hit = run(&events, "full", 0.5, 4);
    let full_miss = run(&events, "full", -0.04, 4);
    println!("full, planted: {:?}\nfull, near miss: {:?}", full_hit.warnings, full_miss.warnings);
    assert_eq!(full_hit.levels, (vec![0], vec![0]));
    assert_eq!(not_at_speed(&full_hit).len(), 1, "the planted rapid through material is reported");
    assert!(not_at_speed(&full_miss).is_empty(), "the near miss is not reported");
    for (top, full) in [(0.5, &full_hit), (-0.04, &full_miss)] {
        let optimized = run(&events, "optimized", top, 4);
        println!("top {top} mm: full {:?}, optimized {:?}", full.wall, optimized.wall);
        assert!(
            optimized.levels.0.iter().chain(&optimized.levels.1).all(|l| *l > 0),
            "the Optimized cell is coarse during the replay: {:?}",
            optimized.levels
        );
        assert_eq!(optimized.warnings, full.warnings, "top {top} mm: same warnings, order and messages");
    }
}
