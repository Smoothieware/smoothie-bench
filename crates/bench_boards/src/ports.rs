//! `validate_ports` (spec 13 section 13.12, codes of spec 06 section 6.6.3) and the default port map.
use crate::harness::port_owner;
use bench_config::board_api::{PortIssue, PortIssueCode, PortSeverity};
use bench_config::{PortMap, PortRedirect};
use bench_types::BoardId;
use std::net::{IpAddr, Ipv4Addr, TcpListener};

/// Default HTTP port of board 0; board N uses `base + 2N` and `base + 2N + 1`.
pub const DEFAULT_PORT_BASE: u16 = 9014;

/// The default map of `board` from `base`.
#[must_use]
pub fn default_port_map(board: &BoardId, base: u16) -> PortMap {
    let http = base.saturating_add(2 * u16::from(board.index()));
    let redirect = |name: &str, host_port| PortRedirect { name: name.into(), host_port, guest_port: 80 };
    PortMap {
        bind: Ipv4Addr::LOCALHOST.to_string(),
        redirects: vec![redirect("http", http), redirect("ws", http.saturating_add(1))],
    }
}

/// True when `bind` is not a loopback address.
#[must_use]
pub fn is_lan_bind(bind: &str) -> bool {
    bind.parse::<IpAddr>().map_or(true, |ip| !ip.is_loopback())
}

/// What a map is checked against.
#[derive(Debug, Clone, Default)]
pub struct PortContext {
    /// The other boards' maps.
    pub others: Vec<(BoardId, PortMap)>,
    /// The API port.
    pub api_port: Option<u16>,
    /// Ports the checked board itself is listening on now (not tested by binding).
    pub own_listening: Vec<u16>,
}

struct Issues(Vec<PortIssue>);

impl Issues {
    fn add(&mut self, redirect: Option<&str>, code: PortIssueCode, message: String) {
        let severity = match code {
            PortIssueCode::BindNotLoopback | PortIssueCode::GuestPortUnusual => PortSeverity::Warning,
            _ => PortSeverity::Error,
        };
        let redirect = redirect.map(str::to_owned);
        self.0.push(PortIssue { redirect, code, severity, message, owner_pid: None });
    }
}

/// Every issue of `ports`; the bind tests close their listener at once.
#[must_use]
pub fn validate_ports(ports: &PortMap, context: &PortContext) -> Vec<PortIssue> {
    let mut issues = Issues(Vec::new());
    let address = ports.bind.parse::<IpAddr>().ok();
    // Binding port 0 succeeds exactly when a local interface has the address.
    // The user network forwards IPv4 only.
    let available = address.is_some_and(|ip| ip.is_ipv4() && TcpListener::bind((ip, 0)).is_ok());
    if !available {
        let message = format!("no local interface has the address {:?}", ports.bind);
        issues.add(None, PortIssueCode::BindAddressUnavailable, message);
    } else if is_lan_bind(&ports.bind) {
        let message = "the board is reachable from the network without authentication".into();
        issues.add(None, PortIssueCode::BindNotLoopback, message);
    }
    for (index, redirect) in ports.redirects.iter().enumerate() {
        let (name, port) = (redirect.name.as_str(), redirect.host_port);
        if ports.redirects[..index].iter().any(|r| r.name == name || r.host_port == port) {
            let message = format!("redirect {name} repeats a name or a host port");
            issues.add(Some(name), PortIssueCode::DuplicateRedirectName, message);
            continue;
        }
        if matches!(name, "http" | "ws") && redirect.guest_port != 80 {
            let message = format!("the firmware serves {name} on port 80, not {}", redirect.guest_port);
            issues.add(Some(name), PortIssueCode::GuestPortUnusual, message);
        }
        if port < 1024 {
            let message = format!("port {port} needs privileges");
            issues.add(Some(name), PortIssueCode::PortPrivileged, message);
            continue;
        }
        if context.api_port == Some(port) {
            let message = format!("port {port} is the API port");
            issues.add(Some(name), PortIssueCode::PortConflictApi, message);
            continue;
        }
        let other = context.others.iter().find(|(_, map)| map.redirects.iter().any(|r| r.host_port == port));
        if let Some((board, _)) = other {
            let message = format!("{} uses port {port}", board.as_str());
            issues.add(Some(name), PortIssueCode::PortConflictBoard, message);
            continue;
        }
        let free = context.own_listening.contains(&port)
            || !available
            || address.is_some_and(|ip| TcpListener::bind((ip, port)).is_ok());
        if !free {
            issues.add(Some(name), PortIssueCode::PortInUse, format!("port {port} is in use"));
            if let Some(last) = issues.0.last_mut() {
                // `0`: held, owner not readable.
                last.owner_pid = port_owner(port).filter(|pid| *pid != 0);
            }
        }
    }
    issues.0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn codes(ports: &PortMap, context: &PortContext) -> Vec<PortIssueCode> {
        validate_ports(ports, context).into_iter().map(|i| i.code).collect()
    }

    #[test]
    fn each_code_has_a_case() {
        let board = BoardId::from_index(0);
        let held = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let busy = held.local_addr().unwrap().port();
        let mut map = default_port_map(&board, busy);
        map.redirects.truncate(1);
        assert_eq!(codes(&map, &PortContext::default()), [PortIssueCode::PortInUse]);
        let own = PortContext { own_listening: vec![busy], ..PortContext::default() };
        assert!(codes(&map, &own).is_empty());
        let api = PortContext { api_port: Some(busy), ..PortContext::default() };
        assert_eq!(codes(&map, &api), [PortIssueCode::PortConflictApi]);
        let other =
            PortContext { others: vec![(BoardId::from_index(1), map.clone())], ..PortContext::default() };
        assert_eq!(codes(&map, &other), [PortIssueCode::PortConflictBoard]);
        map.redirects[0].host_port = 80;
        map.redirects[0].guest_port = 81;
        assert_eq!(
            codes(&map, &PortContext::default()),
            [PortIssueCode::GuestPortUnusual, PortIssueCode::PortPrivileged]
        );
        map.redirects = vec![map.redirects[0].clone(), map.redirects[0].clone()];
        assert!(codes(&map, &PortContext::default()).contains(&PortIssueCode::DuplicateRedirectName));
        map.redirects.clear();
        map.bind = "192.0.2.77".into();
        assert_eq!(codes(&map, &PortContext::default()), [PortIssueCode::BindAddressUnavailable]);
        map.bind = "0.0.0.0".into();
        assert_eq!(codes(&map, &PortContext::default()), [PortIssueCode::BindNotLoopback]);
    }
}
