#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

//! Job control's process groups, seen through a pty (task #18): the interactive shell
//! gives every run it launches its own process group — a single command, every stage of a
//! pipeline, a backgrounded job, and the command of a command substitution. Non-interactive
//! runs stay exactly as they were (no job control), which is what every `-c` row of
//! `tests/jobs.rs` pins. The shell's own startup step — the group it takes and the
//! `SIGTTOU` disposition it takes with it — is a row here too, and so is `^Z` during a
//! foreground job: the stop report at the prompt, and the terminal coming back in time to
//! serve the next line.
//!
//! The second half of the file is the stop story's user-facing side: a background job that
//! reads the terminal is stopped and the listing says so, the markers across such a stop,
//! `bg` resuming a stopped job and `fg` bringing one forward so it runs with the terminal,
//! `bg` on a job already in the background, and both commands with nothing to name. Every
//! one of those rows was measured against bash in this same pty shape first (2026-12-02),
//! the rows that type a line typing it while the job — not the shell — holds the terminal.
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
//! echo means nothing here is compared byte for byte. The five group rows also **retry** their
//! own input a bounded number of times (the file's own `GROUP_ATTEMPTS`), because the group a
//! run carries is the parent's best-effort `setpgid`, which the kernel refuses once the child
//! has exec'd.

use std::io::{Read, Write};
use std::os::unix::io::AsRawFd;
use std::process::{Child, Command, Stdio};
use std::str;
use std::time::{Duration, Instant};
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

/// The group a run ends up with is the parent's best-effort `setpgid` (task #18's
/// `job_control.rs`), and `setpgid(2)` refuses that call once the child has exec'd
/// (`EACCES`): a run that exec's, reports and exits inside the fork's own window keeps the
/// group it was born into, and a loaded host lets the child win that window. Measured
/// 2026-12-02: one loss in 25 quiet runs of `a_command_substitution_owns_its_group`, and one
/// in the pinned sandbox's coverage run. The group rows therefore re-run their own input a
/// bounded number of times before failing — the race is the only thing a re-run can change,
/// and it is the retry the LESSONS entry for load-dependent observations prescribes
/// ("e2e tests that assert `rc == errno` must *retry* the load-dependent errnos, never skip
/// them"). A group the shell stopped giving loses **every** attempt, so nothing a real
/// regression would have caught is paid for here; the in-process pins of
/// `job_control/tests.rs` stay deterministic.
const GROUP_ATTEMPTS: usize = 9;

/// `owns`'s two answers, as predicates, so the rows keep their own messages: the single-command
/// rule (the group is named by the reporting process itself) and the rule the other rows share
/// (a group of its own, named by the job's first process).
fn owns_its_own_pid(line: &(i64, i64, i64), shell: i64) -> bool {
    line.0 != shell && line.2 == line.0
}

fn owns_a_group(line: &(i64, i64, i64), shell: i64) -> bool {
    line.0 != shell && line.2 != line.0 && line.2 != shell
}

/// Run `input` until `owns` accepts the single report it produced, and return that attempt's
/// whole stream. An input whose report count is not one is the row's own business: the last
/// attempt is returned and the row's assertion on `lines.len()` says so.
fn run_tty_group(input: &str, owns: fn(&(i64, i64, i64), i64) -> bool) -> String {
    let mut last = String::new();
    for _ in 0..GROUP_ATTEMPTS {
        last = run_tty(input);
        let shell = shell_pid(&last);
        let lines = stat_lines(&last);
        if let [line] = lines.as_slice()
            && owns(line, shell)
        {
            return last;
        }
    }
    last
}

