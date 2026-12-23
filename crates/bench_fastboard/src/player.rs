//! The SD job player (`Player.cpp`): `play`, `m23`/`m32`, M21, M24-M27, `progress`, `abort`, `suspend`/`resume`
//! (M600/M601) and `Done printing file`.
//!
//! The firmware's player thread feeds one line at a time into the same command queue as the consoles, with its
//! output discarded; here the command loop takes the next file line whenever no console line is waiting.
//! Times are board (simulated) time.
use std::fmt::Write as _;
use std::fs::File;
use std::io::{BufRead, BufReader};

use crate::engine::{Ctx, Reply, Source};
use crate::gcode::{CommandLetter, Gcode};
use crate::modules::Handled;
use crate::net::ConsoleId;

/// Longest line the firmware reads (`fgets(buf, 130)` keeps 128 characters plus `\n`).
const MAX_LINE: usize = 129;

/// The state saved by `suspend`.
#[derive(Debug, Clone)]
struct Suspended {
    /// `suspend_part2` has run (until then only `suspended` is set).
    saved: bool,
    /// Temperature controls switched off by the suspend and their targets (`saved_temperatures`).
    temperatures: Vec<(usize, f32)>,
    /// An SD print was playing (`was_playing_file`).
    was_playing: bool,
    /// `suspend l|h`, M600.1: leave the heaters on (`override_leave_heaters_on`).
    leave_heaters_on: bool,
}

/// The player.
#[derive(Debug, Default)]
#[allow(clippy::struct_excessive_bools, reason = "mirrors the firmware Player flags")]
pub struct Player {
    file: Option<BufReader<File>>,
    filename: String,
    size: Option<u64>,
    played: u64,
    paused: bool,
    started_us: u64,
    reply_to: Option<ConsoleId>,
    echo_to: Option<ConsoleId>,
    timed: bool,
    done: Option<ConsoleId>,
    done_timed: bool,
    suspended: Option<Suspended>,
    /// `suspend_loops`: idle command-loop passes (100 ms without a line each) left before `suspend_part2`.
    suspend_loops: u8,
    /// `[player] leave_heaters_on_suspend`.
    leave_heaters_on: bool,
    /// X Y Z in the WCS saved by the last completed suspend (`saved_position`, zero until then).
    saved_position: [f32; 3],

    /// `[player] after_suspend_gcode` (`_` replaced by spaces).
    after_suspend_gcode: String,
    /// `[player] before_resume_gcode`.
    before_resume_gcode: String,
}

impl Player {
    /// `Player::configure`: the suspend and resume options of `[player]`.
    pub fn configure(cfg: &crate::cfg::Cfg) -> Self {
        let keys = cfg.section("player");
        Self {
            leave_heaters_on: crate::cfg::boolean(&keys, "leave_heaters_on_suspend", false),
            after_suspend_gcode: crate::cfg::string(&keys, "after_suspend_gcode", "").replace('_', " "),
            before_resume_gcode: crate::cfg::string(&keys, "before_resume_gcode", "").replace('_', " "),
            ..Self::default()
        }
    }

    /// A suspend waits for the command loop to be idle to finish (`in_command_ctx(idle)`).
    pub fn suspend_pending(&self) -> bool {
        self.suspended.is_some() && self.suspend_loops > 0
    }

    /// One idle pass of the command loop (`in_command_ctx(true)`): true when `suspend_part2` is due.
    pub fn idle_pass(&mut self) -> bool {
        if !self.suspend_pending() {
            return false;
        }
        self.suspend_loops -= 1;
        self.suspend_loops == 0
    }

    /// The command loop should take a line (or deliver `Done printing file`).
    pub fn wants_line(&self, blocked: bool) -> bool {
        self.done.is_some() || (self.file.is_some() && !self.paused && !blocked)
    }

    /// A file is open (playing or paused).
    pub fn is_playing(&self) -> bool {
        self.file.is_some()
    }

