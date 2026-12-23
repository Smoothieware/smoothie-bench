//! Shell commands (`CommandShell.cpp` and the Player/module commands): lower-case first letter or `$`.
//! Hardware-only commands are refused as unsupported (`error:Unsupported command`) and logged once with the
//! `fastboard.unsupported_command` warning code.
use super::{dispatch, jog, Board, Ctx, Reply, Source};
use crate::{cfg, modules, robot};
use std::fmt::Write as _;

/// `__GITVERSIONSTRING__` of the bench host firmware build.
pub const VERSION: &str = "native-experimental";
/// `__DATE__ " " __TIME__` with `SOURCE_DATE_EPOCH=0`.
pub const BUILD_DATE: &str = "Jan  1 1970 00:00:00";
/// `get_mcu()` of the bench host build.
pub const MCU: &str = "Smoothie V2 native simulator (synthetic identity)";

/// Commands that only make sense on the hardware board.
const HARDWARE: [&str; 11] =
    ["break", "dfu", "flash", "qspi", "msc", "reset", "ed", "ry", "update", "rpm", "thermistors"];

/// Shell commands every board registers (`help` adds the module ones), in `std::map` order.
const COMMANDS: [&str; 52] = [
    "$#",
    "$G",
    "$H",
    "$I",
    "$J",
    "$P",
    "$S",
    "abort",
    "break",
    "cat",
    "cd",
    "config-get",
    "config-set",
    "cp",
    "date",
    "dfu",
    "dl",
    "echo",
    "ed",
    "flash",
    "get",
    "gpio",
    "help",
    "le",
    "load",
    "ls",
    "m23",
    "m32",
    "md5sum",
    "mem",
    "mkdir",
    "modules",
    "msc",
    "mv",
    "net",
    "ntp",
    "o",
    "play",
    "progress",
    "qspi",
    "reset",
    "resume",
    "rm",
    "ry",
    "setregs",
    "suspend",
    "switch",
    "test",
    "truncate",
    "update",
    "version",
    "wget",
];

/// Splits `cmd rest` at the first space (`stringutils::get_command_arguments`).
pub fn split_command(line: &str) -> (&str, &str) {
    match line.split_once(' ') {
        Some((cmd, rest)) => (cmd, rest),
        None => (line, ""),
    }
}

/// `HELP(m)`: the text a registered command prints for `cmd -h` before doing anything else (the SD, switch,
/// temperature and laser commands answer it in their own modules; the staged refusals ignore it).
fn help_text(cmd: &str) -> Option<&'static str> {
    Some(match cmd {
        "help" => "Show available commands\n",
        "load" => "load named config override file\n",
        "mem" => "show memory allocation and threads\n",
        "gpio" => "set and get gpio pins: use PA1 o[ut]/i[n] [on/off | 1/0] [timeout]\n",
        "modules" => "List all registered modules\n\n",
        "get" => "get pos|wcs|state|status|temp|volts|fk|ik\n",
        "$#" => "show grbl $ command\n",
        "$J" => "instant jog: $J [-c] [-r] X0.01 [Y1] [Z1] [S0.5|F300] - axis can be XYZABCE, optional speed (Snnn) is scale of max_rate. -c turns on continuous jog mode, -r returns ok when done\n",
        "version" => "version - print version\n",
        "config-get" => "config-get \"section name\"\n",
        "config-set" => "config-set \"section name\" key [=] [value]\n",
        "dl" => "dl filename size - fast streaming binary download over USB serial\n",
        "ry" => "ymodem recieve\n",
        "echo" => "echo to consoles: [-n] don't send NL [-1] only send to Aux Uart, everything else gets sent\n",
        "date" => "date [YYMMDDhhmmss] - set or get current date/time\n",
        "ed" => "ed infile outfile - the ecce line editor\n",
        "o" => "manage subroutines - o 100 [sub|endsub|call|list|save]\n",
        "le" => "Enter line editor mode, exit with control-D (turn local echo off)\n",
        "setregs" => "setregs 0 00204,981C0,A0000,C000E,E0060\n",
        "net" => "net - show network status, -n also shows netstat, -k shuts down network\n",
        "wget" => "wget url [outfn] - fetch a url and save to outfn or print the contents\n",
        "ntp" => "ntp - set current date/time from NTP\n",
        "m23" => "M23 - select file\n",
        "m32" => "M32 - select file and start print\n",
        "play" => "play file [-v] [-p] [-t]\n",
        "progress" => "Display progress of sdcard print\n",
        "abort" => "abort playing file\n",
        "suspend" => "suspend operation l parameter will leave heaters on\n",
        "resume" => "Resume a suspended operation\n",
        _ => return None,
    })
}

