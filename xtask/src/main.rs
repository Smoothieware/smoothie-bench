//! Renderer fixture capture, review staging and structural regression checks.
mod golden;
#[path = "../../crates/bench_render/tests/scenes/mod.rs"]
mod scenes;

use base64::Engine;
use bench_render::gpu::{software_icd, Renderer};
use clap::{Parser, Subcommand};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const GOLDEN_ROOT: &str = "crates/bench_render/tests/golden/software";
const ARTIFACT_CHUNK: usize = 4096;

#[derive(Parser)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Capture one fixture, or all fixtures, into a caller-owned staging directory.
    RenderScene {
        #[arg(value_parser = scene_parser_all)]
        scene: String,
        /// Select the fixture's default camera or pass its camera identifier.
        #[arg(long, default_value = "default")]
        camera: String,
        #[arg(long, default_value = "software", value_parser = ["software", "auto", "gpu"])]
        backend: String,
        #[arg(long)]
        out: PathBuf,
        /// Include base64 artifact chunks in JSONL so a remote build can return the captures.
        #[arg(long)]
        artifact_stream: bool,
    },
    /// Stage a new software golden for review, or publish a previously reviewed staging directory.
    BlessGolden {
        #[arg(value_parser = scene_parser_all)]
        scene: String,
        #[arg(long, default_value = "software", value_parser = ["software"])]
        backend: String,
        #[arg(long)]
        stage: PathBuf,
        /// Publish reviewed staged candidates to the repository.
        #[arg(long)]
        write: bool,
        #[arg(long, conflicts_with = "write")]
        artifact_stream: bool,
    },
    /// Check captures against repository goldens and save differences for failed comparisons.
    CompareGolden {
        #[arg(default_value = "all", value_parser = scene_parser_all)]
        scene: String,
        #[arg(long, default_value = "software", value_parser = ["software", "auto", "gpu"])]
        backend: String,
        #[arg(long)]
        out: PathBuf,
        #[arg(long)]
        artifact_stream: bool,
    },
}

fn scene_parser_all(name: &str) -> Result<String, String> {
    if name == "all" || scenes::NAMES.contains(&name) {
        Ok(name.into())
    } else {
        Err(format!("unknown scene {name:?}; choose all or one of {}", scenes::NAMES.join(", ")))
    }
}

fn scene_names(name: &str) -> &[&str] {
    if name == "all" {
        return &scenes::NAMES;
    }
    &scenes::NAMES[scenes::NAMES.iter().position(|&candidate| candidate == name).expect("parsed scene")..]
        [..1]
}

fn main() -> ExitCode {
    match run(Cli::parse().command) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(message) => {
            println!("{}", json!({"type":"error", "message":message}));
            ExitCode::FAILURE
        }
    }
}

fn run(command: Command) -> Result<bool, String> {
    match command {
        Command::RenderScene { scene, camera, backend, out, artifact_stream } => {
            if camera != "default" && (scene == "all" || camera != scene) {
                return Err(format!("unknown camera {camera:?} for {scene:?}"));
            }
            capture(&scene, &backend, &out, artifact_stream, Capture::Images)
        }
        Command::BlessGolden { scene, backend, stage, write: false, artifact_stream } => {
            capture(&scene, &backend, &stage, artifact_stream, Capture::Candidate)
        }
        Command::BlessGolden { scene, stage, write: true, .. } => publish(&scene, &stage),
        Command::CompareGolden { scene, backend, out, artifact_stream } => {
            capture(&scene, &backend, &out, artifact_stream, Capture::Compare)
        }
    }
}

#[derive(Clone, Copy)]
enum Capture {
    Images,
    Candidate,
    Compare,
}

