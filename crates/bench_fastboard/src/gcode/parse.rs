//! Port of `GCodeProcessor::parse` (`src/GCodeProcessor.cpp`), including its quirks.

use super::{CommandLetter, Gcode, GcodeProcessor, ParseError, ParseOutcome};
use smallvec::SmallVec;

fn is_space(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r')
}

/// C `strtol(base 10)` from `start`: value (truncated to `int` like the firmware) and the index after the number
/// (`start` when there are no digits).
fn strtol(b: &[u8], start: usize) -> (i32, usize) {
    let mut i = start;
    while i < b.len() && is_space(b[i]) {
        i += 1;
    }
    let mut negative = false;
    if i < b.len() && (b[i] == b'-' || b[i] == b'+') {
        negative = b[i] == b'-';
        i += 1;
    }
    let digits = i;
    let mut value: i64 = 0;
    while i < b.len() && b[i].is_ascii_digit() {
        value = value.saturating_mul(10).saturating_add(i64::from(b[i] - b'0'));
        i += 1;
    }
    if i == digits {
        return (0, start);
    }
    let value = if negative { -value } else { value };
    (value.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32, i)
}

/// `nist_float.cpp` `parse_float`: sign, integer digits, at most 8 fraction digits, no exponent.
fn parse_float(b: &[u8], start: usize) -> (f32, usize) {
    let mut p = start;
    while p < b.len() && is_space(b[p]) {
        p += 1;
    }
    let mut negative = false;
    if p < b.len() && (b[p] == b'-' || b[p] == b'+') {
        negative = b[p] == b'-';
        p += 1;
    }
    let mut whole: u32 = 0;
    while p < b.len() && b[p].is_ascii_digit() {
        whole = whole.wrapping_mul(10).wrapping_add(u32::from(b[p] - b'0'));
        p += 1;
    }
    let mut value = whole as f32;
    if p < b.len() && b[p] == b'.' {
        p += 1;
        let (mut pow10, mut frac, mut count) = (1_u32, 0_u32, 0);
        while p < b.len() && b[p].is_ascii_digit() {
            if count < 8 {
                frac = frac * 10 + u32::from(b[p] - b'0');
                pow10 *= 10;
            }
            p += 1;
            count += 1;
        }
        value += (f64::from(frac) / f64::from(pow10)) as f32;
    }
    (if negative { -value } else { value }, p)
}

/// `parse_code`: `G1`, `G38.2`, `M114.1`.
fn parse_code(b: &[u8], mut p: usize) -> (u16, u16, usize) {
    let (mut a, mut s) = (0_i32, 0_i32);
    while p < b.len() && b[p].is_ascii_digit() {
        a = a.wrapping_mul(10).wrapping_add(i32::from(b[p] - b'0'));
        p += 1;
    }
    if p < b.len() && b[p] == b'.' {
        p += 1;
        while p < b.len() && b[p].is_ascii_digit() {
            s = s.wrapping_mul(10).wrapping_add(i32::from(b[p] - b'0'));
            p += 1;
        }
    }
    (a as u16, s as u16, p)
}

fn add_arg(gc: &mut Gcode, letter: char, value: f32) {
    // The firmware keeps args in a map: a repeated letter replaces the earlier value.
    match gc.args.iter_mut().find(|(l, _)| *l == letter) {
        Some(slot) => slot.1 = value,
        None => gc.args.push((letter, value)),
    }
}

fn blank() -> Gcode {
    Gcode { letter: CommandLetter::G, code: 0, subcode: 0, args: SmallVec::new(), tool_word: false }
}

