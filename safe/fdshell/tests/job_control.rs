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
//! ordinary launch path — the row pins fdshell's answer and README's job-control section
//! records the divergence. bash's startup chatter has no counterpart here; its async
//! ` [1] 12345` report does (task #695's rows, measured against bash 5.3.20).
//!
//! Task #683 adds the `^Z` → `bg` → `fg` round trip (one stop, one report per turn, the
//! terminal handed and taken back twice), the prompt's answers to an ambiguous jobspec and to
//! the mode turned off (the line lands and the shell carries on), and the one prompt twin the
//! current-job rule earned: with an older launch suspended, bash's `bg` resumes that job while
//! fdshell's default operand answers the newest launch. Those rows were measured against bash
//! 5.3.20 (2026-12-03) in the same shapes they run.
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
//! own input a bounded number of times (the file's own `GROUP_ATTEMPTS`): the group a run
//! carries used to be the parent's best-effort `setpgid` alone, which the kernel refuses once
//! the child has exec'd. Since task #781 the job's first process takes the group for itself
//! **before** it execs, so the group is deterministic and the retries are a safety net rather
//! than the thing that carries the rows.

mod common;

use common::{GuardedChild, kill_tree, pace_first_output, poll_into};
use std::io::Write;
use std::process::{Child, Command, Stdio};
use std::str;
use std::time::{Duration, Instant};
use testutil::{Scratch, scratch};

const BIN: &str = env!("CARGO_BIN_EXE_fdshell");

/// The `poll` timeout, i.e. the event loop's cadence (`tests/repl.rs`, same shape).
const POLL_STEP_MS: i32 = 50;

/// Bytes one poll-guarded read takes; `/proc` lines are read whole by the kernel.
const CHUNK: usize = 1024;

/// The row's own settle: a backgrounded job needs the shell alive while it prints, and this
/// is the row's event (the job finishes well inside it; the whole row stays under nextest's
/// 10 s `slow-timeout`).
const SETTLE: &str = "sleep 0.5";