/// CommandShell checks these conditions before capturing input. The bench console never has USB transport.
fn transfer_refusal(b: &Board, source: Source, cmd: &str, args: &str) -> Option<&'static str> {
    let mut words = args.split_ascii_whitespace();
    let input = words.next();
    let output = words.next();
    let busy = !b.motion.is_idle() || b.modules.temperatures.heaters_on();
    let editing = matches!(source, Source::Console(id) if b.consoles.get(&id).is_some_and(|c| c.editor.is_some()));
    match cmd {
        "dl" if output.is_none() => Some("FAIL - Usage dl filename size\n"),
        "dl" if busy => Some("FAIL - download not allowed while printing or heaters are on\n"),
        "dl" => Some("FAIL - download only allowed over USB\n"),
        "ry" if busy => Some("FAIL - ymodem not allowed while printing or heaters are on\n"),
        "ed" if busy => Some("FAIL - ed not allowed while printing or heaters are on\n"),
        "ry" if editing => Some("Something is already capturing input, exiting ymodem\n"),
        "ed" if editing => Some("Something is already capturing input exiting ed\n"),
        "ed" if output.is_none() || input == output => Some("Need unique input file and output file\n"),
        "ed" if output.and_then(|path| b.sd.resolve(path)).is_some_and(|path| path.exists()) => {
            Some("destination file already exists\n")
        }
        _ => None,
    }
}

