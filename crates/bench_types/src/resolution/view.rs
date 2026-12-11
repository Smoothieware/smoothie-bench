//! View hints, regions, interest sources and pins (spec 12 sections 12.5 and 12.10).
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// A camera of a view hint (spec 12 section 12.10).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ViewCamera {
    /// Perspective camera.
    Perspective {
        /// Eye, mm.
        position: [f64; 3],
        /// Look-at point, mm.
        target: [f64; 3],
        /// Up vector.
        up: [f64; 3],
        /// Vertical field of view, degrees.
        fov_y_deg: f64,
    },
    /// Orthographic camera.
    Orthographic {
        /// Eye, mm.
        position: [f64; 3],
        /// Look-at point, mm.
        target: [f64; 3],
        /// Up vector.
        up: [f64; 3],
        /// Visible height, mm.
        height_mm: f64,
    },
}

/// Viewport size in pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct ViewportPx {
    /// Width.
    pub width: u32,
    /// Height.
    pub height: u32,
}

/// What a UI client (or a render camera) looks at (WebSocket `view_hint`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct ViewHint {
    /// Client id (`camera:<id>` for render cameras).
    pub client_id: String,
    /// Camera.
    pub camera: ViewCamera,
    /// Viewport.
    pub viewport_px: ViewportPx,
    /// `machine` or `part`.
    pub frame: String,
    /// Cursor hit, optional.
    #[serde(default)]
    pub focus_point: Option<[f64; 3]>,
    /// Monotonic per client; stale hints are dropped.
    #[ts(type = "number")]
    pub seq: u64,
}

impl ViewHint {
    /// Rejects non-finite numbers, bad fields of view, empty or huge viewports and unknown frames.
    ///
    /// # Errors
    /// The reason, for `400 invalid_view_hint`.
    pub fn check(&self) -> Result<(), String> {
        let finite = |v: &[f64; 3]| v.iter().all(|c| c.is_finite());
        let (position, target, up) = match &self.camera {
            ViewCamera::Perspective { position, target, up, fov_y_deg } => {
                if !(fov_y_deg.is_finite() && *fov_y_deg > 0.1 && *fov_y_deg < 179.0) {
                    return Err(format!("fov_y_deg {fov_y_deg} is outside 0.1 to 179"));
                }
                (position, target, up)
            }
            ViewCamera::Orthographic { position, target, up, height_mm } => {
                if !(height_mm.is_finite() && *height_mm > 0.0) {
                    return Err(format!("height_mm {height_mm} must be positive"));
                }
                (position, target, up)
            }
        };
        if !(finite(position) && finite(target) && finite(up)) {
            return Err("camera numbers must be finite".into());
        }
        if self.focus_point.is_some_and(|p| !finite(&p)) {
            return Err("focus_point must be finite".into());
        }
        let ok = |n: u32| (1..=16384).contains(&n);
        if !ok(self.viewport_px.width) || !ok(self.viewport_px.height) {
            return Err("viewport must be 1 to 16384 pixels on each side".into());
        }
        if !matches!(self.frame.as_str(), "machine" | "part") {
            return Err(format!("frame {:?} must be machine or part", self.frame));
        }
        if self.client_id.is_empty() || self.client_id.len() > 128 {
            return Err("client_id must be 1 to 128 characters".into());
        }
        Ok(())
    }

    /// The same hint in the part frame: a `machine` hint has `origin` (the stock's minimum corner in the
    /// machine frame) subtracted from its eye, target and focus point; a `part` hint is returned unchanged.
    #[must_use]
    pub fn in_part_frame(mut self, origin: [f64; 3]) -> Self {
        if self.frame != "machine" {
            return self;
        }
        let shift = |p: &mut [f64; 3]| p.iter_mut().zip(origin).for_each(|(c, o)| *c -= o);
        match &mut self.camera {
            ViewCamera::Perspective { position, target, .. }
            | ViewCamera::Orthographic { position, target, .. } => {
                shift(position);
                shift(target);
            }
        }
        if let Some(point) = self.focus_point.as_mut() {
            shift(point);
        }
        self.frame = "part".into();
        self
    }
}

/// A region of interest in the part frame.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Region {
    /// Axis-aligned box.
    Aabb {
        /// Minimum corner, mm.
        min: [f64; 3],
        /// Maximum corner, mm.
        max: [f64; 3],
    },
    /// Sphere.
    Sphere {
        /// Centre, mm.
        center: [f64; 3],
        /// Radius, mm.
        radius: f64,
    },
    /// What a camera sees (levels from screen-space error).
    Frustum {
        /// Camera.
        camera: ViewCamera,
        /// Viewport.
        viewport_px: ViewportPx,
    },
}

/// Where an interest comes from (spec 12 section 12.5).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
pub enum InterestSource {
    /// A UI view.
    ViewCamera(String),
    /// A render camera (M8).
    RenderCamera(String),
    /// Near a working tool.
    ToolTip(String),
    /// Probe precision window (Part B).
    ProbeWindow(String),
    /// A user pin.
    UserPin(String),
    /// The user jumped to a warning.
    WarningFocus(String),
    /// An export job.
    Export(String),
    /// A safety candidate being confirmed.
    Verification(String),
}

impl InterestSource {
    /// Correctness interests are never coarsened for the budget (spec 12.5).
    #[must_use]
    pub fn is_correctness(&self) -> bool {
        matches!(self, Self::ProbeWindow(_) | Self::Verification(_))
    }

    /// Display interests are traded against the budget.
    #[must_use]
    pub fn is_display(&self) -> bool {
        matches!(self, Self::ViewCamera(_) | Self::RenderCamera(_))
    }

    /// Short source name for counters (`view_camera`, `tool_tip`, ...).
    #[must_use]
    pub fn kind(&self) -> &'static str {
        match self {
            Self::ViewCamera(_) => "view_camera",
            Self::RenderCamera(_) => "render_camera",
            Self::ToolTip(_) => "tool_tip",
            Self::ProbeWindow(_) => "probe_window",
            Self::UserPin(_) => "user_pin",
            Self::WarningFocus(_) => "warning_focus",
            Self::Export(_) => "export",
            Self::Verification(_) => "verification",
        }
    }
}

/// Body of `POST .../pins` and WebSocket `pin_region`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct PinRequest {
    /// Minimum corner, part frame, mm.
    pub min: [f64; 3],
    /// Maximum corner, mm.
    pub max: [f64; 3],
    /// Wanted level, including sparse negative levels down to −8.
    #[serde(default)]
    pub level: i8,
}

/// A user pin.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct PinView {
    /// Pin id.
    pub pin_id: String,
    /// Minimum corner, mm.
    pub min: [f64; 3],
    /// Maximum corner, mm.
    pub max: [f64; 3],
    /// Level.
    pub level: i8,
}
