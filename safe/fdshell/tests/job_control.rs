#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

//! Job control's process groups, seen through a pty (task #18): the interactive shell
//! gives every run it launches its own process group — a single command, every stage of a
//! pipeline, a backgrounded job, and the command of a command substitution. Non-interactive
//! runs stay exactly as they were (no job control), which is what every `-c` row of
//! `tests/jobs.rs` pins.
//!
//! Each shape was measured against bash 5.3.9 in this same pty shape before pinning, in the
//! same order the rows run. Where the models part — a command substitution, which bash
//! leaves in the shell's group because fdshell runs a substitution's command through its
//! ordinary launch path, and bash's startup chatter and its async ` [1] 12345` report — the
//! row pins fdshell's answer and README's job-control section records the divergence.
//!
//! The harness's child is **not a session leader** — the `$SHELL` that runs it is (task #18's
//! measurement, recorded in LESSONS: "Test tty-gated behavior from safe-crate integration tests via `script`").
//! The shell can hold the terminal as its foreground group but never own it, and that is enough
//! for a hand-over *and* its reclaim, because the shell takes bash's `SIGTTOU` disposition at
//! startup — the LESSONS entry's other half. So the rows below pin the groups, and the rows that
//! hand the terminal to a job and go on to serve the *next* line are pinnable here too.
//!
//! Groups are read from `/proc/self/stat` (field 5), which a command reports about itself;
//! pids are not deterministic, so the rows pin the *relations* between the ids they parsed,
//! never an id. `ps` is not provisioned in the test environment, and the prompt session's
//! echo means nothing here is compared byte for byte.

use std::io::{Read, Write};
use std::os::unix::io::AsRawFd;
use std::process::{Child, Command, Stdio};
use std::str;
use sys::poll::{POLLIN, PollFd, poll};

const BIN: &str = env!("CARGO_BIN_EXE_fdshell");

/// The `poll` timeout, i.e. the event loop's cadence (`tests/repl.rs`, same shape).
const POLL_STEP_MS: i32 = 50;

/// Bytes one poll-guarded read takes; `/proc` lines are read whole by the kernel.
const CHUNK: usize = 1024;

/// The row's own settle: a backgrounded job needs the shell alive while it prints, and this
/// is the row's event (the job finishes well inside it; the whole row stays under nextest's
/// 10 s `slow-timeout`).
const SETTLE: &str = "sleep 0.5";

/// Poll std's own stdout pipe for [`POLL_STEP_MS`] and append what a poll-guarded read
/// yields: readiness means data or EOF is available, so the read cannot block. The fd is
/// std's own pipe, borrowed for one `poll`, so no fd-type rule is bent (STYLE §5.1).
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

/// Block until the child has produced **something** — the first prompt landing — or has
/// exited, so the input written after this lands while the prompt session owns the terminal
/// and the echo has exactly one producer (`tests/repl.rs`). Bytes read here are the row's
/// stream, so the caller keeps them in front of the rest.
fn pace_first_output(child: &mut Child, observed: &mut Vec<u8>) {
    loop {
        poll_into(child, observed);
        if !observed.is_empty() || child.try_wait().unwrap().is_some() {
            return;
        }
    }
}

