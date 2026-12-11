//! User-mode network: one private libslirp instance per board (port of `user_network.cpp`).
//!
//! Each board gets its own virtual network: ARP, a DHCP server leasing 10.0.2.15 and host-port
//! forwards on the requested host address (loopback by default). The guest cannot reach the host, the LAN or the internet.
//! DHCP leases here are synthetic and say nothing about a router lease.

use std::ffi::{c_char, c_int, c_void, CString};
use std::os::fd::RawFd;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;

#[repr(C)]
struct SlirpConfig {
    version: u32,
    restricted: c_int,
    in_enabled: bool,
    vnetwork: u32,
    vnetmask: u32,
    vhost: u32,
    in6_enabled: bool,
    vprefix_addr6: [u8; 16],
    vprefix_len: u8,
    vhost6: [u8; 16],
    vhostname: *const c_char,
    tftp_server_name: *const c_char,
    tftp_path: *const c_char,
    bootfile: *const c_char,
    vdhcp_start: u32,
    vnameserver: u32,
    vnameserver6: [u8; 16],
    vdnssearch: *mut *const c_char,
    vdomainname: *const c_char,
    if_mtu: usize,
    if_mru: usize,
    disable_host_loopback: bool,
    enable_emu: bool,
    outbound_addr: *mut c_void,
    outbound_addr6: *mut c_void,
    disable_dns: bool,
    disable_dhcp: bool,
    mfr_id: u32,
    oob_eth_addr: [u8; 6],
}

type TimerCb = extern "C" fn(*mut c_void);

#[repr(C)]
struct SlirpCb {
    send_packet: Option<extern "C" fn(*const c_void, usize, *mut c_void) -> isize>,
    guest_error: Option<extern "C" fn(*const c_char, *mut c_void)>,
    clock_get_ns: Option<extern "C" fn(*mut c_void) -> i64>,
    timer_new: Option<extern "C" fn(Option<TimerCb>, *mut c_void, *mut c_void) -> *mut c_void>,
    timer_free: Option<extern "C" fn(*mut c_void, *mut c_void)>,
    timer_mod: Option<extern "C" fn(*mut c_void, i64, *mut c_void)>,
    register_poll_fd: Option<extern "C" fn(c_int, *mut c_void)>,
    unregister_poll_fd: Option<extern "C" fn(c_int, *mut c_void)>,
    notify: Option<extern "C" fn(*mut c_void)>,
    init_completed: Option<extern "C" fn(*mut c_void, *mut c_void)>,
    timer_new_opaque: Option<extern "C" fn(c_int, *mut c_void, *mut c_void) -> *mut c_void>,
    register_poll_socket: Option<extern "C" fn(c_int, *mut c_void)>,
    unregister_poll_socket: Option<extern "C" fn(c_int, *mut c_void)>,
}

type AddPoll = extern "C" fn(c_int, c_int, *mut c_void) -> c_int;
type GetRevents = extern "C" fn(c_int, *mut c_void) -> c_int;

#[link(name = "slirp")]
extern "C" {
    fn slirp_new(config: *const SlirpConfig, callbacks: *const SlirpCb, opaque: *mut c_void) -> *mut c_void;
    fn slirp_cleanup(slirp: *mut c_void);
    fn slirp_pollfds_fill_socket(
        slirp: *mut c_void,
        timeout: *mut u32,
        add_poll: AddPoll,
        opaque: *mut c_void,
    );
    fn slirp_pollfds_poll(
        slirp: *mut c_void,
        select_error: c_int,
        get_revents: GetRevents,
        opaque: *mut c_void,
    );
    fn slirp_input(slirp: *mut c_void, packet: *const u8, length: c_int);
    fn slirp_handle_timer(slirp: *mut c_void, id: c_int, cb_opaque: *mut c_void);
    fn slirp_add_hostfwd(
        slirp: *mut c_void,
        is_udp: c_int,
        host_addr: u32,
        host_port: c_int,
        guest_addr: u32,
        guest_port: c_int,
    ) -> c_int;
}

