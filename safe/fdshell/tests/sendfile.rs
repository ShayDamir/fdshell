#![cfg_attr(test, allow(clippy::unwrap_used))]

use std::process::{Command, Output};
use std::str;
use testutil::Scratch;

const BIN: &str = env!("CARGO_BIN_EXE_fdshell");

const SRC: &[u8] = b"hello world";

fn scratch(tag: &str) -> Scratch {
    let guard = testutil::scratch(&format!("sendfile-{tag}"));
    std::fs::write(guard.join("src"), SRC).unwrap();
    std::fs::write(guard.join("dst"), b"").unwrap();
    guard
}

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

fn read_dst(dir: &std::path::Path) -> Vec<u8> {
    std::fs::read(dir.join("dst")).unwrap()
}

/// The input must be a regular file: a pipe end is rejected by the
/// kernel, and the destination is untouched.
#[test]
fn pipe_input_errors() {
    let dir = scratch("pipe_input");
    let out = run(
        &dir,
        "builtin pipe %rd>%r %wr>%w; \
         builtin echo hello >%w; \
         unset %w; \
         builtin openat2 --flags O_WRONLY dst %>%out; \
         builtin sendfile %r %out",
    );
    // Syscall failures exit with the errno: EINVAL is 22.
    assert_eq!(out.status.code(), Some(22), "stderr={}", stderr(&out));
    assert_eq!(read_dst(&dir), b"");
}

/// This kernel's `sendfile` accepts a regular-file destination (see the
/// lesson in `docs/lessons/linux-syscalls-and-uapi.md`), so the builtin
/// copies and prints the byte count.
#[test]
fn regular_file_destination_copies() {
    let dir = scratch("file_to_file");
    let out = run(
        &dir,
        "builtin openat2 --flags O_RDONLY src %>%in; \
         builtin openat2 --flags O_WRONLY dst %>%out; \
         builtin sendfile %in %out 11",
    );
    assert_eq!(stdout(&out), "11\n", "stderr={}", stderr(&out));
    assert_eq!(read_dst(&dir), SRC);
}
