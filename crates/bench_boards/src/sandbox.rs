//! Landlock filesystem confinement for firmware children (port of `sd_sandbox.cpp`).
//! Everything here runs in a forked child before `execve`, so it allocates nothing.

use std::os::fd::RawFd;

const EXECUTE: u64 = 1 << 0;
const WRITE_FILE: u64 = 1 << 1;
const READ_FILE: u64 = 1 << 2;
const READ_DIR: u64 = 1 << 3;
const REMOVE_DIR: u64 = 1 << 4;
const REMOVE_FILE: u64 = 1 << 5;
const MAKE_CHAR: u64 = 1 << 6;
const MAKE_DIR: u64 = 1 << 7;
const MAKE_REG: u64 = 1 << 8;
const MAKE_SOCK: u64 = 1 << 9;
const MAKE_FIFO: u64 = 1 << 10;
const MAKE_BLOCK: u64 = 1 << 11;
const MAKE_SYM: u64 = 1 << 12;
const REFER: u64 = 1 << 13;
const TRUNCATE: u64 = 1 << 14;
const CREATE_RULESET_VERSION: u32 = 1;
const RULE_PATH_BENEATH: libc::c_int = 1;

#[repr(C)]
struct RulesetAttr {
    handled_access_fs: u64,
}

#[repr(C, packed)]
struct PathBeneathAttr {
    allowed_access: u64,
    parent_fd: i32,
}

fn errno() -> i32 {
    // SAFETY: __errno_location always returns a valid thread-local pointer.
    unsafe { *libc::__errno_location() }
}

/// Restricts the calling process to read/write beneath `root_fd`, plus read/execute on each runtime descriptor.
/// Irreversible: call only in an isolated child. Returns 0 or an errno; an unsupported Landlock ABI fails closed.
pub fn restrict_filesystem(root_fd: RawFd, runtime_fds: &[RawFd]) -> i32 {
    // SAFETY: plain syscalls with valid, correctly sized arguments.
    unsafe {
        let mut info: libc::stat = std::mem::zeroed();
        if libc::fstat(root_fd, &mut info) < 0 {
            return errno();
        }
        if info.st_mode & libc::S_IFMT != libc::S_IFDIR {
            return libc::ENOTDIR;
        }
        let abi = libc::syscall(
            libc::SYS_landlock_create_ruleset,
            std::ptr::null::<RulesetAttr>(),
            0usize,
            CREATE_RULESET_VERSION,
        ) as i32;
        if abi < 0 {
            return errno();
        }
        if abi < 3 {
            return libc::EOPNOTSUPP;
        }
        let handled = EXECUTE
            | WRITE_FILE
            | READ_FILE
            | READ_DIR
            | REMOVE_DIR
            | REMOVE_FILE
            | MAKE_CHAR
            | MAKE_DIR
            | MAKE_REG
            | MAKE_SOCK
            | MAKE_FIFO
            | MAKE_BLOCK
            | MAKE_SYM
            | REFER
            | TRUNCATE;
        let allowed = WRITE_FILE
            | READ_FILE
            | READ_DIR
            | REMOVE_DIR
            | REMOVE_FILE
            | MAKE_DIR
            | MAKE_REG
            | REFER
            | TRUNCATE;
        let rules = RulesetAttr { handled_access_fs: handled };
        let fd = libc::syscall(
            libc::SYS_landlock_create_ruleset,
            &rules as *const RulesetAttr,
            std::mem::size_of::<RulesetAttr>(),
            0u32,
        ) as i32;
        if fd < 0 {
            return errno();
        }
        let mut path = PathBeneathAttr { allowed_access: allowed, parent_fd: root_fd };
        let mut error = 0;
        if libc::syscall(
            libc::SYS_landlock_add_rule,
            fd,
            RULE_PATH_BENEATH,
            &path as *const PathBeneathAttr,
            0u32,
        ) < 0
        {
            error = errno();
        }
        for runtime in runtime_fds {
            if error != 0 {
                break;
            }
            if libc::fstat(*runtime, &mut info) < 0 {
                error = errno();
                break;
            }
            let kind = info.st_mode & libc::S_IFMT;
            if kind != libc::S_IFREG && kind != libc::S_IFDIR {
                error = libc::EINVAL;
                break;
            }
            path.parent_fd = *runtime;
            path.allowed_access = READ_FILE | EXECUTE | if kind == libc::S_IFDIR { READ_DIR } else { 0 };
            if libc::syscall(
                libc::SYS_landlock_add_rule,
                fd,
                RULE_PATH_BENEATH,
                &path as *const PathBeneathAttr,
                0u32,
            ) < 0
            {
                error = errno();
            }
        }
        if error == 0 && libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) < 0 {
            error = errno();
        }
        if error == 0 && libc::syscall(libc::SYS_landlock_restrict_self, fd, 0u32) < 0 {
            error = errno();
        }
        libc::close(fd);
        error
    }
}