    /// Next line to dispatch; `None` at the end of the file (then `take_done` has the message).
    pub fn next_line(&mut self) -> Option<String> {
        loop {
            let reader = self.file.as_mut()?;
            let mut bytes = Vec::new();
            match reader.read_until(b'\n', &mut bytes) {
                Ok(0) | Err(_) => {
                    self.finish();
                    return None;
                }
                Ok(n) => self.played += n as u64,
            }
            if bytes == b"\n" {
                continue;
            }
            if bytes.len() > MAX_LINE {
                continue;
            }
            // Firmware quirk: the last character is always dropped, `\n` or not.
            bytes.pop();
            return Some(String::from_utf8_lossy(&bytes).into_owned());
        }
    }

    /// The console that should see each played line (`play -v`).
    pub fn echo_target(&self) -> Option<ConsoleId> {
        self.echo_to
    }

    /// `Done printing file\n` (and the stop time) for the reply console, once.
    pub fn take_done(&mut self, now_us: u64) -> Option<(ConsoleId, String)> {
        let console = self.done.take()?;
        let mut text = String::from("Done printing file\n");
        if self.done_timed {
            let _ = writeln!(text, "Print stopped at: {}", stamp(now_us));
        }
        Some((console, text))
    }

    fn finish(&mut self) {
        self.file = None;
        self.filename.clear();
        self.size = None;
        self.played = 0;
        self.paused = false;
        self.echo_to = None;
        if let Some(console) = self.reply_to.take() {
            self.done = Some(console);
            self.done_timed = self.timed;
        }
        self.timed = false;
    }

    /// HALT stops the job (the firmware still prints `Done printing file`).
    pub fn on_halt(&mut self) {
        if self.file.is_some() {
            self.finish();
        }
    }

    /// `|SD:<elapsed s>,<percent>` while playing.
    pub fn progress(&self, now_us: u64) -> Option<(u64, u8)> {
        self.file.as_ref()?;
        let elapsed = now_us.saturating_sub(self.started_us) / 1_000_000;
        let percent = self.size.filter(|s| *s > 0).map_or(0, |s| (self.played * 100 / s).min(100) as u8);
        Some((elapsed, percent))
    }

    fn open(&mut self, path: &std::path::Path, name: &str, now_us: u64) -> Result<Option<u64>, ()> {
        let file = File::open(path).map_err(|_| ())?;
        let size = file.metadata().ok().map(|m| m.len());
        self.file = Some(BufReader::new(file));
        name.clone_into(&mut self.filename);
        self.size = size;
        self.played = 0;
        self.started_us = now_us;
        self.done = None;
        Ok(size)
    }

    fn progress_text(&self, now_us: u64, bytes: bool) -> String {
        if self.file.is_none() {
            return if self.suspended.is_some() { "Suspended\n" } else { "Not currently playing\n" }
                .to_owned();
        }
        let size = self.size.unwrap_or(0);
        if bytes || self.paused {
            if self.paused && !bytes {
                return format!("SD print is paused at {}/{size}\n", self.played);
            }
            return format!("SD printing byte {}/{size}\n", self.played);
        }
        let Some(size) = self.size.filter(|s| *s > 0) else { return "File size is unknown\n".to_owned() };
        let elapsed = now_us.saturating_sub(self.started_us) / 1_000_000;
        let percent = self.played * 100 / size;
        let mut text = format!(
            "file: {}, {:5.1} % complete, elapsed time: {}",
            self.filename,
            percent as f64,
            hms(elapsed)
        );
        if elapsed > 10 && self.played > 0 {
            let rate = self.played as f64 / elapsed as f64;
            let _ = write!(text, ", est time: {}", hms(((size - self.played) as f64 / rate) as u64));
        }
        text.push('\n');
        text
    }
}

fn hms(secs: u64) -> String {
    format!("{:02}:{:02}:{:02}", secs / 3600, secs % 3600 / 60, secs % 60)
}

fn stamp(now_us: u64) -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let _ = now_us;
    crate::engine::shell::format_date(secs)
}

fn console_of(source: Source) -> Option<ConsoleId> {
    match source {
        Source::Console(id) => Some(id),
        _ => None,
    }
}

