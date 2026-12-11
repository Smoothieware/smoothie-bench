//! Feed window: the nozzle path since the last extruder step (spec 05 5.5.2, step-quantised feed).
//!
//! A real extruder moves in whole motor steps, so between two steps the nozzle travels some distance with no
//! feed at all, and the segmenter cuts a segment at every change between feeding and not feeding. Depositing a
//! step's volume on its own segment alone would squeeze it onto a sliver of path and clamp the bead width. The
//! extrusion process therefore keeps the non-feeding path since the last step here (at one nozzle height) and
//! lays the next step's volume over that path plus its own segment.
//!
//! The window is bounded: it never holds more path than one step can cover at the narrowest allowed bead
//! (`reach`); older path falls out as travel. A height change, a retraction or a pause empties it as travel.
use bench_types::{SimTime, ToolId};
use glam::DVec3;
use std::collections::VecDeque;

/// Heights closer than this are one layer, mm. Delta and other non-Cartesian kinematics rebuild Z from whole
/// actuator steps, so a level move wobbles by a few micrometres; no layer is this thin.
const SAME_HEIGHT_MM: f64 = 0.02;

/// One stretch of nozzle path (part frame) from one motion segment.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PathPiece {
    /// Segment id.
    pub id: u64,
    /// Active tool.
    pub tool: Option<ToolId>,
    /// Start time.
    pub t0: SimTime,
    /// End time.
    pub t1: SimTime,
    /// Nozzle tip at the start.
    pub start: DVec3,
    /// Nozzle tip at the end.
    pub end: DVec3,
}

impl PathPiece {
    /// Path length, mm.
    #[must_use]
    pub fn length(&self) -> f64 {
        self.start.distance(self.end)
    }

    /// The piece split at `u` (0..1 along it): the part before and the part after.
    fn split(&self, u: f64) -> (Self, Self) {
        let at = self.start.lerp(self.end, u);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, clippy::cast_precision_loss)]
        let time = SimTime(self.t0.0 + ((self.t1.0.saturating_sub(self.t0.0)) as f64 * u).round() as u64);
        let before = Self { end: at, t1: time, ..self.clone() };
        let after = Self { start: at, t0: time, ..self.clone() };
        (before, after)
    }
}

/// Non-feeding path since the last extruder step, oldest first.
#[derive(Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct FeedWindow {
    pieces: VecDeque<PathPiece>,
    length_mm: f64,
}

impl FeedWindow {
    /// Path held, mm.
    #[must_use]
    pub fn length_mm(&self) -> f64 {
        self.length_mm
    }

    /// Whether the window holds path at height `z`.
    #[must_use]
    pub fn at_height(&self, z: f64) -> bool {
        self.pieces.back().is_none_or(|p| (p.end.z - z).abs() < SAME_HEIGHT_MM)
    }

    /// Adds a non-feeding piece; returns what fell out as travel: everything held when the piece changes height
    /// (or itself changes height), then the oldest path beyond `cap_mm`.
    pub fn push(&mut self, piece: PathPiece, cap_mm: f64) -> Vec<PathPiece> {
        let level = (piece.start.z - piece.end.z).abs() < SAME_HEIGHT_MM;
        let mut travel = Vec::new();
        if !level || !self.at_height(piece.start.z) {
            travel = self.drain();
        }
        if !level {
            travel.push(piece);
            return travel;
        }
        self.length_mm += piece.length();
        self.pieces.push_back(piece);
        travel.extend(self.trim(cap_mm));
        travel
    }

    /// Empties the window; everything held is travel.
    pub fn drain(&mut self) -> Vec<PathPiece> {
        self.length_mm = 0.0;
        self.pieces.drain(..).collect()
    }

    /// Splits off the oldest path beyond the last `keep_mm` (the oldest kept piece cut at the boundary); returns
    /// it as travel.
    pub fn trim(&mut self, keep_mm: f64) -> Vec<PathPiece> {
        let keep_mm = keep_mm.max(0.0);
        let mut travel = Vec::new();
        while self.length_mm > keep_mm + 1e-12 {
            let Some(first) = self.pieces.pop_front() else { break };
            let length = first.length();
            let excess = self.length_mm - keep_mm;
            if length <= excess || length <= 0.0 {
                self.length_mm -= length;
                travel.push(first);
            } else {
                let (before, after) = first.split(excess / length);
                self.length_mm = keep_mm;
                travel.push(before);
                self.pieces.push_front(after);
            }
        }
        if self.pieces.is_empty() {
            self.length_mm = 0.0;
        }
        travel
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn piece(id: u64, from: (f64, f64, f64), to: (f64, f64, f64)) -> PathPiece {
        PathPiece {
            id,
            tool: None,
            t0: SimTime(id * 100),
            t1: SimTime(id * 100 + 100),
            start: DVec3::new(from.0, from.1, from.2),
            end: DVec3::new(to.0, to.1, to.2),
        }
    }

    #[test]
    fn the_window_keeps_the_newest_path_up_to_its_cap() {
        let mut w = FeedWindow::default();
        assert!(w.push(piece(1, (0.0, 0.0, 1.0), (0.3, 0.0, 1.0)), 0.5).is_empty());
        let travel = w.push(piece(2, (0.3, 0.0, 1.0), (0.6, 0.0, 1.0)), 0.5);
        assert_eq!(travel.len(), 1);
        assert!((travel[0].end.x - 0.1).abs() < 1e-12, "{travel:?}");
        assert!((w.length_mm() - 0.5).abs() < 1e-12);
        let held = w.drain();
        assert!((held[0].start.x - 0.1).abs() < 1e-12);
        assert_eq!(held[0].t0, SimTime(133));
        assert_eq!(held.len(), 2);
        assert!(w.length_mm().abs() < f64::EPSILON);
    }

    #[test]
    fn a_height_change_empties_the_window_as_travel() {
        let mut w = FeedWindow::default();
        assert!(w.push(piece(1, (0.0, 0.0, 1.0), (0.2, 0.0, 1.0)), 1.0).is_empty());
        let travel = w.push(piece(2, (0.2, 0.0, 1.0), (0.2, 0.0, 1.2)), 1.0);
        assert_eq!(travel.iter().map(|p| p.id).collect::<Vec<_>>(), [1, 2]);
        assert!(w.push(piece(3, (0.2, 0.0, 1.2), (0.4, 0.0, 1.2)), 1.0).is_empty());
        assert!(w.at_height(1.2) && !w.at_height(1.0));
    }

    #[test]
    fn step_rounding_of_z_does_not_end_a_layer() {
        let mut w = FeedWindow::default();
        assert!(w.push(piece(1, (0.0, 0.0, 1.0), (0.2, 0.0, 1.004)), 1.0).is_empty());
        assert!(w.push(piece(2, (0.2, 0.0, 1.004), (0.4, 0.0, 0.997)), 1.0).is_empty());
        assert!(w.at_height(1.003) && !w.at_height(1.05));
    }
}
