//! `TemperatureControl` G-code handlers (`handle_mcode`, `handle_M6`, `handle_autopid`) and the `get temp`
//! console text, with the firmware's exact replies. Every control sees every code, in name order (the
//! dispatcher's handler order), and only the codes it registered.
use std::fmt::Write as _;

use super::control::{Control, UNDEFINED};
use super::thermistor::Options;
use super::Temperatures;
use crate::cfmt;
use crate::engine::{Board, Ctx, Reply};
use crate::gcode::{CommandLetter, Gcode};
use crate::modules::Handled;

/// C `%3.1f`.
pub fn f31(v: f32) -> String {
    if v.is_nan() {
        return "nan".into();
    }
    if v.is_infinite() {
        return if v > 0.0 { "inf".into() } else { "-inf".into() };
    }
    format!("{:3.1}", f64::from(v))
}

/// `get_int_arg`.
fn int_arg(gc: &Gcode, letter: char) -> Option<i32> {
    gc.arg(letter).map(|v| v as i32)
}

/// The codes a control registered.
fn registered(c: &Control, code: u16) -> bool {
    code == 6
        || code == c.get_m_code
        || code == 305
        || (!c.readonly() && [143, 301, 303, 500, c.set_m_code, c.set_and_wait_m_code].contains(&code))
}

/// `M105` fragment: `<designator>:<cur> /<target> @<o> ` (inf shown as -100).
pub fn m105_fragment(c: &Control) -> String {
    let current = if c.last_reading.is_infinite() { -100.0 } else { c.last_reading };
    let target = if c.target <= 0.0 { 0.0 } else { c.target };
    format!("{}:{} /{} @{} ", c.designator, f31(current), f31(target), c.o)
}

/// M109/M190 progress line.
pub fn wait_line(c: &Control) -> String {
    let target = if c.target <= 0.0 { 0.0 } else { c.target };
    format!("{}:{} /{} @{}\n", c.designator, f31(c.last_reading), f31(target), c.o)
}

/// `M301` without S.
pub fn m301_report(c: &Control) -> String {
    format!(
        "{}(S{}): PonM: {} P: {} I: {} D: {} X(I_max):{} max pwm: {} O:{}\n",
        c.designator,
        c.tool_id,
        u8::from(c.ponm),
        cfmt::xg(f64::from(c.p)),
        cfmt::xg(f64::from(c.i / c.dt)),
        cfmt::xg(f64::from(c.d * c.dt)),
        cfmt::xg(f64::from(c.i_max)),
        c.max_pwm(),
        c.o
    )
}

/// The control's `M500` lines.
pub fn m500_text(c: &mut Control) -> String {
    let mut text = format!(
        ";PID settings, i_max, max_pwm, PonM:\nM301 S{} P{:.4} I{:.4} D{:.4} X{:.4} Y{} Z{}\n;Max temperature setting:\nM143 S{} P{:.4}\n",
        c.tool_id,
        f64::from(c.p),
        f64::from(c.i / c.dt),
        f64::from(c.d * c.dt),
        f64::from(c.i_max),
        c.max_pwm(),
        u8::from(c.ponm),
        c.tool_id,
        f64::from(c.max_temp)
    );
    if c.sensor_settings {
        if let Some(options) = c.sensor.options().filter(|o| !o.is_empty()) {
            let _ = write!(text, ";Optional temp sensor specific settings:\nM305 S{}", c.tool_id);
            for (letter, value) in options {
                let _ = write!(text, " {letter}{:.12}", f64::from(value));
            }
            text.push('\n');
        }
    }
    text
}

/// `M305` without S: mode, heater pin, raw sensor dump, options.
fn m305_report(c: &mut Control, adc: u32) -> String {
    let mode = if c.readonly() {
        "Readonly"
    } else if c.bang_bang {
        "Bangbang"
    } else {
        "PID"
    };
    let mut text = format!("{}(S{}): using {mode} - active: {}", c.designator, c.tool_id, u8::from(c.active));
    match &c.heater {
        Some(h) => {
            let _ = writeln!(text, ", {}", h.spec.host_name());
        }
        None => text.push('\n'),
    }
    text.push_str(&c.sensor.raw_text(adc));
    if let Some(options) = c.sensor.options() {
        for (letter, value) in options {
            let _ = writeln!(text, "{}(S{}): {letter} {:.12}", c.designator, c.tool_id, f64::from(value));
        }
    }
    text.push('\n');
    text
}