const GUEST_HTTP_PORT: c_int = 80;
const MAX_POLL_MS: u32 = 20;
const MAX_FRAMES_PER_PASS: usize = 64;
const SLIRP_POLL_IN: c_int = 1;
const SLIRP_POLL_OUT: c_int = 2;
const SLIRP_POLL_PRI: c_int = 4;
const SLIRP_POLL_ERR: c_int = 8;
const SLIRP_POLL_HUP: c_int = 16;

/// One board's attachment: the supervisor end of a nonblocking datagram socketpair.
#[derive(Clone, Debug)]
pub struct UserNetworkBoard {
    pub frame_descriptor: RawFd,
    /// Host address the forwards listen on.
    pub bind: std::net::Ipv4Addr,
    /// `(host port, guest port)` of every redirect.
    pub forwards: Vec<(u16, u16)>,
}

fn now_ns() -> i64 {
    let mut value = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: valid timespec.
    unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut value) };
    value.tv_sec * 1_000_000_000 + value.tv_nsec
}

struct Timer {
    callback: Option<TimerCb>,
    id: c_int,
    cb_opaque: *mut c_void,
    armed: bool,
    expire_ms: i64,
}

struct Board {
    frame_descriptor: RawFd,
    slirp: *mut c_void,
    timers: Vec<*mut Timer>,
}

// Boxed so that each board keeps a stable address for the libslirp callbacks.
#[allow(clippy::vec_box)]
struct SendBoards(Vec<Box<Board>>);
// SAFETY: the boards are owned by exactly one thread at a time (the hub before start, then the worker).
unsafe impl Send for SendBoards {}

extern "C" fn send_packet(buffer: *const c_void, length: usize, opaque: *mut c_void) -> isize {
    // SAFETY: the opaque pointer is the owning boxed Board, which outlives the instance.
    let board = unsafe { &*opaque.cast::<Board>() };
    // A full socket drops the frame like a congested wire; the guest's TCP retransmits.
    // SAFETY: slirp provides a valid buffer of `length` bytes.
    let sent = unsafe {
        libc::send(board.frame_descriptor, buffer, length, libc::MSG_DONTWAIT | libc::MSG_NOSIGNAL)
    };
    if sent < 0 {
        length as isize
    } else {
        sent
    }
}
extern "C" fn guest_error(_: *const c_char, _: *mut c_void) {}
extern "C" fn clock_get_ns(_: *mut c_void) -> i64 {
    now_ns()
}
extern "C" fn timer_new(
    callback: Option<TimerCb>,
    cb_opaque: *mut c_void,
    opaque: *mut c_void,
) -> *mut c_void {
    // SAFETY: as in `send_packet`; callbacks run on the single worker thread (or the creator before it starts).
    let board = unsafe { &mut *opaque.cast::<Board>() };
    let timer = Box::into_raw(Box::new(Timer { callback, id: 0, cb_opaque, armed: false, expire_ms: 0 }));
    board.timers.push(timer);
    timer.cast()
}
extern "C" fn timer_new_opaque(id: c_int, cb_opaque: *mut c_void, opaque: *mut c_void) -> *mut c_void {
    let timer = timer_new(None, cb_opaque, opaque).cast::<Timer>();
    // SAFETY: freshly created timer.
    unsafe { (*timer).id = id };
    timer.cast()
}
extern "C" fn timer_free(timer: *mut c_void, opaque: *mut c_void) {
    // SAFETY: as in `timer_new`.
    let board = unsafe { &mut *opaque.cast::<Board>() };
    board.timers.retain(|candidate| candidate.cast::<c_void>() != timer);
    // SAFETY: the timer was created by `timer_new` and is freed exactly once.
    drop(unsafe { Box::from_raw(timer.cast::<Timer>()) });
}
extern "C" fn timer_mod(timer: *mut c_void, expire_ms: i64, _: *mut c_void) {
    // SAFETY: a live timer created by `timer_new`.
    let value = unsafe { &mut *timer.cast::<Timer>() };
    value.armed = true;
    value.expire_ms = expire_ms;
}
extern "C" fn notify(_: *mut c_void) {}
extern "C" fn register_fd(_: c_int, _: *mut c_void) {}

