//! `config-set section key [=] [value]` (`CommandShell::config_set_cmd` + `ConfigWriter::write`) on the SD
//! card's `config.ini` (the working directory is the SD root). The edited file takes effect at the next boot,
//! as on the board.
use std::fmt::Write as _;

/// `stringutils::shift_parameter`: next space-separated token; a token starting with `"` runs to the next `"`.
pub fn shift_parameter(params: &mut String) -> String {
    let text = params.trim_start_matches(' ').to_owned();
    if let Some(rest) = text.strip_prefix('"') {
        if let Some(end) = rest.find('"') {
            let token = rest[..end].to_owned();
            rest[end + 1..].trim_start_matches(' ').clone_into(params);
            return token;
        }
        return String::new();
    }
    if let Some((token, rest)) = text.split_once(' ') {
        let token = token.to_owned();
        rest.clone_into(params);
        token
    } else {
        params.clear();
        text
    }
}

/// Runs the command; returns its whole output (the command never sends `ok`).
pub fn run(args: &str) -> String {
    let mut params = args.to_owned();
    let mut section = shift_parameter(&mut params);
    let key = shift_parameter(&mut params);
    let mut value = shift_parameter(&mut params);
    if value == "=" {
        value = shift_parameter(&mut params);
    }
    if section.is_empty() || key.is_empty() {
        return "Usage: config-set section key [value]\n".to_owned();
    }
    if let Some(p) = section.find('[') {
        section.remove(p);
        if let Some(p) = section.find(']') {
            section.remove(p);
        }
    }
    let Ok(input) = std::fs::read_to_string("config.ini") else {
        return "Error opening file /sd/config.ini\n".to_owned();
    };
    let value = (!value.is_empty()).then_some(value);
    let output = write(&input, &section, &key, value.as_deref());
    if std::fs::write("config.tmp", output).is_err() {
        return "Error opening file /sd/config.tmp\n".to_owned();
    }
    let mut text = match &value {
        None => format!("deleted config: [{section}] {key}\n"),
        Some(v) => format!("set config: [{section}] {key} = {v}\n"),
    };
    let _ = std::fs::remove_file("config.bak");
    if std::fs::rename("config.ini", "config.bak").is_ok() {
        if std::fs::rename("config.tmp", "config.ini").is_err() {
            text.push_str("Failed to rename config.tmp to config.ini\n");
        }
    } else {
        text.push_str("Failed to rename config.ini to config.bak - aborting\n");
    }
    text
}

fn match_section(line: &str) -> Option<&str> {
    if line.len() < 3 || !line.starts_with('[') {
        return None;
    }
    line.find(']').map(|end| &line[1..end])
}

/// `ConfigWriter::write`: the edited file text.
pub fn write(input: &str, section: &str, key: &str, value: Option<&str>) -> String {
    let mut out = String::new();
    let (mut in_section, mut left_section, mut changed) = (false, false, false);
    for s in input.lines() {
        if changed {
            out.push_str(s);
            out.push('\n');
            continue;
        }
        let trimmed = s.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            out.push_str(s);
            out.push('\n');
            continue;
        }
        let (content, comment) = match trimmed.find('#') {
            Some(n) => (&trimmed[..n], &trimmed[n..]),
            None => (trimmed, ""),
        };
        if let Some(sec) = match_section(trimmed) {
            if sec == section {
                in_section = true;
            } else if in_section {
                left_section = true;
                in_section = false;
            }
        }
        if in_section {
            let k = (content.len() >= 3).then(|| content.split_once('=').map(|(k, _)| k.trim())).flatten();
            if k == Some(key) {
                if let Some(v) = value {
                    let _ = write!(out, "{key} = {v}");
                    if !comment.is_empty() {
                        out.push_str("  ");
                        out.push_str(comment);
                    }
                    out.push('\n');
                }
                changed = true;
            } else {
                out.push_str(s);
                out.push('\n');
            }
        } else if left_section {
            if let Some(v) = value {
                let _ = writeln!(out, "{key} = {v}\n");
            }
            out.push_str(s);
            out.push('\n');
            changed = true;
        } else {
            out.push_str(s);
            out.push('\n');
        }
    }
    if let (false, Some(v)) = (changed, value) {
        if !in_section {
            let _ = writeln!(out, "[{section}]");
        }
        let _ = writeln!(out, "{key} = {v}");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{shift_parameter, write};

    #[test]
    fn replaces_inserts_and_deletes() {
        let input = "[a]\nx = 1 # c\n\n[b]\ny = 2\n";
        assert_eq!(write(input, "a", "x", Some("5")), "[a]\nx = 5  # c\n\n[b]\ny = 2\n");
        assert_eq!(write(input, "a", "z", Some("3")), "[a]\nx = 1 # c\n\nz = 3\n\n[b]\ny = 2\n");
        assert_eq!(write(input, "b", "z", Some("3")), "[a]\nx = 1 # c\n\n[b]\ny = 2\nz = 3\n");
        assert_eq!(write(input, "c", "k", Some("v")), "[a]\nx = 1 # c\n\n[b]\ny = 2\n[c]\nk = v\n");
        assert_eq!(write(input, "b", "y", None), "[a]\nx = 1 # c\n\n[b]\n");
    }

    #[test]
    fn shifts_quoted_tokens() {
        let mut p = "\"motion control\" key = 4".to_owned();
        assert_eq!(shift_parameter(&mut p), "motion control");
        assert_eq!(shift_parameter(&mut p), "key");
        assert_eq!(shift_parameter(&mut p), "=");
        assert_eq!(shift_parameter(&mut p), "4");
        assert_eq!(shift_parameter(&mut p), "");
    }
}