/// `get temp [name|chip]`.
pub fn get_temp(t: &Temperatures, args: &str) -> String {
    let what = args.split_whitespace().next().unwrap_or("");
    let line = |c: &Control| (cfmt::f(c.last_reading), cfmt::f(if c.target <= 0.0 { 0.0 } else { c.target }));
    match what {
        "" => {
            let mut text = String::new();
            for c in &t.controls {
                let (cur, target) = line(c);
                let _ = writeln!(
                    text,
                    "{}: {} ({}) temp: {cur}/{target} @{}",
                    c.name, c.designator, c.tool_id, c.o
                );
            }
            text.push_str("chip temp: inf\n");
            text
        }
        "chip" => "chip temp: inf\n".into(),
        name => match t.controls.iter().find(|c| c.name == name) {
            Some(c) => {
                let (cur, target) = line(c);
                format!("{name} temp: {cur}/{target} @{}\n", c.o)
            }
            None => format!("{name} is not a known temperature control"),
        },
    }
}

/// Synchronous part of a control's handler; `Wait` asks the async caller to run M104/M109 waits.
enum Step {
    Done(bool),
    SetTemperature,
    /// M303 for this control: run the autotuner (blocks the command thread until it ends).
    Autopid,
}

fn handle_sync(b: &mut Board, index: usize, gc: &Gcode, reply: &mut Reply) -> Step {
    let code = gc.code;
    let adc = {
        let t = &b.modules.temperatures;
        t.controls[index].sensor.channel().map_or(0, |ch| t.adc_of(ch))
    };
    let t = &mut b.modules.temperatures;
    let c = &mut t.controls[index];
    if !registered(c, code) {
        return Step::Done(false);
    }
    if code == 6 {
        let Some(tool) = int_arg(gc, 'T').filter(|_| gc.tool_word) else { return Step::Done(false) };
        if c.tool_id < 250 {
            c.active = tool == i32::from(c.tool_id);
        }
        return Step::Done(true);
    }
    if code == 303 {
        let (designator, name, tool_id) = (c.designator.clone(), c.name.clone(), c.tool_id);
        return match int_arg(gc, 'P') {
            Some(p) if p == i32::from(tool_id) => {
                reply.print(format!(
                    "// Running autopid on ({designator}) {name}, toolid {tool_id}, control X to abort\n"
                ));
                Step::Autopid
            }
            Some(_) => Step::Done(false),
            None => {
                reply.print(format!("To run autopid for ({designator}) {name}, select tool id with P{tool_id}, use control X to abort\n"));
                Step::Done(false)
            }
        };
    }
    if code == c.get_m_code {
        reply.prepend_ok = true;
        reply.append_nl = true;
        reply.print(m105_fragment(c));
        return Step::Done(true);
    }
    let selected = int_arg(gc, 'S') == Some(i32::from(c.tool_id));
    if code == 305 {
        if selected {
            let options: Options = gc.args.iter().filter(|(l, _)| *l != 'S').copied().collect();
            if options.is_empty() {
                c.sensor_settings = false;
            } else if c.sensor.set_options(&options) {
                c.sensor_settings = true;
            } else {
                reply.print(
                    "Unable to properly set sensor settings, make sure you specify all required values\n",
                );
            }
            return Step::Done(true);
        }
        if !gc.has('S') {
            reply.print(m305_report(c, adc));
            return Step::Done(true);
        }
        return Step::Done(false);
    }
    if c.readonly() {
        return Step::Done(false);
    }
    match code {
        143 => {
            if selected {
                match gc.arg('P') {
                    Some(p) => c.max_temp = p,
                    None => reply.print("Nothing set NOTE Usage is M143 S0 P300 where <S> is the hotend index and <P> is the maximum temp to set\n"),
                }
            } else if gc.args.is_empty() {
                reply.print(format!(
                    "Maximum temperature for {}({}) is {}°C\n",
                    c.designator,
                    c.tool_id,
                    cfmt::f(c.max_temp)
                ));
            }
            Step::Done(true)
        }
        301 => {
            if selected {
                if let Some(p) = gc.arg('P') {
                    c.set_p(p);
                }
                if let Some(i) = gc.arg('I') {
                    c.set_i(i);
                }
                if let Some(d) = gc.arg('D') {
                    c.set_d(d);
                }
                if let Some(x) = gc.arg('X') {
                    c.i_max = x;
                }
                if let Some(y) = gc.arg('Y') {
                    t.change(index, &mut b.io, |c| {
                        if let Some(h) = c.heater.as_mut() {
                            h.set_max(y as i32);
                        }
                    });
                }
                if let Some(z) = gc.arg('Z') {
                    t.controls[index].ponm = (z - 1.0).abs() < f32::EPSILON;
                }
            } else if !gc.has('S') {
                reply.print(m301_report(c));
            }
            Step::Done(true)
        }
        500 => {
            reply.print(m500_text(c));
            Step::Done(true)
        }
        _ if (code == c.set_m_code || code == c.set_and_wait_m_code) && gc.has('S') => {
            let selected_t = int_arg(gc, 'T') == Some(i32::from(c.tool_id));
            if c.tool_id >= 250 {
                c.active = true;
            }
            if (c.active && !gc.has('T')) || selected_t {
                Step::SetTemperature
            } else {
                Step::Done(false)
            }
        }
        _ => Step::Done(false),
    }
}

