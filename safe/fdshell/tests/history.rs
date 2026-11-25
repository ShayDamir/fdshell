#![allow(clippy::unwrap_used)]

//! The history layer's pty rows (task #644): what the list does to the terminal and to
//! `HISTFILE`, measured against bash 5.3.9 on this host on 2026-11-25 and written in the
//! module docs. Every rule these rows pin is one measurement, named in the row.
//!
//! The harness is the repo's own pty shape (`script -qec <bin>`, a copy per test file —
//! `tests/ignoreeof.rs`, `tests/repl.rs`): the pace is the child's first output (the first
//! prompt, drawn after raw mode is on — task #643's D2), never a sleep; every row ends by
//! the child exiting, so the event is the exit; assertions are `contains`/count matches,
//! never echo tallies. `HISTFILE` is **set by the row**, never inherited.

use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt as _;
use std::os::unix::io::AsRawFd;
use std::process::{Child, Command, Stdio};
use std::str;
use std::time::{Duration, Instant};
use sys::poll::{POLLIN, PollFd, poll};

const BIN: &str = env!("CARGO_BIN_EXE_fdshell");

/// The event loop's bound — the repo's documented one: strictly under nextest's
/// 10 s `slow-timeout`.
const SETTLE: Duration = Duration::from_secs(5);

/// The `poll` timeout, i.e. the event loop's cadence.
const POLL_STEP_MS: i32 = 50;

/// Bytes one poll-guarded read takes; pty lines are far shorter.
const CHUNK: usize = 1024;

/// The up arrow, as the decoder names it: `ESC [ A` (task #641).
const UP: &str = "\x1b[A";

/// Accept-line, as the keymap names it: Ctrl+M (task #642).
const ENTER: &str = "\r";

/// The down arrow: `ESC [ B` (task #641).
const DOWN: &str = "\x1b[B";

/// Ctrl+D — the byte that ends the input once `ignoreeof` is off (the reference row is
/// `tests/ignoreeof.rs::eof_off_on_terminal_exits`, which writes one line, then this).
const EOF: &str = "\x04";

/// The line's submit key, spelled as the reference row spells it. The row below uses the same
/// bytes; `{ENTER}` (Ctrl+M) submits everywhere else in this file.
const SUBMIT: &str = "\n";

static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// A per-test scratch dir (pid + counter), removed on drop: pids are recycled, so the dir
/// must die with its process (LESSONS, task #255).
struct Scratch(std::path::PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

impl std::ops::Deref for Scratch {
    type Target = std::path::Path;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

/// A pid + counter scratch dir `fdshell-history-<tag>-<pid>-<counter>`, removed when the
/// test's guard drops; returns the dir plus the guard — bind both.
fn scratch(tag: &str) -> (String, Scratch) {
    let c = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "fdshell-history-{tag}-{}-{}",
        std::process::id(),
        c
    ));
    std::fs::create_dir_all(&dir).unwrap();
    (dir.to_str().unwrap().to_string(), Scratch(dir))
}

/// The file the row is about: `path` inside `dir`, with `lines` written into it before the
/// child starts (the startup read's input). Returns the path as a string the row can name.
fn seeded(dir: &str, name: &str, lines: &[&str]) -> String {
    let path = std::path::Path::new(dir).join(name);
    let mut body = String::new();
    for line in lines {
        body.push_str(line);
        body.push('\n');
    }
    std::fs::write(&path, body).unwrap();
    path.to_str().unwrap().to_string()
}

/// The file as the shell left it, one entry per line — every measurement shows a newline on
/// every line, and a file bash creates gets mode `0600` while an existing file keeps its own
/// mode.
fn lines_of(path: &str) -> Vec<String> {
    let text =
        std::fs::read_to_string(path).unwrap_or_else(|why| panic!("reading {path:?}: {why}"));
    text.lines().map(str::to_string).collect()
}

/// The mode bits of a file's permissions, as the measurement reads them.
fn mode(perms: &std::fs::Permissions) -> u32 {
    perms.mode() & 0o777
}

