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
    let seen = run_tty(
        &format!("set -o nohistexpand{ENTER}shopt histexpand{ENTER}exit{ENTER}"),
        Some(&path),
    );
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