fn capture(
    selected: &str,
    backend: &str,
    out: &Path,
    artifact_stream: bool,
    mode: Capture,
) -> Result<bool, String> {
    fs::create_dir_all(out).map_err(|error| error.to_string())?;
    let icd = if backend == "software" { software_icd() } else { None };
    if let Some(path) = &icd {
        // The CLI has not initialized Vulkan or started threads.
        std::env::set_var("VK_DRIVER_FILES", path);
        std::env::set_var("VK_ICD_FILENAMES", path);
    }
    let renderer = Renderer::new(backend)?;
    let info = &renderer.adapter;
    let actual_backend = if renderer.is_software() { "software" } else { "gpu" };
    let mut passed = true;
    let root = Path::new(GOLDEN_ROOT);
    for &scene in scene_names(selected) {
        let images = scenes::render(&renderer, scene)?;
        let baseline = read_images(root, scene);
        if matches!(mode, Capture::Compare) || (matches!(mode, Capture::Candidate) && baseline.is_ok()) {
            let baseline = baseline?;
            let result = golden::compare(&images, baseline.each_ref().map(Vec::as_slice))?;
            println!(
                "{}",
                json!({"type":"result", "scene":scene, "backend":actual_backend,
                "passed":result.passed, "comparison":result.summary})
            );
            if let Some(diff) = result.diff {
                write_artifact(out, &format!("{scene}_diff.png"), &diff, artifact_stream)?;
            }
            passed &= result.passed;
        }
        if matches!(mode, Capture::Compare) {
            continue;
        }
        for (pass, bytes) in golden::PASSES.into_iter().zip(golden::encode(&images)?) {
            write_artifact(out, &format!("{scene}_{pass}.png"), &bytes, artifact_stream)?;
        }
        let sidecar = json!({"format":1, "scene":scene, "size":images.size, "backend":actual_backend,
            "adapter":info.name, "driver":info.driver, "driver_info":info.driver_info, "vulkan_icd":icd, "thresholds":golden::metrics()});
        let bytes = serde_json::to_vec_pretty(&sidecar).map_err(|error| error.to_string())?;
        write_artifact(out, &format!("{scene}.json"), &bytes, artifact_stream)?;
    }
    // Staging is useful even when testing a deliberate change. Only compare-golden gates on tolerances.
    Ok(!matches!(mode, Capture::Compare) || passed)
}

fn read_images(root: &Path, scene: &str) -> Result<[Vec<u8>; 3], String> {
    let read = |pass| read_file(root, &format!("{scene}_{pass}.png"));
    Ok([read("color")?, read("depth")?, read("segmentation")?])
}

fn read_file(root: &Path, name: &str) -> Result<Vec<u8>, String> {
    let path = root.join(name);
    fs::read(&path).map_err(|error| format!("{}: {error}", path.display()))
}

fn write_artifact(root: &Path, name: &str, bytes: &[u8], stream: bool) -> Result<(), String> {
    let path = root.join(name);
    fs::write(&path, bytes).map_err(|error| format!("{}: {error}", path.display()))?;
    println!("{}", json!({"type":"artifact", "name": name, "path":path, "bytes":bytes.len()}));
    if stream {
        for (sequence, chunk) in bytes.chunks(ARTIFACT_CHUNK).enumerate() {
            println!(
                "{}",
                json!({"type":"artifact_chunk", "name":name, "sequence":sequence,
                "base64":base64::engine::general_purpose::STANDARD.encode(chunk)})
            );
        }
    }
    Ok(())
}

fn publish(selected: &str, stage: &Path) -> Result<bool, String> {
    let mut files = Vec::new();
    for &scene in scene_names(selected) {
        let sidecar_name = format!("{scene}.json");
        let sidecar = read_file(stage, &sidecar_name)?;
        let metadata: Value = serde_json::from_slice(&sidecar).map_err(|error| error.to_string())?;
        if metadata["scene"] != scene || metadata["backend"] != "software" || metadata["format"] != 1 {
            return Err(format!("staged sidecar does not identify a software golden for {scene}"));
        }
        let files_for_scene = read_images(stage, scene)?;
        for (pass, bytes) in golden::PASSES.into_iter().zip(files_for_scene) {
            files.push((format!("{scene}_{pass}.png"), bytes));
        }
        files.push((sidecar_name, sidecar));
    }
    let root = Path::new(GOLDEN_ROOT);
    fs::create_dir_all(root).map_err(|error| error.to_string())?;
    for (name, bytes) in files {
        write_artifact(root, &name, &bytes, false)?;
    }
    Ok(true)
}

#[test]
#[ignore = "requires Mesa lavapipe Vulkan"]
fn camera_software_reproduces_the_saved_goldens() {
    let renderer = Renderer::new("software").unwrap();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(GOLDEN_ROOT);
    for scene in scenes::NAMES {
        let captured = scenes::render(&renderer, scene).unwrap();
        let stored = read_images(&root, scene).unwrap();
        let comparison = golden::compare(&captured, stored.each_ref().map(Vec::as_slice)).unwrap();
        assert!(comparison.passed, "{scene}: {}", comparison.summary);
    }
}
