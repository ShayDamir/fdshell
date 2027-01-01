#![cfg_attr(test, allow(clippy::unwrap_used))]

use std::process::{Command, Output};
use std::str;
use testutil::Scratch;

const BIN: &str = env!("CARGO_BIN_EXE_fdshell");

fn run(dir: &std::path::Path, script: &str) -> Output {
    Command::new(BIN)
        .current_dir(dir)
        .args(["-c", script])
        .output()
        .unwrap()
}

fn stdout(out: &Output) -> String {
    str::from_utf8(&out.stdout).unwrap().to_string()
}

fn stderr(out: &Output) -> String {
    str::from_utf8(&out.stderr).unwrap().to_string()
}

/// Scratch root with an `allowed` and a `denied` subtree.
fn fixture() -> Scratch {
    let root = testutil::scratch("landlock");
    std::fs::create_dir(root.join("allowed")).unwrap();
    std::fs::create_dir(root.join("denied")).unwrap();
    std::fs::write(root.join("allowed/in"), b"ok\n").unwrap();
    std::fs::write(root.join("denied/out"), b"no\n").unwrap();
    root
}

const OPEN_ALLOWED: &str =
    "builtin openat2 --dirfd %CWD --flags O_RDONLY --flags O_DIRECTORY allowed %>%src; ";

/// Skip when Landlock is unavailable: the sys probe fails `ENOSYS`/
/// `EOPNOTSUPP` when the kernel has no Landlock (the verity tests' skip
/// discipline, via the probe rather than a shell rc, which is always 1).
fn available(_dir: &std::path::Path) -> bool {
    match sys::landlock::probe_version() {
        Ok(_) => true,
        Err(e) => {
            let errno = e.errno();
            if errno == sys::errno::ENOSYS || errno == sys::errno::EOPNOTSUPP {
                eprintln!("skipping landlock test: unavailable (errno {errno})");
                false
            } else {
                panic!("landlock probe failed unexpectedly with errno {errno}")
            }
        }
    }
}

#[test]
fn restrict_allows_inside_and_denies_outside() {
    let dir = fixture();
    if !available(&dir) {
        return;
    }
    let out = run(
        &dir,
        &format!(
            "{OPEN_ALLOWED}landlock --allow-rw %src --restrict; \
             builtin openat2 --dirfd %src --flags O_WRONLY --flags O_CREAT --flags O_TRUNC newfile %>%w; builtin echo write_rc=$?; \
             builtin openat2 --flags O_RDONLY denied/out %>%d; builtin echo denied_rc=$?"
        ),
    );
    assert_eq!(out.status.code(), Some(0), "stderr={}", stderr(&out));
    assert_eq!(
        stdout(&out),
        "write_rc=0\ndenied_rc=13\n",
        "an allowed write must succeed and an outside open must be EACCES"
    );
}

#[test]
fn restrict_ro_denies_writes_inside() {
    let dir = fixture();
    if !available(&dir) {
        return;
    }
    let out = run(
        &dir,
        &format!(
            "{OPEN_ALLOWED}landlock --allow-ro %src --restrict; \
             builtin openat2 --flags O_RDONLY allowed/in %>%f; builtin echo read_rc=$?; \
             builtin openat2 --dirfd %src --flags O_WRONLY --flags O_CREAT newfile %>%w; builtin echo write_rc=$?"
        ),
    );
    assert_eq!(out.status.code(), Some(0), "stderr={}", stderr(&out));
    assert_eq!(stdout(&out), "read_rc=0\nwrite_rc=13\n");
}

#[test]
fn missing_restrict_leaves_shell_unrestricted() {
    let dir = fixture();
    if !available(&dir) {
        return;
    }
    let out = run(
        &dir,
        &format!(
            "{OPEN_ALLOWED}landlock --allow-rw %src; builtin echo landlock_rc=$?; \
             builtin openat2 --flags O_RDONLY denied/out %>%d; builtin echo outside_rc=$?"
        ),
    );
    assert_eq!(out.status.code(), Some(0), "stderr={}", stderr(&out));
    assert_eq!(stdout(&out), "landlock_rc=1\noutside_rc=0\n");
    assert!(stderr(&out).contains("landlock"), "stderr={}", stderr(&out));
}

#[test]
fn unknown_var_leaves_shell_unrestricted() {
    let dir = fixture();
    if !available(&dir) {
        return;
    }
    let out = run(
        &dir,
        "landlock --allow-rw %nope --restrict; builtin echo landlock_rc=$?; \
         builtin openat2 --flags O_RDONLY denied/out %>%d; builtin echo outside_rc=$?",
    );
    assert_eq!(out.status.code(), Some(0), "stderr={}", stderr(&out));
    assert_eq!(stdout(&out), "landlock_rc=1\noutside_rc=0\n");
}

#[test]
fn builtin_prefix_is_rejected() {
    let dir = fixture();
    if !available(&dir) {
        return;
    }
    let out = run(
        &dir,
        &format!("{OPEN_ALLOWED}builtin landlock --allow-rw %src --restrict"),
    );
    assert_eq!(out.status.code(), Some(1), "stderr={}", stderr(&out));
    assert!(
        stderr(&out).contains("`builtin`/`command` prefix is not supported"),
        "stderr={}",
        stderr(&out)
    );
}

#[test]
fn capture_is_rejected() {
    let dir = fixture();
    if !available(&dir) {
        return;
    }
    let out = run(&dir, "landlock --allow-rw %src --restrict %>%out");
    assert_eq!(out.status.code(), Some(1), "stderr={}", stderr(&out));
    assert!(
        stderr(&out).contains("landlock: captures are not supported"),
        "stderr={}",
        stderr(&out)
    );
}

#[test]
fn bad_flag_is_rejected() {
    let dir = fixture();
    if !available(&dir) {
        return;
    }
    let out = run(&dir, "landlock --allow-rw %src --bogus --restrict");
    assert_eq!(out.status.code(), Some(1), "stderr={}", stderr(&out));
    assert!(stderr(&out).contains("landlock"), "stderr={}", stderr(&out));
}
