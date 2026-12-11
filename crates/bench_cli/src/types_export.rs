//! `export-types`: writes the ts-rs bindings of every API contract into one folder, or checks a folder
//! against them. The UI imports these files from `shared-types/generated/` (spec 07: contracts live in
//! Rust and are generated, never hand-written in TypeScript).
use bench_design::{
    CatalogueView, DesignAcknowledgementChange, DesignAxisProposal, DesignAxisRequest, DesignEvaluation,
    DesignHeightProposal, DesignHeightRequest, DesignInference, DesignLayoutProposal, DesignMergeField,
    DesignPreset, DesignRequest, SavedDesignAdvice,
};
use bench_types::snapshot::{BoardDeclarationsView, DeclaredMotorView};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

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
use ts_rs::TS;

/// ts-rs `export_to` paths are `../../../shared-types/generated/`, so exports go three levels below a
/// scratch root and land in `<root>/shared-types/generated/`.
fn export_into(root: &Path) -> Result<PathBuf, String> {
    let base = root.join("a").join("b").join("c");
    std::fs::create_dir_all(&base).map_err(|e| format!("create {}: {e}", base.display()))?;
    macro_rules! export {
        ($($t:ty),* $(,)?) => {
            $( <$t as TS>::export_all_to(&base).map_err(|e| format!("export {}: {e}", stringify!($t)))?; )*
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
    Ok(root.join("shared-types").join("generated"))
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

/// Generates the bindings plus `index.ts` in memory (through a temporary folder).
fn generate() -> Result<BTreeMap<String, String>, String> {
    let root = std::env::temp_dir().join(format!("smoothie-bench-export-types-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let result = export_into(&root).and_then(|dir| read_ts(&dir));
    let _ = std::fs::remove_dir_all(&root);
    let mut files = result?;
    let index = index_text(&files);
    files.insert("index.ts".to_owned(), index);
    Ok(files)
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
        for stale in read_ts(dir).map_err(|e| (1, e))?.keys().filter(|n| !files.contains_key(*n)) {
            std::fs::remove_file(dir.join(stale)).map_err(|e| (1, format!("remove {stale}: {e}")))?;
        }
        for (name, text) in &files {
            std::fs::write(dir.join(name), text).map_err(|e| (1, format!("write {name}: {e}")))?;
        }
        println!("{}", serde_json::json!({"type": "summary", "written": files.len(), "out": dir}));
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
