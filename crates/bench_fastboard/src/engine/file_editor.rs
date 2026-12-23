//! Interactive ECCE sessions. The editor has global buffers, so give each invocation
//! a fresh process. Only this board resolves SD paths and publishes the completed file.
use super::{Ctx, Reply};
use crate::net::ConsoleId;
use std::fs::File;
use std::io::{self, Read, Write};
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::process::{Child, Command, Stdio};

/// Entrypoint for the private editor child.
#[allow(unsafe_code)]
pub fn worker() -> i32 {
    unsafe extern "C" {
        fn run_file_editor() -> i32;
    }
    // SAFETY: no cross-language pointers. The C++ editor runs once in this
    // single-threaded child and checks its descriptors before touching files.
    unsafe { run_file_editor() }
}

struct Session {
    child: Child,
    socket: UnixStream,
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Session {
    fn start(input: Option<File>, output: Option<File>) -> io::Result<Self> {
        let (socket, terminal) = UnixStream::pair()?;
        socket.set_nonblocking(true)?;
        let child = Command::new(std::env::current_exe()?)
            .arg("--ecce-worker")
            .stdin(input.map_or_else(Stdio::null, Stdio::from))
            .stdout(output.map_or_else(Stdio::null, Stdio::from))
            .stderr(OwnedFd::from(terminal))
            .spawn()?;
        Ok(Self { child, socket })
    }

    // Leave the engine free to service grants, other connections and disconnects.
    fn pump(&mut self, console: &mut super::ConsoleState) -> io::Result<Option<bool>> {
        let mut bytes = [0; 4096];
        match self.socket.read(&mut bytes) {
            Ok(0) => return Ok(self.child.try_wait()?.map(|s| s.success())),
            Ok(n) => console.output.send(&bytes[..n]),
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
            Err(e) => return Err(e),
        }
        if let Some(queue) = console.capture.as_mut().filter(|q| !q.is_empty()) {
            match self.socket.write(queue.as_slices().0) {
                Ok(n) => {
                    queue.drain(..n);
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
                Err(e) => return Err(e),
            }
        }
        Ok(None)
    }
}

pub(super) async fn edit(ctx: &Ctx, id: ConsoleId, args: &str, reply: &mut Reply) {
    let mut names = args.split_ascii_whitespace();
    let (source, destination) = ctx.with(|b| {
        (
            names.next().and_then(|name| b.sd.resolve(name)),
            names.next().and_then(|name| b.sd.resolve_mut(name)),
        )
    });
    let input = source.filter(|p| p.is_file()).and_then(|p| File::open(p).ok());
    let pending = destination
        .as_ref()
        .and_then(|p| p.parent())
        .and_then(|dir| tempfile::NamedTempFile::new_in(dir).ok());
    let output = pending.as_ref().and_then(|file| file.reopen().ok());
    let Ok(mut session) = Session::start(input, output) else {
        reply.print("edit failed\n");
        return;
    };
    ctx.with(|b| {
        if let Some(c) = b.consoles.get_mut(&id) {
            c.capture = Some(Default::default());
        }
    });
    let mut saved = false;
    ctx.wait_until(|b| {
        let Some(c) = b.consoles.get_mut(&id) else { return true };
        match session.pump(c) {
            Ok(None) => false,
            status => {
                c.capture = None;
                saved = matches!(status, Ok(Some(true)));
                true
            }
        }
    })
    .await;
    if saved && pending.zip(destination).is_some_and(|(file, path)| file.persist_noclobber(path).is_ok()) {
        reply.print("edit was successful\n");
    } else {
        reply.print("edit failed\n");
    }
}