/// Player shell commands; `Some(true)` when handled (the caller sends `ok`).
pub async fn handle_command(
    ctx: &Ctx,
    source: Source,
    cmd: &str,
    args: &str,
    reply: &mut Reply,
) -> Option<bool> {
    match cmd {
        "play" => {
            play(ctx, source, args, reply);
            Some(true)
        }
        "m23" | "m32" => {
            let name = args.trim();
            let path = ctx.with(|b| b.sd.resolve(&format!("/sd/{name}")));
            let opened = ctx.with(|b| {
                if b.player.is_playing() {
                    return Err(());
                }
                let now = b.io.now_us;
                let path = path.ok_or(())?;
                b.player.open(&path, &format!("/sd/{name}"), now)
            });
            match opened {
                Err(()) => reply.print(format!("file.open failed: {name}\n")),
                Ok(size) if cmd == "m23" => {
                    ctx.with(|b| b.player.paused = true);
                    reply.print(format!("File opened:{name} Size:{}\nFile selected\n", size.unwrap_or(0)));
                }
                Ok(_) => ctx.with(|b| b.player.paused = false),
            }
            Some(true)
        }
        "progress" => {
            let text = ctx.with(|b| b.player.progress_text(b.io.now_us, args.trim() == "-b"));
            reply.print(text);
            Some(true)
        }
        "abort" => {
            abort(ctx, !args.trim().is_empty(), reply);
            Some(true)
        }
        "suspend" => {
            suspend(ctx, args, reply);
            Some(true)
        }
        "resume" => {
            resume(ctx, reply).await;
            Some(true)
        }
        _ => None,
    }
}

fn play(ctx: &Ctx, source: Source, args: &str, reply: &mut Reply) {
    let (path, options) = match args.find(" -") {
        Some(i) => (args[..i].trim(), &args[i..]),
        None => (args.trim(), ""),
    };
    let verbose = options.contains("-v");
    let paused = options.contains("-p");
    let timed = options.contains("-t");
    let text = ctx.with(|b| {
        if b.player.is_playing() {
            return "Currently printing, abort print first\n".to_owned();
        }
        let now = b.io.now_us;
        let Some(resolved) = b.sd.resolve(path) else { return format!("File not found: {path}\n") };
        match b.player.open(&resolved, path, now) {
            Err(()) => format!("File not found: {path}\n"),
            Ok(size) => {
                b.player.paused = paused;
                b.player.timed = timed;
                b.player.echo_to = if verbose { console_of(source) } else { None };
                if timed {
                    b.player.reply_to = console_of(source);
                }
                let mut text = match size {
                    Some(size) => format!("Playing {path}\n  File size {size}\n"),
                    None => format!("Playing {path}\nWARNING - Could not get file size\n"),
                };
                if timed {
                    let _ = writeln!(text, "  Print started at: {}", stamp(now));
                }
                text
            }
        }
    });
    reply.print(text);
}

fn abort(ctx: &Ctx, quiet: bool, reply: &mut Reply) {
    let text = ctx.with(|b| {
        let mut text = String::new();
        if b.player.suspended.take().is_some() {
            b.robot.pop_state();
            text.push_str("Suspend cleared\n");
        }
        if !b.player.is_playing() {
            if text.is_empty() {
                text.push_str("Not currently playing\n");
            }
            return text;
        }
        b.player.finish();
        b.motion.stop_now();
        b.robot.clear_tags();
        if !quiet {
            text.push_str("Please wait for abort to complete. Turn any heaters off manually\n");
        }
        text
    });
    reply.print(text);
}

/// `Player::suspend_command`: pauses an SD print or asks the hosts to pause; the rest (`suspend_part2`) runs
/// when the command loop is idle.
fn suspend(ctx: &Ctx, args: &str, reply: &mut Reply) {
    if ctx.with(|b| b.player.suspended.is_some()) {
        reply.print("Already suspended\n");
        return;
    }
    reply.print("// Suspending print, waiting for queue to empty...\n");
    ctx.with(|b| {
        let was_playing = b.player.is_playing() && !b.player.paused;
        if was_playing {
            b.player.paused = true;
        } else {
            b.broadcast("// action:pause\n");
        }
        b.player.suspended = Some(Suspended {
            saved: false,
            temperatures: Vec::new(),
            was_playing,
            leave_heaters_on: args == "l" || args == "h",
        });
        b.player.suspend_loops = 2;
    });
}

