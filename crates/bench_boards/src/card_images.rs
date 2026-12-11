//! Image-backed SD cards of stored boards (spec 06 section 6.6.4, spec 13 section 13.5). `fleet/boardN/sd` is
//! the folder the firmware sees; `fleet/boardN/sd.img` is the image; `sd.image-state` says whether the folder is
//! newer than the image (`open`) or not (`synced`). Replaced folders and images are kept beside the new ones.
use crate::sd_image::{SdImageEvent, SdImageOptions, SdImages};
use bench_config::smoothie::utc_fields;
use bench_fat32::{extract_image, format_image, write_tree, MAX_IMAGE_BYTES, MIN_IMAGE_BYTES};
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Largest image file, bytes.
pub const LARGEST_IMAGE_BYTES: u64 = MAX_IMAGE_BYTES;

/// Image file name inside a board folder.
pub const IMAGE_NAME: &str = "sd.img";
const STATE_NAME: &str = "sd.image-state";

/// Failures of an image operation.
#[derive(Debug, thiserror::Error)]
pub enum ImageError {
    /// The offered file is not a usable FAT32 image.
    #[error("not a usable FAT32 image: {0}")]
    Invalid(String),
    /// The size is outside the supported range.
    #[error("the image size must be {min} to {max} MiB")]
    Size {
        /// Smallest, MiB.
        min: u64,
        /// Largest, MiB.
        max: u64,
    },
    /// Anything else.
    #[error("{0}")]
    Failed(String),
}

fn failed(what: &str) -> impl Fn(std::io::Error) -> ImageError + '_ {
    move |e| ImageError::Failed(format!("{what}: {e}"))
}

fn text(path: &Path) -> Result<&str, ImageError> {
    path.to_str().ok_or_else(|| ImageError::Failed(format!("{} is not UTF-8", path.display())))
}

fn stamp() -> String {
    let (y, mo, d, h, mi, s) = utc_fields(SystemTime::now());
    format!("{y:04}{mo:02}{d:02}-{h:02}{mi:02}{s:02}")
}

/// Renames `path` to the first free `<path>.<label>-<stamp>[-n]`; nothing when it does not exist.
fn move_aside(path: &Path, label: &str) -> Result<(), ImageError> {
    if std::fs::symlink_metadata(path).is_err() {
        return Ok(());
    }
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("sd");
    let base = format!("{name}.{label}-{}", stamp());
    let mut target = path.with_file_name(&base);
    let mut n = 1;
    while std::fs::symlink_metadata(&target).is_ok() {
        n += 1;
        target = path.with_file_name(format!("{base}-{n}"));
    }
    std::fs::rename(path, target).map_err(failed("cannot keep the previous card"))
}

fn set_state(folder: &Path, state: &str) -> Result<(), ImageError> {
    std::fs::write(folder.join(STATE_NAME), format!("{state}\n")).map_err(failed(STATE_NAME))
}

/// The working folder is newer than the image.
#[must_use]
pub fn is_open(folder: &Path) -> bool {
    std::fs::read_to_string(folder.join(STATE_NAME)).is_ok_and(|s| s.trim() == "open")
}

/// Call after the bench changed files of a stopped image-backed card.
pub fn mark_changed(folder: &Path) -> Result<(), ImageError> {
    set_state(folder, "open")
}

/// Writes a newer working folder into the image. Only for a stopped board.
pub fn write_back(folder: &Path) -> Result<(), ImageError> {
    if !is_open(folder) {
        return Ok(());
    }
    let card = std::fs::File::open(folder.join("sd")).map_err(failed("sd"))?;
    let image = folder.join(IMAGE_NAME);
    write_tree(text(&image)?, card.as_raw_fd()).map_err(|e| ImageError::Failed(e.message))?;
    set_state(folder, "synced")
}