/// Run `input` (one command per line) through the shell under a pty and report the whole
/// stream: the pty's echo of the input, the prompts, and the commands' output. The row ends
/// with `exit`, so the child's exit closes the pipes and the drain is the event — no sleep,
/// no kill ([`common::run_script`]'s `Event::Exit` shape).
fn run_tty(input: &str) -> String {
    let (bytes, code, _) = common::run_script(BIN, input, common::Event::Exit, common::SETTLE);
    assert_eq!(code, Some(0), "the shell's exit code");
    String::from_utf8_lossy(&bytes).to_string()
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

/// The group a run ends up with is the job's first process taking it for itself **before**
/// it execs (task #781's child-side half), with the parent's `setpgid` as a best-effort
/// backstop. The backstop alone was racy — `setpgid(2)` refuses it once the child has exec'd
/// (`EACCES`), so a run that exec's, reports and exits inside the fork's own window kept the
/// group it was born into, and a loaded host let the child win that window. Measured
/// 2026-12-02: one loss in 25 quiet runs of `a_command_substitution_owns_its_group`, and one
/// in the pinned sandbox's coverage run. The child-side half removes the race, and the rows
/// still re-run their own input a bounded number of times before failing — the retry the
/// LESSONS entry for load-dependent observations prescribes ("e2e tests that assert
/// `rc == errno` must *retry* the load-dependent errnos, never skip them") now costs nothing
/// and keeps failing when a real regression stops the shell giving groups at all, so no false
/// green is bought; the in-process pins of `job_control/tests.rs` stay deterministic.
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
/// through its own shape; its ` [1] 12345` launch line is fdshell's too since task #695,
/// and the rows below pin it).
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
            // Kill the whole tree before panicking: a panic that leaves the
            // `script` chain alive strands it for the next dispatch (task #862).
            kill_tree(child);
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
    let mut child = GuardedChild::spawn(
        Command::new("script")
            .args(["-qec", BIN, "/dev/null"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped()),
    );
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
    let output = child.wait_bounded(common::SETTLE);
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

/// A background job that reads the terminal is **stopped**, and the first look says it —
/// which since task #679 is the prompt boundary, not the listing (measured against bash in
/// this same pty shape: bash's prompt says `[1]+  Stopped   cat`, then its `jobs` says
/// `Stopped` again). The stop comes from the kernel — the job reads the terminal from a
/// group that does not hold it — and the word is the one task #18 promises.
///
/// Where the two models part is the *second* look, and this row pins both halves of it in the
/// order they happen: bash reports the change at its prompt and its `jobs` re-reads the state
/// every time, so it says `Stopped` twice; fdshell reports on demand and its list-time probe
/// **consumes** the stop it reports (plan §3), so the boundary — the first look after the
/// settle — says `Stopped`, and the listing that follows reads `Running`. The follow-on is
/// measured too and pinned by its own row below: a `bg` that reads that second look answers
/// its already-backgrounded report, while bash — still seeing `Stopped` — resumes the job.
/// README records the divergence.
#[test]
fn a_job_that_reads_the_terminal_is_stopped_and_the_listing_says_so() {
    let mut child = GuardedChild::spawn(
        Command::new("script")
            .args(["-qec", BIN, "/dev/null"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped()),
    );
    let mut observed: Vec<u8> = Vec::new();
    pace_first_output(&mut child, &mut observed);
    type_into(&mut child, "cat & a=$!\n");
    // The kernel's stop, not a settle: once `/proc` reads `T` the boundary
    // preceding `jobs` is the first look and says the stop (task #812).
    type_into(&mut child, &format!("{}\n", until_stopped("a")));
    type_into(&mut child, "jobs\n");
    wait_for(&mut child, &mut observed, "] + Stopped cat", 1);
    type_into(&mut child, "echo MARK1\n");
    wait_for(&mut child, &mut observed, "MARK1", 2);
    type_into(&mut child, "jobs\n");
    wait_for(&mut child, &mut observed, "] + Running cat", 1);
    type_into(&mut child, "exit\n");
    let output = child.wait_bounded(common::SETTLE);
    assert_eq!(output.status.code(), Some(0), "the shell's exit code");
    observed.extend_from_slice(&output.stdout);
    let stream = lossy(&observed);
    assert_eq!(
        occurrences(&stream, "] + Stopped cat"),
        1,
        "the stop is said once, by the first look — the boundary's, so the listing after it \
         reads `Running`: {stream}"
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
/// says so out loud. The state words are both fresh here in fdshell's own way: the boundary's
/// scan is the first look after the settle — by then the second job is launched too, so the
/// older one carries `-`, the marker rule counting the whole snapshot — and the `jobs` the row
/// waits on answers `Running` for `cat`, its probe having consumed the stop the boundary just
/// reported.
#[test]
fn the_markers_stay_with_the_launch_order_across_a_stop() {
    let mut child = GuardedChild::spawn(
        Command::new("script")
            .args(["-qec", BIN, "/dev/null"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped()),
    );
    let mut observed: Vec<u8> = Vec::new();
    pace_first_output(&mut child, &mut observed);
    type_into(&mut child, "cat & a=$!\n");
    settle(&mut child, &mut observed, 700);
    type_into(&mut child, "sleep 2 &\n");
    // The kernel's stop, waited after the second launch so the boundary that
    // follows still carries the `-` marker for `cat` (task #812): a settle
    // before `jobs` lets the stop land between that boundary and the listing.
    type_into(&mut child, &format!("{}\n", until_stopped("a")));
    type_into(&mut child, "jobs\n");
    wait_for(&mut child, &mut observed, "] - Stopped cat", 1);
    type_into(&mut child, "echo MARK1\n");
    wait_for(&mut child, &mut observed, "MARK1", 2);
    type_into(&mut child, "exit\n");
    let output = child.wait_bounded(common::SETTLE);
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
/// boundary says `Stopped` for it at the next prompt (task #679) and the `jobs` after it answers
/// `Running` — the same *fact* bash states at its prompt, once, and the consumption is
/// fdshell's divergence. `bg` leaves rc 0, which is bash's measured answer and why the report is
/// not an error.
#[test]
fn bg_resumes_a_stopped_job_and_reports_it() {
    let mut child = GuardedChild::spawn(
        Command::new("script")
            .args(["-qec", BIN, "/dev/null"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped()),
    );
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
    let output = child.wait_bounded(common::SETTLE);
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
    let mut child = GuardedChild::spawn(
        Command::new("script")
            .args(["-qec", BIN, "/dev/null"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped()),
    );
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
    let output = child.wait_bounded(common::SETTLE);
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
/// the foreground, and no report line follows it in either shell — the death is `fg`'s own
/// wait's answer, so the prompt boundary's reap finds no child to tell about
/// (`safe/fdshell/src/job_control/notify.rs`); the terminal comes back and the shell serves the
/// next line.
#[test]
fn fg_runs_a_stopped_job_with_the_terminal() {
    let mut child = GuardedChild::spawn(
        Command::new("script")
            .args(["-qec", BIN, "/dev/null"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped()),
    );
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
    let output = child.wait_bounded(common::SETTLE);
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
    assert!(
        !stream.contains("Terminated cat"),
        "the death was answered by `fg`'s own wait, so the prompt boundary has nothing left to \
         say — bash prints no report line here either (measured): {stream}"
    );
}

/// A stop during the run `fg` brought forward is reported by the wait that answered it (the
/// existing `^Z` row's rule, measured against bash: the report line for the job, the shell
/// serving the next line). The report is the shape the listing renders, with the word the wait
/// answered — the snapshot this run resolved was taken before the stop, so this is the half
/// that cannot be pinned in-process.
#[test]
fn fg_reports_a_stop_during_the_run_it_brought_forward() {
    let mut child = GuardedChild::spawn(
        Command::new("script")
            .args(["-qec", BIN, "/dev/null"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped()),
    );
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
    let output = child.wait_bounded(common::SETTLE);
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

/// A stop during the run `fg` brought forward, on the **newest of two
/// jobs**: the report's marker is computed over the whole snapshot the
/// run resolved, so bringing forward `%2` (index 1 of 2 rows) answers
/// `+`, not the `-` an index-0 shadow would print. The first job stays
/// backgrounded throughout; only the second is stopped, twice — once at
/// the prompt, once inside `fg`'s own wait.
#[test]
fn fg_reports_a_stop_during_the_run_it_brought_forward_with_the_newest_jobs_marker() {
    let mut child = GuardedChild::spawn(
        Command::new("script")
            .args(["-qec", BIN, "/dev/null"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped()),
    );
    let mut observed: Vec<u8> = Vec::new();
    pace_first_output(&mut child, &mut observed);
    type_into(&mut child, "sleep 20 &\n");
    settle(&mut child, &mut observed, 600);
    type_into(&mut child, "sleep 20\n");
    settle(&mut child, &mut observed, 600);
    type_into(&mut child, "\u{1a}");
    wait_for(&mut child, &mut observed, "] + Stopped sleep 20", 1);
    type_into(&mut child, "fg %2\n");
    settle(&mut child, &mut observed, 700);
    type_into(&mut child, "\u{1a}");
    wait_for(&mut child, &mut observed, "] + Stopped sleep 20", 2);
    type_into(&mut child, "echo MARK1\n");
    wait_for(&mut child, &mut observed, "MARK1", 2);
    type_into(&mut child, "exit\n");
    let output = child.wait_bounded(common::SETTLE);
    assert_eq!(output.status.code(), Some(0), "the shell's exit code");
    observed.extend_from_slice(&output.stdout);
    let stream = lossy(&observed);
    assert_eq!(
        occurrences(&stream, "] + Stopped sleep 20"),
        2,
        "two stops, two `+` reports — the prompt's and `fg`'s own: {stream}"
    );
    assert!(
        !stream.contains("] - Stopped sleep 20"),
        "the marker is the brought-forward job's own (index 1 of 2), not index 0: {stream}"
    );
    assert!(
        stream.lines().any(|line| line.trim_end() == "MARK1"),
        "the shell served the line after the second stop: {stream}"
    );
}

/// A job that changes the terminal settings **during the run `fg` brought forward** (task
/// #681): the snapshot line first — a pty's termios baseline is host state, so the row pins
/// a **delta against the snapshot** (LESSONS entry, and the file's bounded-event discipline
/// throughout). The backgrounded job is stopped by `SIGTTIN` on its `read` — the shape the
/// file's stop rows pin — so the change happens inside `fg`'s own run: the hand-over plus
/// `SIGCONT` wake it, the line typed to it lands while the job holds the terminal, and
/// `stty -echo` runs in the foreground group the terminal was handed to. Measured on this
/// host (2026-12-02) in this shape: fdshell's next answer **carries the change** — the
/// prompt session restores its own baseline, and the baseline the next prompt saves *is*
/// the change (the README's job-control section owns the mechanism) — while bash answers the
/// snapshot, because its line editor carries the pre-change baseline across the run and
/// restores it. So the shells part here, and the row pins fdshell's answer: exactly the
/// ECHO bit differs from the snapshot, nothing else.
#[test]
fn the_run_fg_brought_forward_changes_the_tty_and_the_change_persists() {
    let mut child = GuardedChild::spawn(
        Command::new("script")
            .args(["-qec", BIN, "/dev/null"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped()),
    );
    let mut observed: Vec<u8> = Vec::new();
    pace_first_output(&mut child, &mut observed);
    type_into(&mut child, "stty -g\n");
    settle(&mut child, &mut observed, 500);
    type_into(&mut child, "sh -c 'read x; stty -echo; echo JOBDONE' &\n");
    settle(&mut child, &mut observed, 700);
    type_into(&mut child, "fg\n");
    settle(&mut child, &mut observed, 700);
    type_into(&mut child, "wake\n");
    wait_for(&mut child, &mut observed, "JOBDONE", 2);
    settle(&mut child, &mut observed, 500);
    type_into(&mut child, "stty -g\n");
    settle(&mut child, &mut observed, 500);
    type_into(&mut child, "echo MARK1\n");
    wait_for(&mut child, &mut observed, "MARK1", 2);
    type_into(&mut child, "exit\n");
    let output = child.wait_bounded(common::SETTLE);
    assert_eq!(output.status.code(), Some(0), "the shell's exit code");
    observed.extend_from_slice(&output.stdout);
    let stream = lossy(&observed);
    assert!(
        stream.lines().any(|line| line.trim_end() == "MARK1"),
        "the shell served the line after the job finished: {stream}"
    );
    let answers: Vec<Vec<&str>> = stream
        .lines()
        .map(|line| line.trim_end())
        .filter(|line| line.split(':').count() > 12)
        .map(|line| line.split(':').collect())
        .collect();
    assert_eq!(
        answers.len(),
        2,
        "both `stty -g` answers landed as their own lines: {stream}"
    );
    let (before, after) = (answers.first().unwrap(), answers.get(1).unwrap());
    assert_eq!(before.len(), after.len(), "the answer shape is stable");
    for (field, (b, a)) in before.iter().zip(after).enumerate() {
        if field == 3 {
            let b = u32::from_str_radix(b, 16).unwrap();
            let a = u32::from_str_radix(a, 16).unwrap();
            assert_eq!(
                b & !(1 << 3),
                a,
                "field 4 is `lflag` and the delta is exactly the ECHO bit the job cleared"
            );
        } else {
            assert_eq!(b, a, "every other field answers the snapshot");
        }
    }
}

/// With no jobs at all, both commands answer the default job — `current` — and bash's answer
/// is `no such job` at rc 1 (measured, plan §2). The off-job-control half of the same rule is
/// pinned by the piped-stdin rows of `tests/fg.rs` and `tests/bg.rs`, which run the shell's
/// error channel at bash's rc; at a prompt fdshell prints its own line and **carries on**, the
/// existing interactive-error rule, so what this row pins is that both lines land and the
/// shell is alive afterwards.
#[test]
fn with_no_jobs_both_answer_the_current_job() {
    let mut child = GuardedChild::spawn(
        Command::new("script")
            .args(["-qec", BIN, "/dev/null"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped()),
    );
    let mut observed: Vec<u8> = Vec::new();
    pace_first_output(&mut child, &mut observed);
    type_into(&mut child, "fg\n");
    wait_for(&mut child, &mut observed, "fg: 'current': no such job", 1);
    type_into(&mut child, "bg\n");
    wait_for(&mut child, &mut observed, "bg: 'current': no such job", 1);
    type_into(&mut child, "echo MARK1\n");
    wait_for(&mut child, &mut observed, "MARK1", 2);
    type_into(&mut child, "exit\n");
    let output = child.wait_bounded(common::SETTLE);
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

// --- The monitor rows, piped stdin (task #684) ---
//
// The cheap harness: a plain `-c` run with piped streams, no pty — bash was measured
// in exactly this shape (5.3.20 on this host, 2026-12-02) and every row below re-
// verified its own answer against fdshell before pinning it. The rows pin the
// relations bash was measured on — the bit moves the group decision for jobs and never
// the shell's own group — plus the stop story's answers that need no terminal. The
// mode-on group rows retry like the file's pty group rows (the parent-side best-effort
// `setpgid` race the file header names); the monitor-off sides call no `setpgid` at all
// (measured with `strace`) and are deterministic.

/// The bound of [`until_stopped`]: tries × step, measured at ~27 ms per try on a
/// 32-core host (a `cut` and a `sleep` fork per try), so 100 tries bound a stalled
/// leg at ~2.7 s — ~100x the 24 ms stop-landing latency measured under a 40-spinner
/// load, and inside every consuming row's kill (the 10 s period).
const WAIT_STOPPED_TRIES: u32 = 100;

/// The script fragment that waits until the kernel has really stopped the job `pid`
/// names. `kill -STOP`/`-TSTP` only queue the signal, and fdshell's job state is a
/// `waitid(WUNTRACED|WNOHANG)` probe that **consumes** the pending stop
/// (`unsafe/sys/src/localfd/wait_pidfd.rs::poll_stop_or_exit`,
/// `safe/fdshell/src/state/jobs/list.rs::stopped`), so a row whose next command asks
/// the shell about the job must run only once the stop has landed, or the state it
/// reads is `Running`. A fixed `sleep` is the wall-clock assumption that fails on a
/// loaded host; this reads the kernel's own task state instead, and stays bounded so
/// a row whose job died first still fails at its assertion.
///
/// `pid` is the script's variable name without its `$`; the fragment expands it.
/// Field 3 of `/proc/<pid>/stat` is the state only while `comm` holds no space —
/// true for `sleep` and `sh`, the commands these rows launch.
/// LESSONS: "The parent-side `setpgid` is the racy one, so a group read back from
/// `/proc` is a probabilistic pin (task #18)"
fn until_stopped(pid: &str) -> String {
    format!(
        "for ((i=0;i<{WAIT_STOPPED_TRIES};i++)); do \
         [ \"$(cut -d' ' -f3 /proc/${pid}/stat 2>/dev/null)\" = T ] && break; \
         sleep 0.02; done;"
    )
}

/// A plain `-c` run: `(stdout, stderr, rc)`.
fn run_c(script: &str) -> (String, String, i32) {
    let output = Command::new(BIN).args(["-c", script]).output().unwrap();
    (
        String::from_utf8_lossy(&output.stdout).to_string(),
        String::from_utf8_lossy(&output.stderr).to_string(),
        output.status.code().unwrap_or(-1),
    )
}

/// The test process's own group — the group a `-c` shell is **born into**, and what the
/// monitor bit never moves (measured both off-tty and on a pty). Off the mode it is also
/// the group every child keeps.
fn own_pgid() -> i64 {
    let stat = std::fs::read_to_string("/proc/self/stat").unwrap();
    stat.split_whitespace().nth(4).unwrap().parse().unwrap()
}

/// `run_c` retried on `owns`, like `run_tty_group` for the pty rows; the last attempt's
/// stdout is returned when no attempt satisfies it, and the row's own assertion says so.
fn run_c_group(script: &str, owns: fn(&(i64, i64, i64), i64) -> bool, own: i64) -> String {
    let mut last = String::new();
    for _ in 0..GROUP_ATTEMPTS {
        let (out, _err, code) = run_c(script);
        assert_eq!(code, 0, "the shell exits at 0");
        last = out;
        let lines = stat_lines(&last);
        if let [line] = lines.as_slice()
            && owns(line, own)
        {
            return last;
        }
    }
    last
}

/// With `set -m` on, a backgrounded single-command job reports **a group of its own** —
/// named by the job's first process, the async subshell that leads it (the pty row's
/// relation, `a_background_job_owns_its_group`; bash names the group by the reporting
/// process itself because it execs the command in the leader, same fact through its own
/// shape) — and off the mode the child keeps the group it was born into: the shell's,
/// which here is this process's. Measured against bash 5.3.20 on this host (2026-12-02)
/// in this shape.
#[test]
fn a_monitor_background_job_owns_its_group_over_a_pipe() {
    let own = own_pgid();
    let out = run_c_group("set -m; cat /proc/self/stat & sleep 0.3", owns_a_group, own);
    let lines = stat_lines(&out);
    assert_eq!(
        lines.len(),
        1,
        "one background command, one report: {out:?}"
    );
    assert!(
        owns_a_group(&lines[0], own),
        "the group belongs to the job, not the shell: {lines:?}"
    );

    let (out, _err, code) = run_c("cat /proc/self/stat & sleep 0.3");
    assert_eq!(code, 0, "the shell exits at 0");
    let lines = stat_lines(&out);
    assert_eq!(
        lines.len(),
        1,
        "one background command, one report: {out:?}"
    );
    assert_eq!(
        lines[0].2, own,
        "off the mode the child keeps the shell's group: {lines:?}"
    );
}

/// A backgrounded **pipeline** is one job, so both stages share one group, named by the
/// first stage (measured against bash in this shape). Only the reporting stage's line
/// reaches stdout — the other stage writes into the pipe — so this row pins the same
/// relation `pipeline_stages_share_the_first_stages_group` pins at a prompt: the group is
/// neither the reporter's own pid nor the shell's.
#[test]
fn a_monitor_backgrounded_pipeline_is_one_group_over_a_pipe() {
    let own = own_pgid();
    let out = run_c_group(
        "set -m; cat /proc/self/stat | cat /proc/self/stat & sleep 0.3",
        owns_a_group,
        own,
    );
    let lines = stat_lines(&out);
    assert_eq!(
        lines.len(),
        1,
        "the reporting stage is the one that prints: {out:?}"
    );
    assert!(
        owns_a_group(&lines[0], own),
        "the group is named by the first stage: {lines:?}"
    );
}

/// `jobs` says `Stopped` after a `kill -TSTP` to the job **with the mode on** — bash
/// measured the same in this shape (2026-12-02). Off the mode the two shells **diverge**,
/// and both answers are pinned as measured: bash says `Running` (its job-control reporting
/// rides on monitor mode), fdshell says `Stopped` — its listing tracks the state of the
/// jobs its table owns regardless of the bit. fdshell answers in its own single-spaced
/// listing shape (the slot holds the job's pid, the marker rule the listing's); the state
/// words are what the row asserts. Both rows wait for the kernel's stop to land before
/// the listing asks about the job ([`until_stopped`]): a queued-but-unlanded signal reads
/// `Running` here exactly as it does in `tests/bg.rs`.
#[test]
fn jobs_says_stopped_after_a_kill_when_the_monitor_bit_is_on() {
    // The job outlives the listing, so the rows end by waking it (`kill -CONT`) and
    // letting it finish: a stopped job never takes a pending `SIGTERM`, and the pid the
    // table owns is the async subshell, not the command inside it (the shape the pty rows
    // document), so no kill could release the captured pipe under the harness.
    let (out, _err, code) = run_c(&format!(
        "set -m; sleep 1 & a=$!; sleep 0.3; kill -TSTP $a; {}jobs; kill -CONT $a 2>/dev/null",
        until_stopped("a")
    ));
    assert_eq!(code, 0, "the shell exits at 0");
    assert!(
        out.contains("+ Stopped sleep 1"),
        "with the bit on the listing sees the stop: {out:?}"
    );

    let (out, _err, code) = run_c(&format!(
        "sleep 1 & a=$!; sleep 0.3; kill -TSTP $a; {}jobs; kill -CONT $a 2>/dev/null",
        until_stopped("a")
    ));
    assert_eq!(code, 0, "the shell exits at 0");
    assert!(
        out.contains("+ Stopped sleep 1"),
        "fdshell's listing tracks its own jobs and sees the stop off the bit too; bash,
         measured in this shape, says Running: {out:?}"
    );
}

/// A foreground job that stops **itself** is noticed when the mode is on: the shell
/// reports the stop in the listing's shape (the wait that answered it — the prompt rows'
/// rule) and serves the next command, the job's status 148 = 128+SIGTSTP (measured
/// against bash in this shape). The monitor-off side is not pinnable: bash blocks forever
/// and fdshell blocks identically (measured with a bounded `timeout`), so only the on-side
/// is pinned (task #684's plan §2).
#[test]
fn a_foreground_job_that_stops_itself_is_noticed_when_the_mode_is_on() {
    // The job writes nothing and is closed off from the captured pipe (`>/dev/null`):
    // a stopped job that outlives the shell would otherwise hold the harness's stdout
    // open, measured out to be the only unbounded shape among these rows (the sandbox
    // gives the stop nobody to wake it; the rows above end their jobs on purpose).
    let (out, _err, code) = run_c("set -m; sh -c 'kill -TSTP $$' >/dev/null 2>&1; echo rc=$?");
    assert_eq!(code, 0, "the shell continues after the stop");
    assert!(
        out.contains("+ Stopped sh -c"),
        "the shell reports the stop it answered: {out:?}"
    );
    assert!(
        out.contains("rc=148"),
        "the job's status is 128+SIGTSTP: {out:?}"
    );
}

/// `bg %1` on a **stopped** job resumes it and reports at rc 0 (bash measured in this
/// shape: `[1]+ sleep 30 &` — bash's slot is the job number, fdshell's the pid the table
/// owns, and the resume signal is the group's, not the leader's). The rc is what both
/// shells agree on, and it is the reason the answer is not the rc-1 error family. The row
/// waits for the kernel's stop to land before it asks the shell about the job
/// ([`until_stopped`]), so the answer is the resume report and not the un-landed stop's
/// already-report.
#[test]
fn bg_resumes_a_stopped_job_at_rc_0_over_a_pipe() {
    let (out, _err, code) = run_c(&format!(
        "set -m; sleep 1 & a=$!; sleep 0.3; kill -TSTP $a; {}bg %1; echo rc=$?",
        until_stopped("a")
    ));
    assert_eq!(code, 0, "the shell exits at 0");
    assert!(
        out.contains("+ sleep 1 &"),
        "the resume report, in fdshell's own shape: {out:?}"
    );
    assert!(
        out.contains("rc=0"),
        "`bg` leaves rc 0, as bash measures: {out:?}"
    );
}

/// With no jobs and the mode on, both commands answer the default job — `current` — at
/// bash's rc 1 (bash's lines are `fg: current: no such job` and `bg: current: no such
/// job`, measured in this shape). fdshell prints its own resolver line and the run ends
/// there through the error channel, at the same rc; the off-mode half of the rule stays
/// pinned by the piped rows of `tests/fg.rs` and `tests/bg.rs`, and at a prompt fdshell
/// prints its line and carries on (the existing interactive-error rule).
#[test]
fn with_no_jobs_and_the_mode_on_both_answer_the_current_job_over_a_pipe() {
    let (_out, err, code) = run_c("set -m; fg");
    assert_eq!(code, 1, "bash's rc for the same shape: {err}");
    assert!(err.contains("fg: 'current': no such job"), "stderr={err:?}");

    let (_out, err, code) = run_c("set -m; bg");
    assert_eq!(code, 1, "bash's rc for the same shape: {err}");
    assert!(err.contains("bg: 'current': no such job"), "stderr={err:?}");
}

// --- The prompt boundary's status messages (task #679) ---
//
// POSIX's `set -m` gives a monitor-mode shell a report of a job's status change, **before
// the prompt**, on **stderr**, and XCU 2.11 puts the completion report on the same
// boundary. The rows below pin the mechanism end to end: the report is the prompt
// boundary's, it is said **once** (the list-time probe that answers a stop consumes the
// change it reports — LESSONS: "Report-then-forget removal must reap"), and the gate is
// the mode plus interactivity, so `set +m` and a non-interactive shell are silent. Both
// tables feed it, so a named job's row carries its task name in the slot (bash has no named
// jobs, so that row is fdshell's own shape of the same rule). Every row was measured against
// bash 5.3.20 on this host (2026-12-02) first; where fdshell
// parts company the row says so and the README/POSIX sections record it: bash reports the
// moment it notices a change — so a change landing while it sits at a `PS2` prompt is said
// **there**, and a non-interactive bash with `-m` reports on **stdout** — and bash's word
// for a completion is `Done` where fdshell has the one word `Terminated`.
//
// The rows drive the pty one typed line at a time, each step waiting on the row's own
// bounded event (the LESSONS entry's) before it types the line: a zero settle types at
// once, so a job's state change lands while the shell sits at its prompt, and a row that
// orders the boundary's line against a typed token waits that line first — between prompt
// sessions the pty is canonical again, so bytes forwarded then carry the kernel's echo on
// receipt, ahead of anything the shell says asynchronously. Every row ends with `exit` —
// the child's exit is the event, no sleep and no kill past it.

/// One step of a pty row: the row's own bounded **event**, then the line it types —
/// `Settle` drains for `ms` (zero types at once), `Until` waits for the row's own token
/// on the pty, and `UntilErrLaunch` waits for the row's own launch line in the
/// **stderr file** (the split-stream rows read that file once, at the end, so a
/// launch line that lands after the final read is invisible to a pty-only wait).
#[derive(Clone, Copy)]
enum Step<'a> {
    Settle(u64, &'a str),
    Until(&'a str, &'a str),
    UntilErrLaunch(usize, &'a str),
}

impl Step<'_> {
    /// The step's event: the settle's drain, the token `wait_for` waits for, or
    /// the launch line `wait_for_launch` waits for in the stderr file.
    fn event(&self, child: &mut Child, observed: &mut Vec<u8>, errfile: Option<&str>) {
        match *self {
            Step::Settle(ms, _) => settle(child, observed, ms),
            Step::Until(token, _) => wait_for(child, observed, token, 1),
            Step::UntilErrLaunch(number, _) => match errfile {
                Some(path) => wait_for_launch(child, observed, path, number),
                None => {
                    // Kill the whole tree before panicking (task #862): see `wait_for`.
                    kill_tree(child);
                    panic!("`UntilErrLaunch` needs a split stderr file");
                }
            },
        }
    }

    /// The line this step types after its event.
    fn line(&self) -> &str {
        match *self {
            Step::Settle(_, line) | Step::Until(_, line) | Step::UntilErrLaunch(_, line) => line,
        }
    }
}

/// Wait, bounded like [`wait_for`], until the stderr file carries a launch line
/// for job `number` — [`has_launch_line`], not a bare substring, so a torn read
/// cannot satisfy the wait. A missing file reads as empty and keeps polling.
/// On expiry the panic names the number, the file's contents and the pty
/// stream, so a load-window loss says what landed where.
fn wait_for_launch(child: &mut Child, observed: &mut Vec<u8>, errfile: &str, number: usize) {
    let until = Instant::now() + Duration::from_secs(4);
    loop {
        let err = std::fs::read_to_string(errfile).unwrap_or_default();
        if has_launch_line(&err, number) {
            return;
        }
        if Instant::now() > until {
            // Kill the whole tree before panicking (task #862): see `wait_for`.
            kill_tree(child);
            panic!(
                "launch line `[{number}] <pid>` never landed in the stderr file: {err:?} \
                 (pty: {})",
                lossy(observed)
            );
        }
        poll_into(child, observed);
    }
}

/// The pty run this section's rows share: `command` is what `script -qec` runs (the binary,
/// or `BIN 2>file` for a row that pins a **channel** — the pty merges the two streams, so a
/// split is the only shape that can tell them apart, LESSONS: "Test tty-gated behavior from
/// safe-crate integration tests via `script`"). `steps` are the typed lines, each preceded
/// by the row's own bounded event; the last step is `exit`. Returns the pty stream (the
/// echo, the prompts, and everything the child wrote to the pty) and the stderr file's
/// contents (`""` when the command does not split the channels).
fn run_tty_steps(command: &str, steps: &[Step], errfile: Option<&str>) -> (String, String) {
    let (stream, err, code) = run_tty_steps_code(command, steps, errfile);
    assert_eq!(code, 0, "the shell's exit code");
    (stream, err)
}

/// The same run, returning the shell's exit code: a converted report leaves its
/// status behind, and a bare `exit` carries it (task #771).
fn run_tty_steps_code(
    command: &str,
    steps: &[Step],
    errfile: Option<&str>,
) -> (String, String, i32) {
    let mut child = GuardedChild::spawn(
        Command::new("script")
            .args(["-qec", command, "/dev/null"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped()),
    );
    let mut observed: Vec<u8> = Vec::new();
    pace_first_output(&mut child, &mut observed);
    for step in steps {
        step.event(&mut child, &mut observed, errfile);
        if step.line().is_empty() {
            continue;
        }
        type_into(&mut child, &format!("{}\n", step.line()));
    }
    let output = child.wait_bounded(common::SETTLE);
    observed.extend_from_slice(&output.stdout);
    let err = errfile
        .map(|path| std::fs::read_to_string(path).unwrap())
        .unwrap_or_default();
    (lossy(&observed), err, output.status.code().unwrap_or(-1))
}

/// The row's own stderr file, named after its task and the row so the rows stay
/// parallel-safe. It lives **inside** a guarded scratch dir: the dir is exclusive
/// (pid + counter, allocated by `create_dir`) and its `Drop` retires the file, so
/// a concurrent run cannot share the name and a panic cannot leak it (LESSONS:
/// "pid + counter is collision-free only if"). The caller binds the guard by name.
fn errfile(task: &str, named: &str) -> (String, Scratch) {
    let dir = scratch(&format!("job-control-{task}"));
    let path = dir.join(format!("{named}.err"));
    (path.to_str().unwrap().to_string(), dir)
}

/// The order a row pins: `first` lands before `second` in the pty stream — the two lines
/// are each other's event, so which boundary said what is pinnable without a sleep.
fn assert_order(stream: &str, first: &str, second: &str) {
    let a = stream
        .find(first)
        .unwrap_or_else(|| panic!("no {first:?} in {stream:?}"));
    let b = stream
        .find(second)
        .unwrap_or_else(|| panic!("no {second:?} in {stream:?}"));
    assert!(
        a < b,
        "{first:?} was expected before {second:?}: {stream:?}"
    );
}

/// A background job the **kernel** stops (a `cat &` that reads the terminal from a group
/// that does not hold it) is said by the prompt boundary, and the listing that follows
/// reads `Running` — the boundary's probe consumed the stop, so the change is said **once**
/// and its row stays listed (bash says `Stopped` at its prompt and then re-reads the state
/// every time; the consumption is fdshell's documented divergence).
#[test]
fn the_prompt_boundary_says_a_stop_and_the_listing_then_reads_running() {
    let (stream, _err) = run_tty_steps(
        BIN,
        &[
            Step::Settle(0, "cat & a=$!"),
            // Same kernel-state wait as the split-stream twin: the boundary
            // following the fragment is the first look after the stop lands.
            Step::Settle(0, &until_stopped("a")),
            Step::Settle(0, "echo MARK1"),
            Step::Settle(0, "jobs"),
            Step::Settle(0, "exit"),
        ],
        None,
    );
    assert_eq!(
        occurrences(&stream, "] + Stopped cat"),
        1,
        "one stop, said once — here by the boundary, since the listing after it reads \
         `Running`: {stream:?}"
    );
    assert!(
        stream.lines().any(|line| line.trim_end() == "MARK1"),
        "the shell served the line the settle covered: {stream:?}"
    );
    assert_order(&stream, "] + Stopped cat", "] + Running cat");
    assert_eq!(occurrences(&stream, "] + Running cat"), 1);
}

/// A completion is **said once and forgotten**: the job finishes while the shell runs the
/// foreground line, the boundary says the row before its next prompt, and the `jobs` that
/// follows has nothing left to say — the report-then-forget rule the listing pins
/// (LESSONS: "Report-then-forget removal must reap") is the boundary's too, so `wait $!`
/// answers fdshell's not-found rule for the job the boundary reported. bash measures the
/// same once-only report on stderr with its `Done` word; bash's own `wait $!` answers the
/// child's status at rc 0 (README records the not-found divergence).
#[test]
fn a_completion_at_the_prompt_is_said_once_and_forgotten() {
    // `wait $!`'s not-found report converts (task #771), so the bare `exit`
    // carries its status 1 — bash's `wait $!` answers the child's status at 0
    // and its `exit` carries that (the README's not-found divergence).
    let (stream, _err, code) = run_tty_steps_code(
        BIN,
        &[
            Step::Settle(0, "sleep 0.3 &"),
            Step::Settle(0, "sleep 1"),
            // The boundary's line is the event: `jobs` is typed after it, so no echo of
            // that word can land before it (the between-sessions canonical window).
            Step::Until("] + Terminated sleep 0.3", "jobs"),
            Step::Settle(0, "wait $!"),
            Step::Settle(0, "exit"),
        ],
        None,
    );
    assert_eq!(code, 1, "the converted report's status, carried by `exit`");
    assert_eq!(
        occurrences(&stream, "] + Terminated sleep 0.3"),
        1,
        "said once, by the boundary — the listing after it has nothing left to report: \
         {stream:?}"
    );
    // The line sits between the foreground command that outlived the job and the `jobs`
    // that followed it, so it is the boundary's and not the listing's.
    assert_order(&stream, "sleep 1", "] + Terminated sleep 0.3");
    assert_order(&stream, "] + Terminated sleep 0.3", "jobs");
    assert!(
        stream.contains("task not found"),
        "the forgotten job is `wait`'s not-found rule: {stream:?}"
    );
}

/// The boundary's rows come from **both** tables, so a named job's completion is said with the
/// task name in the slot the listing gives it — the same one report, the same removal, and the
/// `jobs` afterwards has nothing left to say. bash has no named jobs, so this is fdshell's own
/// shape of the same rule.
#[test]
fn a_named_jobs_completion_is_said_with_its_name_in_the_slot() {
    let (stream, _err) = run_tty_steps(
        BIN,
        &[
            Step::Settle(0, "sleep 0.3 &>&j"),
            Step::Settle(0, "sleep 1"),
            // The boundary's line is the event: `jobs` is typed after it, so no echo of
            // that word can land before it (the between-sessions canonical window).
            Step::Until("[j] + Terminated sleep 0.3 &>&j", "jobs"),
            Step::Settle(0, "exit"),
        ],
        None,
    );
    assert_eq!(
        occurrences(&stream, "[j] + Terminated sleep 0.3 &>&j"),
        1,
        "said once, by the boundary — the listing after it has nothing left to report: \
         {stream:?}"
    );
    // Between the foreground line that outlived the job and the `jobs` that followed it: the
    // boundary's line, not the listing's.
    assert_order(&stream, "sleep 1", "[j] + Terminated sleep 0.3 &>&j");
    assert_order(&stream, "[j] + Terminated sleep 0.3 &>&j", "jobs");
}

/// With the bit off, an interactive shell is **silent**: the same completion is not said at
/// the prompt, so the only line is the listing's — the first look, and the first to say it.
/// bash measures the same silence with `set +m`; its launch line survives the bit (task
/// #695), and so does fdshell's — the two gates differ by exactly the mode.
#[test]
fn monitor_off_keeps_the_prompt_boundary_silent() {
    let (stream, _err) = run_tty_steps(
        BIN,
        &[
            Step::Settle(0, "set +m"),
            Step::Settle(0, "sleep 0.3 &"),
            Step::Settle(0, "sleep 1"),
            Step::Settle(0, "jobs"),
            Step::Settle(0, "exit"),
        ],
        None,
    );
    assert_eq!(
        occurrences(&stream, "] + Terminated sleep 0.3"),
        1,
        "one line, and it is the listing's: {stream:?}"
    );
    assert_order(&stream, "jobs", "] + Terminated sleep 0.3");
}

/// A **non-interactive** run keeps the gate shut, so the boundary says nothing even with
/// the bit on and a pty under it (`set -m` inside the `-c` script — the option table's
/// short flag is `set`'s and `$-`'s, not the command line's). fdshell's only line is the
/// `jobs` listing on stdout; bash, measured in this same shape, prints its own `Done`
/// report there and its `jobs` is then silent (the same once-only report, its own channel
/// and word) — recorded in `POSIX_COMPATIBILITY.md`. The empty stderr file pins both
/// gates' interactivity half at once: the boundary's **and** the launch line's (task
/// #695), which a non-interactive shell never says either.
#[test]
fn a_non_interactive_run_with_the_bit_says_nothing_on_stderr() {
    let (file, _guard) = errfile("679", "non-interactive");
    let (stream, err) = run_tty_steps(
        &format!("{BIN} -c 'set -m; sleep 0.3 & sleep 1; jobs' 2>{file}"),
        &[Step::Settle(0, "")],
        Some(&file),
    );
    assert_eq!(err, "", "the gate is shut off a prompt loop: {stream:?}");
    assert!(
        stream.contains("+ Terminated sleep 0.3"),
        "the listing is the only line, and it is stdout's: {stream:?}"
    );
}

/// The channel pin: the status message lands in the **stderr** file, and the `jobs`
/// listing does not — the split-stream shape is the only one that can separate them (the
/// pty merges what it gets). bash puts these messages on stderr too (measured), and its
/// listing stays on stdout.
#[test]
fn the_status_message_is_stderr_and_the_listing_is_stdout() {
    let (file, _guard) = errfile("679", "channel");
    let (stream, err) = run_tty_steps(
        &format!("{BIN} 2>{file}"),
        &[
            Step::Settle(0, "cat & a=$!"),
            // The kernel's stop, not a settle: a `Settle(700)` lets the stop land
            // after the boundary that precedes `jobs` but before `jobs` itself,
            // and `jobs`' probe then consumes it (task #812). Once `/proc` reads
            // `T` the boundary following this fragment is the first look.
            Step::Settle(0, &until_stopped("a")),
            Step::Settle(0, "echo MARK1"),
            Step::Settle(0, "jobs"),
            Step::Settle(0, "exit"),
        ],
        Some(&file),
    );
    assert!(
        err.contains("] + Stopped cat"),
        "the boundary's line is stderr's: {err:?} ({stream:?})"
    );
    assert!(
        !err.contains("] + Running cat"),
        "the listing stays on stdout: {err:?} ({stream:?})"
    );
    assert!(
        stream.lines().any(|line| line.trim_end() == "MARK1"),
        "the shell served the line between the two: {stream:?}"
    );
}

/// Nothing is said **before a continuation prompt**: a job that finishes while the shell
/// sits at `PS2` is reported at the next *primary* prompt — after the construct has run —
/// and the report is said once. bash reports the moment it notices, so it says the line at
/// the continuation boundary too (measured 2026-12-02); primary-prompt-only is fdshell's
/// shape and the README records it.
#[test]
fn nothing_is_said_before_a_continuation_prompt() {
    let (stream, _err) = run_tty_steps(
        BIN,
        &[
            Step::Settle(0, "sleep 0.3 &"),
            Step::Settle(0, "if true; then"),
            Step::Settle(700, "echo INBLOCK"),
            Step::Settle(0, "fi"),
            Step::Settle(0, "exit"),
        ],
        None,
    );
    assert_eq!(
        occurrences(&stream, "] + Terminated sleep 0.3"),
        1,
        "one report, and it is the primary prompt's: {stream:?}"
    );
    let reported_at = stream
        .rfind("] + Terminated sleep 0.3")
        .unwrap_or(usize::MAX);
    let block_ran = stream
        .rfind("INBLOCK")
        .unwrap_or_else(|| panic!("no INBLOCK in {stream:?}"));
    assert!(
        reported_at > block_ran,
        "the `PS2` boundary is silent, so the line comes after the block ran: {stream:?}"
    );
}

// --- What an asynchronous list inherits, at a prompt (task #682) ---
//
// Austin Group **#750**'s two branches, re-measured on a pty before pinning — the interactive
// default mode is where the mode sits by default (the seed turns the bit on, so the plain row is
// the **on** branch and `set +m` is the off one, and `set +m` at a prompt really does turn it back
// off, task #684). Both rows are one async job with a `sleep 3` body, the row's own bounded settle
// before the `kill` (the child installs its own disposition after the fork), then `wait`, then its
// answer line; every row ends with `exit`, which is the event, and each row asserts **its own**
// answer line in the transcript — the pty echo, the prompts and the drawing characters mean nothing
// here is compared byte for byte. bash's numbers are comments: measured on this host on 2026-12-02
// (bash 5.3.20), and the suite itself never spawns bash.

/// The default mode at a prompt is the monitor **on**, so the list inherits the shell's own actions
/// — and that is exactly where the two models part, because what the shell's own action **is**
/// differs: bash's is the kernel's default, so its job dies of the `kill` (130, measured), while
/// fdshell's is the handler its interactive seed installs and a pure fork carries it into the child
/// (task #585, README's "What crosses into a subshell"), which flags the signal, runs no action,
/// and answers 0. The row pins fdshell's measured answer.
#[test]
fn a_background_job_at_a_prompt_inherits_the_shells_own_actions() {
    let (stream, _err) = run_tty_steps(
        BIN,
        &[
            Step::Settle(0, "sleep 2 &"),
            Step::Settle(500, "kill -INT $!"),
            Step::Settle(0, "wait $!"),
            Step::Settle(0, "echo rc=$?"),
            Step::Settle(0, "exit"),
        ],
        None,
    );
    assert!(
        stream.lines().any(|line| line.trim_end() == "rc=0"),
        "the shell's own action answers here, so the job survives the kill (bash 130): {stream:?}"
    );
}

/// `set +m` at a prompt puts the background job under the async rule, and both shells answer the
/// same: the `kill` is discarded, the job runs its full sleep, the answer is 0 (measured side by
/// side). The mode is the whole difference between this row and the one above.
#[test]
fn turning_the_mode_off_at_a_prompt_applies_the_async_rule() {
    let (stream, _err) = run_tty_steps(
        BIN,
        &[
            Step::Settle(0, "set +m"),
            Step::Settle(0, "sleep 2 &"),
            Step::Settle(500, "kill -INT $!"),
            Step::Settle(0, "wait $!"),
            Step::Settle(0, "echo rc=$?"),
            Step::Settle(0, "exit"),
        ],
        None,
    );
    assert!(
        stream.lines().any(|line| line.trim_end() == "rc=0"),
        "bash measures the same 0 with the mode off: {stream:?}"
    );
}

// --- The round trip and the prompt's jobspec answers (task #683) ---
//
// The `Ctrl-Z` → `bg` → `fg` round trip the epic asks for, and the interactive shapes of the
// `fg`/`bg` ambiguity and gate rows: at a prompt the line lands and the shell **carries on**.
// Every row was measured against bash 5.3.20 on this host (2026-12-03) in exactly this shape
// first, typing the line while the job — not the shell — holds the terminal; bash's numbers are
// comments and the suite never spawns bash.

/// The `^Z` → `bg` → `fg` round trip in one row: `^Z` stops the foreground job and the report
/// lands (the existing `^Z` row's rule); `bg` then answers fdshell's already-backgrounded
/// report at rc 0 — the stop was said once, so the snapshot `bg` acts on reads `Running`, the
/// consumption consequence the stop-story rows document — while bash, still seeing `Stopped` at
/// its prompt, resumes the job and prints its report line (`[1]+ cat &`, measured). `fg`
/// announces the job, hands the terminal over, and the line typed to the job comes back — once
/// echoed, once printed, as the existing `fg` row pins; `Ctrl+D` ends the job's read, the death
/// is `fg`'s own wait's answer so no report line follows it, and the shell serves the next line.
/// Every count is this row's own event, bash measured first in this same shape: one stop one
/// report each, NEEDLE twice, MARK1 served — the shells agree on all three; only `bg`'s answer
/// parts, and that divergence is the recorded one.
#[test]
fn a_stop_then_bg_then_fg_round_trips_the_job_and_the_terminal() {
    let mut child = GuardedChild::spawn(
        Command::new("script")
            .args(["-qec", BIN, "/dev/null"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped()),
    );
    let mut observed: Vec<u8> = Vec::new();
    pace_first_output(&mut child, &mut observed);
    type_into(&mut child, "cat\n");
    settle(&mut child, &mut observed, 700);
    type_into(&mut child, "\u{1a}");
    wait_for(&mut child, &mut observed, "] + Stopped cat", 1);
    type_into(&mut child, "bg\n");
    wait_for(
        &mut child,
        &mut observed,
        "bg: job current already in background",
        1,
    );
    type_into(&mut child, "fg\n");
    settle(&mut child, &mut observed, 700);
    type_into(&mut child, "NEEDLE\n");
    wait_for(&mut child, &mut observed, "NEEDLE", 2);
    // `Ctrl+D` at the start of a line is the job's end-of-input, typed the way the row types `^Z`.
    type_into(&mut child, "\u{4}");
    type_into(&mut child, "echo MARK1\n");
    wait_for(&mut child, &mut observed, "MARK1", 2);
    type_into(&mut child, "exit\n");
    let output = child.wait_bounded(common::SETTLE);
    assert_eq!(output.status.code(), Some(0), "the shell's exit code");
    observed.extend_from_slice(&output.stdout);
    let stream = lossy(&observed);
    assert_eq!(
        occurrences(&stream, "] + Stopped cat"),
        1,
        "one stop, one report — the round trip's first turn (bash says the same one at its
         prompt): {stream}"
    );
    assert_eq!(
        occurrences(&stream, "bg: job current already in background"),
        1,
        "fdshell's answer is the consumption consequence, at rc 0; bash, still seeing `Stopped`,
         resumes the job and prints its report line instead (measured): {stream}"
    );
    assert!(
        stream.lines().any(|line| line.trim_end() == "cat"),
        "`fg` announces the job before the terminal goes to it: {stream}"
    );
    assert_eq!(
        occurrences(&stream, "NEEDLE"),
        2,
        "the line typed to the job came back, once echoed and once printed (bash measures the
         same two): {stream}"
    );
    assert!(
        !stream.contains("Terminated cat"),
        "the death was answered by `fg`'s own wait, so the prompt boundary has nothing left to
         say — bash prints no report line here either (measured): {stream}"
    );
    assert!(
        stream.lines().any(|line| line.trim_end() == "MARK1"),
        "the shell served the line after the job finished: {stream}"
    );
}

/// The interactive shape of the fg/bg ambiguity rows: at a prompt the line lands and the shell
/// **carries on** — the interactive-error rule `with_no_jobs_both_answer_the_current_job` pins,
/// where the `-c` rows' rc-1 abort is the contrast. bash measured in this same shape (2026-12-03):
/// its own one line, `fg: sleep: ambiguous job spec` — through `fg` it keeps it to one line and
/// carries on, so the shells agree on the carry-on and the single line; the wording and the
/// off-prompt abort are fdshell's own error channel, recorded with the `jobs` rows.
#[test]
fn an_ambiguous_jobspec_at_a_prompt_is_one_line_and_the_shell_carries_on() {
    let (stream, _err) = run_tty_steps(
        BIN,
        &[
            Step::Settle(0, "sleep 2 &"),
            Step::Settle(0, "sleep 2 &"),
            Step::Settle(500, "fg %sleep"),
            Step::Settle(0, "echo MARK1"),
            Step::Settle(0, "wait"),
            Step::Settle(0, "exit"),
        ],
        None,
    );
    assert_eq!(
        occurrences(&stream, "fg: '%sleep': ambiguous job specification"),
        1,
        "one line for the ambiguous word — the shell printed it and carried on: {stream:?}"
    );
    assert!(
        stream.lines().any(|line| line.trim_end() == "MARK1"),
        "the shell is alive after the error (bash measures the same carry-on, its own words): {stream:?}"
    );
}

/// `set +m` at a prompt really turns the mode off (#684's measurement), so both commands answer
/// their `no job control` line and the shell is alive afterwards — the interactive half of the
/// gate, pinned off a prompt loop only until now. bash measured in this same shape (2026-12-03)
/// answers both commands with its own `no job control` line and carries on: print-and-carry-on
/// at the prompt is the rule both shells follow, the rc-1 abort is the `-c` rows' shape.
#[test]
fn with_the_mode_off_at_a_prompt_both_commands_answer_the_error_and_carry_on() {
    let (stream, _err) = run_tty_steps(
        BIN,
        &[
            Step::Settle(0, "set +m"),
            Step::Settle(200, "fg"),
            Step::Settle(200, "bg"),
            Step::Settle(0, "echo MARK1"),
            Step::Settle(0, "exit"),
        ],
        None,
    );
    for line in ["fg: no job control", "bg: no job control"] {
        assert_eq!(
            occurrences(&stream, line),
            1,
            "one line for each command with the mode off, and the shell carries on — bash
             measures the same rule with its own words: {stream:?}"
        );
    }
    assert!(
        stream.lines().any(|line| line.trim_end() == "MARK1"),
        "the shell is alive after both errors: {stream:?}"
    );
}

/// The one pty twin this task earned, because bash and fdshell part **at a prompt** differently
/// than under `-c`: an older launch suspended, the newest running, and the default operand.
/// bash's prompt-time current-job rule takes the suspended job and its `bg` resumes it —
/// `[1]+ sleep 3 &` (measured against bash 5.3.20 on this host, 2026-12-03, in this shape) —
/// while fdshell's default operand is still the launch stamp and answers the newest launch with
/// the already-backgrounded report, naming the word as typed: the prompt boundary has already
/// said the stop once (the consumption rule its rows document), so what `bg` acts on reads
/// `Running`. Both shells say the stop once at the prompt — bash in its redrawn prompt,
/// fdshell in its own report line — that agreement is pinned at the count. The job stays
/// suspended in fdshell after the answer, so the row `kill -CONT`s it to reap it; bash's `bg`
/// had already resumed the job, and a bare `wait` finished on its own in the measurement.
///
/// The row waits the **kernel's** stop, not a clock: `kill -STOP` only queues the signal, the
/// boundary scan that follows it runs before the stop lands, and a `kill -CONT` typed a settle
/// later cancels it before any scan sees it — so under load the row's stop report never happens
/// (measured: 7/20 failures at loadavg 66-80, 4/20 at 44, 0/20 quiet; the stream carries no
/// stop line at all). The fragment is the event that makes the report inevitable: once the
/// task state is `T`, the *next* prompt's scan says the stop, and `bg`'s list-time probe then
/// reads the consumed state — the divergence the row pins, unchanged.
#[test]
fn the_default_operand_at_a_prompt_answers_the_newest_launch_where_bash_resumes_the_stopped_job() {
    let (stream, _err) = run_tty_steps(
        BIN,
        &[
            Step::Settle(0, "sleep 2 & a=$!"),
            Step::Settle(0, "sleep 2 &"),
            Step::Settle(0, "kill -STOP $a"),
            Step::Settle(0, &until_stopped("a")),
            Step::Settle(0, "bg"),
            Step::Settle(0, "echo MARK1"),
            Step::Settle(0, "kill -CONT $a"),
            Step::Settle(0, "wait"),
            Step::Settle(0, "exit"),
        ],
        None,
    );
    assert_eq!(
        occurrences(&stream, "] - Stopped sleep 2"),
        1,
        "the prompt boundary says the stop exactly once — bash reports it to its prompt too,
         inside the redraw: {stream:?}"
    );
    assert_eq!(
        occurrences(&stream, "bg: job current already in background"),
        1,
        "fdshell's answer names the newest launch through the word as typed, while bash answered
         the older, suspended job with its resume report: {stream:?}"
    );
    assert!(
        stream.lines().any(|line| line.trim_end() == "MARK1"),
        "the shell served the line after the answer: {stream:?}"
    );
}

// --- The `[n] pid` launch line (task #695) ---
//
// POSIX 2.9.3.1 (the text Austin Group #1254's resolution added) requires an interactive
// shell to write `"[%d] %d\n"` — the job number and the pid — to **stderr** when an
// asynchronous list becomes a background job. Measured against bash 5.3.20 on this host
// (2026-12-15), in the split-stream shape below: the line lands **at the launch**, not at
// the prompt boundary (a same-line foreground command outlives it), one line per launch,
// and it is printed under `set +m` too — the gate is interactivity plus the shell-itself
// pid, **not** the monitor bit — while a substitution's subshell says nothing. fdshell
// measures the same on every one of those, so the rows pin the shape, the moment, the
// count and both halves of the gate.
//
// A named job carries a number too and gets the same line: bash has no named job to
// compare against, so that row is fdshell's own shape of the rule.

/// Whether the stream carries a launch line for job `number`: `[<number>] <pid>`, the
/// bracketed token the job number and digits for the pid. The boundary's own lines start
/// `[<pid>] `, which never matches a one-digit number's `] `, so the two shapes stay apart.
fn has_launch_line(stream: &str, number: usize) -> bool {
    stream.lines().any(|line| {
        line.trim_end()
            .strip_prefix(&format!("[{number}] "))
            .is_some_and(|rest| !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit()))
    })
}

/// The line itself, on **stderr**, at the launch: it lands before the boundary's
/// completion report for the same job, which is what pins the moment (bash measures the
/// same order — the launch line while `sleep 1` still runs), and the pty stream does not
/// carry it, because the prompt is stdout's.
#[test]
fn a_background_launch_says_its_number_and_pid_on_stderr() {
    let (file, _guard) = errfile("695", "launch");
    let (stream, err) = run_tty_steps(
        &format!("{BIN} 2>{file}"),
        &[
            Step::Settle(0, "sleep 0.3 &"),
            // Wait on the stderr file itself: `sleep 1` is typed only once the
            // launch line has landed, so the final asserts pin the finished
            // file and this step pins the moment (task #812).
            Step::UntilErrLaunch(1, "sleep 1"),
            Step::Settle(0, "exit"),
        ],
        Some(&file),
    );
    assert!(
        has_launch_line(&err, 1),
        "the launch line is `[1] <pid>` on stderr: {err:?} ({stream:?})"
    );
    assert_order(&err, "[1] ", "] + Terminated sleep 0.3");
    assert!(
        !has_launch_line(&stream, 1),
        "the pty carries the prompt, which is stdout's: {stream:?}"
    );
}

/// The number **counts launches**: two background jobs are `[1]` and `[2]`, both at their
/// own launch (bash measures `[2] <pid>` for the second), so the number is the launch
/// stamp and never a per-session constant.
#[test]
fn the_launch_number_counts_launches() {
    let (file, _guard) = errfile("695", "counts");
    let (stream, err) = run_tty_steps(
        &format!("{BIN} 2>{file}"),
        &[
            Step::Settle(0, "sleep 0.3 &"),
            Step::UntilErrLaunch(1, "sleep 0.4 &"),
            Step::UntilErrLaunch(2, "sleep 1"),
            Step::Settle(0, "exit"),
        ],
        Some(&file),
    );
    assert!(
        has_launch_line(&err, 1),
        "the first launch is job 1: {err:?} ({stream:?})"
    );
    assert!(
        has_launch_line(&err, 2),
        "the second launch is job 2: {err:?}"
    );
    assert_order(&err, "[1] ", "[2] ");
}

/// The gate is interactivity, **not** the mode: `set +m` keeps the line (bash measures the
/// same — Kre's note on #1254's text calls the mode immaterial here). This is the row that
/// separates the launch line's gate from the boundary's, which the mode does close.
#[test]
fn set_plus_m_keeps_the_launch_line() {
    let (file, _guard) = errfile("695", "set-plus-m");
    let (stream, err) = run_tty_steps(
        &format!("{BIN} 2>{file}"),
        &[
            Step::Settle(0, "set +m"),
            Step::Settle(0, "sleep 0.3 &"),
            Step::UntilErrLaunch(1, "sleep 1"),
            Step::Settle(0, "exit"),
        ],
        Some(&file),
    );
    assert!(
        has_launch_line(&err, 1),
        "the mode off does not shut the launch line: {err:?} ({stream:?})"
    );
}

/// A named job's launch is said too, in the same shape — its number counts like any other
/// launch's. bash has no named job to compare against, so this is fdshell's own shape.
#[test]
fn a_named_jobs_launch_is_said_too() {
    let (file, _guard) = errfile("695", "named");
    let (stream, err) = run_tty_steps(
        &format!("{BIN} 2>{file}"),
        &[
            Step::Settle(0, "sleep 0.3 &>&j"),
            Step::UntilErrLaunch(1, "sleep 1"),
            Step::Settle(0, "exit"),
        ],
        Some(&file),
    );
    assert!(
        has_launch_line(&err, 1),
        "the named job's launch is `[1] <pid>`: {err:?} ({stream:?})"
    );
}

/// A substitution's async list says **nothing**: the pid half of the gate shuts a forked
/// `$( … )` subshell, which is not the shell (bash measures the same silence). The `hi`
/// still comes back, so the row's own command ran.
#[test]
fn a_subshells_async_list_says_nothing() {
    let (file, _guard) = errfile("695", "subshell");
    let (stream, err) = run_tty_steps(
        &format!("{BIN} 2>{file}"),
        &[
            Step::Settle(0, "echo $(sleep 1 & echo hi)"),
            Step::Settle(0, "exit"),
        ],
        Some(&file),
    );
    assert!(
        !has_launch_line(&err, 1),
        "the subshell is not the shell, so it says nothing: {err:?} ({stream:?})"
    );
    assert!(
        stream.lines().any(|line| line.trim_end() == "hi"),
        "the substitution's own output came back: {stream:?}"
    );
}