extern "C" fn add_poll(fd: c_int, events: c_int, opaque: *mut c_void) -> c_int {
    // SAFETY: the opaque pointer is the Vec<pollfd> owned by the worker loop for this pass.
    let descriptors = unsafe { &mut *opaque.cast::<Vec<libc::pollfd>>() };
    let mut mask = 0;
    if events & SLIRP_POLL_IN != 0 {
        mask |= libc::POLLIN;
    }
    if events & SLIRP_POLL_OUT != 0 {
        mask |= libc::POLLOUT;
    }
    if events & SLIRP_POLL_PRI != 0 {
        mask |= libc::POLLPRI;
    }
    descriptors.push(libc::pollfd { fd, events: mask, revents: 0 });
    (descriptors.len() - 1) as c_int
}

extern "C" fn get_revents(index: c_int, opaque: *mut c_void) -> c_int {
    // SAFETY: as in `add_poll`.
    let descriptors = unsafe { &*opaque.cast::<Vec<libc::pollfd>>() };
    let Some(entry) = usize::try_from(index).ok().and_then(|slot| descriptors.get(slot)) else {
        return 0;
    };
    let mut result = 0;
    if entry.revents & libc::POLLIN != 0 {
        result |= SLIRP_POLL_IN;
    }
    if entry.revents & libc::POLLOUT != 0 {
        result |= SLIRP_POLL_OUT;
    }
    if entry.revents & libc::POLLPRI != 0 {
        result |= SLIRP_POLL_PRI;
    }
    if entry.revents & libc::POLLERR != 0 {
        result |= SLIRP_POLL_ERR;
    }
    if entry.revents & libc::POLLHUP != 0 {
        result |= SLIRP_POLL_HUP;
    }
    result
}

fn fire_due_timers(board: &mut Board) {
    let now_ms = now_ns() / 1_000_000;
    // Callbacks may free or arm timers, so collect the due ones first.
    let mut due = Vec::new();
    for timer in &board.timers {
        // SAFETY: timers in the list are live.
        let value = unsafe { &mut **timer };
        if value.armed && value.expire_ms <= now_ms {
            value.armed = false;
            due.push(*timer);
        }
    }
    for timer in due {
        if !board.timers.contains(&timer) {
            continue;
        }
        // SAFETY: still in the list, therefore live.
        let (callback, id, cb_opaque) = unsafe { ((*timer).callback, (*timer).id, (*timer).cb_opaque) };
        match callback {
            Some(function) => function(cb_opaque),
            // SAFETY: valid slirp instance on its owning thread.
            None => unsafe { slirp_handle_timer(board.slirp, id, cb_opaque) },
        }
    }
}