/// Creates an image of `size_mib` holding the current folder. The folder stays as the working copy.
pub fn create(folder: &Path, size_mib: u32) -> Result<(), ImageError> {
    let bytes = u64::from(size_mib) << 20;
    if !(MIN_IMAGE_BYTES..=MAX_IMAGE_BYTES).contains(&bytes) {
        return Err(ImageError::Size { min: MIN_IMAGE_BYTES.div_ceil(1 << 20), max: MAX_IMAGE_BYTES >> 20 });
    }
    let new = folder.join("sd.img.new");
    let card = std::fs::File::open(folder.join("sd")).map_err(failed("sd"))?;
    let path = text(&new)?;
    let built = format_image(path, bytes)
        .and_then(|()| write_tree(path, card.as_raw_fd()))
        .map_err(|e| ImageError::Failed(e.message));
    if built.is_err() {
        let _ = std::fs::remove_file(&new);
    }
    built?;
    let image = folder.join(IMAGE_NAME);
    move_aside(&image, "before-create")?;
    std::fs::rename(&new, &image).map_err(failed(IMAGE_NAME))?;
    set_state(folder, "synced")
}

/// Unpacks `image` into the new, empty folder `target`.
fn unpack(image: &Path, target: &Path) -> Result<(), ImageError> {
    std::fs::create_dir(target).map_err(failed("cannot create the folder"))?;
    let directory = std::fs::File::open(target).map_err(failed("cannot open the folder"))?;
    extract_image(text(image)?, directory.as_raw_fd()).map_err(|e| {
        // The folder was created above: removing it touches nothing older.
        let _ = std::fs::remove_dir_all(target);
        ImageError::Invalid(e.message)
    })
}

/// Makes `source` (a file already inside the board folder) the card's image; returns its size in MiB.
pub fn attach(folder: &Path, source: &Path) -> Result<u32, ImageError> {
    let bytes = std::fs::metadata(source).map_err(failed("image"))?.len();
    if !(MIN_IMAGE_BYTES..=MAX_IMAGE_BYTES).contains(&bytes) {
        return Err(ImageError::Invalid(format!("{bytes} bytes is outside the supported sizes")));
    }
    let fresh = folder.join("sd.attach.new");
    unpack(source, &fresh)?;
    let image = folder.join(IMAGE_NAME);
    write_back(folder)?;
    move_aside(&image, "before-attach")?;
    std::fs::rename(source, &image).map_err(failed(IMAGE_NAME))?;
    let card = folder.join("sd");
    move_aside(&card, "before-attach")?;
    std::fs::rename(&fresh, &card).map_err(failed("sd"))?;
    set_state(folder, "synced")?;
    Ok(u32::try_from(bytes >> 20).unwrap_or(u32::MAX))
}

/// Unpacks the image into a new working folder (the previous one is kept). With `to_folder` the card stops
/// being image-backed.
pub fn extract(folder: &Path, to_folder: bool) -> Result<(), ImageError> {
    write_back(folder)?;
    let fresh = folder.join("sd.extract.new");
    unpack(&folder.join(IMAGE_NAME), &fresh)?;
    let card = folder.join("sd");
    move_aside(&card, "before-extract")?;
    std::fs::rename(&fresh, &card).map_err(failed("sd"))?;
    if to_folder {
        std::fs::remove_file(folder.join(STATE_NAME)).map_err(failed(STATE_NAME))
    } else {
        set_state(folder, "synced")
    }
}

/// Fills the working folder from the image before the firmware of board `index` starts.
pub fn prepare_running(fleet_root: &Path, index: u16, size_mib: u32) -> Result<SdImages, ImageError> {
    let options = SdImageOptions { name: IMAGE_NAME.into(), size_bytes: u64::from(size_mib) << 20 };
    let mut events: Vec<SdImageEvent> = Vec::new();
    SdImages::prepare(text(fleet_root)?, &[index], &options, &mut events).map_err(ImageError::Failed)
}

/// The image file of a board folder.
#[must_use]
pub fn image_path(folder: &Path) -> PathBuf {
    folder.join(IMAGE_NAME)
}