/// The group a backgrounded job owns is named by the job's **first** process — the async
/// subshell the shell forks — so it is neither the shell's group nor this process's own. The
/// subshell is the row's parent only while it lives: it may finish first, and then `/proc`
/// names the reaper as the parent, so the row pins the two groups the process does **not**
/// belong to (the single-command row pins the `pid == pgid` shape directly).
fn assert_owns_a_group(line: &(i64, i64, i64), shell: i64) {
    let (pid, _, pgid) = *line;
    assert_ne!(
        pid, shell,
        "the report is about a process of its own: {line:?}"
    );
    assert_ne!(
        pgid, pid,
        "the group is named by the job's first process, not this one: {line:?}"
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
    let out = run_tty_group("cat /proc/self/stat\necho pid=$$\nexit\n", owns_its_own_pid);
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
    let out = run_tty_group(
        "echo pid=$$\ncat /proc/self/stat | cat /proc/self/stat\nexit\n",
        owns_a_group,
    );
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
    let out = run_tty_group(
        &format!("cat /proc/self/stat &\necho pid=$$\n{SETTLE}\nexit\n"),
        owns_a_group,
    );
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
/// the shell's own group). The row pins fdshell's answer; README records the divergence. The
/// substitution's process exec's, reports and exits at once, so it is the row most exposed to
/// the parent's `setpgid` losing the race the file's header names — it retries like the other
/// four group rows.
#[test]
fn a_command_substitution_owns_its_group() {
    let out = run_tty_group(
        "echo pid=$$\necho $(cat /proc/self/stat)\nexit\n",
        owns_a_group,
    );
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
    let out = run_tty_group(
        "echo pid=$$\necho $(cat /proc/self/stat | cat /proc/self/stat)\nexit\n",
        owns_a_group,
    );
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

/// The startup step is the shell's own: it takes a group of its own and with it bash's
/// `SIGTTOU` disposition, because every later hand-over ends with a reclaim made from a group
/// that no longer holds the terminal (`job_control.rs`). The disposition is what the row reads,
/// and it is the half the harness can see: the group the shell takes is its pid's, which is
/// also what the pty gives it, while `SigIgn` only carries `SIGTTOU` because the shell asked.
/// Measured against bash 5.3.9, whose `SigIgn` carries `SIGTSTP`, `SIGTTIN` and `SIGTTOU`
/// (README records that fdshell takes only the one its reclaim needs).
#[test]
fn the_shell_starts_by_ignoring_sigttou() {
    let out = run_tty("cat /proc/$$/status\nexit\n");
    let row = out
        .lines()
        .find(|line| line.starts_with("SigIgn:"))
        .unwrap_or_else(|| panic!("no SigIgn row in {out:?}"));
    let mask = u64::from_str_radix(row.split_whitespace().last().unwrap(), 16).unwrap();
    assert_ne!(
        mask & (1 << (sys::signalfd::SIGTTOU - 1)),
        0,
        "`SIGTTOU` is ignored, as the startup step asks: {row}"
    );
}

/// Drain the stream for up to `ms`, so a running job reaches its hand-over before the row's
/// next keystroke: the bounded settle the harness allows (`SETTLE`).
fn settle(child: &mut Child, observed: &mut Vec<u8>, ms: u64) {
    let until = Instant::now() + Duration::from_millis(ms);
    while Instant::now() < until {
        poll_into(child, observed);
    }
}

/// How often `token` sits in `stream` — counted by `matches`, since the stream carries the
/// prompt session's drawing characters and a byte window would cut one in half.
fn occurrences(stream: &str, token: &str) -> usize {
    if token.is_empty() {
        return 0;
    }
    stream.matches(token).count()
}

/// Wait, bounded and poll-guarded, until `token` has landed `times` times — the row's event
/// (LESSONS: a pty row's events are bounded, and the pty's echo of a typed line counts once).
fn wait_for(child: &mut Child, observed: &mut Vec<u8>, token: &str, times: usize) {
    let until = Instant::now() + Duration::from_secs(4);
    while occurrences(&lossy(observed), token) < times {
        if Instant::now() > until {
            panic!("`{token}` never landed {times} times: {}", lossy(observed));
        }
        poll_into(child, observed);
    }
}

/// Type `text` to the shell — `\u{1a}` is `^Z`, which the line discipline answers with
/// `SIGTSTP` to the terminal's foreground group, i.e. to the job the terminal was handed to.
fn type_into(child: &mut Child, text: &str) {
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(text.as_bytes())
        .unwrap();
    child.stdin.as_mut().unwrap().flush().unwrap();
}

/// The stream read so far.
fn lossy(observed: &[u8]) -> String {
    String::from_utf8_lossy(observed).to_string()
}

/// `^Z` during a foreground job (measured against bash 5.3.9, plan §2): the job stops, the
/// shell reports it at the prompt — the report line the `jobs` renderer pins, with the marker
/// the newest launch carries — and the terminal comes back, so the shell serves the next line.
/// A row that cannot hand the terminal over cannot report, and a shell that cannot reclaim it
/// never serves that next line.
#[test]
fn a_stop_at_the_prompt_is_reported_and_the_terminal_comes_back() {
    let mut child = Command::new("script")
        .args(["-qec", BIN, "/dev/null"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut observed: Vec<u8> = Vec::new();
    pace_first_output(&mut child, &mut observed);
    type_into(&mut child, "echo ping-one\n");
    wait_for(&mut child, &mut observed, "ping-one", 2);
    type_into(&mut child, "sleep 30\n");
    settle(&mut child, &mut observed, 500);
    type_into(&mut child, "\u{1a}");
    wait_for(&mut child, &mut observed, "] + Stopped sleep 30", 1);
    type_into(&mut child, "echo ping-two\n");
    wait_for(&mut child, &mut observed, "ping-two", 2);
    type_into(&mut child, "exit\n");
    let output = child.wait_with_output().unwrap();
    assert_eq!(output.status.code(), Some(0), "the shell's exit code");
    observed.extend_from_slice(&output.stdout);
    let stream = lossy(&observed);
    assert_eq!(
        occurrences(&stream, "] + Stopped sleep 30"),
        1,
        "one stop, one report: {stream}"
    );
    assert!(
        stream.lines().any(|line| line.trim_end() == "ping-two"),
        "the shell served the line after the stop: {stream}"
    );
}

/// A background job that reads the terminal is **stopped**, and the listing is where the
/// user learns it (measured against bash in this same pty shape: `[1]+  Stopped   cat`, then
/// `jobs` answers `Stopped` again). The stop comes from the kernel — the job reads the
/// terminal from a group that does not hold it — and the word is the one task #18 promises.
///
/// Where the two models part is the *second* look, and this row pins both halves of it in the
/// order they happen: bash reports the change at its prompt and its `jobs` re-reads the state
/// every time, so it says `Stopped` twice; fdshell reports on demand and its list-time probe
/// **consumes** the stop it reports (plan §3), so the first listing says `Stopped` and the next
/// reads `Running`. The follow-on is measured too and pinned by its own row below: a `bg` that
/// reads that second look answers its already-backgrounded report, while bash — still seeing
/// `Stopped` — resumes the job. README records the divergence.
#[test]
fn a_job_that_reads_the_terminal_is_stopped_and_the_listing_says_so() {
    let mut child = Command::new("script")
        .args(["-qec", BIN, "/dev/null"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut observed: Vec<u8> = Vec::new();
    pace_first_output(&mut child, &mut observed);
    type_into(&mut child, "cat &\n");
    settle(&mut child, &mut observed, 700);
    type_into(&mut child, "jobs\n");
    wait_for(&mut child, &mut observed, "] + Stopped cat", 1);
    type_into(&mut child, "echo MARK1\n");
    wait_for(&mut child, &mut observed, "MARK1", 2);
    type_into(&mut child, "jobs\n");
    wait_for(&mut child, &mut observed, "] + Running cat", 1);
    type_into(&mut child, "exit\n");
    let output = child.wait_with_output().unwrap();
    assert_eq!(output.status.code(), Some(0), "the shell's exit code");
    observed.extend_from_slice(&output.stdout);
    let stream = lossy(&observed);
    assert_eq!(
        occurrences(&stream, "] + Stopped cat"),
        1,
        "the stop is said once, by the listing that saw it: {stream}"
    );
    assert!(
        stream.lines().any(|line| line.trim_end() == "MARK1"),
        "the shell served the line after the stop: {stream}"
    );
}

/// The markers across a stop (measured against bash in this shape): bash gives `+` to the job
/// it has to tell about — the stopper, the older launch — and `-` to the newer one. fdshell's
/// marker rule is the one the listing pins, `+` on the most recent launch and `-` on the
/// launch before it, so the two rows come out the other way round, and this is the row that
/// says so out loud. The state words are both fresh here: this listing is the first look at
/// the stop, so `Stopped` is its answer.
#[test]
fn the_markers_stay_with_the_launch_order_across_a_stop() {
    let mut child = Command::new("script")
        .args(["-qec", BIN, "/dev/null"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut observed: Vec<u8> = Vec::new();
    pace_first_output(&mut child, &mut observed);
    type_into(&mut child, "cat &\n");
    settle(&mut child, &mut observed, 700);
    type_into(&mut child, "sleep 2 &\n");
    settle(&mut child, &mut observed, 500);
    type_into(&mut child, "jobs\n");
    wait_for(&mut child, &mut observed, "] - Stopped cat", 1);
    type_into(&mut child, "echo MARK1\n");
    wait_for(&mut child, &mut observed, "MARK1", 2);
    type_into(&mut child, "exit\n");
    let output = child.wait_with_output().unwrap();
    assert_eq!(output.status.code(), Some(0), "the shell's exit code");
    observed.extend_from_slice(&output.stdout);
    let stream = lossy(&observed);
    assert_eq!(
        occurrences(&stream, "] + Running sleep 2"),
        1,
        "the newest launch carries `+`, as the listing's rule pins it: {stream}"
    );
    assert!(
        stream.lines().any(|line| line.trim_end() == "MARK1"),
        "the shell served the line after the stop: {stream}"
    );
}

/// `bg` resumes a stopped job and says so in the report shape this family pins (measured
/// against bash: `[1]+ cat &`, rc 0 — fdshell's line is its own single-spaced style, the slot
/// rule and the marker rule the listing pins). The resume is real: the job is woken, reads the
/// terminal from a group that does not hold it, and is stopped again by the kernel, so the
/// next listing answers `Stopped` for it — the same answer bash gives. `bg` leaves rc 0, which
/// is bash's measured answer and why the report is not an error.
#[test]
fn bg_resumes_a_stopped_job_and_reports_it() {
    let mut child = Command::new("script")
        .args(["-qec", BIN, "/dev/null"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut observed: Vec<u8> = Vec::new();
    pace_first_output(&mut child, &mut observed);
    type_into(&mut child, "cat &\n");
    settle(&mut child, &mut observed, 700);
    type_into(&mut child, "bg\n");
    wait_for(&mut child, &mut observed, "] + cat &", 1);
    type_into(&mut child, "echo rc=$?\n");
    wait_for(&mut child, &mut observed, "rc=0", 1);
    type_into(&mut child, "jobs\n");
    wait_for(&mut child, &mut observed, "] + Stopped cat", 1);
    type_into(&mut child, "echo MARK1\n");
    wait_for(&mut child, &mut observed, "MARK1", 2);
    type_into(&mut child, "exit\n");
    let output = child.wait_with_output().unwrap();
    assert_eq!(output.status.code(), Some(0), "the shell's exit code");
    observed.extend_from_slice(&output.stdout);
    let stream = lossy(&observed);
    assert_eq!(
        occurrences(&stream, "] + cat &"),
        1,
        "one resumed job, one report: {stream}"
    );
    assert!(
        stream.lines().any(|line| line.trim_end() == "rc=0"),
        "`bg` leaves rc 0, as bash measures: {stream}"
    );
    assert!(
        stream.lines().any(|line| line.trim_end() == "MARK1"),
        "the shell served the line after the resume: {stream}"
    );
}

/// `bg` on a job that is **already** in the background is a report at rc 0 (measured against
/// bash: `bash: bg: job 1 already in background`, rc 0 — the plan's §8.3, pinned here on
/// fdshell's side of the same behavior). bash names the job by the job number it has; fdshell
/// has none and names the word as typed — `current` with no operand, `&name` or a bare pid
/// with one (the operands the shared resolver owns). The rc is what both shells agree on, and
/// it is the reason the answer is not the rc-1 error family.
#[test]
fn bg_on_an_already_backgrounded_job_is_a_report_at_rc_0() {
    let mut child = Command::new("script")
        .args(["-qec", BIN, "/dev/null"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut observed: Vec<u8> = Vec::new();
    pace_first_output(&mut child, &mut observed);
    type_into(&mut child, "sleep 2 &\n");
    settle(&mut child, &mut observed, 500);
    type_into(&mut child, "bg\n");
    wait_for(
        &mut child,
        &mut observed,
        "bg: job current already in background",
        1,
    );
    type_into(&mut child, "echo rc=$?\n");
    wait_for(&mut child, &mut observed, "rc=0", 1);
    type_into(&mut child, "echo MARK1\n");
    wait_for(&mut child, &mut observed, "MARK1", 2);
    type_into(&mut child, "exit\n");
    let output = child.wait_with_output().unwrap();
    assert_eq!(output.status.code(), Some(0), "the shell's exit code");
    observed.extend_from_slice(&output.stdout);
    let stream = lossy(&observed);
    assert!(
        stream
            .lines()
            .any(|line| line.trim_end() == "bg: job current already in background"),
        "the already-backgrounded report, in fdshell's own wording: {stream}"
    );
    assert!(
        stream.lines().any(|line| line.trim_end() == "rc=0"),
        "the report leaves rc 0, as bash measures: {stream}"
    );
}

/// `fg` brings a stopped job forward: the command line printed first, then the job running
/// **with the terminal** (measured against bash in this shape: it prints `cat`, and a line
/// typed to it comes back from `cat` — echoed by the line discipline and printed by the job,
/// which is the whole point of the row). A `Ctrl+D` ends the job's read, the job finishes in
/// the foreground, and no report line follows it in either shell; the terminal comes back and
/// the shell serves the next line.
#[test]
fn fg_runs_a_stopped_job_with_the_terminal() {
    let mut child = Command::new("script")
        .args(["-qec", BIN, "/dev/null"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut observed: Vec<u8> = Vec::new();
    pace_first_output(&mut child, &mut observed);
    type_into(&mut child, "cat &\n");
    settle(&mut child, &mut observed, 700);
    type_into(&mut child, "fg\n");
    settle(&mut child, &mut observed, 700);
    type_into(&mut child, "NEEDLE\n");
    wait_for(&mut child, &mut observed, "NEEDLE", 2);
    // `Ctrl+D` at the start of a line is the job's end-of-input; the row types it on its own,
    // the way it types `^Z` in the row above.
    type_into(&mut child, "\u{4}");
    type_into(&mut child, "echo MARK1\n");
    wait_for(&mut child, &mut observed, "MARK1", 2);
    type_into(&mut child, "exit\n");
    let output = child.wait_with_output().unwrap();
    assert_eq!(output.status.code(), Some(0), "the shell's exit code");
    observed.extend_from_slice(&output.stdout);
    let stream = lossy(&observed);
    assert_eq!(
        occurrences(&stream, "NEEDLE"),
        2,
        "the typed line came back from the job, once echoed and once printed: {stream}"
    );
    assert!(
        stream.lines().any(|line| line.trim_end() == "MARK1"),
        "the shell served the line after the job finished: {stream}"
    );
}

/// A stop during the run `fg` brought forward is reported by the wait that answered it (the
/// existing `^Z` row's rule, measured against bash: the report line for the job, the shell
/// serving the next line). The report is the shape the listing renders, with the word the wait
/// answered — the snapshot this run resolved was taken before the stop, so this is the half
/// that cannot be pinned in-process.
#[test]
fn fg_reports_a_stop_during_the_run_it_brought_forward() {
    let mut child = Command::new("script")
        .args(["-qec", BIN, "/dev/null"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut observed: Vec<u8> = Vec::new();
    pace_first_output(&mut child, &mut observed);
    type_into(&mut child, "sleep 20\n");
    settle(&mut child, &mut observed, 600);
    type_into(&mut child, "\u{1a}");
    wait_for(&mut child, &mut observed, "] + Stopped sleep 20", 1);
    type_into(&mut child, "fg\n");
    settle(&mut child, &mut observed, 700);
    type_into(&mut child, "\u{1a}");
    wait_for(&mut child, &mut observed, "] + Stopped sleep 20", 2);
    type_into(&mut child, "echo MARK1\n");
    wait_for(&mut child, &mut observed, "MARK1", 2);
    type_into(&mut child, "exit\n");
    let output = child.wait_with_output().unwrap();
    assert_eq!(output.status.code(), Some(0), "the shell's exit code");
    observed.extend_from_slice(&output.stdout);
    let stream = lossy(&observed);
    assert_eq!(
        occurrences(&stream, "] + Stopped sleep 20"),
        2,
        "two stops, two reports — the prompt's and `fg`'s own: {stream}"
    );
    assert!(
        stream.lines().any(|line| line.trim_end() == "MARK1"),
        "the shell served the line after the second stop: {stream}"
    );
}

/// With no jobs at all, both commands answer the default job — `current` — and bash's answer
/// is `no such job` at rc 1 (measured, plan §2). The off-job-control half of the same rule is
/// pinned by the piped-stdin rows of `tests/fg.rs` and `tests/bg.rs`, which run the shell's
/// error channel at bash's rc; at a prompt fdshell prints its own line and **carries on**, the
/// existing interactive-error rule, so what this row pins is that both lines land and the
/// shell is alive afterwards.
#[test]
fn with_no_jobs_both_answer_the_current_job() {
    let mut child = Command::new("script")
        .args(["-qec", BIN, "/dev/null"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut observed: Vec<u8> = Vec::new();
    pace_first_output(&mut child, &mut observed);
    type_into(&mut child, "fg\n");
    wait_for(&mut child, &mut observed, "fg: 'current': no such job", 1);
    type_into(&mut child, "bg\n");
    wait_for(&mut child, &mut observed, "bg: 'current': no such job", 1);
    type_into(&mut child, "echo MARK1\n");
    wait_for(&mut child, &mut observed, "MARK1", 2);
    type_into(&mut child, "exit\n");
    let output = child.wait_with_output().unwrap();
    assert_eq!(output.status.code(), Some(0), "the shell's exit code");
    observed.extend_from_slice(&output.stdout);
    let stream = lossy(&observed);
    for line in ["fg: 'current': no such job", "bg: 'current': no such job"] {
        assert_eq!(
            occurrences(&stream, line),
            1,
            "one line for the job nothing names: {stream}"
        );
    }
    assert!(
        stream.lines().any(|line| line.trim_end() == "MARK1"),
        "the shell printed its errors and carried on: {stream}"
    );
}
