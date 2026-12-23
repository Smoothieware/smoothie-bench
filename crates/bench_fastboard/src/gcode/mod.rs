//! G-code parsing as SmoothieV2's `GCodeProcessor` does it (one shared processor for every console and the SD
//! player: line numbers, M110 and the modal group-1 motion command are global).

mod parse;
mod rewrite;
#[cfg(test)]
mod tests;

pub use rewrite::{is_gcode_line, m28_filename, rewrite_special};

use smallvec::SmallVec;

/// Letter of a command word.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandLetter {
    /// `G`.
    G,
    /// `M`.
    M,
    /// `T` (tool selection, `T<n>` alone; the firmware dispatches it as a gcode with letter T).
    T,
}

/// One parsed G-code command with its arguments.
#[derive(Debug, Clone, PartialEq)]
pub struct Gcode {
    /// G, M or T.
    pub letter: CommandLetter,
    /// Code number (`G38.2` gives 38).
    pub code: u16,
    /// Sub code (`G38.2` gives 2), 0 when absent.
    pub subcode: u16,
    /// Argument words in line order, upper-case letters (X Y Z E F S P ... and any other letter).
    pub args: SmallVec<[(char, f32); 8]>,
    /// A bare `T<n>` command word (the firmware's `has_t()`): `M6 T1` carries T only as an argument.
    pub tool_word: bool,
}

impl Gcode {
    /// The argument for `letter`, if present.
    pub fn arg(&self, letter: char) -> Option<f32> {
        self.args.iter().find(|(l, _)| *l == letter).map(|(_, v)| *v)
    }

    /// Whether the argument is present.
    pub fn has(&self, letter: char) -> bool {
        self.arg(letter).is_some()
    }

    /// `G1`, `M114.2` style name for messages (`ok - G<n> ignored`).
    pub fn name(&self) -> String {
        let letter = match self.letter {
            CommandLetter::G => 'G',
            CommandLetter::M => 'M',
            CommandLetter::T => 'T',
        };
        if self.subcode == 0 {
            format!("{letter}{}", self.code)
        } else {
            format!("{letter}{}.{}", self.code, self.subcode)
        }
    }
}

/// Why a line was rejected (`GCodeProcessor::parse` returned false); `message` is the exact firmware reply text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    /// The firmware's reply (for example `rs N` resend requests or `Error:` text), without the trailing newline.
    pub message: String,
    /// The firmware halts on this error (it does for `Error:` parse failures in non-grbl mode).
    pub halts: bool,
}

/// Result of one line in full: what the firmware's `parse` leaves in its list plus the failure it reports.
#[derive(Debug, Clone, PartialEq)]
pub struct ParseOutcome {
    /// Complete commands, in order. After a word error these are the commands parsed before the bad word (the
    /// firmware drops only the broken one and still dispatches the rest; with none left the reply is `ok`).
    pub gcodes: Vec<Gcode>,
    /// The failure, if any: a resend request (`resend` set) or the `// WARNING gcode parse failed ...` text.
    pub error: Option<ParseError>,
    /// `error` is a checksum or line-number mismatch (`rs N<n>`): nothing is dispatched and no `ok` follows.
    pub resend: bool,
}

/// The shared G-code processor.
#[derive(Debug)]
pub struct GcodeProcessor {
    pub(crate) line_no: i32,
    pub(crate) group1: (u16, u16),
    pub(crate) grbl: bool,
}

impl Default for GcodeProcessor {
    fn default() -> Self {
        Self { line_no: -1, group1: (0, 0), grbl: false }
    }
}

impl GcodeProcessor {
    /// A processor in its boot state (modal group 1 = G0, line number 0).
    pub fn new() -> Self {
        Self::default()
    }

    /// Selects grbl mode (`[system] grbl_mode`), which only changes the parse-failure text.
    pub fn set_grbl_mode(&mut self, grbl: bool) {
        self.grbl = grbl;
    }

    /// The line number the next accepted line must carry (`rs N<n>` asks for it).
    pub fn next_line_number(&self) -> i32 {
        self.line_no.wrapping_add(1)
    }

    /// Parses one console line (already stripped of the line terminator, not of comments) into its commands.
    /// An empty vector means a blank or comment-only line (the firmware answers `ok`, as it does for an `N0 M110`
    /// line). `Err` carries a resend request (`rs N<n>`, no `ok`) or the parse-failure warning; the engine should
    /// prefer [`Self::parse_full`], which keeps the commands before a bad word (the firmware still runs them).
    ///
    /// # Errors
    /// A line-number/checksum mismatch or an illegal word.
    pub fn parse(&mut self, line: &str) -> Result<Vec<Gcode>, ParseError> {
        let outcome = self.parse_full(line);
        match outcome.error {
            Some(error) => Err(error),
            None => Ok(outcome.gcodes),
        }
    }

    /// Like [`Self::parse`] but returns the whole firmware result, see [`ParseOutcome`].
    pub fn parse_full(&mut self, line: &str) -> ParseOutcome {
        parse::parse_line(self, line)
    }

    /// Current modal group-1 motion code (0..=3).
    pub fn modal_motion(&self) -> u16 {
        self.group1.0
    }
}
