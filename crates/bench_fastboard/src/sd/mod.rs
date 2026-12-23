//! The board's SD card as the firmware sees it (`/sd/...` maps to the SD folder the bench passed) and the shell
//! file commands. Path rules and error texts follow the bench firmware host build
//! (`firmware/host/storage/`), which is what the firmware this crate imitates actually runs on.
//!
//! `ls` lists in `readdir` order and reports the host volume's free space like the host build. Divergence from
//! the firmware: the 5 second delay of `cat -d` is not modelled (the frames are the same; the engine may wait [`CAT_DELAY_MS`] after the first frame).
use std::path::{Path, PathBuf};

mod demo;
mod files;
mod ls;
mod md5;
mod params;
pub(crate) mod path;
#[cfg(test)]
mod tests;

/// Delay the firmware waits after `you have 5 seconds ...` before sending the file of `cat <file> -d`.
pub const CAT_DELAY_MS: u64 = 5000;

pub use demo::Demo;

/// Output of a shell file command: the frames the firmware prints (one per `printf`) and whether it ends with
/// `ok` (`ls`, `cat`, `rm`, `md5sum` and friends send no `ok`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CommandOutput {
    /// Frames in order.
    pub frames: Vec<Vec<u8>>,
    /// Send `ok` after the frames.
    pub ok: bool,
}

impl CommandOutput {
    pub(crate) fn say(&mut self, text: &str) {
        self.frames.push(text.as_bytes().to_vec());
    }
}

/// The SD card.
#[derive(Debug, Clone)]
pub struct SdCard {
    root: PathBuf,
    /// Working directory relative to the root (`.` for the root), like the host's `working_directory`.
    cwd: String,
    /// Fixed free space for the long `ls` listing (tests); `None` asks the host volume like the firmware.
    free_bytes: Option<u64>,
    /// The read-only `/demo` volume, when the bench passed it.
    demo: Option<Demo>,
}

impl SdCard {
    /// The SD folder at `root` (the process's view of `/sd`); the shell's working directory starts at `/sd`.
    pub fn new(root: PathBuf) -> Self {
        Self { root, cwd: ".".to_owned(), free_bytes: None, demo: None }
    }

    /// Adds the bench's read-only `/demo` volume.
    pub fn set_demo(&mut self, demo: Demo) {
        self.demo = Some(demo);
    }

    /// Host folder of `/sd`.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Sets the free space the long `ls` listing reports.
    pub fn set_free_bytes(&mut self, bytes: u64) {
        self.free_bytes = Some(bytes);
    }

    /// `f_getfree` of the host build: the host volume's available space in 512-byte sectors (capped at
    /// `u32::MAX`), times `csize` 1 and 512 in the firmware's 32-bit `DWORD` arithmetic (it wraps).
    pub(super) fn free_bytes(&self) -> u64 {
        if let Some(bytes) = self.free_bytes {
            return bytes;
        }
        let Ok(info) = rustix::fs::statvfs(&self.root) else { return 0 };
        let sectors = u128::from(info.f_bavail) * u128::from(info.f_frsize) / 512;
        let sectors = u32::try_from(sectors).unwrap_or(u32::MAX);
        u64::from(sectors.wrapping_mul(512))
    }

    /// Maps a firmware path (absolute `/sd/...`, or relative to the shell's working directory) to a host path
    /// inside the SD folder; `None` when the firmware refuses the path (`..` above the root, control characters,
    /// `:`, empty) or the result would leave the folder through a symbolic link. Like the host firmware, an
    /// absolute path without the `/sd` volume (`/gcodes/a.g`) starts at the SD root.
    pub fn resolve(&self, firmware_path: &str) -> Option<PathBuf> {
        self.host_path(firmware_path).ok()
    }

