//! The closed-form block end against a literal port of `Planner::prepare` + `StepTicker::step_tick`.

use super::{block_ticks, segments, tick_info, FPSCALE};
use crate::motion::planner::{calculate_trapezoid, Block};

const FREQUENCY: u32 = 200_000;

/// A block of `steps` (leading actuator first) over `mm` at `speed` mm/s, `accel` mm/s², planned between `entry`
/// and `exit` mm/s.
fn block(steps: [i64; 6], mm: f32, speed: f32, accel: f32, entry: f32, exit: f32) -> Block {
    let sec = steps.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0);
    let mut b = Block {
        steps,
        backlash: [0; 6],
        steps_event_count: u32::try_from(sec).unwrap(),
        millimeters: mm,
        nominal_speed: speed,
        nominal_rate: sec as f32 * speed / mm,
        acceleration: accel,
        primary_axis: true,
        max_entry_speed: entry,
        entry_speed: entry,
        exit_speed: exit,
        nominal_length_flag: false,
        recalculate_flag: false,
        is_ticking: false,
        initial_rate: 0.0,
        maximum_rate: 0.0,
        final_rate: 0.0,
        accelerate_until: 0,
        decelerate_after: 0,
        total_move_ticks: 0,
        tag: 0,
    };
    calculate_trapezoid(&mut b, entry, exit, FREQUENCY as f32);
    b
}

/// Tick-by-tick `step_tick` (no external stops): ticks until no motor moves.
fn simulate(b: &Block) -> u64 {
    struct Motor {
        to_move: u32,
        count: u32,
        rate: i64,
        counter: i64,
        change: i64,
        next_event: u32,
        info: super::TickInfo,
    }
    let mut motors: Vec<Motor> = b
        .steps
        .iter()
        .filter(|s| **s != 0)
        .map(|s| {
            let steps = u32::try_from(s.unsigned_abs()).unwrap();
            let info = tick_info(b, steps, FREQUENCY);
            let next_event = if b.accelerate_until != 0 {
                b.accelerate_until
            } else if b.decelerate_after == 0 || b.decelerate_after == b.total_move_ticks {
                b.total_move_ticks + 1
            } else {
                b.decelerate_after
            };
            Motor {
                to_move: steps,
                count: 0,
                rate: info.rate,
                counter: 0,
                change: info.acceleration_change,
                next_event,
                info,
            }
        })
        .collect();
    let mut tick: u32 = 0;
    loop {
        let mut moving = false;
        for m in &mut motors {
            if m.to_move == 0 {
                continue;
            }
            m.rate += m.change;
            if tick == m.next_event {
                if tick == b.accelerate_until {
                    m.change = 0;
                    if b.decelerate_after < b.total_move_ticks {
                        m.next_event = b.decelerate_after;
                        if tick != b.decelerate_after {
                            m.rate = m.info.plateau_rate;
                        }
                    }
                }
                if tick == b.decelerate_after {
                    m.change = m.info.deceleration_change;
                }
            }
            if m.rate <= 0 {
                m.counter = FPSCALE;
                m.rate = 0;
            }
            m.counter += m.rate;
            if m.counter >= FPSCALE {
                m.counter -= FPSCALE;
                m.count += 1;
                if m.count == m.to_move {
                    m.to_move = 0;
                }
            }
            if m.to_move != 0 {
                moving = true;
            }
        }
        tick += 1;
        if !moving {
            return u64::from(tick);
        }
        assert!(tick < 50_000_000, "runaway simulation");
    }
}

#[test]
fn closed_form_matches_tick_simulation() {
    let mut seed: u64 = 0x5eed;
    let mut next = |range: f32| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (seed >> 40) as f32 / (1u64 << 24) as f32 * range
    };
    let mut checked = 0;
    for _ in 0..300 {
        let mm = 0.05 + next(40.0);
        let speed = 1.0 + next(150.0);
        let accel = 10.0 + next(3000.0);
        let lead = (mm * 80.0).round().max(1.0) as i64;
        let minor = (lead as f32 * next(1.0)).round() as i64;
        let third = -((lead as f32 * next(1.0)).round() as i64);
        let entry = next(speed);
        let exit = next(speed);
        let b = block([lead, minor, third, 0, 0, 0], mm, speed, accel, entry, exit);
        if b.total_move_ticks == 0 {
            continue;
        }
        assert_eq!(block_ticks(&b, FREQUENCY), Some(simulate(&b)), "{b:?}");
        checked += 1;
    }
    assert!(checked > 250, "only {checked} blocks checked");
}

#[test]
fn raster_row_ends_before_total_move_ticks() {
    // 20 mm at 50 mm/s, 100 mm/s², from and to rest: the last step comes before the planned end.
    let b = block([1600, 0, 0, 0, 0, 0], 20.0, 50.0, 100.0, 0.0, 0.0);
    let ticks = block_ticks(&b, FREQUENCY).unwrap();
    assert_eq!(ticks, simulate(&b));
    assert!(ticks < u64::from(b.total_move_ticks), "{ticks} vs {}", b.total_move_ticks);
    assert!(!segments(&b, tick_info(&b, 1600, FREQUENCY)).is_empty());
}