pub(super) fn parse_line(proc: &mut GcodeProcessor, line: &str) -> ParseOutcome {
    let b = line.as_bytes();
    let mut eos = b.len();
    let mut p = 0;
    let (cs, ln);
    if b.first() == Some(&b'N') {
        let (number, pp) = strtol(b, 1);
        ln = number;
        let star = b[pp..].iter().position(|&c| c == b'*').map(|i| i + pp);
        let mut checksum = 0;
        if let Some(star) = star.filter(|s| s + 1 != eos) {
            checksum = strtol(b, star + 1).0;
            eos = star;
        }
        // `N0 M110*cs`: the five bytes after the number are any char then `M110`, not followed by a digit.
        if pp + 5 <= eos && &b[pp + 1..pp + 5] == b"M110" && (pp + 5 == eos || !b[pp + 5].is_ascii_digit()) {
            proc.line_no = ln;
            return ParseOutcome { gcodes: Vec::new(), error: None, resend: false };
        }
        let xor = b[..eos].iter().fold(0_i32, |acc, &c| acc ^ i32::from(c));
        cs = (xor & 0xff).wrapping_sub(checksum);
        p = pp;
    } else {
        cs = 0;
        ln = proc.line_no.wrapping_add(1);
    }
    let next = proc.line_no.wrapping_add(1);
    if cs == 0 && ln == next {
        proc.line_no = next;
    } else {
        let message = format!("rs N{next}");
        let error = ParseError { message, halts: false };
        return ParseOutcome { gcodes: Vec::new(), error: Some(error), resend: true };
    }
    tokenise(proc, line, p, eos)
}

fn tokenise(proc: &mut GcodeProcessor, line: &str, mut p: usize, eos: usize) -> ParseOutcome {
    let b = line.as_bytes();
    let mut gcodes = Vec::new();
    let mut gc = blank();
    let mut has_command = false;
    let mut start = true;
    let fail = |gcodes: Vec<Gcode>, what: &str, grbl: bool| {
        let message = if grbl {
            format!("error:gcode parse failed {what} - {line}")
        } else {
            format!("// WARNING gcode parse failed {what} - {line}")
        };
        ParseOutcome { gcodes, error: Some(ParseError { message, halts: false }), resend: false }
    };
    while p < eos {
        let ch = b[p];
        if is_space(ch) {
            p += 1;
            continue;
        }
        if ch == b';' {
            break;
        }
        if ch == b'(' {
            while p < b.len() && b[p] != b')' {
                p += 1;
            }
            p = (p + 1).min(b.len());
            continue;
        }
        let c = ch.to_ascii_uppercase();
        p += 1;
        if !c.is_ascii_uppercase() {
            return fail(gcodes, "Illegal word", proc.grbl);
        }
        if (c == b'G' || c == b'M') && !start {
            gcodes.push(std::mem::replace(&mut gc, blank()));
            has_command = false;
            start = true;
        }
        if start {
            start = false;
            if matches!(c, b'G' | b'M' | b'T') {
                if !b.get(p).is_some_and(u8::is_ascii_digit) {
                    return fail(gcodes, "Illegal command word", proc.grbl);
                }
                let (code, sub, end) = parse_code(b, p);
                p = end;
                has_command = true;
                if c == b'T' {
                    // tool change is dispatched as M6 with the tool number in T
                    gc.letter = CommandLetter::M;
                    gc.code = 6;
                    gc.tool_word = true;
                    add_arg(&mut gc, 'T', f32::from(code));
                } else {
                    gc.letter = if c == b'G' { CommandLetter::G } else { CommandLetter::M };
                    gc.code = code;
                    gc.subcode = sub;
                    if c == b'G' && code <= 3 {
                        proc.group1 = (code, sub);
                    }
                }
                continue;
            }
            // parameter word without a command word: the modal group-1 motion command
            gc.letter = CommandLetter::G;
            (gc.code, gc.subcode) = proc.group1;
            has_command = true;
        }
        if !b.get(p).is_some_and(|d| d.is_ascii_digit() || *d == b'-' || *d == b'.') {
            return fail(gcodes, "Illegal parameter word", proc.grbl);
        }
        let (value, end) = parse_float(b, p);
        add_arg(&mut gc, char::from(c), value);
        p = end;
    }
    if has_command {
        gcodes.push(gc);
    }
    ParseOutcome { gcodes, error: None, resend: false }
}
