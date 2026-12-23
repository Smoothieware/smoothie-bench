//! `export-types`: writes the ts-rs bindings of every API contract into one folder, or checks a folder
//! against them. The UI imports these files from `shared-types/generated/` (spec 07: contracts live in
//! Rust and are generated, never hand-written in TypeScript).
use bench_design::{
    CatalogueView, DesignAcknowledgementChange, DesignAxisProposal, DesignAxisRequest, DesignEvaluation,
    DesignHeightProposal, DesignHeightRequest, DesignInference, DesignLayoutProposal, DesignMergeField,
    DesignPreset, DesignRequest, SavedDesignAdvice,
};
use bench_types::snapshot::{BoardDeclarationsView, DeclaredMotorView};
use std::any::TypeId;
use std::collections::{BTreeMap, HashSet};
use std::fmt::Write as _;
use std::path::Path;

use bench_config::board_api::{
    BoardNetwork, BoardState, BoardStatus, BoardUrl, BoardView, CreateBoardRequest, FirmwareLogLine,
    FirmwareLogPage, InitialFiles, PortIssue, PortIssueCode, PortSeverity, PortValidation,
    SdDirectoryRequest, SdEntry, SdEntryKind, SdImageAttachRequest, SdImageCreateRequest,
    SdImageExtractRequest, SdImageInfo, SetPortsRequest, ValidatePortsRequest,
};
use bench_config::check::api::{
    AcknowledgeRequest, BackupEntry, BoardFileWrite, BoardFileWritten, CheckRequest, ConfigComparison,
    ConfigProposal, DiffRequest, FixApplied, FixPreview, FixRequest, FromConfigRequest, GenerateRequest,
    GeneratedFile, RestoreRequest, SectionHunk, SectionHunkKind, SessionCompatibility, ValidationReport,
};
use bench_config::check::CompatibilityReport;
use bench_config::definition::{CameraInfo, CameraScene};
use bench_config::delta_workspace::{WorkspaceProfile, WorkspaceSample};
use bench_config::footprint::MachineFootprint;
use bench_config::machine_api::{
    FieldSchema, HeaterDefaults, ImportEntry, ImportKind, ImportPreview, MachineImport, MachineSchema,
    MeshUpload, SlotLayout, SlotLayoutRequest, SlotProposal,
};
use bench_config::smoothie::ConfigEdit;
use bench_config::tool_library::{LibraryTool, ToolFile, ToolImport};
use bench_config::{
    BoardDefinition, DefinitionFinding, DefinitionValidation, KinematicTreeDefinition, MachineDefinition,
    ToolDefinition,
};
use bench_types::api::{
    ApiErrorBody, BoardFileView, ClientMessage, CommandAccepted, DrivenInputs, DuplicateRequest,
    ForceInputRequest, FromTemplateRequest, HealthResponse, ListPage, MachineSummary, PinCatalog,
    PlaybackRequest, PlaybackState, ProbeResults, ProbeSummary, ResetRequest, SaveAsTemplateRequest,
    ServerMessage, SessionView, SpoolRequest, TemplateSummary, ToolPath,
};
use bench_types::firmware::{FirmwareBuild, FirmwarePin, FirmwareState, FirmwareView};
use bench_types::processes::{ProcessStatus, SetupStatus};
use bench_types::recording::{RecordingDetails, RecordingRequestBody, SessionRecording};
use bench_types::resolution::{
    BenchSettings, JobView, PinRequest, PinView, ResampleRequest, ResolutionCommand, ResolutionPolicyPatch,
    ResolutionStats, ViewHint,
};
use bench_types::system::{ServerSettingsView, VersionInfo};
use bench_types::timeline::PlaybackDensity;
use bench_types::warning::WarningJournal;
use bench_types::workpiece::{
    TileList, WorkpieceCreate, WorkpieceEstimate, WorkpieceJournal, WorkpiecePatch, WorkpieceSummary,
};
use bench_types::{CommandError, ControlCommand, LogEvent, Snapshot, Warning};
use bench_workpiece::materials::{MaterialFile, MaterialView};
use bench_workshop::catalogue::ShopEntry;
use bench_workshop::command::{Command as WorkshopCommand, CommandBatch, CommandOutcome};
use bench_workshop::model::Workshop;
use bench_workshop::{Refusal, RefusalCode};
use ts_rs::{TypeVisitor, TS};

