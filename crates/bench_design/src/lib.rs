//! The machine-design catalogue, shared by the wizard, CLI and design generators.
mod catalogue;
mod drive;
mod generate;
mod geometry;
mod heights;
mod layout;
mod layout_trim;
mod model;
mod thumbnail;
mod validate;

pub use catalogue::{Catalogue, CatalogueIssue, CatalogueView};
pub use drive::{AxisPulseScale, MotorPulseSource};
pub use generate::{
    change_design_acknowledgement, evaluate_design, golden_designs, infer_design, preserve_expert_edits,
    preview_expert_edits, propose_axis, review_expert_edits, router_preset, saved_design_advice,
    AcknowledgementError, DesignAcknowledgementChange, DesignAxisOption, DesignAxisProposal,
    DesignAxisRequest, DesignChart, DesignEstimate, DesignEvaluation, DesignFinding, DesignInference,
    DesignMergeField, DesignPreset, DesignReachArea, DesignRequest, DesignWiring, RouterCapability,
    SavedDesignAdvice,
};
pub use geometry::EvaluatedCataloguePart;
pub use heights::{propose_heights, DesignHeightPlane, DesignHeightProposal, DesignHeightRequest};
pub use layout::{propose_layout, DesignFootprint, DesignLayoutProposal, DesignPlateOutline};
pub use model::*;
pub use thumbnail::thumbnail_png;