/// `Dispatcher::dispatch(line, os)`: `true` when a handler took it.
pub async fn dispatch_command(ctx: &Ctx, source: Source, line: &str, reply: &mut Reply) -> bool {
    let (cmd, args) = split_command(line);
    if args == "-h" {
        if let Some(text) = help_text(cmd) {
            reply.print(text);
            return true;
        }
    }
    match cmd {
        "rpm" if ctx.with(|b| b.io.channel.encoder.is_some()) => {
            let rpm = ctx.with(|b| b.io.channel.encoder.map_or(0.0, |sample| sample.3));
            reply.print(format!("{rpm:.1}\n"));
            true
        }
        "le" => {
            let Source::Console(id) = source else { return false };
            ctx.with(|b| {
                let Some(state) = b.consoles.get_mut(&id) else { return false };
                if state.editor.is_some() {
                    reply.print("Something is already capturing input, exiting line edit mode\n");
                } else {
                    state.editor = Some(Default::default());
                    reply.print("Entering line edit mode, control-D to exit\n");
                }
                true
            })
        }
        "dl" | "ed" | "ry" => {
            if let Some(reason) = ctx.with(|b| transfer_refusal(b, source, cmd, args)) {
                reply.no_response = cmd != "ry";
                reply.print(reason);
                return true;
            }
            if let ("ed", Source::Console(id)) = (cmd, source) {
                reply.no_response = true;
                super::file_editor::edit(ctx, id, args, reply).await;
                return true;
            }
            if let ("ry", Source::Console(id)) = (cmd, source) {
                super::ymodem::receive(ctx, id, args.is_empty(), reply).await;
                return true;
            }
            other(ctx, source, cmd, args, reply).await
        }
        // The bench's firmware staging replaces these embedded-only commands (and `update`) with a refusal that
        // ignores its arguments, `-h` included (`stage_v2_command_safety.py`, `stage_v2_network.py`).
        "break" | "reset" | "flash" | "dfu" | "qspi" | "msc" => {
            reply.print(format!("ERROR: {cmd} is unsupported by the host simulator\n"));
            true
        }
        "net" => {
            super::net_cmds::net(ctx, args, reply);
            true
        }
        "ntp" => {
            super::net_cmds::ntp(reply);
            true
        }
        "wget" => {
            super::net_cmds::wget(args, reply);
            true
        }
        "test" => {
            super::test_cmd::test(ctx, args, reply).await;
            true
        }
        "gpio" => {
            super::test_cmd::gpio(ctx, args, reply).await;
            true
        }
        "setregs" => {
            super::test_cmd::setregs(ctx, args, reply);
            true
        }
        "o" => {
            super::subroutines::command(ctx, source, args, reply).await;
            true
        }
        "update" => {
            reply.print("ERROR: firmware update is unsupported by the host simulator\n");
            true
        }
        "help" => {
            let mut text = String::new();
            ctx.with(|b| {
                for c in help_commands(b) {
                    text.push_str(c);
                    text.push('\n');
                }
            });
            text.push_str("\nuse cmd -h to get help on that command\n");
            reply.print(text);
            true
        }
        "version" => {
            ctx.with(|b| reply.print(version(b)));
            reply.no_response = true;
            true
        }
        "mem" => {
            reply.print(
                "\n\nfree sbrk memory= 0, Total free= 0\nmalloc:      total       used       free    largest\nMem:             0          0          0          0\nDTCMRAM: 0 used, 0 bytes free\nSRAM_1: 0 used, 0 bytes free\n",
            );
            reply.no_response = true;
            true
        }
        "modules" => {
            reply.no_response = true;
            ctx.with(|b| reply.print(module_names(b)));
            true
        }
        "config-get" => {
            config_get(args, reply);
            true
        }
        "config-set" => {
            reply.no_response = true;
            reply.print(super::config_set::run(args));
            true
        }
        "echo" => {
            let text = args.split(' ').filter(|t| *t != "-n" && *t != "-1").collect::<Vec<_>>().join(" ");
            ctx.with(|b| b.broadcast(&format!("echo: {text}\n")));
            true
        }
        "date" => {
            if args.trim().is_empty() {
                let secs = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |d| d.as_secs());
                reply.print(format!("{}\n", format_date(secs)));
            }
            true
        }
        "load" => {
            let name = args.trim();
            if name.is_empty() {
                reply.print("filename required\n");
            } else {
                let path = ctx.with(|b| b.sd.resolve(name));
                let loaded = match path {
                    Some(p) => dispatch::load_override(ctx, &p.to_string_lossy()).await,
                    None => false,
                };
                reply.print(if loaded {
                    format!("loaded config override file {name}\n")
                } else {
                    format!("failed to load config override file {name}\n")
                });
            }
            true
        }
        "$G" | "$I" => {
            ctx.with(|b| reply.print(robot::report::gcode_state(b)));
            if cmd == "$I" {
                reply.no_response = true;
            }
            true
        }
        "$S" => {
            ctx.with(|b| reply.print(modules::switch_states(b, args)));
            reply.no_response = true;
            true
        }
        "$#" => {
            let verbose = args.split(' ').next().is_some_and(|t| t.contains(['v', 'V']));
            ctx.with(|b| reply.print(robot::report::wcs_dump(b, verbose)));
            true
        }
        "$H" => {
            let grbl = ctx.with(|b| b.grbl);
            let gc = synthetic_gcode(28, if grbl { 2 } else { 0 });
            dispatch::dispatch_gcode(ctx, source, &gc, reply, true).await
        }
        "$P" => {
            let rest: Vec<&str> = args.split(' ').filter(|t| !t.is_empty()).collect();
            let mut inner = "G30 P1 ".to_owned();
            for token in rest {
                inner.push_str(token);
                inner.push(' ');
            }
            Box::pin(dispatch::dispatch_line(ctx, source, &inner, reply)).await;
            true
        }
        "$J" => jog::run(ctx, source, args, reply).await,
        "get" => get(ctx, source, args, reply).await,
        _ => other(ctx, source, cmd, args, reply).await,
    }
}

