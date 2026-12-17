//! `rm`, `mv`, `cp`, `cd`, `mkdir`, `cat`, `md5sum` and `truncate`.

use super::params::{shift, strtol};
use super::{md5, CommandOutput, SdCard};
use std::fs;

/// `fgets(buffer, sizeof(buffer) - 1)` with a 132-byte buffer reads at most this many bytes.
const FGETS_MAX: usize = 130;

fn is_file(card: &SdCard, name: &str) -> Option<std::path::PathBuf> {
    let host = card.host_path(name).ok()?;
    fs::metadata(&host).ok().filter(fs::Metadata::is_file).map(|_| host)
}

pub(super) fn rm(card: &SdCard, params: &mut String, out: &mut CommandOutput) {
    let mut name = shift(params);
    while !name.is_empty() {
        let done = card.rel(&name).is_some_and(|rel| {
            let Ok(host) = card.host_path_mut(&name) else { return false };
            if rel == card.cwd {
                return false;
            }
            match fs::symlink_metadata(&host) {
                Ok(m) if m.is_dir() => fs::remove_dir(&host).is_ok(),
                Ok(m) if m.is_file() => fs::remove_file(&host).is_ok(),
                _ => false,
            }
        });
        out.say(&if done { format!("deleted {name}\n") } else { format!("Could not delete {name}\n") });
        name = shift(params);
    }
    out.ok = false;
}

pub(super) fn mv(card: &mut SdCard, params: &mut String, out: &mut CommandOutput) {
    let from = shift(params);
    let to = shift(params);
    if from.is_empty() || to.is_empty() {
        out.say("from and to files required\n");
        return;
    }
    let renamed = (|| {
        let (src, dst) = (card.rel(&from)?, card.rel(&to)?);
        let (hsrc, hdst) = (card.host_path_mut(&from).ok()?, card.host_path_mut(&to).ok()?);
        let meta = fs::symlink_metadata(&hsrc).ok()?;
        if !(meta.is_dir() || meta.is_file()) || fs::symlink_metadata(&hdst).is_ok() {
            return None;
        }
        fs::rename(&hsrc, &hdst).ok()?;
        if card.cwd == src || card.cwd.strip_prefix(&src).is_some_and(|t| t.starts_with('/')) {
            card.cwd = format!("{dst}{}", &card.cwd[src.len()..]);
        }
        Some(())
    })();
    if renamed.is_none() {
        out.say(&format!("Could not rename {from} to {to}\n"));
    }
}

pub(super) fn cp(card: &SdCard, params: &mut String, out: &mut CommandOutput) {
    let from = shift(params);
    let to = shift(params);
    if from.is_empty() || to.is_empty() {
        out.say("from and to files required\n");
        return;
    }
    let Some(src) = is_file(card, &from).and_then(|h| fs::File::open(h).ok()) else {
        out.say(&format!("File {from} does not exist\n"));
        return;
    };
    let Some(mut dst) = card.host_path_mut(&to).ok().and_then(|h| fs::File::create(h).ok()) else {
        out.say(&format!("Could not open File {to} for write\n"));
        return;
    };
    if std::io::copy(&mut &src, &mut dst).is_err() {
        out.say(&format!("Write failed to File {to}\n"));
    }
}

pub(super) fn cd(card: &mut SdCard, params: &mut String, out: &mut CommandOutput) {
    let mut name = shift(params);
    if name.is_empty() {
        name.push('/');
    }
    let target = card.rel(&name).filter(|_| card.host_path(&name).is_ok_and(|h| h.is_dir()));
    match target {
        Some(rel) => card.cwd = rel,
        None => out.say("failed to change to directory\n"),
    }
}

pub(super) fn mkdir(card: &SdCard, params: &mut String, out: &mut CommandOutput) {
    let name = shift(params);
    if name.is_empty() {
        out.say("directory name required\n");
        return;
    }
    if !card.host_path_mut(&name).is_ok_and(|h| fs::create_dir(h).is_ok()) {
        out.say("failed to make directory\n");
    }
}

/// Splits file bytes into the chunks `fgets` returns (through a newline or 130 bytes), each cut at its first NUL
/// like the `puts` that prints it.
fn chunks(data: &[u8]) -> impl Iterator<Item = Vec<u8>> + '_ {
    let mut pos = 0;
    std::iter::from_fn(move || {
        if pos >= data.len() {
            return None;
        }
        let end = data[pos..]
            .iter()
            .take(FGETS_MAX)
            .position(|&c| c == b'\n')
            .map_or_else(|| (pos + FGETS_MAX).min(data.len()), |i| pos + i + 1);
        let chunk = &data[pos..end];
        pos = end;
        let shown = chunk.iter().position(|&c| c == 0).map_or(chunk, |z| &chunk[..z]);
        Some(shown.to_vec())
    })
}

pub(super) fn cat(card: &SdCard, params: &mut String, out: &mut CommandOutput) {
    out.ok = false;
    let name = shift(params);
    let mut limit_param = shift(params);
    if name.is_empty() {
        out.say("file name required\n");
        out.ok = true;
        return;
    }
    let mut delay = false;
    if limit_param.starts_with("-d") {
        delay = true;
        limit_param = shift(params);
    }
    let limit = strtol(&limit_param).filter(|_| !limit_param.is_empty()).unwrap_or(-1);
    let Some(data) = is_file(card, &name).and_then(|h| fs::read(h).ok()) else {
        out.say(&format!("File not found: {name}\n"));
        return;
    };
    if delay {
        out.say("you have 5 seconds to initiate the upload command on the host...\n");
    }
    let mut lines = 0;
    for chunk in chunks(&data) {
        if !chunk.is_empty() {
            out.frames.push(chunk);
        }
        lines += 1;
        if limit > 0 && lines >= limit {
            break;
        }
    }
    if delay {
        out.frames.push(vec![0x1a]);
    }
}

pub(super) fn md5sum(card: &SdCard, params: &mut String, out: &mut CommandOutput) {
    let mut name = shift(params);
    while !name.is_empty() {
        match is_file(card, &name).and_then(|h| fs::read(h).ok()) {
            Some(data) => out.say(&format!("{} {name}\n", md5::hexdigest(&data))),
            None => out.say(&format!("File not found: {name}\n")),
        }
        name = shift(params);
    }
    out.ok = false;
}

pub(super) fn truncate(card: &SdCard, params: &mut String, out: &mut CommandOutput) {
    let name = shift(params);
    let size_text = shift(params);
    if name.is_empty() || size_text.is_empty() {
        out.say("Usage: truncate filename size\n");
        return;
    }
    let size = strtol(&size_text).map_or(0, |v| i64::from(v as i32));
    if size <= 0 {
        out.say("size must be > 0\n");
        return;
    }
    let writable = card.host_path_mut(&name).is_ok();
    let opened = is_file(card, &name)
        .filter(|_| writable)
        .and_then(|h| fs::OpenOptions::new().write(true).open(h).ok());
    let Some(file) = opened else {
        out.say(&format!("file {name} does not exist\n"));
        return;
    };
    if file.set_len(size as u64).is_ok() {
        out.say(&format!("File {name} truncated to {size} bytes\n"));
    } else {
        out.say("error 1 truncating file\n");
    }
}