/// `Player::suspend_part2` (output to the USB/UART consoles only): waits for the queue, saves the WCS position,
/// the extruders and the G-code state (M120), switches the heaters off unless told not to, runs
/// `after_suspend_gcode`.
pub async fn suspend_part2(ctx: &Ctx) {
    ctx.with(|b| {
        b.player.suspend_loops = 0;
        b.broadcast("// Waiting for queue to empty (Host must stop sending)...\n");
    });
    ctx.wait_idle().await;
    let after = ctx.with(|b| {
        if b.halted {
            b.broadcast("Suspend aborted by kill\n");
            b.player.suspended = None;
            return None;
        }
        b.broadcast("// Saving current state...\n");
        let m = b.motion.milestone();
        #[allow(clippy::cast_possible_truncation)]
        let mcs = [m[0] as f32, m[1] as f32, m[2] as f32];
        let position = b.robot.mcs_to_wcs(mcs);
        b.modules.extruders.save_state(&b.motion);
        b.player.saved_position = position;
        b.robot.push_state();
        let keep =
            b.player.leave_heaters_on || b.player.suspended.as_ref().is_some_and(|s| s.leave_heaters_on);
        let temperatures = if keep { Vec::new() } else { b.modules.temperatures.suspend_heaters(&mut b.io) };
        if let Some(s) = b.player.suspended.as_mut() {
            s.saved = true;
            s.temperatures = temperatures;
        }
        Some(b.player.after_suspend_gcode.clone())
    });
    let Some(after) = after else { return };
    if !after.is_empty() {
        let mut null = Reply::new(crate::engine::Sink::Null);
        Box::pin(crate::engine::dispatch::dispatch_line(ctx, Source::Internal, &after, &mut null)).await;
    }
    ctx.with(|b| b.broadcast("// Print Suspended, enter resume to continue printing\n"));
}

/// `Player::resume_command`: heaters back to their targets (waiting, with a report every second), optional
/// `before_resume_gcode`, G-code state (M121), the saved WCS position by G0 in absolute mode, the extruders, then
/// the SD print or the hosts resume.
async fn resume(ctx: &Ctx, reply: &mut Reply) {
    let Some(saved) = ctx.with(|b| b.player.suspended.clone()) else {
        reply.print("Not suspended\n");
        return;
    };
    reply.print("// resuming print...\n");
    if !saved.temperatures.is_empty() {
        ctx.with(|b| {
            for (i, t) in &saved.temperatures {
                b.modules.temperatures.set_target(*i, &mut b.io, *t);
            }
        });
        reply.print("// Waiting for heaters...\n");
        let mut count = 0_u32;
        loop {
            ctx.sleep_us(100_000, false).await;
            let timeup = count.is_multiple_of(10);
            count += 1;
            let (wait, line, halted) = ctx.with(|b| {
                let mut wait = false;
                let mut line = String::new();
                for (i, t) in &saved.temperatures {
                    if let Some((designator, current, target, pwm)) = b.modules.temperatures.current(*i) {
                        if timeup {
                            let _ = write!(
                                line,
                                "{designator}:{} /{} @{pwm} ",
                                crate::modules::temperature::f31(current),
                                crate::modules::temperature::f31(target)
                            );
                        }
                        wait = wait || current < *t;
                    }
                }
                (wait, line, b.halted)
            });
            reply.print(line);
            if timeup {
                reply.print("\n");
            }
            if halted {
                ctx.with(|b| {
                    if b.player.suspended.take().is_some() {
                        reply.print("Resume aborted by kill\n");
                        b.robot.pop_state();
                    }
                });
                return;
            }
            if !wait {
                break;
            }
        }
    }
    let before = ctx.with(|b| {
        b.player.suspended = None;
        if b.halted {
            reply.print("Resume aborted by kill\n");
            b.robot.pop_state();
            return None;
        }
        Some(b.player.before_resume_gcode.clone())
    });
    let Some(before) = before else { return };
    if !before.is_empty() {
        reply.print("// Executing before resume gcode...\n");
        let mut null = Reply::new(crate::engine::Sink::Null);
        Box::pin(crate::engine::dispatch::dispatch_line(ctx, Source::Internal, &before, &mut null)).await;
        ctx.wait_idle().await;
    }
    reply.print("// Restoring saved XYZ positions and state...\n");
    let abs_mode = ctx.with(|b| {
        b.robot.pop_state();
        let abs_mode = b.robot.absolute;
        b.robot.absolute = true;
        abs_mode
    });
    let mut gc = Gcode {
        letter: CommandLetter::G,
        code: 0,
        subcode: 0,
        args: smallvec::SmallVec::new(),
        tool_word: false,
    };
    let p = ctx.with(|b| b.player.saved_position);
    gc.args.extend([('X', p[0]), ('Y', p[1]), ('Z', p[2])]);
    let mut null = Reply::new(crate::engine::Sink::Null);
    Box::pin(crate::engine::dispatch::dispatch_gcode(ctx, Source::Internal, &gc, &mut null, false)).await;
    ctx.wait_idle().await;
    ctx.with(|b| {
        b.robot.absolute = abs_mode;
        b.modules.extruders.restore_state(&mut b.motion);
        if b.halted {
            reply.print("Resume aborted by kill\n");
            return;
        }
        reply.print("// Resuming print\n");
        if saved.was_playing {
            b.player.paused = false;
        } else {
            b.broadcast("// action:resume\n");
        }
    });
}

