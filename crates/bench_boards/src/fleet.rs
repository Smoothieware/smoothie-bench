//! Launch description and process set for a fleet (port of `v2_launch.cpp`, `v2_*fleet_prepare.cpp` and `fleet_processes.cpp`).

use crate::child::{ChildProcess, ChildState, ChildStatus, FilesystemPolicy};
use crate::fleet_cards::{identity_of, validate_card_descriptors};
use crate::identity::{prepare_fleet_identities, IdentityInput};
use crate::storage::open_fleet_storage;
use crate::validation::{validate_fleet, validate_fleet_structure, InstanceDefinition};
use std::collections::BTreeSet;
use std::os::fd::RawFd;
use std::time::{Duration, Instant};

fn errno() -> i32 {
    std::io::Error::last_os_error().raw_os_error().unwrap_or(libc::EIO)
}

#[derive(Clone, Debug)]
pub struct InstanceLaunch {
    pub instance: InstanceDefinition,
    pub executable: String,
    pub arguments: Vec<String>,
    /// Borrowed until `start` returns; passed only to this instance.
    pub allowed_descriptors: Vec<RawFd>,
    pub filesystem: Option<FilesystemPolicy>,
    /// Write end that receives the child's stdout and stderr (borrowed; `None` inherits the bench's own).
    pub output_fd: Option<RawFd>,
}

pub(crate) fn stat_of(fd: RawFd) -> Result<libc::stat, i32> {
    let mut info: libc::stat = unsafe { std::mem::zeroed() };
    // SAFETY: valid stat buffer; an invalid descriptor yields an error.
    if unsafe { libc::fstat(fd, &mut info) } != 0 {
        Err(errno())
    } else {
        Ok(info)
    }
}

const TUNGETIFF: libc::c_ulong = 0x8004_54d2;
const IFF_TAP: i16 = 0x0002;
const IFF_NO_PI: i16 = 0x1000;
const IFF_VNET_HDR: i16 = 0x4000;

#[repr(C)]
struct IfReq {
    name: [u8; 16],
    flags: i16,
    pad: [u8; 22],
}

/// Validates the shape and identity of the descriptors and builds the child's command line.
/// With `user_link` the network descriptor is one end of a datagram socketpair and no TAP identity exists to check.
pub fn make_v2_launch(
    instance: &InstanceDefinition,
    executable: &str,
    tap_fd: RawFd,
    sd_fd: RawFd,
    link_up: bool,
    runtime_fds: &[RawFd],
    user_link: bool,
) -> Result<InstanceLaunch, i32> {
    if !validate_fleet(std::slice::from_ref(instance)).is_empty()
        || !executable.starts_with('/')
        || executable.contains('\0')
        || tap_fd < 3
        || sd_fd < 3
        || tap_fd == sd_fd
    {
        return Err(libc::EINVAL);
    }
    let sd_stat = stat_of(sd_fd)?;
    if sd_stat.st_mode & libc::S_IFMT != libc::S_IFDIR {
        return Err(libc::ENOTDIR);
    }
    // SAFETY: querying descriptor flags.
    let flags = unsafe { libc::fcntl(tap_fd, libc::F_GETFL) };
    if flags < 0 {
        return Err(errno());
    }
    if flags & libc::O_NONBLOCK == 0 {
        return Err(libc::EINVAL);
    }
    if user_link {
        let mut kind: libc::c_int = 0;
        let mut length = std::mem::size_of::<libc::c_int>() as libc::socklen_t;
        // SAFETY: valid output buffer and length.
        if unsafe {
            libc::getsockopt(
                tap_fd,
                libc::SOL_SOCKET,
                libc::SO_TYPE,
                (&mut kind as *mut libc::c_int).cast(),
                &mut length,
            )
        } != 0
        {
            return Err(errno());
        }
        if kind != libc::SOCK_DGRAM {
            return Err(libc::EINVAL);
        }
    } else {
        let mut request = IfReq { name: [0; 16], flags: 0, pad: [0; 22] };
        // SAFETY: TUNGETIFF fills one ifreq-sized structure.
        if unsafe { libc::ioctl(tap_fd, TUNGETIFF, &mut request as *mut IfReq) } != 0 {
            return Err(errno());
        }
        let length = request.name.iter().position(|byte| *byte == 0).unwrap_or(16);
        if request.flags & IFF_TAP == 0
            || request.flags & IFF_NO_PI == 0
            || request.flags & IFF_VNET_HDR != 0
            || instance.tap_name.as_bytes() != &request.name[..length]
        {
            return Err(libc::EINVAL);
        }
    }
    let root = std::ffi::CString::new(instance.sd_root.as_str()).map_err(|_| libc::EINVAL)?;
    // SAFETY: valid C string; the descriptor is closed below.
    let path_fd = unsafe {
        libc::open(root.as_ptr(), libc::O_PATH | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC)
    };
    if path_fd < 0 {
        return Err(errno());
    }
    let path_stat = stat_of(path_fd);
    // SAFETY: closing the descriptor opened above.
    unsafe { libc::close(path_fd) };
    let path_stat = path_stat?;
    if sd_stat.st_dev != path_stat.st_dev || sd_stat.st_ino != path_stat.st_ino {
        return Err(libc::EINVAL);
    }
    for fd in runtime_fds {
        // SAFETY: querying descriptor flags.
        if unsafe { libc::fcntl(*fd, libc::F_GETFD) } < 0 {
            return Err(errno());
        }
    }
    let link = if user_link {
        "user"
    } else if link_up {
        "up"
    } else {
        "down"
    };
    Ok(InstanceLaunch {
        instance: instance.clone(),
        executable: executable.to_string(),
        arguments: vec![tap_fd.to_string(), instance.mac.clone(), link.to_string(), sd_fd.to_string()],
        allowed_descriptors: vec![tap_fd, sd_fd],
        filesystem: Some(FilesystemPolicy { sd_root_fd: sd_fd, runtime_fds: runtime_fds.to_vec() }),
        output_fd: None,
    })
}

