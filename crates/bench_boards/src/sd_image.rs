//! FAT32 `.img` SD cards for boards (port of `sd_image.cpp`).
//!
//! The firmware runs on a host directory, so `boardN/sd` is a working copy of the image: filled from the
//! image before the firmware starts and written back (as a whole new FAT32 volume) while it runs and when it stops.
//! `boardN/sd.image-state` records whether the working copy is "open" (possibly newer than the image) or "synced".

use bench_fat32::{extract_image, format_image, write_tree};
use std::ffi::CString;
use std::fs::OpenOptions;
use std::io::Write;
use std::os::fd::{AsRawFd, OwnedFd};
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::io::FromRawFd;

pub struct SdImageOptions {
    pub name: String,
    pub size_bytes: u64,
}

#[derive(Clone, Debug, Default)]
pub struct SdImageEvent {
    pub board: String,
    pub image: String,
    /// "created", "loaded", "recovered" or "synced".
    pub action: String,
    pub error: i32,
    pub message: String,
    pub bytes: u64,
}

fn event(board: &str, image: &str, action: &str, error: i32, message: &str, bytes: u64) -> SdImageEvent {
    SdImageEvent {
        board: board.into(),
        image: image.into(),
        action: action.into(),
        error,
        message: message.into(),
        bytes,
    }
}

#[derive(Debug)]
struct BoardImage {
    id: String,
    image: String,
    card: String,
    state: String,
    signature: u64,
}

#[derive(Default, Debug)]
pub struct SdImages {
    boards: Vec<BoardImage>,
}

fn errno() -> i32 {
    std::io::Error::last_os_error().raw_os_error().unwrap_or(libc::EIO)
}

fn open_directory(path: &str) -> Result<OwnedFd, i32> {
    let c = CString::new(path).map_err(|_| libc::EINVAL)?;
    // SAFETY: valid C string.
    let fd = unsafe {
        libc::open(c.as_ptr(), libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC)
    };
    if fd < 0 {
        Err(errno())
    } else {
        // SAFETY: fresh descriptor.
        Ok(unsafe { OwnedFd::from_raw_fd(fd) })
    }
}

fn open_at_directory(parent: i32, name: &str) -> Option<OwnedFd> {
    let c = CString::new(name).ok()?;
    // SAFETY: valid descriptor and C string.
    let fd = unsafe {
        libc::openat(
            parent,
            c.as_ptr(),
            libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
        )
    };
    // SAFETY: fresh descriptor when non-negative.
    (fd >= 0).then(|| unsafe { OwnedFd::from_raw_fd(fd) })
}

/// Entry names of a directory descriptor (the descriptor's own read position is untouched).
fn list(directory: i32) -> Vec<String> {
    // SAFETY: duplicating a borrowed descriptor.
    let copy = unsafe { libc::fcntl(directory, libc::F_DUPFD_CLOEXEC, 3) };
    if copy < 0 {
        return Vec::new();
    }
    // SAFETY: `copy` is owned here and handed to the stream.
    let stream = unsafe { libc::fdopendir(copy) };
    if stream.is_null() {
        // SAFETY: closing the duplicate.
        unsafe { libc::close(copy) };
        return Vec::new();
    }
    let mut names = Vec::new();
    // SAFETY: valid stream; the duplicate shares its read position with `directory`, so rewind first.
    unsafe {
        libc::rewinddir(stream);
        loop {
            let entry = libc::readdir(stream);
            if entry.is_null() {
                break;
            }
            let name = std::ffi::CStr::from_ptr((*entry).d_name.as_ptr()).to_string_lossy().into_owned();
            if name != "." && name != ".." {
                names.push(name);
            }
        }
        libc::closedir(stream);
    }
    names
}

fn stat_at(directory: i32, name: &str) -> Option<libc::stat> {
    let c = CString::new(name).ok()?;
    let mut info: libc::stat = unsafe { std::mem::zeroed() };
    // SAFETY: valid descriptor, C string and buffer.
    (unsafe { libc::fstatat(directory, c.as_ptr(), &mut info, libc::AT_SYMLINK_NOFOLLOW) } == 0)
        .then_some(info)
}

fn remove_children(directory: i32, depth: u32) -> i32 {
    if depth > 64 {
        return libc::ELOOP;
    }
    for name in list(directory) {
        let Some(info) = stat_at(directory, &name) else {
            continue;
        };
        let c = CString::new(name.as_str()).expect("names from readdir have no NUL");
        if info.st_mode & libc::S_IFMT == libc::S_IFDIR {
            let Some(child) = open_at_directory(directory, &name) else {
                return errno();
            };
            let error = remove_children(child.as_raw_fd(), depth + 1);
            if error != 0 {
                return error;
            }
            // SAFETY: valid descriptor and C string.
            if unsafe { libc::unlinkat(directory, c.as_ptr(), libc::AT_REMOVEDIR) } != 0 {
                return errno();
            }
        // SAFETY: valid descriptor and C string.
        } else if unsafe { libc::unlinkat(directory, c.as_ptr(), 0) } != 0 {
            return errno();
        }
    }
    0
}

