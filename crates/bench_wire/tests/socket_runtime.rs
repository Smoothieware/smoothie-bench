//! Qualifies both socket families used by the bench on the remote test host.
use std::io::{Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::time::Duration;

use bench_wire::channel::{ControlChannel, Received};
use bench_wire::ipc::MainToSim;

#[test]
fn loopback_and_sequenced_packet_round_trip() {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let timeout = Duration::from_secs(2);
    let mut client = TcpStream::connect_timeout(&listener.local_addr().unwrap(), timeout).unwrap();
    let (mut server, peer) = listener.accept().unwrap();
    assert!(peer.ip().is_loopback());
    server.set_read_timeout(Some(timeout)).unwrap();
    client.set_write_timeout(Some(timeout)).unwrap();
    client.write_all(b"bench").unwrap();
    let mut payload = [0; 5];
    server.read_exact(&mut payload).unwrap();
    assert_eq!(&payload, b"bench");

    let (sender, receiver) = ControlChannel::pair().unwrap();
    sender.send(1, &MainToSim::Shutdown { deadline_ms: 100 }, &[]).unwrap();
    assert!(matches!(
        receiver.recv::<MainToSim>(2_000),
        Received::Message { message: MainToSim::Shutdown { deadline_ms: 100 }, .. }
    ));
}
