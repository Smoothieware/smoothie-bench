//! Validate shipped catalogue files and local overrides without writing to the data directory.
use bench_design::Catalogue;
use clap::Subcommand;
use std::path::PathBuf;

#[derive(Subcommand)]
pub enum Command {
    /// Check built-in entries and any overrides below DATA_DIR/catalogue.
    Check {
        /// Bench data directory.
        #[arg(long, default_value = ".")]
        data_dir: PathBuf,
    },
}

pub fn run(command: Command) -> i32 {
    let Command::Check { data_dir } = command;
    let (version, count, issues) = match Catalogue::load(&data_dir) {
        Ok(catalogue) => {
            let view = catalogue.view();
            (Some(view.version.clone()), view.entries.len(), view.warnings.clone())
        }
        Err(issues) => (None, 0, issues),
    };
    for issue in &issues {
        println!("{}", serde_json::json!({"type": "error", "path": issue.path, "message": issue.message}));
    }
    println!(
        "{}",
        serde_json::json!({"type": "summary", "version": version, "entries": count, "errors": issues.len()})
    );
    i32::from(!issues.is_empty())
}
