#![cfg_attr(test, allow(clippy::unwrap_used))]

use std::process::{Command, Output};
use std::str;
use testutil::Scratch;

const BIN: &str = env!("CARGO_BIN_EXE_fdshell");

const SRC: &[u8] = b"hello world";

fn scratch(tag: &str) -> Scratch {
    let guard = testutil::scratch(&format!("splice-{tag}"));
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

/// Pipe read end to a file, no `COUNT`: runs to EOF (the write end is
/// unset first, so the pipe drains and the loop sees `0`).
#[test]
fn pipe_to_file_runs_to_eof() {
    let dir = scratch("pipe_to_file");
    let out = run(
        &dir,
        "builtin pipe %rd>%r %wr>%w; \
         builtin echo hello >%w; \
         unset %w; \
         builtin openat2 --flags O_WRONLY dst %>%out; \
         builtin splice %r %out",
    );
    assert_eq!(stdout(&out), "6\n", "stderr={}", stderr(&out));
    assert_eq!(read_dst(&dir), b"hello\n");
}

/// File to pipe write end with an explicit `COUNT`: only that many
/// bytes move, then `cat` drains the pipe.
#[test]
fn file_to_pipe_with_count() {
    let dir = scratch("file_to_pipe");
    let out = run(
        &dir,
        "builtin openat2 --flags O_RDONLY src %>%in; \
         builtin pipe %rd>%r %wr>%w; \
         builtin splice %in %w 5; \
         unset %w; \
         cat <%r",
    );
    assert_eq!(stdout(&out), "5\nhello", "stderr={}", stderr(&out));
}

/// A named `--flags` value is accepted by the builtin.
#[test]
fn pipe_to_file_with_flag() {
    let dir = scratch("pipe_to_file_flag");
    let out = run(
        &dir,
        "builtin pipe %rd>%r %wr>%w; \
         builtin echo hello >%w; \
         unset %w; \
         builtin openat2 --flags O_WRONLY dst %>%out; \
         builtin splice %r %out 6 --flags SPLICE_F_NONBLOCK",
    );
    assert_eq!(stdout(&out), "6\n", "stderr={}", stderr(&out));
    assert_eq!(read_dst(&dir), b"hello\n");
}

/// `SPLICE_F_NONBLOCK` on an empty pipe answers `EAGAIN` in the kernel,
/// not `0`: the builtin reports `0` and succeeds instead of failing
/// with rc 11.
#[test]
fn nonblock_empty_pipe_reports_zero() {
    let dir = scratch("nonblock_empty");
    let out = run(
        &dir,
        "builtin pipe %rd>%r %wr>%w; \
         builtin openat2 --flags O_WRONLY dst %>%out; \
         builtin splice %r %out 10 --flags SPLICE_F_NONBLOCK",
    );
    assert_eq!(out.status.code(), Some(0), "stderr={}", stderr(&out));
    assert_eq!(stdout(&out), "0\n", "stderr={}", stderr(&out));
    assert_eq!(read_dst(&dir), b"");
}

/// With the writer still open, `SPLICE_F_NONBLOCK` moves what is
/// available and then answers `EAGAIN`: the builtin prints the bytes
/// moved and succeeds, rather than failing with nothing printed.
#[test]
fn nonblock_partial_reports_moved() {
    let dir = scratch("nonblock_partial");
    let out = run(
        &dir,
        "builtin pipe %rd>%r %wr>%w; \
         builtin echo hello >%w; \
         builtin openat2 --flags O_WRONLY dst %>%out; \
         builtin splice %r %out 10 --flags SPLICE_F_NONBLOCK",
    );
    assert_eq!(out.status.code(), Some(0), "stderr={}", stderr(&out));
    assert_eq!(stdout(&out), "6\n", "stderr={}", stderr(&out));
    assert_eq!(read_dst(&dir), b"hello\n");
}

/// Neither end is a pipe: the kernel answers EINVAL.
#[test]
fn between_regular_files_errors() {
    let dir = scratch("file_to_file");
    let out = run(
        &dir,
        "builtin openat2 --flags O_RDONLY src %>%in; \
         builtin openat2 --flags O_WRONLY dst %>%out; \
         builtin splice %in %out",
    );
    // Syscall failures exit with the errno: EINVAL is 22.
    assert_eq!(out.status.code(), Some(22), "stderr={}", stderr(&out));
    assert_eq!(read_dst(&dir), b"");
}
