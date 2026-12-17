//! Fast board launch (plan 31): the bench's own board process (`smoothie-bench-fastboard`) instead of the firmware.
//!
//! The fast board needs no user network: the bench binds each port redirect itself (same host address and port
//! as the exact board's redirect) and hands the listening sockets to the process, which serves HTTP and the
//! WebSockets on them. The listeners stay open in the bench for the board's whole custody, so a restarted process
//! gets the same sockets and clients reconnect to the same ports. The SD folder, Landlock policy, record channel
//! and `/demo` volume are the same as for the firmware.
use crate::fleet::InstanceLaunch;
use bench_config::PortMap;
use std::net::{Ipv4Addr, TcpListener};
use std::os::fd::{AsRawFd, OwnedFd, RawFd};

/// Binds every redirect of `ports` on `bind` (host side), in redirect order.
///
/// # Errors
/// A message naming the port that could not be bound.
pub fn bind_listeners(board: u16, bind: Ipv4Addr, ports: &PortMap) -> Result<Vec<OwnedFd>, String> {
    let mut listeners = Vec::new();
    for redirect in &ports.redirects {
        let listener = TcpListener::bind((bind, redirect.host_port)).map_err(|e| {
            format!(
                "{}: board{board}: cannot listen on {bind}:{}: {e}",
                bench_types::warning::BOARD_PORT_IN_USE,
                redirect.host_port
            )
        })?;
        listener.set_nonblocking(true).map_err(|e| format!("board{board}: listener: {e}"))?;
        listeners.push(OwnedFd::from(listener));
    }
    Ok(listeners)
}

/// Turns a firmware launch (arguments `tap_fd mac link sd_fd`) into a fast board launch: `--sd-fd=` plus one
/// `--listen-fd=` per listener; the network descriptor is no longer passed.
pub fn convert_launch(launch: &mut InstanceLaunch, listeners: &[OwnedFd]) {
    let sd_fd: RawFd = launch.filesystem.as_ref().map_or(-1, |policy| policy.sd_root_fd);
    launch.arguments = vec![format!("--sd-fd={sd_fd}")];
    launch.allowed_descriptors = vec![sd_fd];
    for listener in listeners {
        let fd = listener.as_raw_fd();
        launch.arguments.push(format!("--listen-fd={fd}"));
        launch.allowed_descriptors.push(fd);
    }
}

#[cfg(test)]
mod tests {
    use super::bind_listeners;
    use bench_config::PortMap;

    #[test]
    fn binds_each_redirect_and_reports_a_taken_port() {
        let holder = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let taken = holder.local_addr().unwrap().port();
        let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let free_port = free.local_addr().unwrap().port();
        drop(free);
        let mut map: PortMap = serde_json::from_value(serde_json::json!({
            "bind": "127.0.0.1",
            "redirects": [{"name": "http", "host_port": free_port, "guest_port": 80}]
        }))
        .unwrap();
        let listeners = bind_listeners(0, std::net::Ipv4Addr::LOCALHOST, &map).unwrap();
        assert_eq!(listeners.len(), 1);
        map.redirects[0].host_port = taken;
        let error = bind_listeners(0, std::net::Ipv4Addr::LOCALHOST, &map).unwrap_err();
        assert!(error.contains("board.port_in_use"), "{error}");
    }
}
