#![allow(clippy::unwrap_used)]

//! `COLUMNS`/`LINES` on a real terminal: the seed, the command-boundary refresh, the
//! option's gate, a SIGWINCH, and the export to a child. Every row drives the binary
//! under util-linux `script` (the pty shape of LESSONS: "Test tty-gated behavior from
//! safe-crate integration tests via `script`") with all-write stdin, decides on a
//! bounded event — the child exiting, never a wall-clock sleep — and asserts with
//! `contains`, because the pty echoes the input and inserts `\r\n`.
//!
//! **Every number a row pins is one the row itself set** (`stty rows/cols` is absolute,
//! and a fresh pty's `TIOCGWINSZ` answers `0 x 0`, so nothing here may assume a size —
//! LESSONS: "A pty's termios baseline is host state, so pins are deltas against a
//! snapshot"). The one exception is the seed row, which pins the measured layout default
//! a fresh pty produces. The end-to-end "the prompt re-wraps in front of me" row is
//! [`the_line_rewraps_at_the_width_the_row_set`] below, and it sets its own width before
//! anything is pinned; the editor's repaint-on-width-change is pinned in-process, at the
//! editor.

use std::io::{Read, Write};
use std::os::unix::io::AsRawFd;
use std::process::{Child, Command, Stdio};
use std::str;
use std::time::{Duration, Instant};

use sys::poll::{POLLIN, PollFd, poll};

const BIN: &str = env!("CARGO_BIN_EXE_fdshell");

/// The event loop's bound: strictly under nextest's 10 s slow-timeout, like the other
/// bounded rows (`tests/loops.rs`, `tests/ignoreeof.rs`).
const SETTLE: Duration = Duration::from_secs(5);

/// The `poll` cadence, i.e. how often the loop checks for the event.
const POLL_STEP_MS: i32 = 50;

/// Bytes one poll-guarded read takes; pty lines are far shorter.
const CHUNK: usize = 1024;

/// The row's own size, set by the row itself before anything is pinned.
const ROW_SIZE: &str = "stty rows 40 cols 132";

/// The numbers the row above should produce, as the row's own `echo` prints them.
const ROW_NUMBERS: &str = "[132-40]";

/// The size the row two rows below sets **after** turning the option off: the numbers
/// must stay at [`ROW_NUMBERS`].
const LATER_SIZE: &str = "stty rows 30 cols 100";

/// The prompt the REPL draws by default — the string `tests/repl.rs` pins byte for byte.
/// The re-wrap row below derives its `\x1b[C` counts from this length, so a version bump
/// cannot move the pin.
const PROMPT: &str = concat!("fdshell-", env!("CARGO_PKG_VERSION"), "$ ");

/// The size the re-wrap row sets for itself: 20 columns, so the line it types — the
/// prompt's width plus 25 columns — is two rows tall where the seed 80 would keep it on
/// one, and the erase walk is one row longer than the line looks.
const WRAP_SIZE: &str = "stty rows 10 cols 20";