async fn other(ctx: &Ctx, source: Source, cmd: &str, args: &str, reply: &mut Reply) -> bool {
    if let Some(ok) = crate::player::handle_command(ctx, source, cmd, args, reply).await {
        reply.no_response |= !ok;
        return true;
    }
    if let Some(ok) = modules::handle_command(ctx, cmd, args, reply).await {
        reply.no_response |= !ok;
        return true;
    }
    let output = ctx.with(|b| b.sd.run_command(cmd, args));
    if let Some(output) = output {
        for frame in output.frames {
            reply.print(String::from_utf8_lossy(&frame));
        }
        reply.no_response |= !output.ok;
        return true;
    }
    if HARDWARE.contains(&cmd) {
        ctx.with(|b| b.unsupported(&format!("shell command '{cmd}'")));
    }
    false
}

fn synthetic_gcode(code: u16, subcode: u16) -> crate::gcode::Gcode {
    crate::gcode::Gcode {
        letter: crate::gcode::CommandLetter::G,
        code,
        subcode,
        args: smallvec::SmallVec::new(),
        tool_word: false,
    }
}

/// The three `version` lines.
pub fn version(b: &Board) -> String {
    let khz = cfg::int(&b.cfg.section("system"), "step_frequency", 200_000).max(1) as f64 / 1000.0;
    format!(
        "{MCU} on HOST_EXPERIMENT. board_id: 00\nBuild version: {VERSION}, Build date: {BUILD_DATE}, System Clock: 0MHz, Step Frequency: {khz:.2}KHz\n{} axis, 3 primary axis\n",
        crate::motion::MAX_ACTUATORS
    )
}

/// `Module::print_modules`: the registry groups in name order; a group of named instances lists them after `: `.
fn module_names(b: &Board) -> String {
    let m = &b.modules;
    let mut groups: Vec<(&str, Vec<String>)> =
        vec![("conveyor", vec![]), ("network", vec![]), ("player", vec![]), ("robot", vec![])];
    let single = [
        ("endstops", m.endstops.is_some()),
        ("zprobe", m.zprobe.as_ref().is_some_and(crate::modules::zprobe::ZProbe::is_active)),
        ("laser", m.laser.is_some()),
        ("killbutton", m.kill.is_some()),
    ];
    groups.extend(single.iter().filter(|(_, on)| *on).map(|(name, _)| (*name, vec![])));
    let named = [
        ("switch", m.switches.names()),
        ("temperature control", m.temperatures.names()),
        ("extruder", m.extruders.names().to_vec()),
    ];
    groups.extend(named.into_iter().filter(|(_, names)| !names.is_empty()));
    groups.sort_by(|a, b| a.0.cmp(b.0));
    let mut text = String::new();
    for (group, names) in groups {
        if names.is_empty() {
            let _ = writeln!(text, "{group}");
        } else {
            let _ = writeln!(text, "{group}: {}", names.join(","));
        }
    }
    text
}

/// `THEDISPATCHER->get_commands()`: every registered shell command in `std::map` order.
fn help_commands(b: &Board) -> Vec<&'static str> {
    let mut list: Vec<&'static str> = COMMANDS.to_vec();
    if b.modules.laser.is_some() {
        list.push("fire");
    }
    if !b.modules.temperatures.names().is_empty() {
        list.push("thermistors");
    }
    if b.modules.temperatures.has_model() {
        list.push("sim-thermal");
    }
    list.sort_unstable();
    list
}

/// `config-get "section name"`: the section's keys in name order (no `ok` after a listing or a missing section).
fn config_get(args: &str, reply: &mut Reply) {
    let mut params = args.to_owned();
    let section = super::config_set::shift_parameter(&mut params);
    if section.is_empty() {
        reply.print("Usage: config-get section\n");
        return;
    }
    let Ok(bytes) = std::fs::read("config.ini") else {
        reply.print("Error opening file /sd/config.ini\n");
        return;
    };
    reply.no_response = true;
    let cfg = cfg::Cfg::parse(&bytes);
    if !cfg.has_section(&section) {
        reply.print(format!("No section named {section}\n"));
        return;
    }
    for (key, value) in cfg.section(&section) {
        reply.print(format!("{key} = {value}\n"));
    }
}

