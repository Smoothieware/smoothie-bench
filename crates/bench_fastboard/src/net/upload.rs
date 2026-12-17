//! The `/upload` state machine: file name frame, size frame, then data frames (firmware `web_socket.cpp:196-290`).

use super::OutFrame;
use std::fs::File;
use std::io::Write;
use std::path::{Component, Path, PathBuf};

enum State {
    Name,
    Size(PathBuf),
    Data { file: File, size: u64, total: u64 },
}

/// One upload connection's state.
pub struct Upload {
    sd_root: PathBuf,
    state: State,
}

/// Maps the client's file name into `sd_root` (`/sd/x` -> `sd_root/x`); `None` if it would escape (divergence:
/// the firmware writes the name as given).
pub fn map_path(name: &str, sd_root: &Path) -> Option<PathBuf> {
    let rest = if name == "/sd" { "" } else { name.strip_prefix("/sd/").unwrap_or(name) };
    let mut path = sd_root.to_path_buf();
    let mut any = false;
    for comp in Path::new(rest).components() {
        match comp {
            Component::Normal(c) => {
                path.push(c);
                any = true;
            }
            Component::CurDir | Component::RootDir => {}
            _ => return None,
        }
    }
    any.then_some(path)
}

fn fail(msg: &str) -> Vec<OutFrame> {
    vec![OutFrame::Text(msg.as_bytes().to_vec()), OutFrame::Close]
}

impl Upload {
    /// A fresh upload expecting the file name.
    pub fn new(sd_root: &Path) -> Self {
        Self { sd_root: sd_root.to_path_buf(), state: State::Name }
    }

    /// Handles one client frame; returned frames are sent in order, a [`OutFrame::Close`] ends the connection.
    pub fn on_frame(&mut self, data: &[u8]) -> Vec<OutFrame> {
        match std::mem::replace(&mut self.state, State::Name) {
            State::Name => {
                // The firmware keeps at most 131 characters.
                let name = String::from_utf8_lossy(&data[..data.len().min(131)]).into_owned();
                match map_path(&name, &self.sd_root) {
                    Some(path) => {
                        self.state = State::Size(path);
                        Vec::new()
                    }
                    None => fail("error file open failed"),
                }
            }
            State::Size(path) => {
                let text = String::from_utf8_lossy(data);
                let digits: String = text.trim_start().chars().take_while(char::is_ascii_digit).collect();
                let size = digits.parse().unwrap_or(0);
                match File::create(&path) {
                    Ok(file) => {
                        self.state = State::Data { file, size, total: 0 };
                        Vec::new()
                    }
                    Err(_) => fail("error file open failed"),
                }
            }
            State::Data { mut file, size, mut total } => {
                if file.write_all(data).is_err() {
                    return fail("error file write failed");
                }
                total += data.len() as u64;
                if total >= size {
                    let _ = file.flush();
                    // The firmware passes length 17 for "ok upload successful", cutting it to this.
                    return fail("ok upload success");
                }
                self.state = State::Data { file, size, total };
                Vec::new()
            }
        }
    }
}
