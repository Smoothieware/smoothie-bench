//! Offline conversion of machine documents without modifying the running fleet.
use bench_config::{load_definition, package::Package};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;

#[derive(clap::Subcommand)]
pub enum Command {
    /// Create a new directory containing the split definition. No SD contents are copied.
    Split { source: PathBuf, destination: PathBuf },
    /// Verify the manifest and reassemble the machine definition.
    Check { directory: PathBuf },
    /// Evaluate the initial link frames and local geometry without starting firmware.
    Pose { source: PathBuf },
    /// Convert a machine to a verified STEP assembly with three cached display levels.
    Cad {
        source: PathBuf,
        destination: PathBuf,
        /// Path to the trusted cad.py worker.
        #[arg(long)]
        worker: PathBuf,
    },
}

pub fn run(command: Command) -> Result<Value, Box<dyn std::error::Error>> {
    let directory = match command {
        Command::Cad { source, destination, worker } => {
            let pose = run(Command::Pose { source })?;
            return Ok(bench_cad::construct(&worker, &destination, &pose)?);
        }
        Command::Pose { source } => {
            let model = Arc::new(load_definition(&source)?);
            let machine = bench_machine::Machine::new(model.clone(), &[], Arc::new(bench_types::NullLogger))?;
            let frames: BTreeMap<_, _> = machine
                .tree()
                .links()
                .iter()
                .zip(&machine.state().link_poses)
                .map(|(link, pose)| (link.link_id.as_str(), pose))
                .collect();
            let links: BTreeMap<_, _> =
                model.tree.links.iter().map(|link| (link.link_id.as_str(), &link.visual)).collect();
            if frames.len() != model.tree.links.len() || !frames.keys().eq(links.keys()) {
                return Err("unresolved link poses".into());
            }
            return Ok(json!({"type":"pose","machine":model.machine_id,"frames":frames,"links":links}));
        }
        Command::Check { directory } => directory,
        Command::Split { source, destination } => {
            let model = load_definition(&source)?;
            let package = Package::split(&model)?;
            if package.resolve()? != model {
                return Err("conversion changed the machine definition".into());
            }
            fs::create_dir(&destination)?;
            for (name, text) in package.documents() {
                let mut file = File::create_new(destination.join(name))?;
                file.write_all(text.as_bytes())?;
                file.sync_all()?;
            }
            File::open(&destination)?.sync_all()?;
            if load_definition(&destination)? != model {
                return Err("written package differs from the original definition".into());
            }
            destination
        }
    };
    let model = Package::read(&directory)?.resolve()?;
    Ok(json!({"type":"result","path":directory,"machine_id":model.machine_id,"links":model.tree.links.len()}))
}
