//! The command coroutine: `command_handler` and `dispatch_line` of `Consoles.cpp`, `Dispatcher::dispatch` for
//! G-codes, and the M500-M503 config-override handling.
use super::{shell, Board, Ctx, Reply, Sink, Source};
use crate::gcode::{self, CommandLetter, Gcode};
use crate::{modules, robot};

/// The firmware's override file (`/sd/config-override`), relative to the SD root (the working directory).
pub const OVERRIDE_FILE: &str = "config-override";
const OVERRIDE_NAME: &str = "/sd/config-override";
/// M-codes accepted while halted.
const ALLOWED_WHEN_HALTED: [u16; 13] = [2, 5, 9, 30, 105, 114, 119, 80, 81, 911, 500, 106, 107];

/// Runs forever: takes the next queued line (consoles first, then the SD player) and dispatches it.
pub async fn command_loop(ctx: Ctx) {
    loop {
        ctx.wait_until(|b| {
            !b.inbox.is_empty()
                || b.player.suspend_pending()
                || b.player.wants_line(b.halted || b.motion.feed_hold())
        })
        .await;
        if ctx.with(|b| b.inbox.is_empty() && b.player.suspend_pending()) {
            if idle_pass(&ctx).await {
                crate::player::suspend_part2(&ctx).await;
            }
            continue;
        }
        let next = ctx.with(|b| {
            if let Some(next) = b.inbox.pop_front() {
                return Some(next);
            }
            if b.halted || b.motion.feed_hold() {
                return None;
            }
            let line = b.player.next_line()?;
            if let Some(console) = b.player.echo_target() {
                b.send_to(Source::Console(console), &format!("{line}\n"));
            }
            Some((Source::Player, line))
        });
        ctx.with(|b| {
            let now = b.io.now_us;
            if let Some((console, text)) = b.player.take_done(now) {
                b.send_to(Source::Console(console), &text);
            }
        });
        let Some((source, mut line)) = next else { continue };
        if let Some(rewritten) = ctx.with(|b| super::subroutines::rewrite(b, source, &line)) {
            line = rewritten;
        }
        let mut reply = Reply::new(ctx.with(|b| b.sink(source)));
        dispatch_line(&ctx, source, &line, &mut reply).await;
        if let Source::Console(id) = source {
            if ctx.with(|b| b.consoles.get(&id).is_some_and(|c| c.editor.is_some())) {
                reply.raw("cmd> ");
            }
        }
        ctx.with(super::status::answer_queries);
    }
}

/// `receive_message_queue` timing out after 100 ms without a line: one idle `in_command_ctx` pass. Returns true
/// when that pass completes a pending suspend; false when a line arrived first (not an idle pass).
async fn idle_pass(ctx: &Ctx) -> bool {
    const RECEIVE_TIMEOUT_US: u64 = 100_000;
    let until = ctx.with(|b| {
        let until = b.io.now_us.saturating_add(RECEIVE_TIMEOUT_US);
        b.wake_at = Some(b.wake_at.map_or(until, |w| w.min(until)));
        until
    });
    ctx.wait_until(|b| b.io.now_us >= until || !b.inbox.is_empty() || !b.player.suspend_pending()).await;
    ctx.with(|b| {
        if b.wake_at.is_some_and(|w| w <= b.io.now_us || w == until) {
            b.wake_at = None;
        }
        b.inbox.is_empty() && b.io.now_us >= until && b.player.idle_pass()
    })
}

fn is_uploading(b: &Board, source: Source) -> bool {
    matches!(source, Source::Console(id) if b.consoles.get(&id).is_some_and(|c| c.upload.is_some()))
}

/// `dispatch_line`.
pub async fn dispatch_line(ctx: &Ctx, source: Source, raw: &str, reply: &mut Reply) {
    let rewritten = gcode::rewrite_special(raw);
    let line = rewritten.as_deref().unwrap_or(raw);
    if let Some(name) = gcode::m28_filename(line) {
        start_upload(ctx, source, name, reply);
        return;
    }
    if !gcode::is_gcode_line(line) {
        reply.clear_flags();
        match shell::dispatch_command(ctx, source, line, reply).await {
            false if line.starts_with('$') => reply.print("error:Invalid statement\n"),
            false => reply.print(format!("error:Unsupported command - {line}\n")),
            true if !reply.no_response => reply.raw("ok\n"),
            true => {}
        }
        reply.no_response = false;
        return;
    }
    let outcome = ctx.with(|b| b.gcode.parse_full(line));
    if let Some(error) = &outcome.error {
        reply.print(format!("{}\n", error.message));
        if outcome.resend {
            return;
        }
    }
    if ctx.with(|b| is_uploading(b, source)) {
        upload_line(ctx, source, line, reply);
        return;
    }
    if outcome.gcodes.is_empty() {
        reply.print("ok\n");
        return;
    }
    let mut remaining = outcome.gcodes.len();
    for mut gc in outcome.gcodes {
        if gc.letter == CommandLetter::T {
            reply.print("ok\n");
            remaining -= 1;
            continue;
        }
        let mut m500 = false;
        if gc.letter == CommandLetter::M && (500..=503).contains(&gc.code) {
            match gc.code {
                500 => m500 = true,
                501 => {
                    let loaded = load_override(ctx, OVERRIDE_FILE).await;
                    reply.print(if loaded {
                        format!("configuration override {OVERRIDE_NAME} loaded\nok\n")
                    } else {
                        format!("failed to load configuration override {OVERRIDE_NAME}\nok\n")
                    });
                    return;
                }
                502 => {
                    let _ = std::fs::remove_file(OVERRIDE_FILE);
                    reply.print("configuration override file deleted\nok\n");
                    return;
                }
                _ => {
                    let loaded = ctx.with(|b| b.override_loaded);
                    reply.print(if loaded {
                        "// NOTE: config override loaded\n"
                    } else {
                        "// NOTE: No config override loaded\n"
                    });
                    gc.code = 500;
                    gc.subcode = 3;
                }
            }
        }
        if m500 {
            let mut capture = Reply::new(Sink::Capture(String::new()));
            dispatch_gcode(ctx, source, &gc, &mut capture, false).await;
            if std::fs::write(OVERRIDE_FILE, capture.captured().unwrap_or("")).is_err() {
                reply.print(format!("ERROR: opening file: {OVERRIDE_NAME}\n"));
                return;
            }
            if !ctx.with(|b| b.use_override) {
                reply.print("WARNING: override will NOT be loaded on boot\n");
            }
            reply.print(format!("Settings Stored to {OVERRIDE_NAME}\nok\n"));
        } else if !dispatch_gcode(ctx, source, &gc, reply, remaining == 1).await && remaining == 1 {
            let letter = if gc.letter == CommandLetter::G { 'G' } else { 'M' };
            reply.print(format!("ok - {letter}{} ignored\n", gc.code));
        }
        remaining -= 1;
    }
}

