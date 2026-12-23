//! The comms side of each console (`process_command_buffer`): connection bookkeeping, real-time bytes, `$X`,
//! instant queries, and queuing complete lines for the command coroutine.
use super::{Board, ConsoleState, Source};
use crate::console::line::{ConsoleInput, LineAssembler, RealtimeByte};
use crate::net::{ConsoleId, NetEvent};

/// Applies one network event.
pub fn on_net_event(b: &mut Board, event: NetEvent) {
    match event {
        NetEvent::Opened { console, output } => {
            b.consoles.insert(
                console,
                ConsoleState {
                    output,
                    assembler: LineAssembler::new(),
                    editor: None,
                    capture: None,
                    upload: None,
                    stop_request: false,
                },
            );
        }
        NetEvent::Input { console, bytes } => {
            let Some(state) = b.consoles.get_mut(&console) else { return };
            if let Some(queue) = &mut state.capture {
                // Keep binary data out of the command parser, including real-time commands.
                if queue.len() + bytes.len() > 2048 {
                    state.output.close();
                } else {
                    queue.extend(bytes);
                }
                return;
            }
            let inputs = if let Some(editor) = &mut state.editor {
                if let Some(exit) = bytes.iter().position(|&c| c == 4) {
                    let mut inputs = editor.feed(&bytes[..exit]);
                    inputs.push(ConsoleInput::Reply("Exiting line edit mode\n".into()));
                    state.editor = None;
                    inputs.extend(state.assembler.feed(&bytes[exit + 1..]));
                    inputs
                } else {
                    editor.feed(&bytes)
                }
            } else {
                state.assembler.feed(&bytes)
            };
            for input in inputs {
                on_input(b, console, input);
            }
        }
        NetEvent::Closed { console } => {
            b.consoles.remove(&console);
            b.queries.retain(|q| q.0 != console);
        }
    }
}

fn on_input(b: &mut Board, console: ConsoleId, input: ConsoleInput) {
    match input {
        ConsoleInput::Line(line) => {
            b.inbox.push_back((Source::Console(console), line));
        }
        ConsoleInput::Query(kind) => {
            if b.queries.len() < 8 {
                let line = match kind {
                    crate::console::line::QueryKind::Info => "$I".to_owned(),
                    crate::console::line::QueryKind::Status | crate::console::line::QueryKind::Switches => {
                        String::new()
                    }
                };
                b.queries.push_back((console, kind, line));
            }
        }
        ConsoleInput::Unlock => {
            if b.halted {
                b.unhalt();
                b.send_to(Source::Console(console), "[Caution: Unlocked]\n");
            }
            b.send_to(Source::Console(console), "ok\n");
        }
        ConsoleInput::Realtime(byte) => realtime(b, console, byte),
        ConsoleInput::Reply(text) => b.send_to(Source::Console(console), &text),
    }
}

/// `!`, `~`, ^X, ^Y.
pub fn realtime(b: &mut Board, console: ConsoleId, byte: RealtimeByte) {
    match byte {
        RealtimeByte::FeedHold => {
            if !b.motion.is_idle() && !b.continuous_jog && !b.motion.feed_hold() {
                b.motion.set_feed_hold(true);
                b.broadcast("// action:feedhold\n");
            }
        }
        RealtimeByte::Resume => {
            if b.motion.feed_hold() {
                b.motion.set_feed_hold(false);
                b.broadcast("// action:feedresume\n");
            }
        }
        RealtimeByte::Abort => {
            if !b.halted {
                b.halt();
                b.broadcast("ALARM: Abort during cycle\n");
            }
        }
        RealtimeByte::StopRequest => {
            if b.halted {
                b.unhalt();
                b.send_to(Source::Console(console), "[Caution: Unlocked]\n");
            } else if let Some(state) = b.consoles.get_mut(&console) {
                state.stop_request = true;
            }
        }
    }
}
