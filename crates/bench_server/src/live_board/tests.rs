use super::{locked, owner_only, BoardSlot, Custody, Health};
use bench_config::{PortMap, PortRedirect};
use bench_types::{firmware::BoardEmulation, NullLogger};
use std::net::TcpListener;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

#[test]
fn abandoned_start_releases_board_ports() {
    let root = tempfile::tempdir().unwrap();
    owner_only(root.path()).unwrap();
    let probe = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = probe.local_addr().unwrap().port();
    drop(probe);
    let stop = Arc::new(AtomicU32::new(0));
    let health = Arc::new(Mutex::new(Health::default()));
    let custody = Custody {
        firmware: "/usr/bin/true".into(),
        root: root.path().to_str().unwrap().into(),
        slot: BoardSlot {
            index: 0,
            ports: PortMap {
                bind: "127.0.0.1".into(),
                redirects: vec![PortRedirect { name: "http".into(), host_port: port, guest_port: 80 }],
            },
            generation: 1,
            emulation: BoardEmulation::Fast,
            makera_model: None,
        },
        board_id: "board0".into(),
        stop: Arc::clone(&stop),
        health: Arc::clone(&health),
        on_restart: Box::new(|_, _| {}),
        logger: Arc::new(NullLogger),
        images: None,
    };
    let (startup, waiting) = mpsc::sync_channel(0);
    drop(waiting);
    let (finished, cleanup) = mpsc::channel();
    let worker = std::thread::spawn(move || {
        let _ = custody.run(&startup);
        let _ = finished.send(());
    });
    let released = cleanup.recv_timeout(Duration::from_secs(30));
    stop.store(1, Ordering::SeqCst);
    worker.join().unwrap();
    released.expect("the custody worker should stop after its starter leaves");
    assert!(locked(&health).pid > 0, "the test board process should reach handoff");
    TcpListener::bind(("127.0.0.1", port)).expect("the abandoned board's port should be reusable");
}