/// `Dispatcher::dispatch(GCode&, os, need_ok)`: halt gate, every handler, error-halt, `ok` placement.
pub async fn dispatch_gcode(ctx: &Ctx, source: Source, gc: &Gcode, reply: &mut Reply, need_ok: bool) -> bool {
    reply.clear_flags();
    if ctx.with(|b| b.halted) {
        if gc.letter == CommandLetter::M && gc.code == 999 {
            ctx.with(Board::unhalt);
            reply.print("WARNING: After HALT you should HOME as position is currently unknown\nok\n");
            return true;
        }
        if gc.letter != CommandLetter::M || !ALLOWED_WHEN_HALTED.contains(&gc.code) {
            reply.print(if ctx.with(|b| b.grbl) { "error:Alarm lock\n" } else { "!!\n" });
            return true;
        }
    }
    let result = handlers(ctx, source, gc, reply).await;
    match result {
        Ok(false) => false,
        Ok(true) => {
            reply.finish(need_ok);
            true
        }
        Err(message) => {
            let grbl = ctx.with(|b| b.grbl);
            reply.print(if grbl { "error: " } else { "Error: " });
            reply.print(format!("{message}\n"));
            reply.print("Entering Alarm/Halt state\n");
            reply.clear_flags();
            ctx.with(Board::halt);
            true
        }
    }
}

/// Every handler in registration order (Robot first, then the modules, then the Player); `Ok(true)` when any
/// handled the code.
async fn handlers(ctx: &Ctx, source: Source, gc: &Gcode, reply: &mut Reply) -> modules::Handled {
    let robot = robot::gcodes::handle(ctx, gc, reply).await?;
    let modules = modules::handle_gcode(ctx, gc, reply).await?;
    let player = crate::player::handle_gcode(ctx, source, gc, reply).await?;
    Ok(robot || modules || player)
}

/// `load_config_override`: every G/M code of the file through the dispatcher with a null stream (M500-M503
/// skipped); unhandled lines are reported to `log`.
pub async fn load_override(ctx: &Ctx, path: &str) -> bool {
    let Ok(text) = std::fs::read_to_string(path) else {
        ctx.with(|b| b.override_loaded = false);
        return false;
    };
    let mut null = Reply::new(Sink::Null);
    for line in text.lines() {
        if line.starts_with(';') {
            continue;
        }
        let parsed = ctx.with(|b| {
            let mut processor = gcode::GcodeProcessor::new();
            processor.set_grbl_mode(b.grbl);
            processor.parse_full(line).gcodes
        });
        for gc in parsed {
            if (500..=503).contains(&gc.code) {
                continue;
            }
            if !dispatch_gcode(ctx, Source::Internal, &gc, &mut null, false).await {
                ctx.with(|b| {
                    b.log(&format!("WARNING: load_config_override: this line was not handled: {line}\n"));
                });
            }
        }
    }
    ctx.with(|b| b.override_loaded = true);
    true
}

fn start_upload(ctx: &Ctx, source: Source, name: &str, reply: &mut Reply) {
    let path = ctx.with(|b| b.sd.resolve_mut(name));
    let file = path.and_then(|p| std::fs::File::create(p).ok());
    match (file, source) {
        (Some(file), Source::Console(id)) => {
            ctx.with(|b| {
                if let Some(console) = b.consoles.get_mut(&id) {
                    console.upload = Some((name.to_owned(), file));
                }
            });
            reply.print(format!("Writing to file: {name}\nok\n"));
        }
        (Some(_), _) => reply.print(format!("Writing to file: {name}\nok\n")),
        (None, _) => reply.print(format!("open failed, File: {name}.\nok\n")),
    }
}

fn upload_line(ctx: &Ctx, source: Source, line: &str, reply: &mut Reply) {
    use std::io::Write;
    let Source::Console(id) = source else { return };
    let done = line == "M29";
    let failed = ctx.with(|b| {
        let console = b.consoles.get_mut(&id)?;
        if done {
            console.upload = None;
            return Some(false);
        }
        let (_, file) = console.upload.as_mut()?;
        if file.write_all(line.as_bytes()).and_then(|()| file.write_all(b"\n")).is_err() {
            console.upload = None;
            return Some(true);
        }
        Some(false)
    });
    if done {
        reply.print("Done saving file.\nok\n");
        return;
    }
    if failed == Some(true) {
        reply.print("Error:error writing to file.\n");
    }
    reply.print("ok\n");
}
