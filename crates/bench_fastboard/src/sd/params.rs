//! `stringutils::shift_parameter` and the small C helpers the file commands use, quirks included.

/// Takes the first parameter off `params`: split at a space, a double-quoted token is returned without its
/// quotes. Mirrors the firmware: a quote that does not start the token drops the text before it and keeps
/// `o - 1` characters from after the quote; an unterminated quote returns an empty token and leaves `params`.
pub(super) fn shift(params: &mut String) -> String {
    let Some(pos) = params.find([' ', '"']) else {
        return std::mem::take(params);
    };
    if params.as_bytes()[pos] == b'"' {
        let Some(o) = params[pos + 1..].find('"').map(|i| i + pos + 1) else {
            return String::new();
        };
        let take = o.saturating_sub(1);
        let end = (pos + 1 + take).min(params.len());
        let ret = params.get(pos + 1..end).unwrap_or("").to_owned();
        let rest = match params[o..].find(' ') {
            Some(n) => params[o + n + 1..].to_owned(),
            None => params[o + 1..].to_owned(),
        };
        *params = rest;
        ret
    } else {
        let ret = params[..pos].to_owned();
        *params = params[pos + 1..].to_owned();
        ret
    }
}

/// `strtol(s, &e, 10)` reduced to what callers test: the value and whether any digit was consumed.
pub(super) fn strtol(s: &str) -> Option<i64> {
    let t = s.trim_start_matches([' ', '\t', '\n', '\r', '\x0b', '\x0c']);
    let (neg, t) = match t.as_bytes().first() {
        Some(b'-') => (true, &t[1..]),
        Some(b'+') => (false, &t[1..]),
        _ => (false, t),
    };
    let digits: String = t.chars().take_while(char::is_ascii_digit).collect();
    if digits.is_empty() {
        return None;
    }
    let v = digits.parse::<i64>().unwrap_or(i64::MAX);
    Some(if neg { -v } else { v })
}
