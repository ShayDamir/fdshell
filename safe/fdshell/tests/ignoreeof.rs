#![allow(clippy::unwrap_used)]

mod common;

use common::{Event, HINT, run_tty};
use std::io::Write;
use std::process::{Command, Stdio};
use std::str;

const BIN: &str = env!("CARGO_BIN_EXE_fdshell");

fn run(script: &str) -> (String, String, i32) {
    let output = Command::new(BIN)
        .args(["-c", script])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .unwrap();
    (
        str::from_utf8(&output.stdout).unwrap().to_string(),
        str::from_utf8(&output.stderr).unwrap().to_string(),
        output.status.code().unwrap_or(-1),
    )
}

/// The REPL on piped stdin: write `input`, close stdin, capture everything.
fn run_pipe(input: &str) -> (String, String, i32) {
    let mut child = Command::new(BIN)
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
    let output = child.wait_with_output().unwrap();
    (
        str::from_utf8(&output.stdout).unwrap().to_string(),
        str::from_utf8(&output.stderr).unwrap().to_string(),
        output.status.code().unwrap_or(-1),
    )
}

#[test]
fn eof_exits_when_ignoreeof_is_off() {
    let mut child = Command::new(BIN)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(b"set +o ignoreeof\n")
        .unwrap();
    drop(child.stdin.take().unwrap());
    let output = child.wait_with_output().unwrap();
    assert_eq!(output.status.code(), Some(0));
}

/// The task #291 fix: a pipe's EOF is sticky, so `ignoreeof` (which guards the
/// interactive loop only) hints once per EOF read and then exits 0 — bash
/// exits 0 on the same stdin, silently.
#[test]
fn eof_on_pipe_hints_once_and_exits() {
    let (out, err, code) = run_pipe("set -o ignoreeof\n");
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out.matches(HINT).count(), 1, "stdout: {out:?}");
    assert!(err.is_empty(), "stderr={err}");
}

/// Task #807's policy row: the `ignoreeof` hint/exit rule is untouched by a
/// buffered tail. The EOF read that **carried** the line still hints, the line
/// runs, and the *next* EOF read — an empty buffer — hints and ends: **two**
/// hints, one per EOF read, the count `tests/repl.rs`'s
/// `ignoreeof_mid_continuation_on_pipe_exits` pins for the mid-continuation shape
/// (not one: the tail's own read is an EOF read too). bash on the same stdin
/// prints `x` and exits silently (IGNOREEOF=1 there is a tty-only default).
#[test]
fn an_unterminated_tail_runs_and_hints_per_eof_read() {
    let (out, err, code) = run_pipe("set -o ignoreeof\necho x");
    assert_eq!(code, 0, "stderr={err}");
    assert!(out.contains("x\n"), "stdout: {out:?}");
    assert_eq!(out.matches(HINT).count(), 2, "stdout: {out:?}");
    assert!(err.is_empty(), "stderr={err}");
}

#[test]
fn short_i_flag_turns_ignoreeof_on() {
    // `set -i` is the short form of `set -o ignoreeof` (task #231): the same
    // hint, the same single-shot exit — the spelling must not spin.
    let (out, err, code) = run_pipe("set -i\n");
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out.matches(HINT).count(), 1, "stdout: {out:?}");
    assert!(err.is_empty(), "stderr={err}");
}

/// A tty delivers EOF as an event and then blocks, so `ignoreeof` (on by
/// default there, from the tty seed) keeps the shell alive after one hint:
/// the pinned output is the `PS1` default (`\s-\v\$ `, printed verbatim since
/// epic #197) then `use \`exit' to leave\r\n` then that prompt again. The row feeds the
/// Ctrl+`D` byte — the key the shell reads as EOF on an empty line since the session took
/// raw mode (task #643) — and the pty's close of the harness's stdin may add a second EOF,
/// so the hint's **count** is host state and the pin is a lower bound: at least one hint,
/// and the shell still alive at the bound (the tty default is `ignoreeof`).
#[test]
fn eof_on_terminal_keeps_shell_alive() {
    let (out, code, alive) = run_tty("\x04", Event::Seen(HINT));
    assert!(alive, "shell exited at tty EOF with code {code:?}: {out:?}");
    assert!(
        out.matches(HINT).count() >= 1,
        "the hint landed at least once: {out:?}"
    );
}