/// Network input of one board: a TAP descriptor (observed link state) or one end of a user-network socketpair.
#[derive(Clone, Debug)]
pub struct NetworkInput {
    /// Board number: its folder is `board<index>`.
    pub index: u16,
    pub tap_name: String,
    pub descriptor: RawFd,
    pub link_up: bool,
    pub user_link: bool,
}

pub struct StoredFleet {
    pub storage: crate::storage::FleetStorage,
    pub launches: Vec<InstanceLaunch>,
}

/// Opens the fleet storage under `root`, assigns persistent identities and builds one launch per board.
pub fn prepare_stored_fleet(
    root: &str,
    network: &[NetworkInput],
    executable: &str,
    runtime_fds: &[RawFd],
) -> Result<StoredFleet, Vec<String>> {
    if network.is_empty() || network.len() > 256 {
        return Err(vec!["fleet requires between 1 and 256 network inputs".into()]);
    }
    let canonical = match std::fs::canonicalize(root) {
        Ok(path) => path.to_string_lossy().into_owned(),
        Err(error) => return Err(vec![format!("cannot resolve fleet root: {error}")]),
    };
    let mut definitions = Vec::new();
    for input in network {
        let id = format!("board{}", input.index);
        if input.descriptor < 3 {
            return Err(vec![format!("{id}: invalid network descriptor")]);
        }
        definitions.push(InstanceDefinition {
            sd_root: format!("{canonical}/{id}/sd"),
            id,
            tap_name: input.tap_name.clone(),
            mac: String::new(),
        });
    }
    let errors = validate_fleet_structure(&definitions);
    if !errors.is_empty() {
        return Err(errors);
    }
    let indices: Vec<u16> = network.iter().map(|input| input.index).collect();
    let storage = open_fleet_storage(&canonical, &indices)
        .map_err(|error| vec![format!("fleet storage preparation failed (error {error})")])?;
    let states = storage.state_fds();
    let cards = storage.card_fds();
    let identities: Vec<IdentityInput> = definitions
        .iter()
        .zip(&states)
        .map(|(definition, state)| IdentityInput {
            definition: definition.clone(),
            state_directory_fd: *state,
        })
        .collect();
    let instances = prepare_fleet_identities(&identities)?;
    let mut launches = Vec::new();
    for (index, instance) in instances.iter().enumerate() {
        let input = &network[index];
        match make_v2_launch(
            instance,
            executable,
            input.descriptor,
            cards[index],
            input.link_up,
            runtime_fds,
            input.user_link,
        ) {
            Ok(launch) => launches.push(launch),
            Err(error) => {
                return Err(vec![format!("{}: launch validation failed (error {error})", instance.id)])
            }
        }
    }
    Ok(StoredFleet { storage, launches })
}

// ---- process set -------------------------------------------------------------------------------