/// Poll std's own stdout pipe for [`POLL_STEP_MS`] and append what a poll-guarded read
/// yields: readiness means data or EOF is available, so the read cannot block. Reads
/// happen only while waiting for the event, and the event is the child exiting — no
/// stdout read loop after it.
fn poll_into(child: &mut std::process::Child, observed: &mut Vec<u8>) {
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
/// which the session draws after it has entered raw mode (task #643) — so the bytes the
/// rows write arrive under the mode the rows are about, and are echoed once (by the
/// editor) instead of twice (by the kernel, then by the editor). The wait is the event,
/// never a sleep (the epic's D2), and what it reads is kept as part of the observed
/// output.
fn pace_first_output(child: &mut Child, observed: &mut Vec<u8>) {
    let deadline = Instant::now() + SETTLE;
    while observed.is_empty() && Instant::now() < deadline {
        poll_into(child, observed);
    }
}

/// The REPL under a pty: write `input`, close the pty's stdin, wait for the child to
/// exit (bounded by [`SETTLE`]), `kill` it if it is still alive, then drain. Reports the
/// stdout seen, the exit code (`None` when the row timed out and the child was killed)
/// and whether it was.
fn run_tty(input: &str) -> (String, Option<i32>, bool) {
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
    let alive = child.try_wait().unwrap().is_none();
    if alive {
        let _ = child.kill();
    }
    let output = child.wait_with_output().unwrap();
    let mut bytes = observed;
    bytes.extend_from_slice(&output.stdout);
    (
        str::from_utf8(&bytes).unwrap().to_string(),
        output.status.code(),
        alive,
    )
}

/// The seed, on a fresh pty: bash 5.3.9 on this box (measured 2026-11-24) answers
/// `COLUMNS=80`, `LINES=24` for an interactive shell — the layout default, which is
/// what the editor already pins at 80 columns. Non-interactive bash leaves both unset
/// (`tests/redirect.rs`'s `env` rows are the child-env control).
#[test]
fn a_fresh_pty_seed_is_the_measured_default() {
    let (out, code, alive) = run_tty("echo [${COLUMNS}-${LINES}]\nexit\n");
    assert!(!alive, "the row's own `exit` decided it: {out:?}");
    assert_eq!(code, Some(0), "stdout: {out:?}");
    assert!(out.contains("[80-24]"), "stdout: {out:?}");
}

/// The refresh point, measured: `stty` run as its own command lands **before the next
/// command** runs — bash's post-command check, the same boundary the trap table runs on
/// (`checkwinsize` is on by default in both modes on this box). The child row is
/// fdshell's **divergence**: bash's child environment has no `COLUMNS` row (measured),
/// while fdshell exports the pair through the existing filter path.
#[test]
fn a_resize_lands_before_the_next_command() {
    let input = format!("{ROW_SIZE}\necho [${{COLUMNS}}-${{LINES}}]\nenv\nexit\n");
    let (out, code, alive) = run_tty(&input);
    assert!(!alive, "the row's own `exit` decided it: {out:?}");
    assert_eq!(code, Some(0), "stdout: {out:?}");
    assert!(out.contains(ROW_NUMBERS), "stdout: {out:?}");
    assert!(out.contains("COLUMNS=132"), "the child env row: {out:?}");
    assert!(out.contains("LINES=40"), "the child env row: {out:?}");
}

/// The gate, measured both ways: with `checkwinsize` off the numbers stay where the row
/// had put them, and re-enabling the option afterwards does not apply the change that
/// passed while it was off. The row sets its own baseline first, so the only difference
/// from the row above is the option.
#[test]
fn the_option_off_keeps_the_numbers_the_row_set() {
    let input = format!(
        "{ROW_SIZE}\nshopt -u checkwinsize\n{LATER_SIZE}\necho [${{COLUMNS}}-${{LINES}}]\nexit\n"
    );
    let (out, code, alive) = run_tty(&input);
    assert!(!alive, "the row's own `exit` decided it: {out:?}");
    assert_eq!(code, Some(0), "stdout: {out:?}");
    assert!(out.contains(ROW_NUMBERS), "stdout: {out:?}");
    assert!(!out.contains("[100-30]"), "stdout: {out:?}");
}

/// SIGWINCH and the shell: the row sets its own size, sends the signal, and the shell
/// survives and keeps serving prompts — bash survives it too, and every number pinned
/// here is one the row set. Nothing traps, so the marker printed after the signal is the
/// shell's own doing. (This box answers `Ign` for SIGWINCH's default disposition, measured
/// 2026-11-24, so surviving is bash-parity behavior rather than a consequence of the
/// `sigaction`; what the registration buys is the flag, pinned at the mask in
/// `src/trap_exec/tests.rs::a_sigwinch_flag_reaches_the_boundary_check`.)
#[test]
fn the_shell_survives_a_sigwinch_it_has_no_trap_for() {
    let input = format!("{ROW_SIZE}\nkill -WINCH $$\necho tail\nexit\n");
    let (out, code, alive) = run_tty(&input);
    assert!(!alive, "the row's own `exit` decided it: {out:?}");
    assert_eq!(code, Some(0), "the shell served the `exit`: {out:?}");
    assert!(
        out.contains("\r\ntail\r\n"),
        "printed after the signal: {out:?}"
    );
}

/// SIGWINCH through the machinery that exists: a user's `trap … WINCH` action and the
/// shell's own re-read both come from the one consumed mask, so both happen at the same
/// boundary. The marker is echoed once by the editor (task #643) and printed once by the
/// action, hence the count; the numbers are the ones the row set.
#[test]
fn a_trap_on_sigwinch_and_the_shell_both_get_the_mask() {
    let input = format!(
        "{ROW_SIZE}\ntrap 'echo HITWINCH9' WINCH\nkill -WINCH $$\necho [${{COLUMNS}}-${{LINES}}]\necho tail\nexit\n"
    );
    let (out, code, alive) = run_tty(&input);
    assert!(!alive, "the row's own `exit` decided it: {out:?}");
    assert_eq!(code, Some(0), "stdout: {out:?}");
    assert_eq!(out.matches("HITWINCH9").count(), 2, "stdout: {out:?}");
    assert!(out.contains(ROW_NUMBERS), "stdout: {out:?}");
    assert!(
        out.contains("tail"),
        "the shell kept serving prompts: {out:?}"
    );
}

/// The export respects `envfilter` per name — the child sees no `COLUMNS` row once the
/// name is denied, while the pair is still what the shell itself reports.
#[test]
fn a_denied_name_stays_out_of_the_child_env() {
    let input = format!("{ROW_SIZE}\nenvfilter --deny COLUMNS\nenv\necho tail\nexit\n");
    let (out, code, alive) = run_tty(&input);
    assert!(!alive, "the row's own `exit` decided it: {out:?}");
    assert_eq!(code, Some(0), "stdout: {out:?}");
    assert!(out.contains("tail"), "the child ran: {out:?}");
    assert!(!out.contains("COLUMNS=132"), "stdout: {out:?}");
    assert!(
        out.contains("LINES=40"),
        "the other name is still there: {out:?}"
    );
}

/// The deferred row, on the wire: the line re-wraps at the width **this row** sets. Its own
/// `stty` line is echoed at the seed layout — host state, nothing there is pinned — so the
/// pinned segment starts at the next prompt. Which site supplies that width, the session's
/// per-prompt `TIOCGWINSZ` (`src/repl/line/session/tty.rs`) or the command-boundary cache
/// (`src/winsize.rs`), is an implementation detail: the resize is visible from the next prompt
/// on either way, and the row pins the wire, not the mechanism.
///
/// The two row moves and the run of rights as long as [`PROMPT`] on each side of the erase
/// are what only a 20-column layout can produce — at the seed 80 the same key emits no row
/// move at all. The in-process twins
/// `safe/fdshell/src/repl/line/editor/tests.rs::a_narrower_screen_repaints_the_whole_line` and
/// `safe/fdshell/src/repl/line/editor/tests.rs::word_rubout_on_a_three_row_line_walks_the_row_it_emptied`
/// pin the shape; this is the end-to-end wire. bash 5.3.9 on this pty (measured 2026-11-25, and
/// it is the layout oracle only — LESSONS: "The editor hardcodes its byte primitives because the crate has no terminfo, so bash is the layout oracle (task #642)")
/// walks the same rows for the same key — the erase covers the row the printing left and the two
/// below it — and answers its own run of rights (sixteen), so the rows agree and the shapes are
/// bash's.
#[test]
fn the_line_rewraps_at_the_width_the_row_set() {
    let input = format!("{WRAP_SIZE}\necho aaaaaaaaaaaaaaaaaaaa\x15echo ok\nexit\n");
    let (out, code, alive) = run_tty(&input);
    assert!(!alive, "the row's own `exit` decided it: {out:?}");
    assert_eq!(code, Some(0), "stdout: {out:?}");
    let rights = "\x1b[C".repeat(PROMPT.len());
    let segment = format!(
        "{PROMPT}echo aaaaaaaaaaaaaaaaaaaa\x1b[A\x1b[A\r{rights}\
         \x1b[K\r\x1b[B\x1b[K\r\x1b[B\x1b[K\x1b[A\x1b[A\r{rights}\
         echo ok\r\nok\r\n"
    );
    assert!(
        out.contains(&segment),
        "the segment from the prompt the row's own width draws: {out:?}"
    );
}
