//! Answers a firmware's "make this demo path exist" requests. One datagram socket pair per board: the firmware sends a
//! path relative to the demo root, the service replies with a 4-byte little-endian errno (0 = done). The service runs in
//! plain threads and never touches the board clock, so a firmware waiting for it cannot deadlock the pacing.
use crate::cache::Cache;
use std::os::unix::net::UnixDatagram;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

/// The service side of every board's request socket.
pub struct DemoService {
    cache: Arc<Cache>,
    stop: Arc<AtomicBool>,
    threads: Vec<JoinHandle<()>>,
}

impl DemoService {
    /// A service answering from `cache`.
    #[must_use]
    pub fn new(cache: Cache) -> Self {
        Self { cache: Arc::new(cache), stop: Arc::new(AtomicBool::new(false)), threads: Vec::new() }
    }

    /// The cache directory (the firmware gets a read-only descriptor of it).
    #[must_use]
    pub fn cache(&self) -> &Cache {
        &self.cache
    }

    /// Adds a board: returns the firmware end of its request socket.
    ///
    /// # Errors
    /// The I/O error of the socket setup.
    pub fn add_board(&mut self) -> std::io::Result<UnixDatagram> {
        let (service_end, firmware_end) = UnixDatagram::pair()?;
        service_end.set_read_timeout(Some(Duration::from_millis(200)))?;
        let (cache, stop) = (Arc::clone(&self.cache), Arc::clone(&self.stop));
        self.threads.push(std::thread::spawn(move || serve(&service_end, &cache, &stop)));
        Ok(firmware_end)
    }
}

fn serve(socket: &UnixDatagram, cache: &Cache, stop: &AtomicBool) {
    let mut buffer = [0u8; 1024];
    while !stop.load(Ordering::Relaxed) {
        let Ok(length) = socket.recv(&mut buffer) else { continue };
        let code = std::str::from_utf8(&buffer[..length]).map_or(22, |path| cache.ensure(path).err().unwrap_or(0));
        let _ = socket.send(&(code as u32).to_le_bytes());
    }
}

impl Drop for DemoService {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        for thread in self.threads.drain(..) {
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(socket: &UnixDatagram, path: &str) -> u32 {
        socket.send(path.as_bytes()).unwrap();
        let mut reply = [0u8; 4];
        assert_eq!(socket.recv(&mut reply).unwrap(), 4);
        u32::from_le_bytes(reply)
    }

    #[test]
    fn two_boards_share_one_cache() {
        let dir = tempfile::tempdir().unwrap();
        let mut service = DemoService::new(Cache::open(dir.path()).unwrap());
        let (a, b) = (service.add_board().unwrap(), service.add_board().unwrap());
        assert_eq!(ask(&a, "gcode/5/corner/surface"), 0);
        let file = format!("gcode/5/corner/surface/{}.nc", crate::stocks::all()[1].slug);
        assert_eq!(ask(&b, &file), 0);
        assert!(std::fs::metadata(dir.path().join(&file)).unwrap().len() > 100);
        assert_eq!(ask(&a, "gcode/4"), 2);
        drop(service);
    }
}