async fn get(ctx: &Ctx, source: Source, args: &str, reply: &mut Reply) -> bool {
    let (what, rest) = split_command(args.trim_start());
    match what {
        "pos" => ctx.with(|b| reply.print(robot::report::get_pos(b))),
        "wcs" => ctx.with(|b| reply.print(robot::report::wcs_dump(b, true))),
        "state" => ctx.with(|b| {
            let text = robot::report::gcode_state(b);
            reply.print(format!("{}\n", text.trim_end().trim_start_matches('[').trim_end_matches(']')));
        }),
        "status" => ctx.with(|b| {
            let text = super::status::query_string(b);
            reply.print(format!("{}\n", text.trim_end().trim_start_matches('<').trim_end_matches('>')));
        }),
        "temp" => {
            if modules::handle_command(ctx, "get temp", rest, reply).await.is_none() {
                // The host build reads no ADC3: `read_temp()` is infinity (firmware/host/v2_adc3_unsupported.cpp).
                reply.print("chip temp: inf\n");
            }
        }
        "volts" => reply.print("No voltage monitors configured\n"),
        "fk" | "ik" => get_kinematics(ctx, source, what == "fk", rest, reply).await,
        _ => return false,
    }
    true
}

/// `get fk|ik [-m] x[,y,z]`: forward or inverse kinematics of the arm solution, optionally moving there (MCS,
/// absolute, waiting for idle, G-code state restored).
async fn get_kinematics(ctx: &Ctx, source: Source, forward: bool, rest: &str, reply: &mut Reply) {
    let mut words = rest.split_whitespace();
    let mut list = words.next().unwrap_or("");
    let moving = list == "-m";
    if moving {
        list = words.next().unwrap_or("");
    }
    if list.is_empty() {
        reply.print("error:usage: get [fk|ik] [-m] x[,y,z]\n");
        return;
    }
    let values: Vec<f32> = list.split(',').map(cfg::strtof).collect();
    let x = values[0];
    let y = values.get(1).copied().unwrap_or(x);
    let z = values.get(2).copied().unwrap_or(y);
    let fmt = |n: f32| crate::cfmt::xf(f64::from(n), 6);
    let mut target = [x, y, z];
    if forward {
        let pos = ctx.with(|b| b.motion.arm_forward([x, y, z])).unwrap_or([f32::NAN; 3]);
        reply.print(format!("cartesian= X {}, Y {}, Z {}\n", fmt(pos[0]), fmt(pos[1]), fmt(pos[2])));
        target = pos;
    } else {
        let act = ctx.with(|b| {
            // `LinearDeltaSolution::cartesian_to_actuator` halts on an unreachable point, query or not.
            if let Some(message) = b.motion.arm_inverse_halt([x, y, z]) {
                b.halt();
                b.broadcast(&format!("{message}\n"));
            }
            b.motion.arm_inverse([x, y, z])
        });
        let act = act.unwrap_or([f32::NAN; 3]);
        reply.print(format!("actuator= X {}, Y {}, Z {}\n", fmt(act[0]), fmt(act[1]), fmt(act[2])));
    }
    if moving {
        ctx.with(|b| {
            b.robot.push_state();
            b.robot.absolute = true;
            b.robot.next_mcs = true;
        });
        let mut gc = synthetic_gcode(0, 0);
        gc.args.extend([('X', target[0]), ('Y', target[1]), ('Z', target[2])]);
        Box::pin(dispatch::dispatch_gcode(ctx, source, &gc, reply, true)).await;
        ctx.wait_idle().await;
        ctx.with(|b| b.robot.pop_state());
    }
}

/// `YYYY-MM-DD HH:MM:SS` (UTC) of a Unix time.
pub fn format_date(secs: u64) -> String {
    let days = secs / 86_400;
    let rem = secs % 86_400;
    // Civil-from-days (Howard Hinnant).
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02}", rem / 3600, rem % 3600 / 60, rem % 60)
}
