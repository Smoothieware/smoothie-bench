//! Line assembly as `process_command_buffer` does it, one assembler per console (contract; body filled by the
//! console implementation).

/// Something a console's bytes produced, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConsoleInput {
    /// A complete command line for the command queue (terminator removed, length cut like the firmware's
    /// 132-byte buffer).
    Line(String),
    /// A query answered outside the command queue: `?`, `$I` or `$S`.
    Query(QueryKind),
    /// `$X` answered at once by the comms thread.
    Unlock,
    /// A real-time byte.
    Realtime(RealtimeByte),
    /// Text the comms thread answers itself, without the command queue and without `ok`
    /// (`error:Discarding long line\n` for an over-long line).
    Reply(String),
}

/// Queries that bypass the queue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueryKind {
    /// `?`.
    Status,
    /// `$I`.
    Info,
    /// `$S`.
    Switches,
}

/// Real-time bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RealtimeByte {
    /// `!` at the start of a line: feed hold.
    FeedHold,
    /// `~` at the start of a line: resume.
    Resume,
    /// 0x18 (^X): halt.
    Abort,
    /// 0x19 (^Y): unlock when halted, else stop request.
    StopRequest,
}

/// The firmware's `MAX_LINE_LENGTH`.
const MAX_LINE_LENGTH: usize = 132;

/// Per-console line assembler.
#[derive(Debug, Default)]
pub struct LineAssembler {
    line: Vec<u8>,
    discard: bool,
}

impl LineAssembler {
    /// A new assembler (empty line buffer).
    pub fn new() -> Self {
        Self::default()
    }

    /// Feeds received bytes; returns the inputs they complete, in order.
    ///
    /// Mirrors `process_command_buffer` byte by byte, first match wins: `^X`, `^Y`, `!` and `~` with an empty
    /// line, `?` anywhere (never stored), discard mode (until `\n`), the 131-byte overflow check (so a line of
    /// 131 characters plus its `\n` is itself discarded, and the discard then also swallows the next line), `\n`,
    /// `\r` (ignored), backspace/DEL, otherwise the byte is stored. Line bytes that are not UTF-8 are replaced.
    pub fn feed(&mut self, bytes: &[u8]) -> Vec<ConsoleInput> {
        let mut out = Vec::new();
        for &c in bytes {
            let empty = self.line.is_empty();
            match c {
                24 => {
                    out.push(ConsoleInput::Realtime(RealtimeByte::Abort));
                    self.discard = false;
                    self.line.clear();
                }
                25 => out.push(ConsoleInput::Realtime(RealtimeByte::StopRequest)),
                b'!' if empty => out.push(ConsoleInput::Realtime(RealtimeByte::FeedHold)),
                b'~' if empty => out.push(ConsoleInput::Realtime(RealtimeByte::Resume)),
                b'?' => out.push(ConsoleInput::Query(QueryKind::Status)),
                _ if self.discard => {
                    if c == b'\n' {
                        self.discard = false;
                    }
                }
                _ if self.line.len() >= MAX_LINE_LENGTH - 1 => {
                    self.discard = true;
                    self.line.clear();
                    out.push(ConsoleInput::Reply("error:Discarding long line\n".to_owned()));
                }
                b'\n' => {
                    out.push(Self::complete(&self.line));
                    self.line.clear();
                }
                b'\r' => {}
                8 | 127 => {
                    self.line.pop();
                }
                _ => self.line.push(c),
            }
        }
        out
    }