/// Every control's handler for `gc`.
pub async fn handle(ctx: &Ctx, gc: &Gcode, reply: &mut Reply) -> Handled {
    if gc.letter != CommandLetter::M {
        return Ok(false);
    }
    let count = ctx.with(|b| b.modules.temperatures.controls.len());
    let mut handled = false;
    for index in 0..count {
        match ctx.with(|b| handle_sync(b, index, gc, reply)) {
            Step::Done(h) => handled |= h,
            Step::SetTemperature => {
                set_temperature(ctx, index, gc, reply).await;
                handled = true;
            }
            Step::Autopid => {
                super::autopid::run(ctx, index, gc, reply).await;
                handled = true;
            }
        }
    }
    Ok(handled)
}

/// M104/M140 and M109/M190 for the selected control: waits for idle, sets the target, and for the wait code
/// polls every 200 ms until the reading reaches the target (heating only), printing progress about every 1.2 s.
#[allow(clippy::float_cmp)]
async fn set_temperature(ctx: &Ctx, index: usize, gc: &Gcode, reply: &mut Reply) {
    ctx.wait_idle().await;
    let value = gc.arg('S').unwrap_or(0.0);
    let wait = ctx.with(|b| {
        let t = &mut b.modules.temperatures;
        let wait_code = gc.code == t.controls[index].set_and_wait_m_code;
        if value == 0.0 {
            t.change(index, &mut b.io, |c| {
                c.target = UNDEFINED;
                c.heater_off();
            });
            return false;
        }
        t.change(index, &mut b.io, |c| c.set_desired(value));
        wait_code
    });
    if !wait {
        return;
    }
    let unreliable = ctx.with(|b| {
        let t = &b.modules.temperatures;
        let c = &t.controls[index];
        let adc = c.sensor.channel().map_or(0, |ch| t.adc_of(ch));
        let fresh = match &c.sensor {
            super::thermistor::Sensor::Thermistor(th) => th.adc_to_temperature(adc),
            super::thermistor::Sensor::Max31855(m) => m.last(),
            super::thermistor::Sensor::Dummy => -1.0,
        };
        c.last_reading.is_infinite() && fresh.is_infinite()
    });
    if unreliable {
        ctx.with(|b| {
            let designator = b.modules.temperatures.controls[index].designator.clone();
            reply.print(format!("ERROR: Temperature reading is unreliable on {designator} HALT asserted - reset or M999 required\n"));
            b.halt();
        });
        return;
    }
    let mut count = 0;
    while ctx.with(|b| {
        let c = &b.modules.temperatures.controls[index];
        c.last_reading < c.target
    }) {
        ctx.sleep_us(200_000, true).await;
        let (stop, line) = ctx.with(|b| {
            let c = &b.modules.temperatures.controls[index];
            (b.halted || c.target == UNDEFINED, wait_line(c))
        });
        if stop {
            reply.print("Wait on temperature aborted by kill\n");
            break;
        }
        count += 1;
        if count > 5 {
            reply.print(line);
            count = 0;
        }
    }
}
