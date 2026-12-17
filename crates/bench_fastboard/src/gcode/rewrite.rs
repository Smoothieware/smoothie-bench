//! The raw-line decisions `dispatch_line` makes before and instead of the G-code parser (`Consoles.cpp`).

/// The firmware's rewrite of the special M-codes that carry a string parameter (matched case-sensitively at
/// column 0 with the trailing space required): `M23 ` -> `m23 `, `M32 ` -> `m32 `, `M117 ` -> `m117 ` (no handler
/// exists, so it ends in `error:Unsupported command`), `M30 ` -> `rm `. `None` when the line is not rewritten.
/// `M28 ` is not rewritten but handled inline by the console: see [`m28_filename`].
pub fn rewrite_special(line: &str) -> Option<String> {
    if line.starts_with("M23 ") || line.starts_with("M32 ") || line.starts_with("M117 ") {
        return Some(format!("m{}", &line[1..]));
    }
    line.strip_prefix("M30 ").map(|rest| format!("rm {rest}"))
}

/// The file name of an `M28 <path>` upload start (the text after `M28 `, verbatim), `None` for any other line.
pub fn m28_filename(line: &str) -> Option<&str> {
    line.strip_prefix("M28 ")
}

/// Whether `dispatch_line` sends the (already rewritten) line to the G-code parser: false when its first
/// character is an ASCII lower-case letter or `$` (a shell command), true otherwise, including the empty line.
pub fn is_gcode_line(line: &str) -> bool {
    !matches!(line.as_bytes().first(), Some(b'a'..=b'z' | b'$'))
}
