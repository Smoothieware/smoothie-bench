//! A small line diff for board file previews (files of a few hundred lines).

/// One line of the edit script.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Line<'a> {
    Same(&'a str),
    Removed(&'a str),
    Added(&'a str),
}

/// Context lines around a change.
const CONTEXT: usize = 3;

fn script<'a>(old: &[&'a str], new: &[&'a str]) -> Vec<Line<'a>> {
    // The common prefix is always matched first by the walk below, so it stays out of the quadratic table.
    let prefix = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    if prefix > 0 {
        let mut out: Vec<Line<'a>> = old[..prefix].iter().map(|line| Line::Same(line)).collect();
        out.extend(script(&old[prefix..], &new[prefix..]));
        return out;
    }
    // Longest common subsequence lengths of the suffixes.
    let width = new.len() + 1;
    let mut common = vec![0_u32; (old.len() + 1) * width];
    for i in (0..old.len()).rev() {
        for j in (0..new.len()).rev() {
            common[i * width + j] = if old[i] == new[j] {
                common[(i + 1) * width + j + 1] + 1
            } else {
                common[(i + 1) * width + j].max(common[i * width + j + 1])
            };
        }
    }
    let (mut i, mut j, mut out) = (0, 0, Vec::new());
    while i < old.len() || j < new.len() {
        if i < old.len() && j < new.len() && old[i] == new[j] {
            out.push(Line::Same(old[i]));
            (i, j) = (i + 1, j + 1);
        } else if i < old.len()
            && (j == new.len() || common[(i + 1) * width + j] >= common[i * width + j + 1])
        {
            out.push(Line::Removed(old[i]));
            i += 1;
        } else {
            out.push(Line::Added(new[j]));
            j += 1;
        }
    }
    out
}

/// The unified diff from `old` to `new` of the file `name`; empty when the lines are equal.
#[must_use]
pub fn unified_diff(name: &str, old: &str, new: &str) -> String {
    let old: Vec<&str> = old.lines().collect();
    let new: Vec<&str> = new.lines().collect();
    let lines = script(&old, &new);
    let changed: Vec<usize> = (0..lines.len()).filter(|k| !matches!(lines[*k], Line::Same(_))).collect();
    if changed.is_empty() {
        return String::new();
    }
    // Changes closer than two contexts share a hunk.
    let mut hunks: Vec<(usize, usize)> = Vec::new();
    for k in changed {
        let (start, end) = (k.saturating_sub(CONTEXT), (k + CONTEXT + 1).min(lines.len()));
        match hunks.last_mut() {
            Some(last) if start <= last.1 => last.1 = end,
            _ => hunks.push((start, end)),
        }
    }
    let mut out = format!("--- {name}\n+++ {name}\n");
    for (start, end) in hunks {
        let count = |range: &[Line<'_>], skip_added: bool| {
            range
                .iter()
                .filter(|l| !matches!((l, skip_added), (Line::Added(_), true) | (Line::Removed(_), false)))
                .count()
        };
        let before = (count(&lines[..start], true), count(&lines[..start], false));
        let size = (count(&lines[start..end], true), count(&lines[start..end], false));
        // An empty side is addressed by the line before it.
        let first = |before: usize, size: usize| before + usize::from(size > 0);
        let (old_first, new_first) = (first(before.0, size.0), first(before.1, size.1));
        let header = ["@@ -", &old_first.to_string(), ",", &size.0.to_string(), " +", &new_first.to_string()];
        out += &header.concat();
        out += &[",", &size.1.to_string(), " @@\n"].concat();
        for line in &lines[start..end] {
            let (mark, text) = match line {
                Line::Same(t) => (' ', t),
                Line::Removed(t) => ('-', t),
                Line::Added(t) => ('+', t),
            };
            out.push(mark);
            out.push_str(text);
            out.push('\n');
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::unified_diff;

    #[test]
    fn a_changed_line_is_shown_with_context() {
        let diff = unified_diff("f", "a\nb\nc\nd\ne\n", "a\nb\nC\nd\ne\nf\n");
        assert_eq!(diff, "--- f\n+++ f\n@@ -1,5 +1,6 @@\n a\n b\n-c\n+C\n d\n e\n+f\n");
    }

    #[test]
    fn new_and_equal_files() {
        assert_eq!(unified_diff("f", "", "a\n"), "--- f\n+++ f\n@@ -0,0 +1,1 @@\n+a\n");
        assert_eq!(unified_diff("f", "a\n", "a\n"), "");
    }
}
