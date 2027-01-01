// mutants: --include-test landlock

//! Landlock syscalls (Linux 5.13): create a ruleset, add `PATH_BENEATH`
//! rules, and restrict the calling thread. `libc` exports only the syscall
//! numbers, so the wrappers go through `libc::syscall` like `openat2`.

mod uapi;

pub use uapi::{
    ACCESS_FS_ALL, ACCESS_FS_EXECUTE, ACCESS_FS_MAKE_DIR, ACCESS_FS_MAKE_FIFO, ACCESS_FS_MAKE_REG,
    ACCESS_FS_MAKE_SOCK, ACCESS_FS_MAKE_SYM, ACCESS_FS_READ_DIR, ACCESS_FS_READ_FILE,
    ACCESS_FS_REFER, ACCESS_FS_REMOVE_DIR, ACCESS_FS_REMOVE_FILE, ACCESS_FS_TRUNCATE,
    ACCESS_FS_WRITE_FILE, PathBeneathAttr, RulesetAttr,
};
use uapi::{CREATE_RULESET_VERSION, RESTRICT_SELF_NO_NEW_PRIVS, RULE_PATH_BENEATH};

use crate::fcntl::{F_SETFD, FD_CLOEXEC};
use crate::{LocalFd, SyscallError, cvt};

/// Highest Landlock ABI version the kernel supports, via
/// `landlock_create_ruleset(NULL, 0, LANDLOCK_CREATE_RULESET_VERSION)`.
/// `ENOSYS`/`EOPNOTSUPP` means Landlock is unavailable.
pub fn probe_version() -> Result<u32, SyscallError> {
    // SAFETY: SYS_landlock_create_ruleset (444) is valid on Linux x86_64;
    // a NULL attr with size 0 and the VERSION flag is the version query.
    cvt(unsafe {
        libc::syscall(
            libc::SYS_landlock_create_ruleset,
            core::ptr::null::<u8>(),
            0,
            CREATE_RULESET_VERSION,
        ) as isize
    })
    .map(|ret| ret as u32)
}

/// Create a ruleset handling only the filesystem rights in `handled_access_fs`.
pub fn create_ruleset(handled_access_fs: u64) -> Result<LocalFd, SyscallError> {
    let attr = RulesetAttr { handled_access_fs };
    // SAFETY: SYS_landlock_create_ruleset (444) is valid on Linux x86_64;
    // `attr` is a valid 8-byte buffer the kernel only reads.
    let ret = cvt(unsafe {
        libc::syscall(
            libc::SYS_landlock_create_ruleset,
            &raw const attr,
            core::mem::size_of_val(&attr),
            0,
        ) as isize
    })?;
    // SAFETY: `ret` is a valid open fd; `F_SETFD` with `FD_CLOEXEC`
    // establishes the `LocalFd` invariant regardless of the kernel's
    // documented (or undocumented) default for ruleset fds.
    cvt(unsafe { libc::fcntl(ret as i32, F_SETFD, FD_CLOEXEC) as isize })?;
    // SAFETY: `FD_CLOEXEC` is set above, satisfying the `LocalFd` invariant.
    Ok(unsafe { LocalFd::from_raw(ret as i32) })
}

/// Add a `PATH_BENEATH` rule allowing `allowed_access` beneath `parent_fd`.
pub fn add_rule(
    ruleset: &LocalFd,
    parent_fd: i32,
    allowed_access: u64,
) -> Result<(), SyscallError> {
    let attr = PathBeneathAttr {
        allowed_access,
        parent_fd,
    };
    // SAFETY: SYS_landlock_add_rule (445) is valid on Linux x86_64;
    // `ruleset` is a valid ruleset fd and `attr` a valid packed buffer the
    // kernel only reads; `parent_fd` names an open fd in this process.
    cvt(unsafe {
        libc::syscall(
            libc::SYS_landlock_add_rule,
            ruleset.as_raw() as i64,
            RULE_PATH_BENEATH as i64,
            &raw const attr,
            0,
        ) as isize
    })?;
    Ok(())
}

/// Enforce `ruleset` on the calling thread, setting `no_new_privs` only if
/// enforcement succeeds. Irreversible for this thread and its descendants.
pub fn restrict_self(ruleset: &LocalFd) -> Result<(), SyscallError> {
    #[cfg(coverage)]
    // Flush before the irreversible syscall, while the coverage
    // directory is still reachable (the `execveat` precedent): after
    // enforcement, `sys::exit`'s flush may be denied by the domain.
    crate::exit::flush_coverage();
    // SAFETY: SYS_landlock_restrict_self (446) is valid on Linux x86_64;
    // `ruleset` is a valid ruleset fd.
    cvt(unsafe {
        libc::syscall(
            libc::SYS_landlock_restrict_self,
            ruleset.as_raw() as i64,
            RESTRICT_SELF_NO_NEW_PRIVS as i64,
        ) as isize
    })?;
    Ok(())
}
