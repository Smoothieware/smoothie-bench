//! Offline FAT32 conversion. These commands never replace an existing destination.
use clap::Subcommand;
use std::fs::{self, File};
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};

#[derive(Subcommand)]
pub enum Command {
    /// Pack a directory into a new image.
    Create {
        #[arg(long)]
        size_mib: u32,
        #[arg(long)]
        from: PathBuf,
        #[arg(long)]
        image: PathBuf,
    },
    /// Unpack an image into a new directory.
    Extract {
        #[arg(long)]
        image: PathBuf,
        #[arg(long)]
        to: PathBuf,
    },
}

fn image_path(path: &Path) -> Result<&str, String> {
    path.to_str().ok_or_else(|| format!("image path is not UTF-8: {}", path.display()))
}

fn create(size_mib: u32, from: &Path, image: &Path) -> Result<(), String> {
    let source = from.canonicalize().map_err(|e| format!("open {}: {e}", from.display()))?;
    if !source.is_dir() {
        return Err(format!("{} is not a directory", source.display()));
    }
    let parent = image.parent().filter(|path| !path.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let parent = parent.canonicalize().map_err(|e| format!("open {}: {e}", parent.display()))?;
    if parent.starts_with(&source) {
        return Err("the image must be outside the source directory".into());
    }
    let directory = File::open(&source).map_err(|e| format!("open {}: {e}", source.display()))?;
    // The FAT32 writer replaces the staged file atomically, so stage in a private directory.
    let stage = tempfile::tempdir_in(parent).map_err(|e| format!("stage image: {e}"))?;
    let staged = stage.path().join("card.img");
    let path = image_path(&staged)?;
    bench_fat32::format_image(path, u64::from(size_mib) << 20).map_err(|e| e.message)?;
    bench_fat32::write_tree(path, directory.as_raw_fd()).map_err(|e| e.message)?;
    fs::hard_link(&staged, image).map_err(|e| format!("publish {}: {e}", image.display()))
}

fn extract(image: &Path, to: &Path) -> Result<(), String> {
    let path = image_path(image)?;
    fs::create_dir(to).map_err(|e| format!("create {}: {e}", to.display()))?;
    let result = File::open(to)
        .map_err(|e| format!("open {}: {e}", to.display()))
        .and_then(|directory| bench_fat32::extract_image(path, directory.as_raw_fd()).map_err(|e| e.message));
    if let Err(error) = result {
        fs::remove_dir_all(to).map_err(|cleanup| format!("{error}; clean {}: {cleanup}", to.display()))?;
        return Err(error);
    }
    Ok(())
}

pub fn run(command: Command) -> Result<(), String> {
    let (operation, output) = match command {
        Command::Create { size_mib, from, image } => {
            create(size_mib, &from, &image)?;
            ("create", image)
        }
        Command::Extract { image, to } => {
            extract(&image, &to)?;
            ("extract", to)
        }
    };
    println!("{}", serde_json::json!({"type": "result", "operation": operation, "output": output}));
    Ok(())
}