/// All roots share one dependency traversal. Different generic instantiations
/// may emit the same declaration but still depend on different types.
#[derive(Default)]
struct Bindings {
    seen: HashSet<TypeId>,
    files: BTreeMap<String, String>,
    error: Option<String>,
}

impl TypeVisitor for Bindings {
    fn visit<T: TS + 'static + ?Sized>(&mut self) {
        if self.error.is_some() || !self.seen.insert(TypeId::of::<T>()) {
            return;
        }
        let Some(path) = T::output_path() else {
            return;
        };
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            self.error = Some(format!("invalid binding path {}", path.display()));
            return;
        };
        match T::export_to_string() {
            Ok(text) => {
                if self.files.get(name).is_some_and(|prior| prior != &text) {
                    self.error = Some(format!("conflicting bindings for {name}"));
                    return;
                }
                self.files.insert(name.to_owned(), text);
                T::visit_dependencies(self);
            }
            Err(error) => self.error = Some(format!("export {name}: {error}")),
        }
    }
}

/// Generate each contract in memory. Only --out writes files.
fn generate() -> Result<BTreeMap<String, String>, String> {
    let mut bindings = Bindings::default();
    macro_rules! export {
        ($($t:ty),* $(,)?) => {
            $( bindings.visit::<$t>(); )*
        };
    }
    export!(
        Snapshot,
        ProcessStatus,
        SetupStatus,
        CatalogueView,
        DesignAcknowledgementChange,
        DesignAxisProposal,
        DesignAxisRequest,
        DesignEvaluation,
        DesignHeightProposal,
        DesignHeightRequest,
        DesignInference,
        DesignLayoutProposal,
        DesignMergeField,
        DesignRequest,
        DesignPreset,
        SavedDesignAdvice,
        DrivenInputs,
        ForceInputRequest,
        ProbeResults,
        ProbeSummary,
        ServerSettingsView,
        VersionInfo,
        RecordingDetails,
        RecordingRequestBody,
        SessionRecording,
        ControlCommand,
        CommandError,
        Warning,
        WarningJournal,
        LogEvent,
        ServerMessage,
        ClientMessage,
        HealthResponse,
        ApiErrorBody,
        SessionView,
        ToolPath,
        ListPage<SessionView>,
        PlaybackState,
        PlaybackRequest,
        PlaybackDensity,
        ResetRequest,
        SpoolRequest,
        CommandAccepted,
        MachineSummary,
        MachineFootprint,
        TemplateSummary,
        BoardFileView,
        bench_config::Controller,
        MachineDefinition,
        CameraInfo,
        CameraScene,
        DefinitionFinding,
        DefinitionValidation,
        DuplicateRequest,
        FromTemplateRequest,
        SaveAsTemplateRequest,
        PinCatalog,
        KinematicTreeDefinition,
        BoardDefinition,
        ToolDefinition,
        ToolFile,
        ListPage<LibraryTool>,
        ToolImport,
        CompatibilityReport,
        SessionCompatibility,
        ConfigEdit,
        BoardFileWrite,
        BoardFileWritten,
        GenerateRequest,
        GeneratedFile,
        BackupEntry,
        RestoreRequest,
        CheckRequest,
        FixRequest,
        BoardState,
        BoardStatus,
        BoardNetwork,
        BoardUrl,
        BoardView,
        CreateBoardRequest,
        FirmwareLogLine,
        FirmwareLogPage,
        InitialFiles,
        PortIssue,
        PortIssueCode,
        PortSeverity,
        PortValidation,
        SdDirectoryRequest,
        SdEntry,
        SdEntryKind,
        SdImageAttachRequest,
        SdImageCreateRequest,
        SdImageExtractRequest,
        SdImageInfo,
        SetPortsRequest,
        ValidatePortsRequest,
        AcknowledgeRequest,
        FromConfigRequest,
        FirmwareBuild,
        FirmwarePin,
        FirmwareState,
        FirmwareView,
        FieldSchema,
        MachineSchema,
        ImportEntry,
        ImportKind,
        MachineImport,
        ImportPreview,
        MeshUpload,
        SlotLayout,
        SlotLayoutRequest,
        SlotProposal,
        ConfigComparison,
        DiffRequest,
        SectionHunk,
        SectionHunkKind,
        ConfigProposal,
        FixPreview,
        FixApplied,
        ValidationReport,
        WorkspaceProfile,
        WorkspaceSample,
        HeaterDefaults,
        BoardDeclarationsView,
        DeclaredMotorView,
        MaterialFile,
        WorkpieceCreate,
        WorkpiecePatch,
        WorkpieceSummary,
        ListPage<WorkpieceSummary>,
        bench_types::inspection::InspectionSection,
        bench_types::inspection::InspectionBaselineMeta,
        bench_types::inspection::InspectionClassifyRequest,
        bench_types::inspection::InspectionClassification,
        bench_types::inspection::PartTraceRecord,
        bench_types::inspection::PartTracePage,
        bench_types::warning::CollisionEvidence,
        bench_types::warning::CollisionLocation,
        WorkpieceEstimate,
        ListPage<MaterialView>,
        WorkpieceJournal,
        TileList,
        ResolutionStats,
        ResolutionPolicyPatch,
        ResolutionCommand,
        PinRequest,
        PinView,
        ViewHint,
        ResampleRequest,
        JobView,
        ListPage<JobView>,
        BenchSettings,
        Workshop,
        WorkshopCommand,
        CommandBatch,
        CommandOutcome,
        Refusal,
        RefusalCode,
        ShopEntry,
    );
    if let Some(error) = bindings.error {
        return Err(error);
    }
    let mut files = bindings.files;
    files.insert("index.ts".to_owned(), index_text(&files));
    Ok(files)
}

