//! A tiny G-code writer that tracks the tool position, so generators only say where to go.
use std::fmt::Write;

/// Highest number of motion lines of one file: a safety net; generators coarsen their spacing before it matters.
pub const MAX_LINES: usize = 300_000;

/// Text of one program plus the modal state needed to avoid repeating words.
pub struct Writer {
    /// Program text.
    pub out: String,
    /// Motion lines written so far.
    pub lines: usize,
    /// Cutting moves (G1 in X or Y) written so far.
    pub cuts: usize,
    offset: (f64, f64),
    /// Safe travel height above the stock top (mm).
    pub safe: f64,
    /// Cutting feed (mm/min).
    pub feed: f64,
    /// Plunge feed (mm/min).
    pub plunge: f64,
    z: f64,
    pos: Option<(f64, f64)>,
    truncated: bool,
}

fn num(v: f64) -> String {
    let s = format!("{v:.3}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" || s.is_empty() { "0".into() } else { s.into() }
}

impl Writer {
    /// New writer; `offset` converts stock-centred coordinates to work coordinates.
    #[must_use]
    pub fn new(offset: (f64, f64), feed: f64) -> Self {
        Self {
            out: String::new(),
            lines: 0,
            cuts: 0,
            offset,
            safe: 5.0,
            feed,
            plunge: (feed / 3.0).round().max(60.0),
            z: 5.0,
            pos: None,
            truncated: false,
        }
    }

    /// A comment line.
    pub fn comment(&mut self, text: &str) {
        let _ = writeln!(self.out, "; {text}");
    }

    /// A raw line.
    pub fn raw(&mut self, text: &str) {
        let _ = writeln!(self.out, "{text}");
    }

    fn room(&mut self) -> bool {
        if self.lines >= MAX_LINES {
            if !self.truncated {
                self.truncated = true;
                self.comment("line limit reached: the rest of this operation is omitted");
            }
            return false;
        }
        self.lines += 1;
        true
    }

    /// Lifts to the safe height.
    pub fn lift(&mut self) {
        if self.z < self.safe && self.room() {
            let _ = writeln!(self.out, "G0 Z{}", num(self.safe));
            self.z = self.safe;
        }
    }

    /// Rapid move at the safe height to a stock-centred point.
    pub fn travel(&mut self, p: (f64, f64)) {
        if self.pos == Some(p) && self.z >= self.safe {
            return;
        }
        self.lift();
        if self.room() {
            let _ = writeln!(self.out, "G0 X{} Y{}", num(p.0 + self.offset.0), num(p.1 + self.offset.1));
            self.pos = Some(p);
        }
    }

    /// Vertical feed move to `z` (stock top is zero).
    pub fn dive(&mut self, z: f64) {
        if self.room() {
            let feed = if z < self.z { self.plunge } else { self.feed };
            let _ = writeln!(self.out, "G1 Z{} F{}", num(z), num(feed));
            self.z = z;
        }
    }

    /// Cutting move to a stock-centred point, optionally changing depth on the way.
    pub fn cut(&mut self, p: (f64, f64), z: Option<f64>) {
        if self.room() {
            let zw = z.map_or(String::new(), |z| format!(" Z{}", num(z)));
            let _ = writeln!(self.out, "G1 X{} Y{}{zw} F{}", num(p.0 + self.offset.0), num(p.1 + self.offset.1), num(self.feed));
            self.pos = Some(p);
            if let Some(z) = z {
                self.z = z;
            }
            self.cuts += 1;
        }
    }

    /// Position after the last horizontal move, in stock-centred coordinates.
    #[must_use]
    pub fn at(&self) -> Option<(f64, f64)> {
        self.pos
    }

    /// Current height.
    #[must_use]
    pub fn height(&self) -> f64 {
        self.z
    }

    /// Travels to the first point, plunges to `z` and cuts through the rest.
    pub fn path(&mut self, pts: &[(f64, f64)], z: f64) {
        let Some((first, rest)) = pts.split_first() else { return };
        self.travel(*first);
        self.dive(z);
        for p in rest {
            self.cut(*p, None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_trimmed() {
        assert_eq!(num(1.0), "1");
        assert_eq!(num(-0.0001), "0");
        assert_eq!(num(2.50), "2.5");
        assert_eq!(num(-3.1234), "-3.123");
    }

    #[test]
    fn offset_applies_to_xy_only() {
        let mut w = Writer::new((10.0, 5.0), 600.0);
        w.travel((1.0, 2.0));
        w.dive(-1.0);
        w.cut((3.0, 2.0), None);
        assert!(w.out.contains("G0 X11 Y7") && w.out.contains("G1 Z-1 F200") && w.out.contains("G1 X13 Y7 F600"));
    }
}