/// The terminal arm of the `ignoreeof`-off row: `set +o ignoreeof` turns the
/// tty default off and EOF exits (rc 0, `script` propagates the child's
/// status), with no hint at all. The Ctrl+`D` byte is the row's EOF, and the write is
/// paced so it lands on a prompt the session holds in raw mode; the verdict is the same
/// either way, which is why this row can feed the key and the one above cannot.
#[test]
fn eof_off_on_terminal_exits() {
    let (out, code, alive) = run_tty("set +o ignoreeof\n\x04", Event::Exit);
    assert!(!alive, "shell alive at tty EOF with ignoreeof off: {out:?}");
    assert_eq!(code, Some(0), "stdout: {out:?}");
    assert_eq!(out.matches(HINT).count(), 0, "stdout: {out:?}");
}

/// The other half of Ctrl+`D` — the half that is **not** the EOF: with text on the line the key
/// deletes the unit under the cursor, and here the cursor is past the last unit, so it does nothing
/// at all — no bell (the editor's bell is off, LESSONS task #642), no glyph on the wire, and no
/// hint: the option is fdshell's own and the hint belongs to the EOF, which this key did not
/// produce. The line then runs as typed, and the row ends with the child's own `exit` (measured on
/// this host 2026-11-25; bash's answer for the same shape is the same no-op plus Enter running
/// `MARK`, its `bind -p` measuring `\C-d` as plain `delete-char`). The empty-line half — the key
/// that *is* the EOF, with the hint and the shell alive — is
/// [`eof_on_terminal_keeps_shell_alive`] above.
#[test]
fn ctrl_d_on_a_line_with_text_never_hints() {
    let (out, code, alive) = run_tty("set -o ignoreeof\nabc\x04\nexit\n", Event::Exit);
    assert!(!alive, "the row ends with the child's own `exit`: {out:?}");
    // `exit` with no argument reports the last status, which is the failed `abc` — the row's own
    // command, not the key: the key left no status of its own.
    assert_eq!(code, Some(1), "stdout: {out:?}");
    assert_eq!(
        out.matches(HINT).count(),
        0,
        "the key is not the EOF for a line with text: {out:?}"
    );
    assert!(out.contains("abc\r\n"), "the line ran as typed: {out:?}");
    assert!(out.contains("\"abc\" not found"), "and ran: {out:?}");
}

#[test]
fn ignoreeof_defaults_on_when_stdin_is_a_tty() {
    // `script` (util-linux) attaches a pty, so fdshell's stdin is a terminal
    // and the default-on `ignoreeof` must show up in `$-`. `histexpand` is seeded by the same
    // test (task #21), so its short flag `H` joins the pair, and the `monitor` bit is seeded by
    // the same test too (task #684): bash's interactive `$-` on a pty answers `imBHs` (measured
    // on bash 5.3.20, 2026-12-02), so `m` joins the trio — the pin moved because bash was
    // measured, fdshell prints its own table's flags, in table order.
    let mut child = Command::new("script")
        .args(["-qec", BIN, "/dev/null"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(b"builtin echo [$-]\nexit\n")
        .unwrap();
    let output = child.wait_with_output().unwrap();
    let out = str::from_utf8(&output.stdout).unwrap();
    assert!(
        out.contains("[iHm]"),
        "tty default ignoreeof missing from $-: {out:?}"
    );
}

#[test]
fn ignoreeof_appears_in_dollar_dash_when_on() {
    let (out, _err, code) = run("set -o ignoreeof; builtin echo [$-]");
    assert_eq!(code, 0);
    assert_eq!(out, "[i]\n");
    let (out, _err, code) = run("set -o ignoreeof; set +o ignoreeof; builtin echo [$-]");
    assert_eq!(code, 0);
    assert_eq!(out, "[]\n");
}
