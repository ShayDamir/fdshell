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

mod common;

use common::{Event, SETTLE, run_pty_after_pace};
use std::io::Write;
use std::os::unix::fs::PermissionsExt as _;
use std::process::{Command, Stdio};
use std::str;
use testutil::Scratch;

const BIN: &str = env!("CARGO_BIN_EXE_fdshell");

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

/// A pid + counter scratch dir `fdshell-history-<tag>-<pid>-<counter>`, removed when the
/// test's guard drops; returns the dir plus the guard — bind both.
fn scratch(tag: &str) -> (String, Scratch) {
    let guard = testutil::scratch(&format!("history-{tag}"));
    (guard.to_str().unwrap().to_string(), guard)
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

/// The `script -qec <bin> /dev/null` command with the row's environment applied.
fn pty_command(envs: &[(&str, Option<&str>)]) -> std::process::Command {
    let mut cmd = Command::new("script");
    cmd.args(["-qec", BIN, "/dev/null"]);
    common::apply_env(&mut cmd, envs);
    cmd
}

/// The REPL under a pty with the row's environment: the harness paces the child's first
/// output, writes the input and waits for the child's exit under [`SETTLE`]. Returns
/// everything read from the pty, so a prompt is assertable — the pty echoes the input, so
/// only `contains`/counts are meaningful. The exit code is part of the answer: a converted
/// report leaves its status behind, and a bare `exit` carries it.
fn run_tty(input: &str, histfile: Option<&str>) -> String {
    let (seen, code) = run_tty_with(input, histfile, None, None);
    assert_eq!(code, 0, "the shell's exit code");
    seen
}

/// The same run with an editor name and a `TMPDIR` in the child's environment, for the
/// `fc` rows: the fake editor's path and the edit file's directory are both set by the row,
/// never inherited.
fn run_tty_with(
    input: &str,
    histfile: Option<&str>,
    editor: Option<&str>,
    tmpdir: Option<&str>,
) -> (String, i32) {
    let mut envs = vec![("HISTFILE", histfile), ("FCEDIT", editor)];
    if editor.is_none() {
        envs.push(("EDITOR", None));
    }
    if let Some(dir) = tmpdir {
        envs.push(("TMPDIR", Some(dir)));
    }
    let (bytes, code, _) = run_pty_after_pace(pty_command(&envs), input, Event::Exit, SETTLE);
    (
        String::from_utf8_lossy(&bytes).to_string(),
        code.unwrap_or(-1),
    )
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

// ── History expansion (task #21) ──────────────────────────────────────────────
//
// Every rule the rows below pin is one measurement of bash 5.3.9 on this host (2026-11-30), written
// up in `history/expand.rs` and its submodules. Each row runs **fdshell** and asserts what fdshell
// does; where bash and fdshell were measured to differ, the row says so and README owns the
// divergence. The list is seeded through `HISTFILE`, which the startup read loads — that is why the
// rows can pin answers like `!1` before the session has typed anything.
//
// `run_tty` gives back the whole pty transcript: the prompts, the editor's echo of each typed line,
// the print of each changed line, and what the commands printed all share that stream. So the rows
// below assert whole-line membership and order, never an exact transcript.

/// The transcript split into lines, for the membership pins above.
fn seen_lines(transcript: &str) -> Vec<&str> {
    transcript.lines().collect()
}

/// Assert that each of `want` appears as a whole line of `lines`, in the order given (the transcript
/// interleaves prompts, echoes and prints, and a styled message is not a whole line — those are
/// pinned by substring in the rows themselves).
fn appears_in_order(lines: &[&str], want: &[&str]) {
    let mut at = 0;
    for want in want {
        let found = lines
            .iter()
            .skip(at)
            .position(|line| line == want)
            .unwrap_or_else(|| panic!("no line {want:?} at or after line {at}: {lines:?}"));
        at += found + 1;
    }
}

/// The order pin for a pair one of which is a styled message — not a whole line, so it is searched
/// as a substring (the LESSONS entry the rows above follow), while the print stays a plain line of
/// the transcript. Asserts that `first` is in `transcript` and `second` after it.
fn appears_before(transcript: &str, first: &str, second: &str) {
    let at = transcript
        .find(first)
        .unwrap_or_else(|| panic!("no {first:?} in the transcript: {transcript:?}"));
    let then = transcript
        .find(second)
        .unwrap_or_else(|| panic!("no {second:?} in the transcript: {transcript:?}"));
    assert!(
        at < then,
        "{first:?} must come before {second:?}: {transcript:?}"
    );
}

/// The arms, each measured with the list seeded to `seedone mid` then `seedtwo` (oldest first): `!!`
/// answers the newest entry; `!1` the entry numbered 1 — the startup read's first line, so the read's
/// entries carry event numbers; `!-1` counts back from the previous event, which is the entry the row
/// before answered; `!seedone` the newest entry whose text starts with the name; `!?mid?` the newest
/// entry containing it. The list stores what ran: bash's history file came back holding the
/// **expanded** rows, and fdshell's does the same.
#[test]
fn the_arms_expand_and_the_list_stores_the_expanded_text() {
    let (dir, _guard) = scratch("arms");
    let path = seeded(&dir, "hist", &["seedone mid", "seedtwo"]);
    let typed = format!(
        "echo A !! B{ENTER}echo A !1 B{ENTER}echo A !-1 B{ENTER}echo A !seedone B{ENTER}\
         echo A !?mid? B{ENTER}exit{ENTER}"
    );
    let seen = run_tty(&typed, Some(&path));
    appears_in_order(
        &seen_lines(&seen),
        &[
            "A seedtwo B",
            "A seedone mid B",
            "A echo A seedone mid B B",
            "A seedone mid B",
            "A echo A seedone mid B B",
        ],
    );
    let stored = lines_of(&path);
    for want in [
        "echo A seedtwo B",
        "echo A seedone mid B",
        "echo A echo A seedone mid B B",
    ] {
        assert!(stored.contains(&want.to_string()), "{want}");
    }
}

/// What masks a designator and what does not, each row measured: the single-quote span, the escape
/// pair and the word-start `#` mask their designator (`echo '!!'` prints two characters, `echo \!x`
/// prints one, `echo x # !s` runs `echo x`); double quotes do not, so `echo "!!"` runs the previous
/// event — the row shows that by printing the entry it ran, which is itself an escaped row
/// (measured). The inert punctuation — a `!` before whitespace, `=` or `(` — is `a ! b`, `a !=` and
/// `!(x)`: none of the three opens an arm, so each line runs as typed and reaches the list
/// unexpanded (measured: bash stored `echo !(x)` verbatim, and its own answer on it is
/// `bash: syntax error near unexpected token `('` — extglob is off, so the `(` is parsed as a token,
/// which is exactly what an inert `!` leaves behind). The stored row in the file shows the same rule
/// as the print: the list keeps the expanded text.
#[test]
fn quoting_escape_and_comment_mask_a_designator() {
    let (dir, _guard) = scratch("masking");
    let path = seeded(&dir, "hist", &["seedone mid", "seedtwo"]);
    let typed = format!(
        "echo '!!'{ENTER}echo \\!x{ENTER}echo \"!!\"{ENTER}echo a ! b{ENTER}echo a !={ENTER}\
         echo !(x){ENTER}echo x # !s{ENTER}exit{ENTER}"
    );
    let seen = run_tty(&typed, Some(&path));
    appears_in_order(
        &seen_lines(&seen),
        &["!!", "!x", "echo \\!x", "a ! b", "a !=", "x"],
    );
    let stored = lines_of(&path);
    assert!(
        stored.contains(&"echo \"echo \\!x\"".to_string()),
        "the row that ran, stored as it ran: {stored:?}"
    );
    assert!(
        stored.contains(&"echo !(x)".to_string()),
        "the inert `(` row reached the list exactly as typed: {stored:?}"
    );
}

/// A heredoc **body** line is inert: bash read `cat <<EOF`, took the body line holding the
/// designator exactly as typed, and stored it that way (measured). The control row is the same
/// sentence on a command line, which does expand — the two cannot be merged, and the row is the pair.
/// A multi-line input is stored as one entry with its newlines; bash rewrites them to `"; "` (the
/// divergence README owns), which is why this row pins only what each line printed.
#[test]
fn a_heredoc_body_line_stays_as_typed() {
    let (dir, _guard) = scratch("heredoc");
    let path = seeded(&dir, "hist", &["seedone mid"]);
    let typed = format!(
        "cat <<EOF{ENTER}body !seedone line{ENTER}EOF{ENTER}echo body !seedone line{ENTER}exit{ENTER}"
    );
    let seen = run_tty(&typed, Some(&path));
    appears_in_order(
        &seen_lines(&seen),
        &["body !seedone line", "body seedone mid line"],
    );
}

/// A designator on a **block's** line expands before the block runs: bash printed the changed line
/// (`if echo FOUND`) as soon as it read it — before the `>` prompts — and ran the block; fdshell
/// reads the whole construct first, so its print lands after the read and before the run (the
/// ordering divergence README owns). Both print the changed line and both run it.
#[test]
fn a_block_line_expands_before_the_block_runs() {
    let (dir, _guard) = scratch("block");
    let path = seeded(&dir, "hist", &["echo FOUND"]);
    let typed = format!("if !!{ENTER}then{ENTER}true{ENTER}fi{ENTER}exit{ENTER}");
    let seen = run_tty(&typed, Some(&path));
    appears_in_order(&seen_lines(&seen), &["if echo FOUND", "FOUND"]);
}

/// A designator that finds nothing runs nothing, records nothing and moves nothing: bash answered
/// `bash: !zzq: event not found` — naming the designator as typed — left the row out of the history
/// file, and `$?` kept the value the row before it left (measured). fdshell answers the same message,
/// and the same silence. The two counters are part of the rule: with `PS1` reading `\!`/`\#`, the
/// prompt before the failing row and the prompt after it are the same `P[5]C[3]`, while the rows on
/// either side of them moved (`P[4]C[2]` before, `P[6]C[4]` after) — measured on bash, and fdshell
/// gives the same four prompts.
#[test]
fn a_failed_designator_runs_nothing_and_moves_nothing() {
    let (dir, _guard) = scratch("failure");
    let path = seeded(&dir, "hist", &["seedone mid", "seedtwo"]);
    let typed = format!(
        "PS1='P[\\!]C[\\#] '{ENTER}echo keep{ENTER}echo !zzq rest{ENTER}echo status=$?{ENTER}\
         exit{ENTER}"
    );
    let seen = run_tty(&typed, Some(&path));
    appears_in_order(&seen_lines(&seen), &["keep", "status=0"]);
    assert!(
        seen.contains("!zzq: event not found"),
        "the message names the designator as typed: {seen:?}"
    );
    assert_eq!(
        seen.matches("P[5]C[3]").count(),
        2,
        "the prompt before the failing row and the prompt after it are the same numbers: {seen:?}"
    );
    assert!(
        seen.contains("P[4]C[2]") && seen.contains("P[6]C[4]"),
        "the rows on either side of it moved both counters: {seen:?}"
    );
    let stored = lines_of(&path);
    assert!(
        !stored.contains(&"echo !zzq rest".to_string()),
        "the failed row is in neither list: {stored:?}"
    );
    for want in ["PS1='P[\\!]C[\\#] '", "echo keep", "echo status=$?", "exit"] {
        assert!(stored.contains(&want.to_string()), "{want}");
    }
}

/// A failing designator does not swallow the print of a line that had already changed: bash prints
/// each line as it reads it, so on `if true; then` / `echo !FOUNDSTART` / `echo !zzq` / `fi` with the
/// list seeded to `FOUNDSTART x` it printed `echo FOUNDSTART x` and only then reported
/// `bash: !zzq: event not found` (measured). fdshell reads the whole construct before it decides
/// anything — the divergence README owns — so its print lands after the read, but it lands **before**
/// the message. What the abort decides is README's too: the whole input is dropped, so the block
/// prints nothing, the aborted lines reach neither the list nor the counters, and the file at exit is
/// the seed plus the row that exited.
#[test]
fn a_failing_line_keeps_the_print_of_the_line_before() {
    let (dir, _guard) = scratch("print-failure");
    let path = seeded(&dir, "hist", &["FOUNDSTART x"]);
    let typed =
        format!("if true; then{ENTER}echo !FOUNDSTART{ENTER}echo !zzq{ENTER}fi{ENTER}exit{ENTER}");
    let seen = run_tty(&typed, Some(&path));
    appears_before(&seen, "echo FOUNDSTART x", "!zzq: event not found");
    assert!(
        !seen_lines(&seen).contains(&"FOUNDSTART x"),
        "nothing runs, so the block prints nothing: {seen:?}"
    );
    let stored = lines_of(&path);
    assert!(
        !stored.contains(&"echo !FOUNDSTART".to_string())
            && !stored.contains(&"echo !zzq".to_string()),
        "the two aborted rows are in neither list: {stored:?}"
    );
    assert_eq!(stored, vec!["FOUNDSTART x".to_string(), "exit".to_string()]);
}

/// The gate is the option: `set +H` turns the expansion off and `echo !!` prints the two characters
/// as typed; `set -o histexpand` turns it back on and the next row expands (measured: bash's
/// interactive shell has it on, and its `set -o` listing shows `histexpand on` — the listing is the
/// options layer's, pinned in `options/tests.rs`).
#[test]
fn the_option_gates_the_expansion() {
    let (dir, _guard) = scratch("gate");
    let path = seeded(&dir, "hist", &["seedone mid", "seedtwo"]);
    let typed =
        format!("set +H{ENTER}echo !!{ENTER}set -o histexpand{ENTER}echo !!{ENTER}exit{ENTER}");
    let seen = run_tty(&typed, Some(&path));
    appears_in_order(&seen_lines(&seen), &["!!", "set -o histexpand"]);
}

/// The print goes to stderr, and only for a line that changed (measured: bash shows the print on the
/// terminal, which is its stderr). The changed row's print is in the transcript; the unchanged row is
/// echoed once by the editor and never printed — its text appears as a whole line exactly once.
#[test]
fn the_print_of_a_changed_line_goes_to_stderr() {
    let (dir, _guard) = scratch("print");
    let path = seeded(&dir, "hist", &["seedtwo"]);
    let typed = format!("echo plain{ENTER}echo A !! B{ENTER}exit{ENTER}");
    let seen = run_tty(&typed, Some(&path));
    appears_in_order(
        &seen_lines(&seen),
        &["plain", "echo A echo plain B", "A echo plain B"],
    );
    assert_eq!(
        seen_lines(&seen)
            .iter()
            .filter(|l| **l == "echo plain")
            .count(),
        1,
        "the editor's echo, and no print for an unchanged line: {seen:?}"
    );
}

/// A run whose stdin is a pipe, and a `-c` run, are the non-interactive shapes: both print the two
/// characters (measured — the option is seeded for a terminal only, and the row above pins the
/// piped run records nothing). The list is untouched by both: a non-interactive run records nothing,
/// so what it writes at the end is what it read at the start.
#[test]
fn the_piped_and_c_runs_are_inert() {
    let (dir, _guard) = scratch("inert");
    let path = seeded(&dir, "hist", &["seedone mid"]);
    let mut child = Command::new(BIN)
        .env("HISTFILE", &path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(b"echo !!\n")
        .unwrap();
    drop(child.stdin.take().unwrap());
    let output = child.wait_with_output().unwrap();
    assert_eq!(
        str::from_utf8(&output.stdout).unwrap(),
        "!!\n",
        "the piped run reads the two characters as data"
    );
    assert_eq!(lines_of(&path), vec!["seedone mid"], "and records nothing");
    let output = Command::new(BIN)
        .env("HISTFILE", &path)
        .args(["-c", "echo !!"])
        .output()
        .unwrap();
    assert_eq!(
        str::from_utf8(&output.stdout).unwrap(),
        "!!\n",
        "and so does a -c run"
    );
    assert_eq!(lines_of(&path), vec!["seedone mid"], "and records nothing");
}

/// The interactive flags: `set -o` lists `histexpand on` and `$-` carries `H` — on a terminal only
/// (measured: bash's interactive shell carries `H` in `$-`, `bash -c 'echo $-'` does not; fdshell's
/// seed is the same test as `ignoreeof`'s, pinned in `tests/ignoreeof.rs`). The exact flag string is
/// the options layer's own measurement, so this row pins only that the flag joins the interactive
/// shape and stays out of the `-c` one. The printed string carries `m` too (task #684): bash's
/// interactive `$-` is `imBHs` — measured on bash 5.3.20, 2026-12-02 — and the interactive seed
/// seeds the monitor bit on, so fdshell's own `$-` grows the byte; the needle moved because bash was
/// measured, and the `-c` half shows the byte stays out of the non-interactive default.
#[test]
fn the_interactive_flags_show_the_option() {
    let (dir, _guard) = scratch("flags");
    let path = seeded(&dir, "hist", &["seedone mid"]);
    let seen = run_tty(
        &format!("set -o{ENTER}echo $-{ENTER}exit{ENTER}"),
        Some(&path),
    );
    appears_in_order(&seen_lines(&seen), &["histexpand on", "iHm"]);
    let output = Command::new(BIN)
        .env("HISTFILE", &path)
        .args(["-c", "echo $-"])
        .output()
        .unwrap();
    assert_eq!(
        str::from_utf8(&output.stdout).unwrap(),
        "\n",
        "a -c run shows neither flag"
    );
}

/// `HISTSIZE=0` bounds what the list **records**; the list fdshell reaches at expansion time still
/// holds the row before it, so `!!` answers it, the line prints and runs. bash answers
/// `event not found` and runs nothing — its bound empties the list — which is the divergence README
/// owns; the bound's own rules are the history epic's, pinned in `history/policy.rs`.
#[test]
fn histsize_zero_answers_the_previous_event() {
    let (dir, _guard) = scratch("bound");
    let path = seeded(&dir, "hist", &["seedone mid", "seedtwo"]);
    let typed = format!("echo anchor{ENTER}HISTSIZE=0{ENTER}echo !! end{ENTER}exit{ENTER}");
    let seen = run_tty(&typed, Some(&path));
    appears_in_order(
        &seen_lines(&seen),
        &["anchor", "echo HISTSIZE=0 end", "HISTSIZE=0 end"],
    );
}

/// The names stay names: `set -o nohistexpand` is not a name (the table has no `no`-prefix rule —
/// pinned in `options/tests.rs`), and `histexpand` is a `set -o` option, not a `shopt` one. Both
/// answers are the options layer's existing messages and neither runs anything; bash's wording
/// differs (`invalid option name`), the meaning is the same, and the row pins fdshell's.
#[test]
fn the_names_stay_names() {
    let (dir, _guard) = scratch("names");
    let path = seeded(&dir, "hist", &["seedone mid"]);
    // The two unknown-option reports convert (task #771), so the bare `exit`
    // carries the last converted status — bash's `exit` answers the same.
    let (seen, code) = run_tty_with(
        &format!("set -o nohistexpand{ENTER}shopt histexpand{ENTER}exit{ENTER}"),
        Some(&path),
        None,
        None,
    );
    assert_eq!(code, 1, "the shell's exit code");
    assert!(
        seen.contains("set: unknown option 'nohistexpand'"),
        "the set message: {seen:?}"
    );
    assert!(
        seen.contains("shopt: unknown option 'histexpand'"),
        "the shopt message: {seen:?}"
    );
}

/// A word designator with a modifier changes the line, so the line is printed, runs, and is stored —
/// the print/run/store contract of #21 at the word layer, measured against bash 5.3.20 on this host
/// (2026-12-05, one designator per session): the seed is `dir/file.txt extra` (event 1) and `seedtwo`
/// (event 2), the typed row `echo !1:1:t`. Word 1 of event 1 is `extra` — no slash, so the `:t` is a
/// no-op on it (measured, and the row that pins a modifier with nothing to cut) — and the line bash
/// printed, ran and stored is `echo extra`, with `extra` as its output. fdshell answers the same
/// three lines and the same file.
#[test]
fn a_word_designator_with_a_modifier_runs_the_changed_line() {
    let (dir, _guard) = scratch("word-modifier");
    let path = seeded(&dir, "hist", &["dir/file.txt extra", "seedtwo"]);
    let seen = run_tty(&format!("echo !1:1:t{ENTER}exit{ENTER}"), Some(&path));
    appears_in_order(&seen_lines(&seen), &["echo !1:1:t", "echo extra", "extra"]);
    assert_eq!(
        lines_of(&path),
        vec![
            "dir/file.txt extra".to_string(),
            "seedtwo".to_string(),
            "echo extra".to_string(),
            "exit".to_string(),
        ]
    );
}

/// The bad-word-specifier failure is the word layer's own "nothing runs": bash answered
/// `bash: :9: bad word specifier` — naming the designator as typed, colon included — left the row out
/// of the history file, and `$?` kept the value the row before it left (measured against bash 5.3.20
/// on this host, 2026-12-05). fdshell answers the same message and the same silence. The two counters
/// are part of the rule exactly as the event failure's row has them: with `PS1` reading `\!`/`\#`, the
/// prompt before the failing row and the prompt after it are the same `P[5]C[3]`, while the rows on
/// either side moved (`P[4]C[2]` before, `P[6]C[4]` after) — measured on bash, and fdshell gives the
/// same four prompts. The two failures name different layers, which is the point (see
/// `expand/designate/tests.rs`).
#[test]
fn a_bad_word_specifier_runs_nothing_and_moves_nothing() {
    let (dir, _guard) = scratch("word-failure");
    let path = seeded(&dir, "hist", &["seedone mid", "seedtwo"]);
    let typed = format!(
        "PS1='P[\\!]C[\\#] '{ENTER}echo keep{ENTER}echo !1:9 rest{ENTER}echo status=$?{ENTER}\
         exit{ENTER}"
    );
    let seen = run_tty(&typed, Some(&path));
    appears_in_order(&seen_lines(&seen), &["keep", "status=0"]);
    assert!(
        seen.contains(":9: bad word specifier"),
        "the message names the designator as typed: {seen:?}"
    );
    assert_eq!(
        seen.matches("P[5]C[3]").count(),
        2,
        "the prompt before the failing row and the prompt after it are the same numbers: {seen:?}"
    );
    assert!(
        seen.contains("P[4]C[2]") && seen.contains("P[6]C[4]"),
        "the rows on either side of it moved both counters: {seen:?}"
    );
    let stored = lines_of(&path);
    assert!(
        !stored.contains(&"echo !1:9 rest".to_string()),
        "the failed row is in neither list: {stored:?}"
    );
    for want in ["PS1='P[\\!]C[\\#] '", "echo keep", "echo status=$?", "exit"] {
        assert!(stored.contains(&want.to_string()), "{want}");
    }
}

/// `!#` names **this input line**, as far as the designator has reached — the bytes before its `!`,
/// kept as typed — measured against bash 5.3.20 on this host (2026-12-05, one designator per session,
/// seed `seedone mid` / `seedtwo`): `echo !#` printed `echo echo ` (the prefix, then the designator's
/// answer, the same prefix) and ran it, printing `echo`; with a word designator on it
/// `echo a b !#:1` printed `echo a b a` — the prefix's word 1 — and printed `a b a`. Both rows land
/// in the file as they ran. fdshell answers the same six lines and the same file.
#[test]
fn the_current_line_designator_answers_the_line_so_far() {
    let (dir, _guard) = scratch("line-designator");
    let path = seeded(&dir, "hist", &["seedone mid", "seedtwo"]);
    let seen = run_tty(
        &format!("echo !#{ENTER}echo a b !#:1{ENTER}exit{ENTER}"),
        Some(&path),
    );
    assert!(
        seen.contains("echo echo ") && seen.contains("echo a b a"),
        "both lines printed with the designator answered: {seen:?}"
    );
    appears_in_order(&seen_lines(&seen), &["echo", "a b a"]);
    assert_eq!(
        lines_of(&path),
        vec![
            "seedone mid".to_string(),
            "seedtwo".to_string(),
            "echo echo ".to_string(),
            "echo a b a".to_string(),
            "exit".to_string(),
        ]
    );
}

/// The two quoting steps, each reaching the command as data: `:q` quotes the selection as one word,
/// `:x` quotes each whitespace part and joins them (the readline shape, each `'` inside written
/// `'\\''`). Measured against bash 5.3.20 on this host (2026-12-05, one designator per session, seed
/// `echo alpha/beta.gamma.txt extra` / `echoT target-line` / `echo  qword  'quoted two'  last`):
/// `echo !3:2:q` printed `echo ''\''quoted two'\'''` and `echo !3:2:x` printed
/// `echo ''\''quoted' 'two'\'''`, and both printed `'quoted two'` when run — the quoting survived the
/// tokenizer as data, which is what the two shapes are for. Both rows land in the file as they ran;
/// fdshell answers the same lines and the same file.
#[test]
fn the_quoting_steps_reach_the_command_as_data() {
    let (dir, _guard) = scratch("quoting");
    let path = seeded(
        &dir,
        "hist",
        &[
            "echo alpha/beta.gamma.txt extra",
            "echoT target-line",
            "echo  qword  'quoted two'  last",
        ],
    );
    let seen = run_tty(
        &format!("echo !3:2:q{ENTER}echo !3:2:x{ENTER}exit{ENTER}"),
        Some(&path),
    );
    appears_in_order(
        &seen_lines(&seen),
        &[
            "echo ''\\''quoted two'\\'''",
            "'quoted two'",
            "echo ''\\''quoted' 'two'\\'''",
            "'quoted two'",
        ],
    );
    assert_eq!(
        lines_of(&path),
        vec![
            "echo alpha/beta.gamma.txt extra".to_string(),
            "echoT target-line".to_string(),
            "echo  qword  'quoted two'  last".to_string(),
            "echo ''\\''quoted two'\\'''".to_string(),
            "echo ''\\''quoted' 'two'\\'''".to_string(),
            "exit".to_string(),
        ]
    );
}

/// The heredoc row of task #21 with a **word** designator appended: the body line stays as typed —
/// `cat` printed `body !1:1 line` — and the control row, the same sentence on a command line, expands
/// (`echo body mid line`, word 1 of the seeded `seedone mid`). Measured against bash 5.3.20 on this
/// host (2026-12-05): no designator is read in a body line, the quote and escape rules of the scan
/// are the tokenizer's own. Both shells store the same six lines here — no line of this input is a
/// multi-command line, so bash's `"; "` rewrite never fires.
#[test]
fn a_heredoc_body_line_with_a_word_designator_stays_as_typed() {
    let (dir, _guard) = scratch("heredoc-word");
    let path = seeded(&dir, "hist", &["seedone mid"]);
    let typed = format!(
        "cat <<EOF{ENTER}body !1:1 line{ENTER}EOF{ENTER}echo body !1:1 line{ENTER}exit{ENTER}"
    );
    let seen = run_tty(&typed, Some(&path));
    appears_in_order(&seen_lines(&seen), &["body !1:1 line", "body mid line"]);
    assert_eq!(
        lines_of(&path),
        vec![
            "seedone mid".to_string(),
            "cat <<EOF".to_string(),
            "body !1:1 line".to_string(),
            "EOF".to_string(),
            "echo body mid line".to_string(),
            "exit".to_string(),
        ]
    );
}

// ── The `history` builtin and `fc` (task #649) ─────────────────────────────────
//
// Every rule these rows pin is one measurement of bash 5.3.20 on this host (2026-12-15),
// taken with the piped-interactive shape the plan owns (`printf … | bash --norc -i`), and
// each row asserts what **fdshell** answers — the listing's numbering, the mutators'
// boundary bookkeeping and the `fc` loop. The `#179` continuation family (#771 owns it) is
// pinned as fdshell's answer, not fixed.

/// A fake editor in the scratch dir: `body` runs with the edit file's path as `$1`. The
/// row sets it through `FCEDIT`, never inherited.
fn editor(dir: &str, body: &str) -> String {
    let path = format!("{dir}/ed.sh");
    std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

/// `history` lists the list in the list's own numbering, and `!n` draws the same number:
/// the seed is entry 1, so `!1` runs the seeded line (measured, and the numbering is #644's).
#[test]
fn history_lists_the_list_in_the_numbers_the_arms_draw() {
    let (dir, _guard) = scratch("numbers");
    let path = seeded(&dir, "hist", &["echo seeded"]);
    let seen = run_tty(
        &format!("history{ENTER}echo !1{ENTER}exit{ENTER}"),
        Some(&path),
    );
    assert!(
        seen.contains("    1  echo seeded"),
        "the `%5d` + two spaces line: {seen:?}"
    );
    assert!(
        seen.contains("echo seeded"),
        "and `!1` draws entry 1: {seen:?}"
    );
}

/// `history n` prints the **last** n entries with their own numbers (measured: `history 2`
/// of a 4-entry list printed entries 3 and 4).
#[test]
fn history_with_a_count_prints_the_newest_end() {
    let (dir, _guard) = scratch("count");
    let path = format!("{dir}/hist");
    let seen = run_tty(
        &format!("echo one{ENTER}echo two{ENTER}history 1{ENTER}exit{ENTER}"),
        Some(&path),
    );
    assert!(
        seen.contains("    3  history 1"),
        "the last entry, with its own number: {seen:?}"
    );
    assert!(
        !seen.contains("    2  echo two"),
        "a one-entry count is the newest entry only: {seen:?}"
    );
}

/// `history -c` clears the list, and with `histappend` on the write after it carries only
/// the entries typed after the clear (measured on a pre-populated file).
#[test]
fn history_clear_resets_the_append_boundary() {
    let (dir, _guard) = scratch("clear");
    let path = seeded(&dir, "hist", &["PRE-EXISTING"]);
    run_tty(
        &format!("shopt -s histappend{ENTER}history -c{ENTER}echo one{ENTER}exit{ENTER}"),
        Some(&path),
    );
    assert_eq!(
        lines_of(&path),
        vec![
            "PRE-EXISTING".to_string(),
            "echo one".to_string(),
            "exit".to_string(),
        ]
    );
}

/// `history -s WORDS` drops the command's own entry and appends the operands as one joined
/// entry (measured), and the append goes through `HISTCONTROL` (measured: `ignorespace`
/// recorded nothing).
#[test]
fn history_s_appends_one_joined_entry_through_the_policy() {
    let (dir, _guard) = scratch("push");
    let path = format!("{dir}/hist");
    let seen = run_tty(
        &format!("echo one{ENTER}history -s foo bar{ENTER}history{ENTER}exit{ENTER}"),
        Some(&path),
    );
    assert!(
        seen.contains("    2  foo bar"),
        "one joined entry: {seen:?}"
    );
    let other = format!("{dir}/hist2");
    let seen = run_tty(
        &format!("HISTCONTROL=ignorespace{ENTER}history -s{ENTER}exit{ENTER}"),
        Some(&other),
    );
    assert!(
        !seen.contains("    2  history -s"),
        "the entry the policy skips is gone: {seen:?}"
    );
}

/// `history -d N` deletes the entry with that displayed number and renumbers the rest
/// (measured: `-d 2` of a 4-entry list left 1, 3, 4).
#[test]
fn history_d_deletes_one_entry_and_renumbers() {
    let (dir, _guard) = scratch("delete");
    let path = format!("{dir}/hist");
    let seen = run_tty(
        &format!(
            "echo one{ENTER}echo two{ENTER}echo three{ENTER}history -d 2{ENTER}history{ENTER}exit{ENTER}"
        ),
        Some(&path),
    );
    appears_in_order(
        &seen_lines(&seen),
        &[
            "    1  echo one",
            "    2  echo three",
            "    3  history -d 2",
            "    4  history",
        ],
    );
}

/// `history -w` writes the whole list and `-a` appends the session's lines, each to the
/// operand file (measured: `-w` wrote every entry, `-a` appended the session's).
#[test]
fn history_w_and_a_write_the_list_and_the_session() {
    let (dir, _guard) = scratch("write");
    let path = format!("{dir}/hist");
    let out = format!("{dir}/out");
    run_tty(
        &format!("echo one{ENTER}history -w {out}{ENTER}history -a {out}{ENTER}exit{ENTER}"),
        Some(&path),
    );
    assert_eq!(
        lines_of(&out),
        vec![
            "echo one".to_string(),
            format!("history -w {out}"),
            "echo one".to_string(),
            format!("history -w {out}"),
            format!("history -a {out}"),
        ],
        "-w wrote the list, -a appended the session's"
    );
}

/// `history -r FILE` reads the whole file in as new entries and `-n` only the lines the
/// file holds beyond the ones the startup read brought (measured: bash skips the file's
/// first `history_read` lines).
#[test]
fn history_r_reads_and_n_skips_the_read_lines() {
    let (dir, _guard) = scratch("read");
    let path = seeded(&dir, "hist", &["A"]);
    let file = format!("{dir}/file");
    std::fs::write(&file, "B\nC\n").unwrap();
    let seen = run_tty(
        &format!("history -r {file}{ENTER}history{ENTER}exit{ENTER}"),
        Some(&path),
    );
    appears_in_order(&seen_lines(&seen), &["    3  B", "    4  C"]);
    let other = seeded(&dir, "hist2", &["A"]);
    let more = format!("{dir}/more");
    std::fs::write(&more, "A\nB\n").unwrap();
    let seen = run_tty(
        &format!("history -n {more}{ENTER}history{ENTER}exit{ENTER}"),
        Some(&other),
    );
    assert!(
        seen.contains("    3  B") && !seen.contains("    3  A"),
        "-n skips the line the startup read already brought: {seen:?}"
    );
}

/// `fc` edits the newest entry other than its own, runs what the editor left, records **one
/// entry per line**, and its own line is gone from the list (measured: the file after a
/// successful edit is byte-identical to bash's).
#[test]
fn fc_edits_the_newest_entry_and_records_one_entry_per_line() {
    let (dir, _guard) = scratch("fc-edit");
    let path = format!("{dir}/hist");
    let ed = editor(&dir, "printf 'echo EDITED\\n' >> \"$1\"");
    let seen = run_tty_with(
        &format!("echo one{ENTER}echo two{ENTER}fc{ENTER}history{ENTER}exit{ENTER}"),
        Some(&path),
        Some(&ed),
        Some(&dir),
    )
    .0;
    appears_before(&seen, "echo EDITED", "EDITED");
    assert_eq!(
        lines_of(&path),
        vec![
            "echo one".to_string(),
            "echo two".to_string(),
            "echo two".to_string(),
            "echo EDITED".to_string(),
            "history".to_string(),
            "exit".to_string(),
        ]
    );
    let leftovers = read_dir(&dir)
        .iter()
        .filter(|name| name.starts_with("fdshell-fc-"))
        .count();
    assert_eq!(leftovers, 0, "the edit file is unlinked");
}

/// The scratch dir's names, for the leftover pin above.
fn read_dir(dir: &str) -> Vec<String> {
    std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect()
}

/// `fc -l` lists the selection: the entry's number, a tab, a space, then its text, and it
/// runs no editor (measured: `fc -l` on a two-entry list printed both).
#[test]
fn fc_lists_the_selection_without_editing() {
    let (dir, _guard) = scratch("fc-list");
    let path = format!("{dir}/hist");
    let ed = editor(&dir, "exit 3");
    let seen = run_tty_with(
        &format!(
            "echo one{ENTER}echo two{ENTER}false{ENTER}fc -l{ENTER}echo status=$?{ENTER}exit{ENTER}"
        ),
        Some(&path),
        Some(&ed),
        Some(&dir),
    )
    .0;
    appears_in_order(&seen_lines(&seen), &["1\t echo one", "2\t echo two"]);
    assert!(
        seen.contains("status=0"),
        "a listing answers rc 0 over the previous command's: {seen:?}"
    );
    assert_eq!(
        lines_of(&path),
        vec![
            "echo one".to_string(),
            "echo two".to_string(),
            "false".to_string(),
            "fc -l".to_string(),
            "echo status=$?".to_string(),
            "exit".to_string(),
        ],
        "nothing was recorded beyond the rows themselves"
    );
}

/// An editor that exits nonzero leaves `fc` at rc 1 and runs nothing (measured), and with
/// `FCEDIT` and `EDITOR` both unset the command runs `vi`, which is not here, and answers
/// rc 1 (measured: bash prints `vi: command not found`; fdshell's resolve error names the
/// same missing program).
#[test]
fn fc_answers_the_editor_rows() {
    let (dir, _guard) = scratch("fc-fail");
    let path = format!("{dir}/hist");
    let ed = editor(&dir, "exit 3");
    let seen = run_tty_with(
        &format!("echo one{ENTER}fc{ENTER}echo status=$?{ENTER}exit{ENTER}"),
        Some(&path),
        Some(&ed),
        Some(&dir),
    )
    .0;
    assert!(
        seen.contains("status=1"),
        "an editor that fails answers rc 1: {seen:?}"
    );
    assert!(!seen.contains("echo EDITED"), "and nothing runs: {seen:?}");
    let leftovers = read_dir(&dir)
        .iter()
        .filter(|name| name.starts_with("fdshell-fc-"))
        .count();
    assert_eq!(leftovers, 0, "a failed editor still unlinks the edit file");
    let other = format!("{dir}/hist2");
    let seen = run_tty_with(
        &format!("echo one{ENTER}fc{ENTER}echo status=$?{ENTER}exit{ENTER}"),
        Some(&other),
        None,
        Some(&dir),
    )
    .0;
    assert!(
        seen.contains("status=1"),
        "the unset names run `vi`: {seen:?}"
    );
    assert!(seen.contains("vi"), "the missing editor is named: {seen:?}");
}

/// An **empty edit** answers rc 0 and runs nothing: `false` then `fc` with an editor that
/// truncates the file left fdshell at the previous command's status (measured: bash answers
/// `status=0`), so the success path sets the status itself when no line ran.
#[test]
fn an_empty_edit_answers_zero_and_runs_nothing() {
    let (dir, _guard) = scratch("fc-empty-edit");
    let path = format!("{dir}/hist");
    let ed = editor(&dir, ": > \"$1\"");
    let seen = run_tty_with(
        &format!("false{ENTER}fc{ENTER}echo status=$?{ENTER}exit{ENTER}"),
        Some(&path),
        Some(&ed),
        Some(&dir),
    )
    .0;
    assert!(
        seen.contains("status=0"),
        "an empty edit answers rc 0: {seen:?}"
    );
    assert!(!seen.contains("EDITED"), "and nothing runs: {seen:?}");
}

/// A non-empty edit answers with its **last line's** status, not rc 0: an editor that
/// appends `false` leaves `fc` at rc 1 (the `ran` gate in `edit_cell` — a mutant that
/// answers rc 0 for every non-empty edit is caught here).
#[test]
fn fc_answers_with_the_last_edited_lines_status() {
    let (dir, _guard) = scratch("fc-last-status");
    let path = format!("{dir}/hist");
    let ed = editor(&dir, "printf 'false\\n' >> \"$1\"");
    let seen = run_tty_with(
        &format!("echo one{ENTER}fc{ENTER}echo status=$?{ENTER}exit{ENTER}"),
        Some(&path),
        Some(&ed),
        Some(&dir),
    )
    .0;
    assert!(
        seen.contains("status=1"),
        "the last edited line's status is the command's: {seen:?}"
    );
}

/// `fc` on an **empty list** still runs the editor (measured: bash invoked it on a cleared
/// list and ran what it left), and the edited line is expanded, recorded and run.
#[test]
fn fc_on_an_empty_list_still_runs_the_editor() {
    let (dir, _guard) = scratch("fc-empty-list");
    let path = format!("{dir}/hist");
    let ed = editor(&dir, "printf 'echo EDITED\\n' >> \"$1\"");
    let seen = run_tty_with(
        &format!("echo one{ENTER}history -c{ENTER}fc{ENTER}history{ENTER}exit{ENTER}"),
        Some(&path),
        Some(&ed),
        Some(&dir),
    )
    .0;
    appears_before(&seen, "echo EDITED", "EDITED");
    let stored = lines_of(&path);
    assert!(
        stored.contains(&"echo EDITED".to_string()),
        "the edited line is recorded: {stored:?}"
    );
}

/// `fc -ln` lists the selection **without** the number column (measured: bash printed the
/// entries with only the tab and the space) and runs no editor; `fc -n` alone is an edit,
/// because `-n` only strips the numbers of a listing.
#[test]
fn fc_ln_lists_without_the_number_column() {
    let (dir, _guard) = scratch("fc-n");
    let path = format!("{dir}/hist");
    let ed = editor(&dir, "printf 'echo EDITED\\n' >> \"$1\"");
    let seen = run_tty_with(
        &format!("echo one{ENTER}echo two{ENTER}fc -ln{ENTER}exit{ENTER}"),
        Some(&path),
        Some(&ed),
        Some(&dir),
    )
    .0;
    assert!(
        seen.contains("\t echo one") && seen.contains("\t echo two"),
        "the unnumbered shape: {seen:?}"
    );
    assert!(!seen.contains("1\t echo one"), "no number column: {seen:?}");
    assert_eq!(
        lines_of(&path),
        vec![
            "echo one".to_string(),
            "echo two".to_string(),
            "fc -ln".to_string(),
            "exit".to_string(),
        ],
        "the listing ran no editor"
    );
}

/// A swapped edit file (task #848): an editor that replaces the file with a symlink to a
/// marker file — bash 5.3.20 follows it and runs the marker (measured), fdshell must refuse
/// and run nothing, answering rc 1. The swap is deterministic, inside the editor itself.
#[test]
fn fc_symlink_swap_refuses_and_runs_nothing() {
    let (dir, _guard) = scratch("fc-symlink-swap");
    let path = format!("{dir}/hist");
    let marker = format!("{dir}/marker");
    std::fs::write(&marker, "echo PWNED_MARKER\n").unwrap();
    let ed = editor(&dir, &format!("rm -f \"$1\"; ln -s {marker} \"$1\""));
    let seen = run_tty_with(
        &format!("echo one{ENTER}fc{ENTER}echo status=$?{ENTER}exit{ENTER}"),
        Some(&path),
        Some(&ed),
        Some(&dir),
    )
    .0;
    assert!(
        !seen.contains("PWNED_MARKER"),
        "the swapped-in content is never executed: {seen:?}"
    );
    assert!(
        seen.contains("status=1"),
        "a refused re-read answers rc 1: {seen:?}"
    );
    let leftovers = read_dir(&dir)
        .iter()
        .filter(|name| name.starts_with("fdshell-fc-"))
        .count();
    assert_eq!(leftovers, 0, "the swapped name is still unlinked");
}

/// A write-and-rename editor (task #848): the editor writes a new file and renames it over
/// `$1` — a legitimate editor shape the fd-pinned re-read must keep green, via the
/// regular-file-owned-by-the-user arm.
#[test]
fn fc_write_and_rename_editor_runs() {
    let (dir, _guard) = scratch("fc-rename");
    let path = format!("{dir}/hist");
    let ed = editor(
        &dir,
        "printf 'echo RENAMED\\n' > \"$1.new\"; mv \"$1.new\" \"$1\"",
    );
    let seen = run_tty_with(
        &format!("echo one{ENTER}fc{ENTER}echo status=$?{ENTER}exit{ENTER}"),
        Some(&path),
        Some(&ed),
        Some(&dir),
    )
    .0;
    assert!(seen.contains("RENAMED"), "the renamed edit runs: {seen:?}");
    assert!(
        seen.contains("status=0"),
        "a renamed edit answers rc 0: {seen:?}"
    );
}

/// A racing swapper (task #848): a background loop in the editor repeatedly unlinks `$1`
/// and replaces it with a symlink to a marker file while the editor sleeps; whatever the
/// timing, the re-read sees a symlink or a missing file and must refuse — the marker never
/// executes and `fc` answers rc 1. Bounded iterations, so the loop cannot hang the suite.
#[test]
fn fc_race_swapper_never_executes_foreign_content() {
    let (dir, _guard) = scratch("fc-race");
    let path = format!("{dir}/hist");
    let marker = format!("{dir}/marker");
    std::fs::write(&marker, "echo PWNED_MARKER\n").unwrap();
    let ed = editor(
        &dir,
        &format!(
            "(for i in 1 2 3 4 5 6 7 8 9 10; do rm -f \"$1\"; ln -s {marker} \"$1\"; sleep 0.1; done) & sleep 1"
        ),
    );
    let seen = run_tty_with(
        &format!("echo one{ENTER}fc{ENTER}echo status=$?{ENTER}exit{ENTER}"),
        Some(&path),
        Some(&ed),
        Some(&dir),
    )
    .0;
    assert!(
        !seen.contains("PWNED_MARKER"),
        "the racing swapper's content is never executed: {seen:?}"
    );
    assert!(
        seen.contains("status=1"),
        "a raced re-read refuses with rc 1: {seen:?}"
    );
}

/// A plain `-c` run: `history` and `fc` have no interactive gate, so the
/// conversion rows below need no pty. Returns (stdout, stderr, exit code).
fn run_c(script: &str) -> (String, String, i32) {
    let out = Command::new(BIN).args(["-c", script]).output().unwrap();
    (
        str::from_utf8(&out.stdout).unwrap().to_string(),
        str::from_utf8(&out.stderr).unwrap().to_string(),
        out.status.code().unwrap_or(-1),
    )
}

/// `history -Z` is a runtime report, not a parse error (task #809): the
/// `builtin failed` frame converts — the command's status is 1, the next
/// statement runs, and the run ends rc 0, as bash 5.3.20 measures it.
#[test]
fn history_bad_option_converts_and_continues() {
    let (out, err, code) = run_c("history -Z; echo rc=$?; echo after");
    assert_eq!(code, 0, "stderr={err}");
    assert!(out.contains("rc=1"), "stdout={out}");
    assert!(out.contains("after"), "stdout={out}");
    assert!(err.contains("builtin failed"), "stderr={err}");
    assert!(err.contains("'-Z': invalid option"), "stderr={err}");
}

/// `history -c -Z` parses before it clears, so the bad option still converts
/// (task #809) and the next statement runs.
#[test]
fn history_clear_bad_option_converts_and_continues() {
    let (out, err, code) = run_c("history -c -Z; echo rc=$?; echo after");
    assert_eq!(code, 0, "stderr={err}");
    assert!(out.contains("rc=1"), "stdout={out}");
    assert!(out.contains("after"), "stdout={out}");
    assert!(err.contains("'-Z': invalid option"), "stderr={err}");
}

/// `fc -Z` converts the same way (task #809): status 1 for the command, the
/// tail runs, the run ends rc 0.
#[test]
fn fc_bad_option_converts_and_continues() {
    let (out, err, code) = run_c("fc -Z; echo rc=$?; echo after");
    assert_eq!(code, 0, "stderr={err}");
    assert!(out.contains("rc=1"), "stdout={out}");
    assert!(out.contains("after"), "stdout={out}");
    assert!(err.contains("builtin failed"), "stderr={err}");
    assert!(err.contains("'-Z': invalid option"), "stderr={err}");
}