fn run(mut boards: SendBoards, stop: &AtomicBool, wake: RawFd) {
    // libslirp writes to host clients that may already have closed; the supervisor treats SIGPIPE as a stop request,
    // so this thread blocks it and such writes fail with EPIPE instead.
    // SAFETY: standard signal-mask manipulation for the calling thread.
    unsafe {
        let mut blocked: libc::sigset_t = std::mem::zeroed();
        libc::sigemptyset(&mut blocked);
        libc::sigaddset(&mut blocked, libc::SIGPIPE);
        libc::pthread_sigmask(libc::SIG_BLOCK, &blocked, std::ptr::null_mut());
    }
    let mut descriptors: Vec<libc::pollfd> = Vec::new();
    let mut frame = [0u8; 4096];
    while !stop.load(Ordering::SeqCst) {
        descriptors.clear();
        descriptors.push(libc::pollfd { fd: wake, events: libc::POLLIN, revents: 0 });
        let mut timeout_ms = MAX_POLL_MS;
        let slots: Vec<usize> = boards
            .0
            .iter()
            .map(|board| {
                descriptors.push(libc::pollfd {
                    fd: board.frame_descriptor,
                    events: libc::POLLIN,
                    revents: 0,
                });
                descriptors.len() - 1
            })
            .collect();
        for board in &boards.0 {
            // SAFETY: valid instance; the context is the descriptor vector for this pass.
            unsafe {
                slirp_pollfds_fill_socket(
                    board.slirp,
                    &mut timeout_ms,
                    add_poll,
                    (&mut descriptors as *mut Vec<libc::pollfd>).cast(),
                )
            };
            let now_ms = now_ns() / 1_000_000;
            for timer in &board.timers {
                // SAFETY: live timer.
                let value = unsafe { &**timer };
                if value.armed {
                    timeout_ms = timeout_ms.min((value.expire_ms - now_ms).max(0) as u32);
                }
            }
        }
        // SAFETY: valid pollfd array.
        let ready = unsafe {
            libc::poll(
                descriptors.as_mut_ptr(),
                descriptors.len() as libc::nfds_t,
                timeout_ms.min(MAX_POLL_MS) as c_int,
            )
        };
        if ready < 0 && std::io::Error::last_os_error().raw_os_error() != Some(libc::EINTR) {
            break;
        }
        if descriptors[0].revents != 0 {
            break;
        }
        for (index, board) in boards.0.iter_mut().enumerate() {
            if descriptors[slots[index]].revents & libc::POLLIN != 0 {
                for _ in 0..MAX_FRAMES_PER_PASS {
                    // SAFETY: valid buffer; nonblocking receive.
                    let received = unsafe {
                        libc::recv(
                            board.frame_descriptor,
                            frame.as_mut_ptr().cast(),
                            frame.len(),
                            libc::MSG_DONTWAIT,
                        )
                    };
                    if received <= 0 {
                        break;
                    }
                    // SAFETY: valid instance and frame of `received` bytes.
                    unsafe { slirp_input(board.slirp, frame.as_ptr(), received as c_int) };
                }
            }
            // SAFETY: valid instance; revents were filled by the poll above.
            unsafe {
                slirp_pollfds_poll(
                    board.slirp,
                    c_int::from(ready < 0),
                    get_revents,
                    (&mut descriptors as *mut Vec<libc::pollfd>).cast(),
                )
            };
            fire_due_timers(board);
        }
    }
    for board in &mut boards.0 {
        // SAFETY: the instance is released exactly once, on its owning thread.
        unsafe { slirp_cleanup(board.slirp) };
        for timer in board.timers.drain(..) {
            // SAFETY: leftover timers were created by `timer_new`.
            drop(unsafe { Box::from_raw(timer) });
        }
    }
}

pub struct UserNetworkHub {
    stop: Arc<AtomicBool>,
    wake_write: RawFd,
    wake_read: RawFd,
    worker: Option<JoinHandle<()>>,
}

fn address(text: &str) -> u32 {
    // The network-order representation of an in_addr is the little-endian read of the octets on this host.
    let octets: std::net::Ipv4Addr = text.parse().expect("constant address");
    u32::from_ne_bytes(octets.octets())
}

