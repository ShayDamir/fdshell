#![allow(clippy::unwrap_used)]

use std::process::Command;
use std::str;

const BIN: &str = env!("CARGO_BIN_EXE_fdshell");
const FDSEND: &str = env!("CARGO_BIN_EXE_fdsend");

/// `fdshell -c script` as `(stdout, stderr, exit code)`.
fn run(script: &str) -> (String, String, i32) {
    let output = Command::new(BIN)
        .args(["-c", script])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .output()
        .unwrap();
    (
        str::from_utf8(&output.stdout).unwrap().to_string(),
        str::from_utf8(&output.stderr).unwrap().to_string(),
        output.status.code().unwrap_or(-1),
    )
}

/// A script that fills a memfd, rewinds it, and hands it to `fdsend`
/// under tag `m` into capture `%>%got`.
fn round_trip(capture: &str) -> String {
    format!(
        "builtin memfd %>%m; echo hello >%m; builtin lseek %m 0; \
         \"{FDSEND}\" m %m {capture}; cat <%got"
    )
}

#[test]
fn single_round_trip_returns_content_unmodified() {
    let (out, err, rc) = run(&round_trip("%>%got"));
    assert_eq!(rc, 0, "stderr={err}");
    assert!(out.ends_with("hello\n"), "stdout={out:?}");
}

#[test]
fn tagged_capture_accepts_only_its_tag() {
    let (out, err, rc) = run(&round_trip("%m>%got"));
    assert_eq!(rc, 0, "stderr={err}");
    assert!(out.ends_with("hello\n"), "stdout={out:?}");
}

#[test]
fn capture_under_another_tag_aborts_and_nothing_lands() {
    let (out, err, rc) = run(&round_trip("%other>%got"));
    assert_ne!(rc, 0, "stdout={out:?} stderr={err:?}");
    assert!(!out.contains("hello"), "stdout={out:?}");
}

#[test]
fn multiple_fds_one_tag_fill_a_bounded_capture() {
    let script = format!(
        "builtin memfd %>%a; echo first >%a; builtin lseek %a 0; \
         builtin memfd %>%b; echo second >%b; builtin lseek %b 0; \
         \"{FDSEND}\" m %a %b %m>%arr[2]; \
         for %x in %arr; do cat <%x; done"
    );
    let (out, err, rc) = run(&script);
    assert_eq!(rc, 0, "stderr={err}");
    assert!(out.ends_with("first\nsecond\n"), "stdout={out:?}");
}

#[test]
fn duplicate_fd_listing_sends_the_same_descriptor_twice() {
    let script = format!(
        "builtin memfd %>%m; echo dup >%m; builtin lseek %m 0; \
         \"{FDSEND}\" m %m %m %m>%arr[2]; \
         for %x in %arr; do builtin lseek %x 0 >/dev/null; cat <%x; done"
    );
    let (out, err, rc) = run(&script);
    assert_eq!(rc, 0, "stderr={err}");
    assert!(out.ends_with("dup\ndup\n"), "stdout={out:?}");
}

#[test]
fn bad_fd_number_fails_the_child() {
    let script = format!("\"{FDSEND}\" m notanumber %>%got; echo rc=$?");
    let (out, _err, _rc) = run(&script);
    assert!(out.contains("rc=1"), "stdout={out:?}");
}

#[test]
fn closed_fd_number_fails_the_child() {
    let script = format!("\"{FDSEND}\" m 999 %>%got; echo rc=$?");
    let (out, _err, _rc) = run(&script);
    assert!(out.contains("rc=1"), "stdout={out:?}");
}

#[test]
fn over_long_tag_fails_the_send() {
    let tag = "t".repeat(5000);
    let script = format!("builtin memfd %>%m; \"{FDSEND}\" {tag} %m %>%got; echo rc=$?");
    let (out, err, _rc) = run(&script);
    assert!(out.contains("rc=1"), "stdout={out:?}");
    assert!(err.contains("failed to send"), "stderr={err}");
}

/// `fdsend` run directly, outside fdshell, with a clean environment.
fn run_direct(args: &[&str], env: &[(&str, &str)]) -> (String, String, i32) {
    let mut command = Command::new(FDSEND);
    command.args(args).env_clear();
    // Keep the coverage profile file: `env_clear` would otherwise drop
    // `LLVM_PROFILE_FILE` and the child's coverage would never be merged.
    if let Ok(profile) = std::env::var("LLVM_PROFILE_FILE") {
        command.env("LLVM_PROFILE_FILE", profile);
    }
    for (name, value) in env {
        command.env(name, value);
    }
    let output = command
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .output()
        .unwrap();
    (
        str::from_utf8(&output.stdout).unwrap().to_string(),
        str::from_utf8(&output.stderr).unwrap().to_string(),
        output.status.code().unwrap_or(-1),
    )
}

#[test]
fn direct_run_without_socket_names_fdshell_socket() {
    let (_out, err, rc) = run_direct(&["m", "3"], &[]);
    assert_ne!(rc, 0);
    assert!(err.contains("FDSHELL_SOCKET"), "stderr={err}");
}

#[test]
fn direct_run_with_unparsable_socket_names_it_invalid() {
    let (_out, err, rc) = run_direct(&["m", "3"], &[("FDSHELL_SOCKET", "notanumber")]);
    assert_ne!(rc, 0);
    assert!(err.contains("FDSHELL_SOCKET"), "stderr={err}");
}

#[test]
fn direct_run_with_closed_socket_names_it_invalid() {
    let (_out, err, rc) = run_direct(&["m", "3"], &[("FDSHELL_SOCKET", "999")]);
    assert_ne!(rc, 0);
    assert!(err.contains("FDSHELL_SOCKET"), "stderr={err}");
}

#[test]
fn direct_run_without_arguments_is_an_error() {
    let (_out, err, rc) = run_direct(&[], &[]);
    assert_ne!(rc, 0);
    assert!(err.contains("missing tag"), "stderr={err}");
}

#[test]
fn direct_run_with_tag_only_is_an_error() {
    let (_out, err, rc) = run_direct(&["m"], &[]);
    assert_ne!(rc, 0);
    assert!(err.contains("missing file descriptor"), "stderr={err}");
}

#[test]
fn fdsend_ready_alone_succeeds_from_within_fdshell() {
    let script = format!("\"{FDSEND}\" ready; echo rc=$?");
    let (out, err, _rc) = run(&script);
    assert!(out.contains("rc=0"), "stdout={out:?} stderr={err}");
}

#[test]
fn direct_run_ready_with_an_fd_names_ready_takes_no_fds() {
    let (_out, err, rc) = run_direct(&["ready", "3"], &[]);
    assert_ne!(rc, 0);
    assert!(
        err.contains("ready takes no file descriptors"),
        "stderr={err}"
    );
}
