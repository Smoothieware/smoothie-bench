//! Interactive console editing, matching SmoothieV2's LineEditor.cpp.
use super::line::ConsoleInput;

#[derive(Debug, Default)]
enum Escape {
    #[default]
    Plain,
    Prefix,
    Arrow,
    Delete,
}

#[derive(Debug, Default)]
pub(crate) struct Editor {
    line: String,
    cursor: usize,
    history: Vec<String>,
    index: usize,
    escape: Escape,
}

impl Editor {
    fn move_to(&mut self, pos: usize, echo: &mut String) {
        if pos < self.cursor {
            echo.push_str(&"\x08".repeat(self.cursor - pos));
        } else {
            echo.push_str(&self.line[self.cursor..pos]);
        }
        self.cursor = pos;
    }

    fn remove(&mut self, echo: &mut String) {
        if self.cursor < self.line.len() {
            self.line.remove(self.cursor);
            echo.push_str(&self.line[self.cursor..]);
            echo.push(' ');
            echo.push_str(&"\x08".repeat(self.line.len() - self.cursor + 1));
        }
    }

    fn recall(&mut self, index: usize, echo: &mut String) {
        self.move_to(0, echo);
        echo.push_str(&" ".repeat(self.line.len()));
        echo.push_str(&"\x08".repeat(self.line.len()));
        self.index = index;
        self.line = self.history.get(index).cloned().unwrap_or_default();
        self.move_to(self.line.len(), echo);
    }

    fn arrow(&mut self, key: u8, echo: &mut String) {
        match key {
            b'D' if self.cursor > 0 => self.move_to(self.cursor - 1, echo),
            b'C' if self.cursor < self.line.len() => self.move_to(self.cursor + 1, echo),
            b'H' => self.move_to(0, echo),
            b'F' => self.move_to(self.line.len(), echo),
            b'3' => self.escape = Escape::Delete,
            b'A' if self.index > 0 => self.recall(self.index - 1, echo),
            b'B' if self.index < self.history.len() => self.recall(self.index + 1, echo),
            _ => {}
        }
    }

    fn submit(&mut self) -> String {
        let mut line = std::mem::take(&mut self.line);
        if !line.is_empty() {
            self.history.retain(|entry| entry != &line);
            if self.history.len() == 16 {
                self.history.remove(0);
            }
            self.history.push(line.clone());
        }
        self.index = self.history.len();
        self.cursor = 0;
        // CommandShell passes a 255-byte buffer including the line terminator.
        line.truncate(254);
        line
    }

    fn add(&mut self, c: u8, echo: &mut String) -> Option<String> {
        match std::mem::take(&mut self.escape) {
            Escape::Prefix if c == b'[' => self.escape = Escape::Arrow,
            Escape::Arrow => self.arrow(c, echo),
            Escape::Delete if c == b'~' => self.remove(echo),
            Escape::Plain => match c {
                b'\n' => {
                    echo.push('\n');
                    return Some(self.submit());
                }
                27 => self.escape = Escape::Prefix,
                8 | 127 if self.cursor > 0 => {
                    self.move_to(self.cursor - 1, echo);
                    self.remove(echo);
                }
                32..=126 => {
                    self.line.insert(self.cursor, char::from(c));
                    echo.push_str(&self.line[self.cursor..]);
                    self.cursor += 1;
                    echo.push_str(&"\x08".repeat(self.line.len() - self.cursor));
                }
                _ => {}
            },
            _ => {}
        }
        None
    }

    pub(crate) fn feed(&mut self, bytes: &[u8]) -> Vec<ConsoleInput> {
        let mut inputs = Vec::new();
        let mut echo = String::new();
        for &c in bytes {
            if let Some(line) = self.add(c, &mut echo) {
                inputs.push(ConsoleInput::Reply(std::mem::take(&mut echo)));
                inputs.push(ConsoleInput::Line(line));
            }
        }
        if !echo.is_empty() {
            inputs.push(ConsoleInput::Reply(echo));
        }
        inputs
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_and_fragmented_editing() {
        let mut editor = Editor::default();
        for n in 0..18 {
            editor.feed(format!("M{n}\n").as_bytes());
        }
        editor.feed(b"M16\n");
        assert_eq!(editor.history.len(), 16);
        assert_eq!(editor.history[0], "M2");
        editor.feed(b"\x1b[A\x1b[A\x1b[");
        editor.feed(b"B\x1b[D\x1b[3");
        editor.feed(b"~14");
        assert_eq!(editor.submit(), "M114");
        editor.feed(&[b'a'; 260]);
        assert_eq!(editor.submit().len(), 254);
    }
}
