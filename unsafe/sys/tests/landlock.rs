#![allow(clippy::unwrap_used)]

use std::ffi::CString;
use std::os::unix::ffi::OsStrExt;

use sys::landlock::{
    ACCESS_FS_READ_DIR, ACCESS_FS_READ_FILE, ACCESS_FS_TRUNCATE, ACCESS_FS_WRITE_FILE, add_rule,
    create_ruleset, probe_version, restrict_self,
};
use sys::openat2::open;
use sys::siginfo::WaitStatus;

/// Landlock is unavailable when the probe fails `ENOSYS`/`EOPNOTSUPP`; skip
/// rather than fail (the verity tests' skip discipline).
fn available() -> bool {
    match probe_version() {
        Ok(v) => {
            assert!(v >= 1, "ABI version must start at 1");
            true
        }
        Err(e) => {
            let errno = e.errno();
            if errno == libc::ENOSYS || errno == libc::EOPNOTSUPP {
                eprintln!("skipping landlock test: unavailable (errno {errno})");
                false
            } else {
                panic!("probe_version failed unexpectedly with errno {errno}")
            }
        }
    }
}

fn cstr(path: &std::path::Path) -> CString {
    CString::new(path.as_os_str().as_bytes()).unwrap()
}

fn scratch_dir(name: &str) -> testutil::Scratch {
    testutil::scratch(name)
}

#[test]
fn probe_returns_an_abi_version() {
    available();
}

#[test]
fn create_ruleset_returns_a_cloexec_fd() {
    if !available() {
        return;
    }
    let rs = create_ruleset(ACCESS_FS_READ_FILE + ACCESS_FS_READ_DIR).unwrap();
    rs.verify().unwrap();
}

#[test]
fn create_ruleset_rejects_an_unknown_handled_bit() {
    if !available() {
        return;
    }
    match create_ruleset(1 << 63) {
        Err(err) => assert_eq!(err.errno(), libc::EINVAL, "got {err}"),
        Ok(_) => panic!("an unknown handled bit must be rejected"),
    }
}

#[test]
fn add_rule_rejects_a_bad_parent_fd() {
    if !available() {
        return;
    }
    let rs = create_ruleset(ACCESS_FS_READ_FILE + ACCESS_FS_READ_DIR).unwrap();
    let err = add_rule(&rs, -1, ACCESS_FS_READ_FILE).unwrap_err();
    assert_eq!(err.errno(), libc::EBADF, "got {err}");
}

#[test]
fn add_rule_rejects_rights_outside_handled() {
    if !available() {
        return;
    }
    let dir = scratch_dir("landlock-add");
    let parent = open(cstr(&dir).as_c_str(), sys::fcntl::O_DIRECTORY).unwrap();
    let rs = create_ruleset(ACCESS_FS_READ_FILE).unwrap();
    let err = add_rule(&rs, parent.as_raw(), ACCESS_FS_READ_DIR).unwrap_err();
    assert_eq!(err.errno(), libc::EINVAL, "got {err}");
}

#[test]
fn add_rule_accepts_a_directory_parent() {
    if !available() {
        return;
    }
    let dir = scratch_dir("landlock-add-ok");
    let parent = open(cstr(&dir).as_c_str(), sys::fcntl::O_DIRECTORY).unwrap();
    let rs = create_ruleset(ACCESS_FS_READ_FILE + ACCESS_FS_READ_DIR).unwrap();
    add_rule(
        &rs,
        parent.as_raw(),
        ACCESS_FS_READ_FILE + ACCESS_FS_READ_DIR,
    )
    .unwrap();
}

/// `restrict_self` on a non-ruleset fd fails without restricting the
/// process, exercising the wrapper's error return in-process.
#[test]
fn restrict_self_rejects_a_non_ruleset_fd() {
    if !available() {
        return;
    }
    let dir = scratch_dir("landlock-nonruleset");
    let parent = open(cstr(&dir).as_c_str(), sys::fcntl::O_DIRECTORY).unwrap();
    let err = restrict_self(&parent).unwrap_err();
    assert_eq!(err.errno(), libc::EBADFD, "got {err}");
}

/// `restrict_self` is irreversible, so it runs in a forked child (the
/// parent's domain must stay unrestricted): the child restricts to a
/// scratch dir, then an allowed open succeeds and a denied open fails
/// `EACCES`; the parent observes the exit code.
#[test]
fn restrict_self_enforces_in_a_forked_child() {
    if !available() {
        return;
    }
    let allowed = scratch_dir("landlock-allowed");
    let denied = scratch_dir("landlock-denied");
    std::fs::write(allowed.join("in"), b"ok\n").unwrap();
    std::fs::write(denied.join("out"), b"no\n").unwrap();
    let allowed_path = cstr(&allowed);
    let denied_path = cstr(&denied.join("out"));
    let allowed_file = cstr(&allowed.join("in"));

    let (pid, pidfd) = sys::fork_pidfd::fork_pidfd().unwrap();
    if pid.as_raw() == 0 {
        // Child: restrict, then probe both sides; exit 0 only if both hold.
        // LESSONS: a panicking forked child is caught by the libtest
        // harness, so catch unwinds and exit nonzero on panic.
        let outcome = std::panic::catch_unwind(|| {
            let parent = open(allowed_path.as_c_str(), sys::fcntl::O_DIRECTORY).unwrap();
            let handled = ACCESS_FS_READ_FILE
                + ACCESS_FS_READ_DIR
                + ACCESS_FS_WRITE_FILE
                + ACCESS_FS_TRUNCATE;
            let rs = create_ruleset(handled).unwrap();
            add_rule(&rs, parent.as_raw(), handled).unwrap();
            restrict_self(&rs).unwrap();
            let ok = open(allowed_file.as_c_str(), sys::fcntl::O_RDONLY).is_ok();
            let denied_errno = match open(denied_path.as_c_str(), sys::fcntl::O_RDONLY) {
                Ok(_) => -1,
                Err(e) => e.errno(),
            };
            ok && denied_errno == libc::EACCES
        });
        sys::exit(if outcome.is_ok_and(|ok| ok) { 0 } else { 1 });
    }
    let Some(pidfd) = pidfd else {
        panic!("parent fork must return a pidfd");
    };
    assert!(
        matches!(pidfd.wait_pidfd().unwrap(), WaitStatus::Exited(0)),
        "child must restrict successfully and deny the outside open"
    );
}