/// Reads every `.ts` file of a folder, keyed by file name.
fn read_ts(dir: &Path) -> Result<BTreeMap<String, String>, String> {
    let mut files = BTreeMap::new();
    let entries = std::fs::read_dir(dir).map_err(|e| format!("read {}: {e}", dir.display()))?;
    for entry in entries {
        let entry = entry.map_err(|e| e.to_string())?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if entry.path().extension().is_some_and(|ext| ext == "ts") {
            let text = std::fs::read_to_string(entry.path()).map_err(|e| format!("read {name}: {e}"))?;
            files.insert(name, text);
        }
    }
    Ok(files)
}

/// The barrel file: one type re-export per generated file, sorted.
fn index_text(names: &BTreeMap<String, String>) -> String {
    let mut text = String::from("// Generated by `smoothie-bench-cli export-types`; do not edit.\n");
    for name in names.keys().filter(|n| n.as_str() != "index.ts") {
        let stem = name.trim_end_matches(".ts");
        let _ = writeln!(text, "export type {{ {stem} }} from './{stem}';");
    }
    text
}

/// `--out DIR`: writes the files (replacing stale `.ts` files); `--check DIR`: exit 1 when DIR differs.
/// Prints JSONL: one `difference` line per differing file, then a `summary`.
pub fn run(out: Option<&str>, check: Option<&str>, emit: bool) -> Result<i32, (i32, String)> {
    let files = generate().map_err(|e| (1, e))?;
    if emit {
        for (name, text) in &files {
            println!("{}", serde_json::json!({"type": "file", "name": name, "text": text}));
        }
        return Ok(0);
    }
    if let Some(dir) = out {
        let dir = Path::new(dir);
        std::fs::create_dir_all(dir).map_err(|e| (1, format!("create {}: {e}", dir.display())))?;
        let existing = read_ts(dir).map_err(|e| (1, e))?;
        for stale in existing.keys().filter(|n| !files.contains_key(*n)) {
            std::fs::remove_file(dir.join(stale)).map_err(|e| (1, format!("remove {stale}: {e}")))?;
        }
        let mut written = 0;
        for (name, text) in &files {
            if existing.get(name) == Some(text) {
                continue;
            }
            std::fs::write(dir.join(name), text).map_err(|e| (1, format!("write {name}: {e}")))?;
            written += 1;
        }
        println!("{}", serde_json::json!({"type": "summary", "written": written, "out": dir}));
        return Ok(0);
    }
    let Some(dir) = check else {
        return Err((2, "export-types needs --out DIR or --check DIR".to_owned()));
    };
    let existing = read_ts(Path::new(dir)).map_err(|e| (1, e))?;
    let mut differences = 0;
    for name in files.keys().chain(existing.keys().filter(|n| !files.contains_key(*n))) {
        let state = match (files.get(name), existing.get(name)) {
            (Some(a), Some(b)) if a == b => continue,
            (Some(_), Some(_)) => "changed",
            (Some(_), None) => "missing",
            _ => "stale",
        };
        differences += 1;
        println!("{}", serde_json::json!({"type": "difference", "file": name, "state": state}));
    }
    println!(
        "{}",
        serde_json::json!({"type": "summary", "checked": files.len(), "differences": differences})
    );
    Ok(i32::from(differences > 0))
}