#[derive(Clone, Debug, Default)]
pub struct ProcessStatus {
    pub id: String,
    pub start_error: i32,
    pub process: ChildStatus,
}

#[derive(Clone, Debug, Default)]
pub struct RestartResult {
    pub error: i32,
    pub forced: bool,
}

#[derive(Debug, Default)]
pub struct StopResult {
    /// True for each direct child that received the requested SIGTERM.
    pub terminated: Vec<bool>,
    pub error: i32,
    pub processes: Vec<ProcessStatus>,
    pub forced: Vec<bool>,
}

struct Entry {
    definition: InstanceDefinition,
    start_error: i32,
    process: ChildProcess,
    sd_identity: Option<(u64, u64)>,
}

#[derive(Default)]
pub struct FleetProcesses {
    entries: Vec<Entry>,
    started: bool,
}

impl FleetProcesses {
    /// Process id of board `index`'s current child (0 when none was started).
    pub fn pid(&self, index: usize) -> i32 {
        self.entries.get(index).map_or(0, |e| e.process.pid())
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Returns (errors, number of children that failed to start).
    pub fn start(&mut self, instances: &[InstanceLaunch]) -> (Vec<String>, usize) {
        if self.started {
            return (vec!["fleet has already been started".into()], 0);
        }
        let definitions: Vec<InstanceDefinition> =
            instances.iter().map(|instance| instance.instance.clone()).collect();
        let mut errors = validate_fleet(&definitions);
        if errors.is_empty() {
            errors = validate_card_descriptors(instances);
        }
        if !errors.is_empty() {
            return (errors, 0);
        }
        let mut identities = Vec::new();
        for instance in instances {
            match &instance.filesystem {
                None => identities.push(None),
                Some(policy) => match stat_of(policy.sd_root_fd) {
                    Ok(info) => identities.push(Some(identity_of(&info))),
                    Err(_) => {
                        return (
                            vec![format!("cannot retain opened SD identity: {}", instance.instance.id)],
                            0,
                        )
                    }
                },
            }
        }
        for (instance, identity) in instances.iter().zip(identities) {
            self.entries.push(Entry {
                definition: instance.instance.clone(),
                start_error: 0,
                process: ChildProcess::default(),
                sd_identity: identity,
            });
        }
        self.started = true;
        let mut failures = 0;
        for (entry, instance) in self.entries.iter_mut().zip(instances) {
            entry.process.output_fd = instance.output_fd;
            entry.start_error = entry.process.start(
                &instance.executable,
                &instance.arguments,
                &instance.allowed_descriptors,
                instance.filesystem.as_ref(),
            );
            if entry.start_error != 0 {
                failures += 1;
            }
        }
        (Vec::new(), failures)
    }

    pub fn poll(&mut self, index: usize) -> ProcessStatus {
        match self.entries.get_mut(index) {
            None => ProcessStatus {
                id: String::new(),
                start_error: libc::EINVAL,
                process: ChildStatus::default(),
            },
            Some(entry) => ProcessStatus {
                id: entry.definition.id.clone(),
                start_error: entry.start_error,
                process: entry.process.poll(),
            },
        }
    }

    /// Restarts one board with fresh borrowed grants for the same board definition and SD inode.
    /// Invalid identities or grants are rejected before the existing child is stopped.
    pub fn restart(
        &mut self,
        index: usize,
        launch: &InstanceLaunch,
        grace_ms: i32,
        kill_wait_ms: i32,
    ) -> RestartResult {
        let reject = |error: i32| RestartResult { error, forced: false };
        if index >= self.entries.len() || grace_ms < 0 || kill_wait_ms < 0 {
            return reject(libc::EINVAL);
        }
        let entry = &mut self.entries[index];
        if entry.definition != launch.instance || entry.sd_identity.is_some() != launch.filesystem.is_some() {
            return reject(libc::EINVAL);
        }
        let mut grants = BTreeSet::new();
        for fd in &launch.allowed_descriptors {
            if *fd < 3 || !grants.insert(*fd) {
                return reject(libc::EINVAL);
            }
            // SAFETY: querying descriptor flags.
            if unsafe { libc::fcntl(*fd, libc::F_GETFD) } < 0 {
                return reject(errno());
            }
        }
        if let Some(policy) = &launch.filesystem {
            if !grants.contains(&policy.sd_root_fd) {
                return reject(libc::EINVAL);
            }
            match stat_of(policy.sd_root_fd) {
                Err(error) => return reject(error),
                Ok(info) => {
                    if info.st_mode & libc::S_IFMT != libc::S_IFDIR
                        || entry.sd_identity != Some(identity_of(&info))
                    {
                        return reject(libc::EINVAL);
                    }
                }
            }
            for fd in &policy.runtime_fds {
                // SAFETY: querying descriptor flags.
                if unsafe { libc::fcntl(*fd, libc::F_GETFD) } < 0 {
                    return reject(errno());
                }
            }
        }
        let mut forced = false;
        let child = &mut entry.process;
        if child.poll().state == ChildState::Lost {
            return reject(libc::ECHILD);
        }
        if child.poll().state == ChildState::Running {
            let mut error = child.terminate();
            if error != 0 && error != libc::ECHILD {
                return reject(error);
            }
            let (mut status, wait_error) = child.wait_for(grace_ms);
            if wait_error != 0 {
                return reject(wait_error);
            }
            if status.state == ChildState::Running {
                error = child.force_kill();
                if error != 0 && error != libc::ECHILD {
                    return reject(error);
                }
                forced = error == 0;
                let (after, wait_error) = child.wait_for(kill_wait_ms);
                if wait_error != 0 {
                    return RestartResult { error: wait_error, forced };
                }
                status = after;
                if status.state == ChildState::Running {
                    return RestartResult { error: libc::ETIMEDOUT, forced };
                }
            }
            if status.state == ChildState::Lost {
                return RestartResult { error: libc::ECHILD, forced };
            }
        }
        entry.process = ChildProcess::default();
        entry.process.output_fd = launch.output_fd;
        entry.start_error = entry.process.start(
            &launch.executable,
            &launch.arguments,
            &launch.allowed_descriptors,
            launch.filesystem.as_ref(),
        );
        RestartResult { error: entry.start_error, forced }
    }

    /// Two shared deadlines bound graceful waiting and post-kill observation; Running results remain possible.
    pub fn stop_all(&mut self, grace_ms: i32, kill_wait_ms: i32) -> StopResult {
        let mut result = StopResult::default();
        if grace_ms < 0 || kill_wait_ms < 0 {
            result.error = libc::EINVAL;
            return result;
        }
        if !self.started {
            result.error = libc::ENOENT;
            return result;
        }
        result.forced = vec![false; self.entries.len()];
        result.terminated = vec![false; self.entries.len()];
        let mut set_error = |result: &mut StopResult, error: i32| {
            if error != 0 && result.error == 0 {
                result.error = error;
            }
        };
        for (index, entry) in self.entries.iter_mut().enumerate() {
            if entry.process.poll().state != ChildState::Running {
                continue;
            }
            let mut error = entry.process.terminate();
            if error == 0 {
                result.terminated[index] = true;
            } else if error == libc::ECHILD && entry.process.poll().state != ChildState::Running {
                error = 0;
            }
            set_error(&mut result, error);
        }
        let wait_to = |entries: &mut Vec<Entry>,
                       result: &mut StopResult,
                       deadline: Instant,
                       set_error: &mut dyn FnMut(&mut StopResult, i32)| {
            for entry in entries.iter_mut() {
                let remaining = deadline.saturating_duration_since(Instant::now());
                let (status, error) = entry.process.wait_for(remaining.as_micros().div_ceil(1000) as i32);
                set_error(result, error);
                if status.state == ChildState::Lost {
                    set_error(result, status.error);
                }
            }
        };
        wait_to(
            &mut self.entries,
            &mut result,
            Instant::now() + Duration::from_millis(grace_ms as u64),
            &mut set_error,
        );
        for (index, entry) in self.entries.iter_mut().enumerate() {
            if entry.process.poll().state != ChildState::Running {
                continue;
            }
            let mut error = entry.process.force_kill();
            if error == libc::ECHILD && entry.process.poll().state != ChildState::Running {
                error = 0;
            } else if error == 0 {
                result.forced[index] = true;
            }
            set_error(&mut result, error);
        }
        wait_to(
            &mut self.entries,
            &mut result,
            Instant::now() + Duration::from_millis(kill_wait_ms as u64),
            &mut set_error,
        );
        for index in 0..self.entries.len() {
            let current = self.poll(index);
            if current.process.state == ChildState::Running {
                set_error(&mut result, libc::ETIMEDOUT);
            }
            result.processes.push(current);
        }
        result
    }
}