/// Run `input` (one command per line) through the shell under a pty and report the whole
/// stream: the pty's echo of the input, the prompts, and the commands' output. The row ends
/// with `exit`, so the child's exit closes the pipes and the drain is the event — no sleep,
/// no kill (`tests/repl.rs::run_script`'s `Event::Exit` shape).
fn run_tty(input: &str) -> String {
    let mut child = Command::new("script")
        .args(["-qec", BIN, "/dev/null"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut observed: Vec<u8> = Vec::new();
    pace_first_output(&mut child, &mut observed);
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    drop(child.stdin.take().unwrap());
    let output = child.wait_with_output().unwrap();
    assert_eq!(output.status.code(), Some(0), "the shell's exit code");
    observed.extend_from_slice(&output.stdout);
    String::from_utf8_lossy(&observed).to_string()
}

/// `(pid, ppid, pgid)` of every `/proc/self/stat` line the commands printed — `/proc`'s
/// fields 1, 4 and 5 (`pid (comm) state ppid pgid …`). The pty's escape sequences ride in
/// front of a line, so the pid is found as the line's first all-digit token: three tokens
/// behind it sit the state field, the parent and the group.
fn stat_lines(out: &str) -> Vec<(i64, i64, i64)> {
    out.lines()
        .filter(|line| line.contains("(cat)"))
        .filter_map(|line| {
            let fields: Vec<&str> = line.split_whitespace().collect();
            let pid = fields
                .iter()
                .position(|field| field.chars().all(|c| c.is_ascii_digit()))?;
            Some((
                fields[pid].parse().unwrap(),
                fields.get(pid + 3)?.parse().unwrap(),
                fields.get(pid + 4)?.parse().unwrap(),
            ))
        })
        .collect()
}

/// The shell's own pid, read back from the `echo pid=$$` line every row types: the pty
/// echoes the typed line too, so the digits behind the marker are what tells the two apart.
fn shell_pid(out: &str) -> i64 {
    out.split_whitespace()
        .find_map(|token| {
            token
                .strip_prefix("pid=")
                .filter(|rest| !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit()))
        })
        .unwrap_or_else(|| panic!("no `pid=<digits>` token in {out:?}"))
        .parse()
        .unwrap()
}

/// The group a job owns is named by the job's **first** process: the reported process itself
/// when it is the shell's direct child (bash's shape, and fdshell's for a foreground
/// command), or its parent when the shell forked a subshell first (fdshell's shape for a
/// backgrounded job). Both are pinned here; the group is never the shell's own.
fn assert_owns_a_group(line: &(i64, i64, i64), shell: i64) {
    let (pid, ppid, pgid) = *line;
    assert_ne!(
        pid, shell,
        "the report is about a process of its own: {line:?}"
    );
    assert!(
        pgid == pid || pgid == ppid,
        "the group is named by the job's first process: {line:?}"
    );
    assert_ne!(
        pgid, shell,
        "the group belongs to the job, not the shell: {line:?}"
    );
}

/// A single command runs in a group of its own, so the group it reports is the one named by
/// its own pid (measured against bash: `pid == pgid`).
#[test]
fn a_single_command_owns_its_group() {
    let out = run_tty("cat /proc/self/stat\necho pid=$$\nexit\n");
    let lines = stat_lines(&out);
    assert_eq!(lines.len(), 1, "one command, one report: {out:?}");
    let (pid, _, pgid) = lines[0];
    assert_ne!(
        pid,
        shell_pid(&out),
        "the report is not the shell's own: {lines:?}"
    );
    assert_eq!(
        pgid, pid,
        "the job's group is named by its first process: {lines:?}"
    );
}

/// Every stage of a pipeline job shares **one** group, named by the first stage — so the line
/// printed by the stage that reads the pipe reports a group that is neither its own pid nor
/// the shell's (measured against bash: one line, `pid != pgid`).
#[test]
fn pipeline_stages_share_the_first_stages_group() {
    let out = run_tty("echo pid=$$\ncat /proc/self/stat | cat /proc/self/stat\nexit\n");
    let lines = stat_lines(&out);
    assert_eq!(
        lines.len(),
        1,
        "the reporting stage is the one that prints: {out:?}"
    );
    let (pid, _, pgid) = lines[0];
    let shell = shell_pid(&out);
    assert_ne!(pid, shell, "the stage is a process of its own: {lines:?}");
    assert_ne!(
        pgid, pid,
        "the group is named by the first stage, not this one: {lines:?}"
    );
    assert_ne!(
        pgid, shell,
        "the group belongs to the job, not the shell: {lines:?}"
    );
}

/// A backgrounded job owns its group too — the async subshell the shell forks for it is the
/// job's first process, and the command inherits that group (bash reaches the same rule
/// through its own shape, and adds its ` [1] 12345` report, which fdshell does not print at
/// the prompt).
#[test]
fn a_background_job_owns_its_group() {
    let out = run_tty(&format!(
        "cat /proc/self/stat &\necho pid=$$\n{SETTLE}\nexit\n"
    ));
    let lines = stat_lines(&out);
    assert_eq!(
        lines.len(),
        1,
        "one background command, one report: {out:?}"
    );
    assert_owns_a_group(&lines[0], shell_pid(&out));
}

/// A command substitution is a run the shell launches, so fdshell gives it a group — where
/// bash leaves a substitution's processes in the shell's group (measured: bash's report names
/// the shell's own group). The row pins fdshell's answer; README records the divergence.
#[test]
fn a_command_substitution_owns_its_group() {
    let out = run_tty("echo pid=$$\necho $(cat /proc/self/stat)\nexit\n");
    let lines = stat_lines(&out);
    assert_eq!(lines.len(), 1, "one substitution, one report: {out:?}");
    let (pid, _, pgid) = lines[0];
    let shell = shell_pid(&out);
    assert_ne!(
        pid, shell,
        "the substituted command is a process of its own: {lines:?}"
    );
    assert_ne!(
        pgid, shell,
        "the group belongs to the job, not the shell: {lines:?}"
    );
    assert_ne!(
        pgid, pid,
        "the group is named by the substitution's first process: {lines:?}"
    );
}

/// A pipeline **inside** a command substitution: both shells agree that the stages share one
/// group, and fdshell's is its own (bash leaves the whole substitution in the shell's group —
/// measured). The group is named by one of the stages, never by the shell.
#[test]
fn a_pipeline_inside_a_substitution_owns_its_group() {
    let out = run_tty("echo pid=$$\necho $(cat /proc/self/stat | cat /proc/self/stat)\nexit\n");
    let lines = stat_lines(&out);
    assert_eq!(
        lines.len(),
        1,
        "the reporting stage is the one that prints: {out:?}"
    );
    let (pid, _, pgid) = lines[0];
    let shell = shell_pid(&out);
    assert_ne!(
        pid, shell,
        "the reporting stage is a process of its own: {lines:?}"
    );
    assert_ne!(
        pgid, pid,
        "the group is named by the first stage, not this one: {lines:?}"
    );
    assert_ne!(
        pgid, shell,
        "the group belongs to the job, not the shell: {lines:?}"
    );
}