/// The mode of a file the shell created, as the measurement reads it.
fn mode_of(path: &str) -> u32 {
    let meta = std::fs::metadata(path).unwrap();
    let mode = mode(&meta.permissions());
    mode & 0o777
}

fn poll_into(child: &mut Child, observed: &mut Vec<u8>) {
    let Some(pipe) = child.stdout.as_mut() else {
        return;
    };
    let mut pfd = [PollFd::new(pipe.as_raw_fd(), POLLIN)];
    if poll(&mut pfd, POLL_STEP_MS).unwrap() == 0 {
        return;
    }
    let mut buf = vec![0u8; CHUNK];
    let read = pipe.read(&mut buf).unwrap();
    buf.truncate(read);
    observed.append(&mut buf);
}

/// The pace before the input lands: wait for the child's first output — the first prompt,
/// which the session draws after it has entered raw mode (task #643) — so the bytes land
/// under the mode the row is about. The wait is the event, never a sleep (the epic's D2).
fn pace_first_output(child: &mut Child) {
    let deadline = Instant::now() + SETTLE;
    let mut drained = Vec::new();
    while drained.is_empty() && Instant::now() < deadline {
        poll_into(child, &mut drained);
    }
    drop(drained);
}

/// The REPL under a pty (`script -qec <bin>`, so `isatty(0)` is true), with `histfile` in the
/// child's environment (set by the row, never inherited). The input is written after the
/// first prompt; the row's last keys make the child exit, which is the event the loop waits
/// for. Returns everything read from the pty, so a prompt is assertable — the pty echoes the
/// input, so only `contains`/counts are meaningful.
fn run_tty(input: &str, histfile: Option<&str>) -> String {
    let mut command = Command::new("script");
    command
        .args(["-qec", BIN, "/dev/null"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(path) = histfile {
        command.env("HISTFILE", path);
    }
    let mut child = command.spawn().unwrap();
    let mut stdin = child.stdin.take().unwrap();
    if !input.is_empty() {
        pace_first_output(&mut child);
        stdin.write_all(input.as_bytes()).unwrap();
        stdin.flush().unwrap();
    }
    let mut observed: Vec<u8> = Vec::new();
    let deadline = Instant::now() + SETTLE;
    loop {
        if child.try_wait().unwrap().is_some() {
            break;
        }
        if Instant::now() >= deadline {
            break;
        }
        poll_into(&mut child, &mut observed);
    }
    // The pty's input is closed only once the child is done: the row's keystrokes reach the
    // shell before `script` leaves, and a child that outlived its own row is the harness's
    // to kill. Reads happen only on poll readiness (a blocking read would hang to the
    // slow-timeout).
    drop(stdin);
    if child.try_wait().unwrap().is_none() {
        let _ = child.kill();
    }
    let output = child.wait_with_output().unwrap();
    observed.extend_from_slice(&output.stdout);
    str::from_utf8(&observed).unwrap().to_string()
}

/// The REPL on piped stdin — the shell bash measures as **non-interactive**, which records
/// and writes nothing (measured; the reason the record point sits on the interactive path).
fn run_pipe(input: &str, histfile: &str) {
    let mut child = Command::new(BIN)
        .env("HISTFILE", histfile)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    drop(child.stdin.take().unwrap());
    child.wait_with_output().unwrap();
}

/// The exit write, on the path that ends input (two Ctrl+D on a terminal, `ignoreeof`
/// included): the `EXIT` trap runs first, then the file (`repl/run/finish.rs`).
#[test]
fn end_of_input_writes_the_list_at_the_end() {
    let (dir, _guard) = scratch("exit-write");
    let path = format!("{dir}/hist");
    let seen = run_tty(
        &format!("echo one{SUBMIT}set +o ignoreeof{SUBMIT}{EOF}"),
        Some(&path),
    );
    assert!(
        seen.contains("echo one"),
        "the line the row typed: {seen:?}"
    );
    assert_eq!(
        lines_of(&path),
        vec!["echo one".to_string(), "set +o ignoreeof".to_string()]
    );
    assert_eq!(
        mode_of(&path),
        0o600,
        "the mode bash gives a file it creates"
    );
}

/// The other path that ends the shell: the `exit` builtin (`intercept/exit.rs`), which runs
/// the same trap and the same write.
#[test]
fn the_exit_builtin_writes_the_list() {
    let (dir, _guard) = scratch("builtin-exit");
    let path = format!("{dir}/hist");
    run_tty(&format!("echo one{ENTER}exit{ENTER}"), Some(&path));
    assert_eq!(
        lines_of(&path),
        vec!["echo one".to_string(), "exit".to_string()]
    );
}

/// The default (`histappend` off, both measurements on a pty and `bash -c`): the file is
/// rewritten **from the list** — the startup read's lines included, which is why they come
/// back — while `histappend` would have kept the file's own content and appended only the
/// session's. `HISTSIZE=1` is what pulls the read line out of the list on the way (measured,
/// an assignment trims what is already there).
#[test]
fn the_default_rewrites_the_file_from_the_list() {
    let (dir, _guard) = scratch("replace");
    let path = seeded(&dir, "hist", &["PRE-EXISTING"]);
    run_tty(
        &format!("HISTSIZE=1{ENTER}echo one{ENTER}exit{ENTER}"),
        Some(&path),
    );
    assert_eq!(lines_of(&path), vec!["exit".to_string()]);
}

/// With `shopt -s histappend` on, the file keeps its own content and only the entries added
/// during this session are appended (measured on a pre-populated file).
#[test]
fn histappend_keeps_the_files_own_content() {
    let (dir, _guard) = scratch("append");
    let path = seeded(&dir, "hist", &["PRE-EXISTING"]);
    run_tty(
        &format!("shopt -s histappend{ENTER}echo one{ENTER}exit{ENTER}"),
        Some(&path),
    );
    assert_eq!(
        lines_of(&path),
        vec![
            "PRE-EXISTING".to_string(),
            "shopt -s histappend".to_string(),
            "echo one".to_string(),
            "exit".to_string(),
        ]
    );
}

/// A file whose name the shell did not know at startup is left alone by the default —
/// measured, it is not even created.
#[test]
fn a_file_it_did_not_know_at_startup_is_left_alone() {
    let (dir, _guard) = scratch("late-file");
    let path = format!("{dir}/hist");
    let typed = format!("HISTFILE={path}{ENTER}echo one{ENTER}exit{ENTER}");
    run_tty(&typed, None);
    assert!(
        !std::path::Path::new(&path).exists(),
        "bash creates nothing"
    );
}

/// …while `histappend` on writes it, with every entry (the same measurement's other half: an
/// assignment made mid-session moves the rule for what follows it).
#[test]
fn histappend_makes_a_file_named_mid_session_appear() {
    let (dir, _guard) = scratch("late-append");
    let path = format!("{dir}/hist");
    let typed =
        format!("shopt -s histappend{ENTER}HISTFILE={path}{ENTER}echo one{ENTER}exit{ENTER}");
    run_tty(&typed, None);
    assert_eq!(
        lines_of(&path),
        vec![
            "shopt -s histappend".to_string(),
            format!("HISTFILE={path}"),
            "echo one".to_string(),
            "exit".to_string(),
        ]
    );
}

/// `HISTFILESIZE`: unset means no cap, and a number caps the write to its newest lines —
/// measured. `0` truncates the file to nothing.
#[test]
fn the_file_cap_keeps_the_newest_lines() {
    let (dir, _guard) = scratch("cap");
    let path = seeded(&dir, "hist", &["PRE-EXISTING"]);
    let typed = format!("HISTFILESIZE=1{ENTER}echo one{ENTER}exit{ENTER}");
    run_tty(&typed, Some(&path));
    assert_eq!(lines_of(&path), vec!["exit".to_string()]);
    let other = seeded(&dir, "hist0", &["PRE-EXISTING"]);
    let typed = format!("HISTFILESIZE=0{ENTER}echo one{ENTER}exit{ENTER}");
    run_tty(&typed, Some(&other));
    assert_eq!(lines_of(&other), Vec::<String>::new());
}

/// `HISTSIZE` bounds the **list**, and an assignment mid-session trims what is already there
/// (measured, and the setter's own hook).
#[test]
fn histsize_bounds_the_list_and_an_assignment_trims_it() {
    let (dir, _guard) = scratch("bound");
    let path = format!("{dir}/hist");
    let typed = format!("HISTSIZE=2{ENTER}echo one{ENTER}echo two{ENTER}exit{ENTER}");
    run_tty(&typed, Some(&path));
    assert_eq!(
        lines_of(&path),
        vec!["echo two".to_string(), "exit".to_string()]
    );
}

/// The recall through the pty: `↑` from an empty prompt is the newest entry, the cursor lands
/// at its end (so Enter runs it), and the run is recorded like any other command — the list
/// the exit write hands over is the startup read's lines plus this session's, oldest first.
#[test]
fn recall_walks_the_list_and_the_run_is_recorded() {
    let (dir, _guard) = scratch("recall");
    let path = seeded(&dir, "hist", &["echo seeded-one", "echo seeded-two"]);
    let seen = run_tty(&format!("{UP}{ENTER}exit{ENTER}"), Some(&path));
    assert!(
        seen.contains("echo seeded-two"),
        "the recalled line: {seen:?}"
    );
    assert_eq!(
        lines_of(&path),
        vec![
            "echo seeded-one".to_string(),
            "echo seeded-two".to_string(),
            "echo seeded-two".to_string(),
            "exit".to_string(),
        ]
    );
}

/// Each further `↑` is the entry before that, and `↓` walks back down — one entry per key,
/// until a `↓` from the oldest entry returns the **bottom slot**: the line that was there
/// before the first movement, an empty one here (all measured). Enter on that slot submits a
/// blank input, which is recorded in neither list nor counter (measured), so the row's only
/// recorded commands are the seed's two lines and `exit`.
#[test]
fn down_returns_the_line_that_was_there_before_the_first_up() {
    let (dir, _guard) = scratch("down");
    let path = seeded(&dir, "hist", &["echo seeded-one", "echo seeded-two"]);
    run_tty(
        &format!("{UP}{UP}{DOWN}{DOWN}{ENTER}exit{ENTER}"),
        Some(&path),
    );
    assert_eq!(
        lines_of(&path),
        vec![
            "echo seeded-one".to_string(),
            "echo seeded-two".to_string(),
            "exit".to_string(),
        ]
    );
}

/// The split the measurement forced: `\!` counts the list and `\#` counts the session's
/// commands, so with one entry read from `HISTFILE` and one command run they answer 3 and 2 —
/// the same numbers bash gives on the same input (the unit rows in
/// `repl/prompt/value/shell/tests.rs` pin the split in-process).
#[test]
fn the_two_counters_split_once_the_list_is_not_empty() {
    let (dir, _guard) = scratch("counters");
    let path = seeded(&dir, "hist", &["echo seeded"]);
    let typed = format!("PS1='P[\\!]C[\\#] '{ENTER}exit{ENTER}");
    let seen = run_tty(&typed, Some(&path));
    assert!(seen.contains("P[3]C[2]"), "the second prompt: {seen:?}");
}

/// Measured: a shell whose stdin is a pipe records nothing and writes nothing, which is why
/// the record point is on the interactive path only.
#[test]
fn a_piped_shell_records_and_writes_nothing() {
    let (dir, _guard) = scratch("piped");
    let path = format!("{dir}/hist");
    run_pipe("echo one\nexit\n", &path);
    assert!(!std::path::Path::new(&path).exists(), "bash writes nothing");
}