    /// A finished line: the instant `$` commands, else a queued line.
    fn complete(line: &[u8]) -> ConsoleInput {
        if line.len() >= 2 && line[0] == b'$' {
            match line[1] {
                b'I' => return ConsoleInput::Query(QueryKind::Info),
                b'S' => return ConsoleInput::Query(QueryKind::Switches),
                b'X' => return ConsoleInput::Unlock,
                _ => {}
            }
        }
        ConsoleInput::Line(String::from_utf8_lossy(line).into_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(inputs: &[ConsoleInput]) -> Vec<&str> {
        inputs
            .iter()
            .filter_map(|i| if let ConsoleInput::Line(l) = i { Some(l.as_str()) } else { None })
            .collect()
    }

    #[test]
    fn fragmented_input_joins_across_feeds() {
        let mut a = LineAssembler::new();
        assert!(a.feed(b"G1 X").is_empty());
        assert!(a.feed(b"10 Y2").is_empty());
        assert_eq!(a.feed(b"0\nG0"), vec![ConsoleInput::Line("G1 X10 Y20".into())]);
        assert_eq!(a.feed(b" X1\n"), vec![ConsoleInput::Line("G0 X1".into())]);
    }

    #[test]
    fn cr_lf_combinations() {
        let mut a = LineAssembler::new();
        let out = a.feed(b"G1\r\nG2\n\r\nG3\rG4\n\n");
        assert_eq!(lines(&out), ["G1", "G2", "", "G3G4", ""]);
    }

    #[test]
    fn realtime_bytes_only_at_line_start() {
        let mut a = LineAssembler::new();
        assert_eq!(
            a.feed(b"!~"),
            vec![
                ConsoleInput::Realtime(RealtimeByte::FeedHold),
                ConsoleInput::Realtime(RealtimeByte::Resume)
            ]
        );
        // in the middle they are ordinary characters
        assert_eq!(a.feed(b"M117 hi!~\n"), vec![ConsoleInput::Line("M117 hi!~".into())]);
        assert_eq!(a.feed(&[24]), vec![ConsoleInput::Realtime(RealtimeByte::Abort)]);
        assert_eq!(a.feed(&[25]), vec![ConsoleInput::Realtime(RealtimeByte::StopRequest)]);
    }

    #[test]
    fn abort_drops_the_partial_line() {
        let mut a = LineAssembler::new();
        let out = a.feed(b"G1 X1\x18G2\n");
        assert_eq!(out, vec![ConsoleInput::Realtime(RealtimeByte::Abort), ConsoleInput::Line("G2".into())]);
    }

    #[test]
    fn question_mark_anywhere_is_a_query_and_not_stored() {
        let mut a = LineAssembler::new();
        let out = a.feed(b"G1 ?X1\n?");
        assert_eq!(
            out,
            vec![
                ConsoleInput::Query(QueryKind::Status),
                ConsoleInput::Line("G1 X1".into()),
                ConsoleInput::Query(QueryKind::Status)
            ]
        );
    }

    #[test]
    fn instant_dollar_commands() {
        let mut a = LineAssembler::new();
        let out = a.feed(b"$I\n$S foo\n$Xbar\n$G\n$\n$$\n");
        assert_eq!(
            out,
            vec![
                ConsoleInput::Query(QueryKind::Info),
                ConsoleInput::Query(QueryKind::Switches),
                ConsoleInput::Unlock,
                ConsoleInput::Line("$G".into()),
                ConsoleInput::Line("$".into()),
                ConsoleInput::Line("$$".into()),
            ]
        );
    }

    #[test]
    fn backspace_and_delete() {
        let mut a = LineAssembler::new();
        assert_eq!(lines(&a.feed(b"G12\x08\x7f\x08\x08\x08X\n")), ["X"]);
    }

    #[test]
    fn overflow_discards_to_the_next_newline() {
        let mut a = LineAssembler::new();
        let ok = "G".repeat(130);
        assert_eq!(a.feed(format!("{ok}\n").as_bytes()), vec![ConsoleInput::Line(ok.clone())]);
        // 131 characters fill the buffer; the next byte (even the newline) trips the discard
        let long = "G".repeat(131);
        let out = a.feed(format!("{long}\nG1\nG2\n").as_bytes());
        assert_eq!(
            out,
            vec![ConsoleInput::Reply("error:Discarding long line\n".into()), ConsoleInput::Line("G2".into())]
        );
        // a longer line: discarded until its newline, then normal again
        let longer = "G".repeat(300);
        let out = a.feed(format!("{longer}\nM1\n").as_bytes());
        assert_eq!(
            out,
            vec![ConsoleInput::Reply("error:Discarding long line\n".into()), ConsoleInput::Line("M1".into())]
        );
    }

    #[test]
    fn realtime_and_queries_work_while_discarding() {
        let mut a = LineAssembler::new();
        let out = a.feed(format!("{}x?!\x18G1\n", "G".repeat(140)).as_bytes());
        assert_eq!(
            out,
            vec![
                ConsoleInput::Reply("error:Discarding long line\n".into()),
                ConsoleInput::Query(QueryKind::Status),
                ConsoleInput::Realtime(RealtimeByte::FeedHold),
                ConsoleInput::Realtime(RealtimeByte::Abort),
                ConsoleInput::Line("G1".into()),
            ]
        );
    }
}