/// Player G/M codes: M21, M24-M27, M600/M601, and G28's suspend cancel.
pub async fn handle_gcode(ctx: &Ctx, source: Source, gc: &Gcode, reply: &mut Reply) -> Handled {
    if gc.letter == CommandLetter::G {
        if gc.code == 28 && ctx.with(|b| b.player.suspended.take().is_some()) {
            ctx.with(|b| b.robot.pop_state());
            reply.print("//Suspend cancelled due to homing cycle\n");
        }
        return Ok(false);
    }
    if gc.letter != CommandLetter::M {
        return Ok(false);
    }
    match gc.code {
        21 => reply.print("SD card ok\n"),
        24 => ctx.with(|b| {
            if b.player.is_playing() {
                b.player.paused = false;
                b.player.reply_to = console_of(source);
            }
        }),
        25 => ctx.with(|b| {
            if b.player.is_playing() {
                b.player.paused = true;
            }
        }),
        26 => {
            let restart = ctx.with(|b| {
                if !b.player.is_playing() {
                    return None;
                }
                let name = b.player.filename.clone();
                let path = b.sd.resolve(&name)?;
                b.player.file = None;
                Some((path, name))
            });
            match restart {
                None => reply.print("No file loaded\n"),
                Some((path, name)) => ctx.with(|b| {
                    let now = b.io.now_us;
                    let _ = b.player.open(&path, &name, now);
                }),
            }
        }
        27 => {
            let text = ctx.with(|b| b.player.progress_text(b.io.now_us, true));
            reply.print(text);
        }
        600 => suspend(ctx, if gc.subcode == 1 { "l" } else { "" }, reply),
        601 => resume(ctx, reply).await,
        _ => return Ok(false),
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::Player;
    use std::io::Write;

    #[test]
    fn reads_lines_like_fgets() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("job.g");
        let mut f = std::fs::File::create(&path).unwrap();
        write!(f, "G1 X1\n\n{}\nG1 X2\nM2", "X".repeat(200)).unwrap();
        let mut p = Player::default();
        p.open(&path, "/sd/job.g", 0).unwrap();
        assert_eq!(p.next_line().as_deref(), Some("G1 X1"));
        assert_eq!(p.next_line().as_deref(), Some("G1 X2"));
        assert_eq!(p.next_line().as_deref(), Some("M"));
        assert_eq!(p.next_line(), None);
        assert!(!p.is_playing());
    }
}