    pub(crate) fn host_path(&self, firmware_path: &str) -> Result<PathBuf, path::PathError> {
        let rel = path::resolve(&self.cwd, firmware_path)?;
        if demo::is_demo(&rel) {
            // The SD folder's own `demo` entry is shadowed, as on the firmware; without the volume it names nothing.
            return self.demo.as_ref().and_then(|d| d.host(&rel)).ok_or(path::PathError::NotFound);
        }
        let host = if rel == "." { self.root.clone() } else { self.root.join(rel) };
        if self.contained(&host) {
            Ok(host)
        } else {
            Err(path::PathError::Denied)
        }
    }

    /// Like [`Self::host_path`] for a path about to be written, created, renamed or removed: the `/demo` volume
    /// refuses it (`EROFS`, `FR_WRITE_PROTECTED`).
    pub(crate) fn host_path_mut(&self, firmware_path: &str) -> Result<PathBuf, path::PathError> {
        let rel = path::resolve(&self.cwd, firmware_path)?;
        if demo::is_demo(&rel) {
            return Err(path::PathError::ReadOnly);
        }
        self.host_path(firmware_path)
    }

    /// [`Self::host_path_mut`] without the reason.
    pub fn resolve_mut(&self, firmware_path: &str) -> Option<PathBuf> {
        self.host_path_mut(firmware_path).ok()
    }

    /// Resolved path relative to the SD root (`.` for the root), for the commands that compare paths.
    pub(crate) fn rel(&self, firmware_path: &str) -> Option<String> {
        path::resolve(&self.cwd, firmware_path).ok()
    }

    /// Whether `host` (which may not exist yet) stays inside the root once symbolic links are followed.
    fn contained(&self, host: &Path) -> bool {
        let Ok(root) = self.root.canonicalize() else { return true };
        let mut probe = host;
        loop {
            if let Ok(real) = probe.canonicalize() {
                return real.starts_with(&root);
            }
            match probe.parent() {
                Some(parent) => probe = parent,
                None => return false,
            }
        }
    }

    /// Runs a file shell command (`ls`, `cd`, `cat`, `rm`, `mv`, `mkdir`, `md5sum`, `cp`, `truncate`; the firmware
    /// has no `pwd`, `touch` or redirecting `echo`); `None` when `command` is not one of them. `args` is the text
    /// after the first space, untrimmed.
    pub fn run_command(&mut self, command: &str, args: &str) -> Option<CommandOutput> {
        let help = match command {
            "ls" => "list files: dir [-1] [folder]",
            "rm" => "delete: file(s) or directory. quote names with spaces",
            "mv" => "rename: from to",
            "cp" => "copy a file: from to",
            "cd" => "change directory",
            "mkdir" => "make directory",
            "cat" => "display file: nnn option will show first nnn lines, -d will delay output and send ^D at end to terminate",
            "md5sum" => "calculate the md5sum of given filename(s)",
            "truncate" => "truncate file to size: truncate filename size-in-bytes",
            _ => return None,
        };
        let mut out = CommandOutput { frames: Vec::new(), ok: true };
        if args == "-h" {
            out.say(&format!("{help}\n"));
            return Some(out);
        }
        let mut params = args.to_owned();
        match command {
            "ls" => ls::ls(self, &mut params, &mut out),
            "rm" => files::rm(self, &mut params, &mut out),
            "mv" => files::mv(self, &mut params, &mut out),
            "cp" => files::cp(self, &mut params, &mut out),
            "cd" => files::cd(self, &mut params, &mut out),
            "mkdir" => files::mkdir(self, &mut params, &mut out),
            "cat" => files::cat(self, &mut params, &mut out),
            "md5sum" => files::md5sum(self, &mut params, &mut out),
            _ => files::truncate(self, &mut params, &mut out),
        }
        Some(out)
    }

    /// `M20` listing text: `Begin file list`, `ls -1 /sd`, `End file list`, then `ok`.
    pub fn m20_listing(&self) -> CommandOutput {
        let mut out = CommandOutput { frames: Vec::new(), ok: true };
        out.say("Begin file list\n");
        let mut params = "-1 /sd".to_owned();
        ls::ls(self, &mut params, &mut out);
        out.say("End file list\n");
        out.ok = true;
        out
    }
}