/// Order-independent fold over name, size and modification time of every entry.
fn signature(directory: i32, depth: u32) -> u64 {
    const BASIS: u64 = 1_469_598_103_934_665_603;
    const PRIME: u64 = 1_099_511_628_211;
    let mut sum = BASIS;
    if depth > 64 {
        return sum;
    }
    for name in list(directory) {
        let Some(info) = stat_at(directory, &name) else {
            continue;
        };
        let mut entry = PRIME;
        for byte in name.bytes() {
            entry = (entry ^ u64::from(byte)).wrapping_mul(PRIME);
        }
        entry = (entry ^ info.st_size as u64).wrapping_mul(PRIME);
        entry = (entry ^ info.st_mtime as u64).wrapping_mul(PRIME);
        entry = (entry ^ info.st_mtime_nsec as u64).wrapping_mul(PRIME);
        if info.st_mode & libc::S_IFMT == libc::S_IFDIR {
            if let Some(child) = open_at_directory(directory, &name) {
                entry ^= signature(child.as_raw_fd(), depth + 1);
            }
        }
        sum = sum.wrapping_add(entry); // addition keeps the fold independent of directory order
    }
    sum
}

fn read_state(path: &str) -> String {
    std::fs::read(path)
        .map(|bytes| String::from_utf8_lossy(&bytes[..bytes.len().min(15)]).into_owned())
        .unwrap_or_default()
}

fn write_state(path: &str, text: &str) -> i32 {
    let temp = format!("{path}.tmp");
    let result = (|| -> std::io::Result<()> {
        let mut file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
            .open(&temp)?;
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        std::fs::rename(&temp, path)
    })();
    match result {
        Ok(()) => 0,
        Err(error) => {
            let _ = std::fs::remove_file(&temp);
            error.raw_os_error().unwrap_or(libc::EIO)
        }
    }
}

fn file_size(path: &str) -> u64 {
    std::fs::metadata(path).map(|meta| meta.len()).unwrap_or(0)
}

fn problem(board: &str, what: &str, error: i32) -> String {
    if error != 0 {
        format!(
            "{board}: {what} ({})",
            std::io::Error::from_raw_os_error(error).to_string().split(" (os error").next().unwrap_or("")
        )
    } else {
        format!("{board}: {what}")
    }
}

impl SdImages {
    /// Call with the fleet root locked and before any firmware starts. Returns an error message on failure.
    pub fn prepare(
        root: &str,
        boards: &[u16],
        options: &SdImageOptions,
        events: &mut Vec<SdImageEvent>,
    ) -> Result<Self, String> {
        let mut images = Self::default();
        for index in boards {
            let id = format!("board{index}");
            let directory = format!("{root}/{id}");
            let image = format!("{directory}/{}", options.name);
            let card_path = format!("{directory}/sd");
            let state_path = format!("{directory}/sd.image-state");
            let state = read_state(&state_path);
            let card = open_directory(&card_path)
                .map_err(|error| problem(&id, "cannot open the SD working directory", error))?;
            let card_fd = card.as_raw_fd();
            let has_content = !list(card_fd).is_empty();
            let metadata = std::fs::symlink_metadata(&image).ok();
            if metadata.as_ref().is_some_and(|meta| !meta.file_type().is_file()) {
                return Err(problem(&id, "the SD image path is not a regular file", 0));
            }
            if has_content && state.is_empty() {
                return Err(problem(
                    &id,
                    "sd/ already holds folder data; move it away before using an SD image",
                    0,
                ));
            }
            if metadata.is_none() {
                format_image(&image, options.size_bytes).map_err(|error| {
                    problem(&id, &format!("cannot create the SD image: {}", error.message), error.errno)
                })?;
                events.push(event(&id, &image, "created", 0, "", options.size_bytes));
            }
            if has_content && state == "open\n" {
                // The previous run ended without a final write-back: its working copy is the newest data.
                write_tree(&image, card_fd).map_err(|error| {
                    problem(
                        &id,
                        &format!("cannot recover the previous session into the image: {}", error.message),
                        error.errno,
                    )
                })?;
                events.push(event(&id, &image, "recovered", 0, "", 0));
            }
            let cleared = remove_children(card_fd, 0);
            if cleared != 0 {
                return Err(problem(&id, "cannot clear the SD working copy", cleared));
            }
            extract_image(&image, card_fd).map_err(|error| {
                problem(&id, &format!("cannot read the SD image: {}", error.message), error.errno)
            })?;
            let recorded = write_state(&state_path, "open\n");
            if recorded != 0 {
                return Err(problem(&id, "cannot record the SD state", recorded));
            }
            events.push(event(&id, &image, "loaded", 0, "", file_size(&image)));
            let current = signature(card_fd, 0);
            images.boards.push(BoardImage {
                id,
                image,
                card: card_path,
                state: state_path,
                signature: current,
            });
        }
        Ok(images)
    }

    fn sync(&mut self, last: bool) -> Vec<SdImageEvent> {
        let mut events = Vec::new();
        for board in &mut self.boards {
            let card = match open_directory(&board.card) {
                Ok(card) => card,
                Err(error) => {
                    events.push(event(
                        &board.id,
                        &board.image,
                        "synced",
                        error,
                        "cannot open the SD working directory",
                        0,
                    ));
                    continue;
                }
            };
            let current = signature(card.as_raw_fd(), 0);
            if current == board.signature && !last {
                continue;
            }
            if current != board.signature {
                if let Err(error) = write_tree(&board.image, card.as_raw_fd()) {
                    events.push(event(&board.id, &board.image, "synced", error.errno, &error.message, 0));
                    continue;
                }
                board.signature = current;
                events.push(event(&board.id, &board.image, "synced", 0, "", file_size(&board.image)));
            }
            if last {
                write_state(&board.state, "synced\n");
            }
        }
        events
    }

    /// Writes changed working copies back to their images; cheap when nothing changed.
    pub fn sync_changed(&mut self) -> Vec<SdImageEvent> {
        self.sync(false)
    }

    /// Final write-back after every firmware has stopped; marks each working copy "synced".
    pub fn sync_final(&mut self) -> Vec<SdImageEvent> {
        self.sync(true)
    }
}