impl UserNetworkHub {
    /// Descriptors are borrowed and must outlive the hub.
    pub fn start(requested: &[UserNetworkBoard]) -> Result<Self, String> {
        if requested.is_empty() {
            return Err("no boards".into());
        }
        let mut wake = [0 as RawFd; 2];
        // SAFETY: valid array for the pipe ends.
        if unsafe { libc::pipe2(wake.as_mut_ptr(), libc::O_CLOEXEC | libc::O_NONBLOCK) } != 0 {
            return Err(format!("wake pipe: {}", std::io::Error::last_os_error()));
        }
        let callbacks = Box::leak(Box::new(SlirpCb {
            send_packet: Some(send_packet),
            guest_error: Some(guest_error),
            clock_get_ns: Some(clock_get_ns),
            timer_new: Some(timer_new),
            timer_free: Some(timer_free),
            timer_mod: Some(timer_mod),
            register_poll_fd: Some(register_fd),
            unregister_poll_fd: Some(register_fd),
            notify: Some(notify),
            init_completed: None,
            timer_new_opaque: Some(timer_new_opaque),
            register_poll_socket: Some(register_fd),
            unregister_poll_socket: Some(register_fd),
        })) as *const SlirpCb;
        let hostname = CString::new("smoothie").expect("constant");
        let mut boards = SendBoards(Vec::new());
        let mut error = String::new();
        for (index, request) in requested.iter().enumerate() {
            let mut board = Box::new(Board {
                frame_descriptor: request.frame_descriptor,
                slirp: std::ptr::null_mut(),
                timers: Vec::new(),
            });
            // SAFETY: all-zero is a valid SlirpConfig (null pointers, false flags).
            let mut config: SlirpConfig = unsafe { std::mem::zeroed() };
            config.version = 4;
            config.restricted = 1; // the guest cannot open outbound connections
            config.in_enabled = true;
            config.vnetwork = address("10.0.2.0");
            config.vnetmask = address("255.255.255.0");
            config.vhost = address("10.0.2.2");
            config.vdhcp_start = address("10.0.2.15");
            config.vnameserver = address("10.0.2.3");
            config.vhostname = hostname.as_ptr();
            config.if_mtu = 1500;
            config.if_mru = 1500;
            config.disable_host_loopback = true; // the guest cannot reach host loopback services
            config.disable_dns = true;
            let opaque: *mut Board = &mut *board;
            // SAFETY: the config and callbacks are valid; the board's heap address is stable inside its Box.
            board.slirp = unsafe { slirp_new(&config, callbacks, opaque.cast()) };
            if board.slirp.is_null() {
                error = format!("cannot create user network for board {index}");
                boards.0.push(board);
                break;
            }
            for &(port, guest) in &request.forwards {
                // SAFETY: valid instance.
                let result = unsafe {
                    slirp_add_hostfwd(
                        board.slirp,
                        0,
                        u32::from_ne_bytes(request.bind.octets()),
                        c_int::from(port),
                        address("10.0.2.15"),
                        c_int::from(guest),
                    )
                };
                if result != 0 {
                    error = format!(
                        "cannot listen on {}:{port}: {}",
                        request.bind,
                        std::io::Error::last_os_error()
                    );
                    break;
                }
            }
            boards.0.push(board);
            if !error.is_empty() {
                break;
            }
        }
        if !error.is_empty() {
            for board in &mut boards.0 {
                if !board.slirp.is_null() {
                    // SAFETY: valid instance, released once.
                    unsafe { slirp_cleanup(board.slirp) };
                }
                for timer in board.timers.drain(..) {
                    // SAFETY: created by `timer_new`.
                    drop(unsafe { Box::from_raw(timer) });
                }
            }
            // SAFETY: closing the pipe ends created above.
            unsafe {
                libc::close(wake[0]);
                libc::close(wake[1]);
            }
            return Err(error);
        }
        let stop = Arc::new(AtomicBool::new(false));
        let thread_stop = Arc::clone(&stop);
        let wake_read = wake[0];
        let worker = std::thread::Builder::new()
            .name("user-network".into())
            .spawn(move || run(boards, &thread_stop, wake_read))
            .map_err(|spawn| format!("cannot start user network thread: {spawn}"))?;
        Ok(Self { stop, wake_write: wake[1], wake_read: wake[0], worker: Some(worker) })
    }
}

impl Drop for UserNetworkHub {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let byte = 1u8;
        // SAFETY: writing one byte to the owned pipe.
        unsafe { libc::write(self.wake_write, (&byte as *const u8).cast(), 1) };
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
        // SAFETY: closing the owned pipe ends.
        unsafe {
            libc::close(self.wake_read);
            libc::close(self.wake_write);
        }
    }
}
