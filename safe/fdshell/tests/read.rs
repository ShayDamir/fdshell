//! E2E bash-parity tests for the `read` builtin's flag families: default
//! backslash processing, `-r`, `-d delim` (including `-d ''`), `-t` timeout,
//! the EOF status rule (EOF before the delimiter → 1, even with data), and the
//! `-p` prompt's terminal gate on the fd `read` actually reads from.
//!
//! `read` rejects direct redirects, so stdin is fed through `exec < file`;
//! a fifo (O_RDWR, no peer) is the deterministic "open, empty, no EOF"
//! source for the `-t 0` timeout case.

#![cfg_attr(test, allow(clippy::unwrap_used))]

use std::process::{Command, Output, Stdio};
use std::str;
use testutil::scratch;

const BIN: &str = env!("CARGO_BIN_EXE_fdshell");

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

/// Default mode processes backslashes: `a\nb` (a, backslash, n, b) → `anb`.
#[test]
fn default_backslash_processing() {
    let dir = scratch("read");
    let script = r#"printf "a\\\\nb\\n" > in; exec < in; read x; printf "[%s]\n" "$x""#;
    let out = run(&dir, script);
    assert_eq!(
        out.status.code(),
        Some(0),
        "script={script} stderr={}",
        stderr(&out)
    );
    assert_eq!(stdout(&out), "[anb]\n", "script={script}");
}

/// `-r` keeps the backslash literal: `a\nb` stays `a\nb`.
#[test]
fn r_keeps_backslash_literal() {
    let dir = scratch("read");
    let script = r#"printf "a\\\\nb\\n" > in; exec < in; read -r x; printf "[%s]\n" "$x""#;
    let out = run(&dir, script);
    assert_eq!(
        out.status.code(),
        Some(0),
        "script={script} stderr={}",
        stderr(&out)
    );
    assert_eq!(stdout(&out), "[a\\nb]\n", "script={script}");
}

/// A backslash + newline is a continuation: both bytes are dropped.
#[test]
fn continuation_line_dropped() {
    let dir = scratch("read");
    let script = r#"printf "a\\\\\\nb\\n" > in; exec < in; read x; printf "[%s]\n" "$x""#;
    let out = run(&dir, script);
    assert_eq!(
        out.status.code(),
        Some(0),
        "script={script} stderr={}",
        stderr(&out)
    );
    assert_eq!(stdout(&out), "[ab]\n", "script={script}");
}

/// A trailing backslash at EOF is dropped (bash behavior), status 1.
#[test]
fn trailing_backslash_at_eof_dropped() {
    let dir = scratch("read");
    let script = r#"printf "a\\\\" > in; exec < in; read x; printf "[%s] rc=%s\n" "$x" "$?""#;
    let out = run(&dir, script);
    assert_eq!(
        out.status.code(),
        Some(0),
        "script={script} stderr={}",
        stderr(&out)
    );
    assert_eq!(stdout(&out), "[a] rc=1\n", "script={script}");
}

/// `-r` keeps a trailing backslash at EOF literal, status 1.
#[test]
fn trailing_backslash_at_eof_raw_kept() {
    let dir = scratch("read");
    let script = r#"printf "a\\\\" > in; exec < in; read -r x; printf "[%s] rc=%s\n" "$x" "$?""#;
    let out = run(&dir, script);
    assert_eq!(
        out.status.code(),
        Some(0),
        "script={script} stderr={}",
        stderr(&out)
    );
    assert_eq!(stdout(&out), "[a\\] rc=1\n", "script={script}");
}

/// `-d :` stops at the colon: `a:b:c` → `a`, status 0.
#[test]
fn colon_delimiter() {
    let dir = scratch("read");
    let script = r#"printf "a:b:c" > in; exec < in; read -d : x; printf "[%s] rc=%s\n" "$x" "$?""#;
    let out = run(&dir, script);
    assert_eq!(
        out.status.code(),
        Some(0),
        "script={script} stderr={}",
        stderr(&out)
    );
    assert_eq!(stdout(&out), "[a] rc=0\n", "script={script}");
}

/// `-d ':|'` stops at the first byte of the set: `ab|cd` → `ab`, status 0.
#[test]
fn multi_char_delimiter_set() {
    let dir = scratch("read");
    let script =
        r#"printf "ab|cd" > in; exec < in; read -d ":|" x; printf "[%s] rc=%s\n" "$x" "$?""#;
    let out = run(&dir, script);
    assert_eq!(
        out.status.code(),
        Some(0),
        "script={script} stderr={}",
        stderr(&out)
    );
    assert_eq!(stdout(&out), "[ab] rc=0\n", "script={script}");
}

/// `-d ''` reads the whole stream; EOF is still a failure (status 1), data kept.
#[test]
fn empty_delim_reads_to_eof() {
    let dir = scratch("read");
    let script = r#"printf "a:b:c" > in; exec < in; read -d "" x; printf "[%s] rc=%s\n" "$x" "$?""#;
    let out = run(&dir, script);
    assert_eq!(
        out.status.code(),
        Some(0),
        "script={script} stderr={}",
        stderr(&out)
    );
    assert_eq!(stdout(&out), "[a:b:c] rc=1\n", "script={script}");
}

/// EOF before the newline delimiter → status 1, even with partial data.
#[test]
fn eof_without_newline_status_1() {
    let dir = scratch("read");
    let script = r#"printf "abc" > in; exec < in; read x; printf "[%s] rc=%s\n" "$x" "$?""#;
    let out = run(&dir, script);
    assert_eq!(
        out.status.code(),
        Some(0),
        "script={script} stderr={}",
        stderr(&out)
    );
    assert_eq!(stdout(&out), "[abc] rc=1\n", "script={script}");
}

/// A newline-terminated line → status 0.
#[test]
fn newline_terminated_status_0() {
    let dir = scratch("read");
    let script = r#"printf "abc\\n" > in; exec < in; read x; printf "[%s] rc=%s\n" "$x" "$?""#;
    let out = run(&dir, script);
    assert_eq!(
        out.status.code(),
        Some(0),
        "script={script} stderr={}",
        stderr(&out)
    );
    assert_eq!(stdout(&out), "[abc] rc=0\n", "script={script}");
}

/// `-t 0` with data immediately available reads it, status 0.
#[test]
fn timeout_zero_data_ready() {
    let dir = scratch("read");
    let script = r#"printf "hi\\n" > in; exec < in; read -t 0 x; printf "[%s] rc=%s\n" "$x" "$?""#;
    let out = run(&dir, script);
    assert_eq!(
        out.status.code(),
        Some(0),
        "script={script} stderr={}",
        stderr(&out)
    );
    assert_eq!(stdout(&out), "[hi] rc=0\n", "script={script}");
}

/// `-t 0` on an open, empty fifo (O_RDWR: no data, no EOF) times out:
/// status 1, the variable is unset.
#[test]
fn timeout_zero_no_data_fifo() {
    let dir = scratch("read");
    let script = "builtin mkfifoat --mode 0600 ch %>%ch; \
                  builtin openat2 --flags O_RDWR ch %>%p; \
                  read -u %p -t 0 L; \
                  echo $?:$L";
    let out = run(&dir, script);
    assert_eq!(
        out.status.code(),
        Some(0),
        "script={script} stderr={}",
        stderr(&out)
    );
    // status 1 and the variable left unset: an unset `$L` expands to empty, so
    // the word collapses to `1:`.
    assert_eq!(stdout(&out), "1:\n", "script={script}");
}

// ---- task #600: bash's numeric-argument grammars for `-n` and `-t` ----

/// Task #600 (#608): bash's `-t` grammar accepts fractions (`0.5`, `.5`,
/// `1.0`, measured) and `read` waits their fraction. On the open, empty fifo
/// each row times out after the waited fraction at status 1 (fdshell's own
/// status rule, pinned by the `-t 0` rows above) and parses silently: the
/// acceptance, not an error report, is what is pinned. The run takes ~2 s.
#[test]
fn timeout_fractions_wait_and_time_out() {
    let dir = scratch("read");
    let script = "builtin mkfifoat --mode 0600 ch %>%ch; \
                  builtin openat2 --flags O_RDWR ch %>%p; \
                  read -u %p -t 0.5 L; echo $?:$L; \
                  read -u %p -t .5 L; echo $?:$L; \
                  read -u %p -t 1.0 L; echo $?:$L";
    let start = std::time::Instant::now();
    let out = run(&dir, script);
    let elapsed = start.elapsed();
    assert_eq!(
        out.status.code(),
        Some(0),
        "script={script} stderr={}",
        stderr(&out)
    );
    assert_eq!(stdout(&out), "1:\n1:\n1:\n", "script={script}");
    assert_eq!(
        stderr(&out),
        "",
        "accepted shapes parse silently: script={script}"
    );
    assert!(
        elapsed >= std::time::Duration::from_millis(1700),
        "each row waited its fraction: {elapsed:?}"
    );
}

/// Task #600: past `u32::MAX` the widened grammar reaches the saturate-to-
/// infinite rule, so `-t 999999999999` blocks for a late writer — bash's
/// measured parity — and so does `4294967296`, where bash returns immediately
/// (non-monotonic overflow, not the contract; recorded in the README). Both
/// rows pin fdshell's measured behaviour: the late line is read, status 0.
#[test]
fn timeout_past_u32_blocks_for_a_late_writer() {
    for word in ["999999999999", "4294967296"] {
        let dir = scratch("read");
        let setup = run(&dir, "builtin mkfifoat --mode 0600 fifo");
        assert_eq!(setup.status.code(), Some(0), "mkfifoat: {}", stderr(&setup));
        let writer_fifo = dir.join("fifo");
        let writer = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(400));
            use std::io::Write as _;
            let mut f = std::fs::OpenOptions::new()
                .write(true)
                .open(&writer_fifo)
                .unwrap();
            f.write_all(b"late\n").unwrap();
        });
        let script = format!("exec < fifo; read -t {word} L; echo $?:$L");
        let out = run(&dir, &script);
        writer.join().unwrap();
        assert_eq!(
            out.status.code(),
            Some(0),
            "script={script} stderr={}",
            stderr(&out)
        );
        assert_eq!(stdout(&out), "0:late\n", "script={script}");
    }
}

// ---- task #604: the trim at the line's edges, and the tail kept verbatim ----

/// Task #604 (bash 5.3.9 measured, `cat -A`-checked): with two targets the
/// last variable gets the tail of the line with its separator text intact —
/// `a··b⇥c` answers `a` / `b⇥c`, not a rejoin with single spaces.
#[test]
fn last_variable_keeps_the_separator_text() {
    let dir = scratch("read");
    let script =
        r#"printf 'a  b\tc\n' > in; exec < in; read x y; printf "[%s][%s] rc=%s\n" "$x" "$y" "$?""#;
    let out = run(&dir, script);
    assert_eq!(
        out.status.code(),
        Some(0),
        "script={script} stderr={}",
        stderr(&out)
    );
    assert_eq!(stdout(&out), "[a][b\tc] rc=0\n", "script={script}");
}

/// Task #604 (bash 5.3.9 measured): IFS whitespace is stripped at the line's
/// edges, internal separators stay — `··a··b··` into one variable answers
/// `a··b`, and the all-whitespace line `···` answers the empty value.
#[test]
fn edges_are_trimmed_internal_separators_stay() {
    for (word, want) in [("'  a  b  \n'", "[a  b] rc=0\n"), ("'   \n'", "[] rc=0\n")] {
        let dir = scratch("read");
        let script = format!(
            "printf {word} > in; exec < in; read x; printf \"[%s] rc=%s\\n\" \"$x\" \"$?\""
        );
        let out = run(&dir, &script);
        assert_eq!(
            out.status.code(),
            Some(0),
            "script={script} stderr={}",
            stderr(&out)
        );
        assert_eq!(stdout(&out), want, "script={script}");
    }
}

/// Task #604 (bash 5.3.9 measured): the trim applies to the text `-n` capped,
/// so `··a··` with `-n 5` answers `a`.
#[test]
fn trim_applies_to_the_capped_text() {
    let dir = scratch("read");
    let script =
        r#"printf '  a  \n' > in; exec < in; read -n 5 x; printf "[%s] rc=%s\n" "$x" "$?""#;
    let out = run(&dir, script);
    assert_eq!(
        out.status.code(),
        Some(0),
        "script={script} stderr={}",
        stderr(&out)
    );
    assert_eq!(stdout(&out), "[a] rc=0\n", "script={script}");
}

/// Task #604 (bash 5.3.9 measured): newline is in the default-IFS trim set, so
/// an EOF read (`-d ''`) of `\na·b·` answers `a·b` at rc 1 — the newline is
/// trimmed at the edges, and the EOF status rule (pinned above) still holds.
#[test]
fn newline_edges_trimmed_on_an_eof_read() {
    let dir = scratch("read");
    let script =
        r#"printf '\na b \n' > in; exec < in; read -d "" x; printf "[%s] rc=%s\n" "$x" "$?""#;
    let out = run(&dir, script);
    assert_eq!(
        out.status.code(),
        Some(0),
        "script={script} stderr={}",
        stderr(&out)
    );
    assert_eq!(stdout(&out), "[a b] rc=1\n", "script={script}");
}

/// Task #600 (the verified-unknown sibling): `read -n` parses its count
/// through bash's `legal_number` grammar, so `" 3"`, `+3` and `03` each take
/// 3 characters of a 6-character line at rc 0 (bash 5.3.9 measured).
#[test]
fn n_accepts_legal_number_shapes() {
    for word in ["\" 3\"", "+3", "03"] {
        let dir = scratch("read");
        let script = format!(
            "printf 'abcdef\\n' > in; exec < in; read -n {word} v; printf '[%s] rc=%s\\n' \"$v\" \"$?\""
        );
        let out = run(&dir, &script);
        assert_eq!(
            out.status.code(),
            Some(0),
            "script={script} stderr={}",
            stderr(&out)
        );
        assert_eq!(stdout(&out), "[abc] rc=0\n", "script={script}");
    }
}

// ---- task #607: `-p` is gated on the fd `read` reads from being a terminal ----

/// Runs the script with `input` piped into the child's stdin (a pipe is not a
/// terminal) so the streams stay separable: the pin is on captured stderr.
fn run_with_piped_stdin(dir: &std::path::Path, script: &str, input: &str) -> Output {
    use std::io::Write as _;
    let mut child = Command::new(BIN)
        .current_dir(dir)
        .args(["-c", script])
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
    drop(child.stdin.take());
    child.wait_with_output().unwrap()
}

/// Runs the script under util-linux `script`, which attaches a pty and forwards
/// the test's piped stdin into it, making the shell's stdin a terminal (LESSONS:
/// "Test tty-gated behavior from safe-crate integration tests via `script`");
/// returns the pty stream, which carries both streams plus the fed input's echo
/// with `\r\n` — so rows assert `contains` / absence, never exact equality.
/// Empty `input` feeds nothing (the row's `read` is fed by its own fd). Every
/// row ends with a read that gets its data, so the shell exits on its own and
/// the wait is bounded. `script` runs the command through a shell, so the inner
/// script is single-quoted and must quote with double quotes itself.
fn run_on_a_tty(dir: &std::path::Path, script: &str, input: &str) -> String {
    use std::io::Write as _;
    let mut child = Command::new("script")
        .current_dir(dir)
        .args(["-qec", &format!("{BIN} -c '{script}'"), "/dev/null"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    if !input.is_empty() {
        child
            .stdin
            .as_mut()
            .unwrap()
            .write_all(input.as_bytes())
            .unwrap();
    }
    drop(child.stdin.take());
    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(0), "script={script}");
    str::from_utf8(&out.stdout).unwrap().to_string()
}

/// Task #607 (bash 5.3.9 measured): stdin is a pipe, so the prompt is not drawn.
#[test]
fn prompt_stays_silent_when_stdin_is_a_pipe() {
    let dir = scratch("read");
    let script = r#"read -p "P: " x; echo got=$x"#;
    let out = run_with_piped_stdin(&dir, script, "answer\n");
    assert_eq!(
        out.status.code(),
        Some(0),
        "script={script} stderr={}",
        stderr(&out)
    );
    assert_eq!(stdout(&out), "got=answer\n", "script={script}");
    assert_eq!(
        stderr(&out),
        "",
        "a non-tty fd read from draws no prompt: script={script}"
    );
}

/// Task #607 (bash 5.3.9 measured): stdin is a regular file — silence, as for a
/// pipe.
#[test]
fn prompt_stays_silent_when_stdin_is_a_regular_file() {
    let dir = scratch("read");
    let script = r#"printf "answer\n" > in; exec < in; read -p "P: " x; echo got=$x"#;
    let out = run(&dir, script);
    assert_eq!(
        out.status.code(),
        Some(0),
        "script={script} stderr={}",
        stderr(&out)
    );
    assert_eq!(stdout(&out), "got=answer\n", "script={script}");
    assert_eq!(
        stderr(&out),
        "",
        "a non-tty fd read from draws no prompt: script={script}"
    );
}

/// Task #607 (bash 5.3.9 measured): stdin is a terminal, so the prompt is drawn.
#[test]
fn prompt_is_drawn_when_stdin_is_a_tty() {
    let dir = scratch("read");
    let stream = run_on_a_tty(&dir, r#"read -p "P: " x; echo got=$x"#, "answer\n");
    assert!(stream.contains("P: "), "a tty fd read from draws: {stream}");
    assert!(
        stream.contains("got=answer"),
        "the fed line is read: {stream}"
    );
}

/// Task #643: no session runs at a `read -p` prompt — nothing on this path takes raw
/// mode — so the tty that `read -p` hands back to its caller is the tty it found —
/// measured 2026-11-24, the `stty -g` string printed before
/// the prompt is the same string printed after the read. `stty -g` is coreutils' own
/// snapshot form and is pinned as a delta against itself, never as an absolute flag number
/// (LESSONS: "A pty's termios baseline is host state, so pins are deltas against a
/// snapshot"). The prompt drew, the fed line was read, and the two snapshots match.
#[test]
fn a_read_p_prompt_leaves_the_tty_cooked() {
    let dir = scratch("read");
    let script = r#"stty -g; read -p "p: " x; stty -g; echo done=$x"#;
    let stream = run_on_a_tty(&dir, script, "answer\n");
    assert!(stream.contains("p: "), "a tty fd read from draws: {stream}");
    assert!(
        stream.contains("done=answer"),
        "the fed line is read: {stream}"
    );
    let after = stream
        .lines()
        .find(|line| line.strip_prefix("p: ").is_some())
        .unwrap();
    let snapshot = after.strip_prefix("p: ").unwrap();
    assert!(!snapshot.is_empty(), "a snapshot is a string: {stream}");
    assert!(
        stream.lines().any(|line| line == snapshot),
        "the prompt drew, then the same termios came back: {stream}"
    );
}

/// Task #607 (bash 5.3.9 measured): stdin is the terminal but `-u 3` reads a
/// regular file — the fd tested is the fd read from, so nothing is drawn even
/// though stdin would pass the test. Every fd-3 row establishes fd 3 itself, so
/// no harness-inherited fd (a jobserver pipe) can leak into the mapping.
#[test]
fn prompt_stays_silent_on_a_tty_when_the_u_fd_is_a_regular_file() {
    let dir = scratch("read");
    let script = r#"printf "answer\n" > in; exec 3< in; read -u 3 -p "P: " x; echo got=$x"#;
    let stream = run_on_a_tty(&dir, script, "");
    assert!(
        !stream.contains("P: "),
        "the fd read from is not a tty: {stream}"
    );
    assert!(
        stream.contains("got=answer"),
        "the fd's line is read: {stream}"
    );
}

/// Task #607 (bash 5.3.9 measured): the task's process-substitution row, whose
/// executable stand-in here is a here-string — fdshell has no `<(...)`, and
/// bash measures the same silence for `exec 3<<<answer` (neither fd is a
/// terminal), so the rule pins identically.
#[test]
fn prompt_stays_silent_on_a_tty_when_the_u_fd_is_a_here_string() {
    let dir = scratch("read");
    let script = r#"exec 3<<<answer; read -u 3 -p "P: " x; echo got=$x"#;
    let stream = run_on_a_tty(&dir, script, "");
    assert!(
        !stream.contains("P: "),
        "the fd read from is not a tty: {stream}"
    );
    assert!(
        stream.contains("got=answer"),
        "the fd's line is read: {stream}"
    );
}

/// Task #607 (bash 5.3.9 measured): stdin is the terminal and `-u 3` is opened
/// on `/dev/tty` — under the `script` wrapper both names the same pty, so the fd
/// passes the test and the prompt is drawn.
#[test]
fn prompt_is_drawn_on_a_tty_when_the_u_fd_is_the_tty() {
    let dir = scratch("read");
    let script = r#"exec 3</dev/tty; read -u 3 -p "P: " x; echo got=$x"#;
    let stream = run_on_a_tty(&dir, script, "answer\n");
    assert!(stream.contains("P: "), "a tty fd read from draws: {stream}");
    assert!(
        stream.contains("got=answer"),
        "the fed line is read: {stream}"
    );
}

// ---- task #623: the `-p` operand is an ordinary word, expanded by the pipeline ----

// bash decodes prompt escapes only for its four prompt drawers, so the `-p`
// operand goes through the normal word pipeline — parameter, command
// substitution (both spellings), arithmetic, the escape-pair fold, `IFS`
// splitting, glob — and the operand slot takes the first field. Every row below
// was measured against bash 5.3.9 on this machine on 2026-11-20 before pinning;
// the pty rows feed their line through the harness's stdin.

/// Task #623 (bash 5.3.9 measured 2026-11-20: `P[V] ` then `got=data`): a
/// parameter expansion in the operand fires before the prompt is drawn.
#[test]
fn the_operand_word_expands_on_a_tty() {
    let dir = scratch("read");
    let script = r#"v=V; read -p "P[$v] " x; echo got=$x"#;
    let stream = run_on_a_tty(&dir, script, "data\n");
    assert!(
        stream.contains("P[V] "),
        "bash draws the expansion: {stream}"
    );
    assert!(
        stream.contains("got=data"),
        "the fed line is read: {stream}"
    );
}

/// Task #623 (bash 5.3.9 measured 2026-11-20: `P[hi] ` and `P[bt] `): the two
/// command-substitution spellings, and the arithmetic arm, all fire on this word.
#[test]
fn the_operand_word_fires_the_substitution_arms() {
    let dir = scratch("read");
    let script = r#"read -p "P[$(echo hi)] " x; echo got=$x"#;
    let stream = run_on_a_tty(&dir, script, "data\n");
    assert!(stream.contains("P[hi] "), "bash draws the same: {stream}");
    assert!(
        stream.contains("got=data"),
        "the fed line is read: {stream}"
    );

    let script = r#"read -p "P[`echo bt`] " x; echo got=$x"#;
    let stream = run_on_a_tty(&dir, script, "data\n");
    assert!(stream.contains("P[bt] "), "bash draws the same: {stream}");

    let script = r#"read -p "P[$((1+1))] " x; echo got=$x"#;
    let stream = run_on_a_tty(&dir, script, "data\n");
    assert!(stream.contains("P[2] "), "bash draws the same: {stream}");
}

/// Task #623 (bash 5.3.9 measured 2026-11-20: `*.txt ` with a match in the
/// directory): a quoted operand is not globbed — quoting protects this word from
/// pathname expansion, exactly as it does everywhere else.
#[test]
fn a_quoted_operand_keeps_its_glob_char() {
    let dir = scratch("read");
    let script = r#"touch one.txt; read -p "*.txt" x; echo got=$x"#;
    let stream = run_on_a_tty(&dir, script, "data\n");
    // The two needles are asserted apart: the prompt has no newline of its own,
    // but the pty echoes the fed line either before the prompt or between the
    // prompt and the output (whichever the delivery lands first), so contiguity
    // is delivery timing, not the pin — the pattern itself is drawn.
    assert!(
        stream.contains("*.txt"),
        "bash draws the pattern itself: {stream}"
    );
    assert!(
        stream.contains("got=data"),
        "the fed line is read: {stream}"
    );
}

/// Task #623 (bash 5.3.9 measured 2026-11-20: the matched name `one.txt ` when it
/// is the only match): unquoted, the operand globs.
#[test]
fn an_unquoted_operand_is_globbed_to_its_match() {
    let dir = scratch("read");
    let script = r#"touch one.txt; read -p *.txt x; echo got=$x"#;
    let stream = run_on_a_tty(&dir, script, "data\n");
    // Prompt and output apart, as in the quoted row above: the echo may land
    // between them.
    assert!(stream.contains("one.txt"), "bash draws the match: {stream}");
    assert!(
        stream.contains("got=data"),
        "the fed line is read: {stream}"
    );
}

/// Task #632 (bash 5.3.20 measured 2026-12-15: prompt `A`, `B` is the name and
/// takes the line): the operand slot takes the **first** field and the rest of the
/// split become names. The whole word list goes through the pipeline before the
/// handler parses its grammar, so the target list is the field list too.
#[test]
fn the_operand_slot_takes_the_first_field() {
    let dir = scratch("read");
    let script = r#"v="A B"; read -p $v x; echo "got=[$x] b=[$B]""#;
    let stream = run_on_a_tty(&dir, script, "data\n");
    // Prompt and output apart (the echo may land between them): the bare `A`
    // appears nowhere in the echo or the output, so it proves the first field
    // was drawn as the prompt.
    assert!(
        stream.contains("A"),
        "the first field is the prompt: {stream}"
    );
    assert!(
        stream.contains("got=[] b=[data]"),
        "the rest are names: {stream}"
    );
}

/// Task #623 (bash 5.3.9 measured 2026-11-20: `P\a$ `, the word text as the
/// parser left it): the operand is not prompt-decoded — its escape pairs fold as
/// any word's do, and no prompt escapes are read in it.
#[test]
fn the_operand_folds_its_escape_pairs_and_decodes_nothing() {
    let dir = scratch("read");
    let script = r#"read -p "P\\a\$ " x; echo got=$x"#;
    let stream = run_on_a_tty(&dir, script, "data\n");
    // Prompt and output apart, as in the quoted row: the echo may land between.
    assert!(
        stream.contains("P\\a$ "),
        "bash draws the folded word text: {stream}"
    );
    assert!(
        stream.contains("got=data"),
        "the fed line is read: {stream}"
    );
}

/// Task #623 (bash 5.3.9 measured 2026-11-20: the file is made and nothing is
/// drawn): the operand's expansion runs at parse time, whether or not the prompt
/// is — a `read -p` off a terminal still pays for the expansion (and the fork).
#[test]
fn the_operand_expands_even_when_nothing_is_drawn() {
    let dir = scratch("read");
    let script = r#"printf "data\n" > in; exec < in; read -p "P[$(touch made)] " x; ls made"#;
    let out = run(&dir, script);
    assert_eq!(
        out.status.code(),
        Some(0),
        "script={script} stderr={}",
        stderr(&out)
    );
    assert_eq!(
        stdout(&out),
        "made\n",
        "bash makes the file too: script={script}"
    );
    assert_eq!(
        stderr(&out),
        "",
        "a non-tty source draws no prompt: script={script}"
    );
}

/// Task #632 (bash 5.3.20 measured 2026-12-15: `P[V]du=x`): the read's words now
/// go through the pipeline as a whole, so the handler hands its field list to the
/// frame and `$_` is the last **expanded** field (LESSONS: "`$_` is the last
/// expanded field: expanding intercepts hand their list to one frame
/// (task #376)"). The answer is the same word `x` — the rule is the one that
/// landed.
#[test]
fn the_read_hands_its_field_list_to_the_frame() {
    let dir = scratch("read");
    let script = r#"v=V; read -p "P[$v]" x; echo du=$_"#;
    let stream = run_on_a_tty(&dir, script, "data\n");
    // Prompt and output apart: the pty echoes the fed line either before the
    // prompt or between the prompt and `du=x` (delivery timing, not the pin —
    // bash's own stream shows the same echo, ahead of the prompt here). The
    // pin is the expansion in each half: `P[V]` and `du=x`.
    assert!(stream.contains("P[V]"), "bash measures the same: {stream}");
    assert!(stream.contains("du=x"), "bash measures the same: {stream}");
    // The word the frame would report **raw** is `A B`; the field list's last
    // field is `B`, which is what both shells answer (bash 5.3.20 measured
    // 2026-12-15). A handler that kept the raw rule answers `A B` here.
    let script = r#"v="A B"; read x $v; echo du=$_"#;
    let stream = run_on_a_tty(&dir, script, "data\n");
    assert!(
        stream.contains("du=B"),
        "the last field, not the raw word: {stream}"
    );
}

/// Task #632 (bash 5.3.20 measured 2026-12-15, script and REPL: `N=data`): the
/// name word is expanded like every other word, so `read "$v"` names `N` and not
/// `$v`. The REPL row measures the same on a terminal-fed session.
#[test]
fn a_name_word_expands_to_the_name_it_names() {
    let dir = scratch("read");
    let script = r#"printf "data\n" > in; exec < in; v=N; read "$v"; echo "[$N]""#;
    let out = run(&dir, script);
    assert_eq!(
        out.status.code(),
        Some(0),
        "script={script} stderr={}",
        stderr(&out)
    );
    assert_eq!(stdout(&out), "[data]\n", "bash names `N`: script={script}");
}

/// Task #632 (bash 5.3.20 measured 2026-12-15: `read: 'P\a$': not a valid
/// identifier`, rc 1): the escape-pair fold is not the operand's — **every** word
/// folds, so the name rule judges the folded text.
#[test]
fn the_fold_of_a_name_word_reaches_the_name_rule() {
    let dir = scratch("read");
    let script = r#"printf "data\n" > in; exec < in; read "P\\a\$" x; echo rc=$?"#;
    let out = run(&dir, script);
    assert_eq!(
        out.status.code(),
        Some(0),
        "the script keeps running: stderr={}",
        stderr(&out)
    );
    assert_eq!(stdout(&out), "rc=1\n", "the name rule rejects it: {out:?}");
    assert!(
        stderr(&out).contains("P\\a$"),
        "the folded name is reported: {}",
        stderr(&out)
    );
}

/// Task #632 R2 (the `%` arm is **off** for `read`): `-u %name` keeps its `%` for
/// the fd-variable lookup — the word list is not the `%fd` surface.
#[test]
fn an_fd_variable_source_keeps_its_percent() {
    let dir = scratch("read");
    let script = r#"printf "data\n" > in; \
                  builtin openat2 --dirfd %CWD --flags O_RDONLY in %>%g; \
                  read -u %g L; echo "got $L""#;
    let out = run(&dir, script);
    assert_eq!(
        out.status.code(),
        Some(0),
        "script={script} stderr={}",
        stderr(&out)
    );
    assert_eq!(stdout(&out), "got data\n", "script={script}");
}

/// Task #632 (bash 5.3.20 measured 2026-12-15: `read x` with the line in `x`): a
/// word that expands to **no fields** is not a name — the list loses it, so the
/// next word takes the name slot (LESSONS: "A parent-side intercept's words are a
/// substitution surface", task #279 item 5).
#[test]
fn a_word_that_expands_to_no_fields_is_not_a_name() {
    let dir = scratch("read");
    let script = r#"printf "data\n" > in; exec < in; shopt -s nullglob; read $nope x; echo "[$x]""#;
    let out = run(&dir, script);
    assert_eq!(
        out.status.code(),
        Some(0),
        "script={script} stderr={}",
        stderr(&out)
    );
    assert_eq!(stdout(&out), "[data]\n", "script={script}");
}

/// Task #623 (bash 5.3.9 measured 2026-11-20: `nope: unbound variable`, and the
/// builtin does not run): a failing operand expansion is reported and the
/// builtin runs nothing. The report names the variable bash names; its wording is
/// fdshell's own (the README's failing-expansion paragraph), and the failure is
/// fatal (task #798) at the shell-wide 1 rather than bash's 127.
#[test]
fn a_nounset_operand_is_reported_and_runs_nothing() {
    let dir = scratch("read");
    let script = r#"set -u; read -p "P[$nope]" x; echo ran rc=$?"#;
    let out = run(&dir, script);
    assert_eq!(out.status.code(), Some(1), "script={script}");
    assert_eq!(stdout(&out), "", "the fatal report ends the run");
    assert!(
        stderr(&out).contains("nope: unbound variable"),
        "the report names the variable: {}",
        stderr(&out)
    );
}

// ---- task #609: the tail of a chunk feeds the next read on the same source ----

// bash keeps the bytes a `read(2)` chunk carried past the end of the line and
// answers them to the next read on that source. Every row below was measured
// against bash 5.3.9 on this machine, 6/6, before being pinned.

/// Three reads from one file: the first takes the chunk and the other two answer
/// what it left behind (bash `x=a y=b z=c`).
#[test]
fn three_reads_from_one_file_get_the_three_lines() {
    let dir = scratch("read");
    let script = r#"printf "a\nb\nc\n" > in; exec < in; read x; read y; read z; printf "x=%s y=%s z=%s\n" "$x" "$y" "$z""#;
    let out = run(&dir, script);
    assert_eq!(
        out.status.code(),
        Some(0),
        "script={script} stderr={}",
        stderr(&out)
    );
    assert_eq!(stdout(&out), "x=a y=b z=c\n", "script={script}");
}

/// The `-n` cap is a stop reason: the line takes two characters and the next read
/// gets the rest of the line (bash `x=ab y=cdef`).
#[test]
fn a_capped_read_leaves_the_rest_of_the_line_for_the_next_one() {
    let dir = scratch("read");
    let script = r#"read -n 2 x; read y; printf "x=%s y=%s\n" "$x" "$y""#;
    let out = run_with_piped_stdin(&dir, script, "abcdef\n");
    assert_eq!(
        out.status.code(),
        Some(0),
        "script={script} stderr={}",
        stderr(&out)
    );
    assert_eq!(stdout(&out), "x=ab y=cdef\n", "script={script}");
}

/// A `-d` delimiter is the third stop reason (bash `x=a y=b`).
#[test]
fn a_delimited_read_leaves_the_rest_of_the_line_for_the_next_one() {
    let dir = scratch("read");
    let script = r#"read -d : x; read -d : y; printf "x=%s y=%s\n" "$x" "$y""#;
    let out = run_with_piped_stdin(&dir, script, "a:b:c\n");
    assert_eq!(
        out.status.code(),
        Some(0),
        "script={script} stderr={}",
        stderr(&out)
    );
    assert_eq!(stdout(&out), "x=a y=b\n", "script={script}");
}

/// The buffer follows the fd the script named, so two `-u 3` reads on one file
/// answer its first two lines (bash `x=a y=b`).
#[test]
fn two_reads_on_one_u_fd_get_the_two_lines() {
    let dir = scratch("read");
    let script = r#"printf "a\nb\n" > in; exec 3< in; read -u 3 x; read -u 3 y; printf "x=%s y=%s\n" "$x" "$y""#;
    let out = run(&dir, script);
    assert_eq!(
        out.status.code(),
        Some(0),
        "script={script} stderr={}",
        stderr(&out)
    );
    assert_eq!(stdout(&out), "x=a y=b\n", "script={script}");
}

/// The multi-line `while read` the bug was about: bash iterates three times, and a
/// reader that drops its chunk iterates once.
#[test]
fn while_read_iterates_every_line_of_the_source() {
    let dir = scratch("read");
    let script =
        r#"printf "a\nb\nc\n" > in; exec < in; while read l; do printf "got=%s\n" "$l"; done"#;
    let out = run(&dir, script);
    assert_eq!(
        out.status.code(),
        Some(0),
        "script={script} stderr={}",
        stderr(&out)
    );
    assert_eq!(stdout(&out), "got=a\ngot=b\ngot=c\n", "script={script}");
}

/// The pin that protects the buffer's lifetime rule: a read from piped stdin
/// buffers a tail, `exec <` then reassigns stdin to another file, and the next
/// read must answer the **second** file — the buffer belongs to the descriptor it
/// was taken from, not to the name (bash 5.3.9 measured `a=FIRST-1 b=SECOND-1`).
#[test]
fn a_reassigned_stdin_loses_the_stale_buffer() {
    let dir = scratch("read");
    let script = r#"printf "SECOND-1\nSECOND-2\n" > second; read a; exec < second; read b; printf "a=%s b=%s\n" "$a" "$b""#;
    let out = run_with_piped_stdin(&dir, script, "FIRST-1\nFIRST-2\n");
    assert_eq!(
        out.status.code(),
        Some(0),
        "script={script} stderr={}",
        stderr(&out)
    );
    assert_eq!(stdout(&out), "a=FIRST-1 b=SECOND-1\n", "script={script}");
}

// ---- task #610: a nameless `read` fills REPLY with the raw line ----

// bash's extension over POSIX's ≥1-name rule. Every expectation below was
// measured against bash 5.3.9 on this machine before being pinned: the raw line
// (no edge trim, no field splitting), the EOF assignment of an empty REPLY at
// status 1, and the explicit `read REPLY` name staying an ordinary, trimmed
// target.

/// [`run`] with the `build.rs` helper dir first on `PATH` (the
/// `tests/getopts.rs::run` shape) so the script's `env_print` call resolves,
/// and with `REPLY` removed from the harness environment so an absent row is
/// the script's own doing.
fn run_with_helper_path(dir: &std::path::Path, script: &str) -> Output {
    let helper_dir = env!("ENV_PRINT_PATH")
        .rsplit_once('/')
        .map(|(d, _)| d)
        .unwrap_or("/usr/bin");
    let ambient = std::env::var("PATH").unwrap_or_default();
    Command::new(BIN)
        .current_dir(dir)
        .args(["-c", script])
        .env("PATH", format!("{helper_dir}:{ambient}"))
        .env_remove("REPLY")
        .output()
        .unwrap()
}

/// No names: the raw line arrives whole, edges included (bash
/// `rc=0 REPLY=[  a  b  ]`).
#[test]
fn no_names_assign_reply_the_raw_line() {
    let dir = scratch("read");
    let script =
        r#"printf '  a  b  \n' > in; exec < in; read; printf 'rc=%s REPLY=[%s]\n' "$?" "$REPLY""#;
    let out = run(&dir, script);
    assert_eq!(
        out.status.code(),
        Some(0),
        "script={script} stderr={}",
        stderr(&out)
    );
    assert_eq!(stdout(&out), "rc=0 REPLY=[  a  b  ]\n", "script={script}");
}

/// EOF with nothing read: bash **assigns** REPLY the empty value at status 1 —
/// a named target stays fdshell's pinned divergence (unset), REPLY is assigned
/// (bash `rc=1 REPLY=[]`).
#[test]
fn no_names_at_eof_clears_reply() {
    let dir = scratch("read");
    let script = r#"REPLY=old; : > e; exec < e; read; printf 'rc=%s REPLY=[%s]\n' "$?" "$REPLY""#;
    let out = run(&dir, script);
    assert_eq!(
        out.status.code(),
        Some(0),
        "script={script} stderr={}",
        stderr(&out)
    );
    assert_eq!(stdout(&out), "rc=1 REPLY=[]\n", "script={script}");
}

/// The same EOF row under `set -u`: bash prints `[]` without an unbound report,
/// because REPLY was assigned — the row pins the assignment, not the value (the
/// set-ness marker `${NAME+set}` does work on both spellings now — a set-but-empty
/// REPLY answers `[set]` in bash and in fdshell — so the row keeps reading `$REPLY`
/// exactly as bash measures it).
#[test]
fn set_u_reports_nothing_for_a_reply_cleared_at_eof() {
    let dir = scratch("read");
    let script = r#"set -u; : > e; exec < e; read; printf '[%s]\n' "$REPLY""#;
    let out = run(&dir, script);
    assert_eq!(
        out.status.code(),
        Some(0),
        "script={script} stderr={}",
        stderr(&out)
    );
    assert_eq!(stdout(&out), "[]\n", "script={script}");
}

/// Flags-only forms take the same REPLY path (bash rows: `rc=0 REPLY=[a\nb]`,
/// `rc=0 REPLY=[ab]`, `rc=0 REPLY=[ab]`), each after backslash processing,
/// delimiter removal and the `-n`/`-d` stop — with no trim.
#[test]
fn a_flags_only_read_fills_reply() {
    for (printf_body, read_part, want) in [
        (r#""a\\\\nb\\n""#, "read -r", "rc=0 REPLY=[a\\nb]\n"),
        (r#""abcdef\\n""#, "read -n 2", "rc=0 REPLY=[ab]\n"),
        (r#""ab:cd\\n""#, "read -d :", "rc=0 REPLY=[ab]\n"),
    ] {
        let dir = scratch("read");
        let script = format!(
            "printf {printf_body} > in; exec < in; {read_part}; printf 'rc=%s REPLY=[%s]\\n' \"$?\" \"$REPLY\""
        );
        let out = run(&dir, &script);
        assert_eq!(
            out.status.code(),
            Some(0),
            "script={script} stderr={}",
            stderr(&out)
        );
        assert_eq!(stdout(&out), want, "script={script}");
    }
}

/// An explicit `read REPLY` is an ordinary target — trimmed like any other
/// (bash `rc=0 REPLY=[a  b]`), which is why "no names" must stay a distinct
/// signal rather than a synthetic REPLY target.
#[test]
fn an_explicit_reply_name_is_trimmed_like_any_target() {
    let dir = scratch("read");
    let script = r#"printf '  a  b  \n' > in; exec < in; read REPLY; printf 'rc=%s REPLY=[%s]\n' "$?" "$REPLY""#;
    let out = run(&dir, script);
    assert_eq!(
        out.status.code(),
        Some(0),
        "script={script} stderr={}",
        stderr(&out)
    );
    assert_eq!(stdout(&out), "rc=0 REPLY=[a  b]\n", "script={script}");
}

/// The multi-line `while read` through the REPLY path (also the putback buffer
/// of task #609): three lines, all raw (bash rows `[line one]`…`[line three]`).
#[test]
fn while_read_fills_reply_for_every_line() {
    let dir = scratch("read");
    let script = r#"printf 'line one\nline two\nline three\n' > in; exec < in; while read; do printf '[%s]\n' "$REPLY"; done"#;
    let out = run(&dir, script);
    assert_eq!(
        out.status.code(),
        Some(0),
        "script={script} stderr={}",
        stderr(&out)
    );
    assert_eq!(
        stdout(&out),
        "[line one]\n[line two]\n[line three]\n",
        "script={script}"
    );
}

/// A newline-only line assigns REPLY the empty string at rc 0 in both shells.
#[test]
fn a_newline_only_line_assigns_an_empty_reply() {
    let dir = scratch("read");
    let script = r#"printf '\n' > in; exec < in; read; printf 'rc=%s REPLY=[%s]\n' "$?" "$REPLY""#;
    let out = run(&dir, script);
    assert_eq!(
        out.status.code(),
        Some(0),
        "script={script} stderr={}",
        stderr(&out)
    );
    assert_eq!(stdout(&out), "rc=0 REPLY=[]\n", "script={script}");
}

/// The env row mirroring `tests/getopts.rs`: REPLY is an ordinary variable —
/// absent from the child environment by default, present after an ordinary
/// `export` (bash agrees on both).
#[test]
fn reply_stays_out_of_the_child_environment() {
    let dir = scratch("read");
    let script = r#"printf "x\\n" > in; exec < in; read; env_print"#;
    let out = run_with_helper_path(&dir, script);
    assert_eq!(
        out.status.code(),
        Some(0),
        "script={script} stderr={}",
        stderr(&out)
    );
    assert!(
        !stdout(&out).lines().any(|l| l.starts_with("REPLY=")),
        "bash measures no REPLY row here: script={script}"
    );

    let script = r#"printf "x\\n" > in; exec < in; read; export REPLY; env_print"#;
    let out = run_with_helper_path(&dir, script);
    assert_eq!(
        out.status.code(),
        Some(0),
        "script={script} stderr={}",
        stderr(&out)
    );
    assert!(
        stdout(&out).lines().any(|l| l == "REPLY=x"),
        "the ordinary export path exports, in bash too: script={script}"
    );
}

// ---- task #630: one shared stdin buffer for the parse layer and `read` ----

// bash answers the parse layer and `read` from one buffered reader for
// stdin; fdshell joins the two sides through the task #609 buffer. Every row
// here was measured against bash 5.3.9 on this machine before being pinned.

/// Runs the script as a **stdin-fed session** — no `-c`, the script arrives
/// on the piped stdin, so the parse layer's buffered reader is in play (the
/// `tests/repl.rs::run_repl` shape). Off a terminal `prompt::resolve` draws
/// nothing, so for the clean rows here stdout is exact and stderr empty.
fn run_stdin_session(dir: &std::path::Path, script: &str) -> Output {
    use std::io::Write as _;
    let mut child = Command::new(BIN)
        .current_dir(dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(script.as_bytes())
        .unwrap();
    drop(child.stdin.take());
    child.wait_with_output().unwrap()
}

/// Task #630 (bash 5.3.9 measured): the builtin's line sits in the parse
/// layer's buffered chunk — with one shared buffer `read` answers `second`
/// and nothing runs as a command after it (bash `top`, `[second]`, rc 0).
#[test]
fn a_stdin_fed_session_shares_the_stdin_buffer() {
    let dir = scratch("read");
    let out = run_stdin_session(&dir, "echo top; read x; echo [$x]\nsecond\n");
    assert_eq!(
        out.status.code(),
        Some(0),
        "the session ends clean: stderr={}",
        stderr(&out)
    );
    assert_eq!(stdout(&out), "top\n[second]\n");
    assert_eq!(stderr(&out), "");
}

/// Task #630 (bash 5.3.9 measured): the forward direction — the builtin takes
/// the parse layer's whole buffered second line, and the parser then reads
/// EOF and exits without executing anything else.
#[test]
fn a_read_consumes_the_parsers_buffered_line() {
    let dir = scratch("read");
    let out = run_stdin_session(&dir, "read x; echo [$x]\necho kept\n");
    assert_eq!(
        out.status.code(),
        Some(0),
        "the session ends clean: stderr={}",
        stderr(&out)
    );
    assert_eq!(stdout(&out), "[echo kept]\n");
    assert_eq!(stderr(&out), "");
}

/// Task #630 (bash 5.3.9 measured): the reverse direction — `read -n 4` takes
/// `echo` from the shared buffer and puts back ` kept\n`, so the parser's
/// next line is `kept`: command-not-found on both shells. Both stderrs carry
/// reports (so only stdout is pinned), and the shells' exit codes disagree
/// here (bash 127, fdshell 0 — the REPL's EOF exit is pinned elsewhere), so
/// the status is left out.
#[test]
fn a_read_putback_is_visible_to_the_parsers_next_line() {
    let dir = scratch("read");
    let out = run_stdin_session(&dir, "read -n 4 x; echo [$x]\necho kept\n");
    assert_eq!(
        stdout(&out),
        "[echo]\n",
        "stderr carries the report: {}",
        stderr(&out)
    );
}

// ---- task #783: a redirected `read` leaves the parser's tail to the session ----

// The #630 buffer's temporary case: a `read` whose source is a command
// redirect (here-string, file, heredoc) runs inside a scope that parks the
// parser's tail for the command's duration, so the fed session continues —
// bash answers `A`, `B` for every redirected form (measured, bash 5.3.20).
// The bare-stdin form needs no row here: #630's pins above hold it (no
// redirect → no park → the identical path).

/// Task #783 (bash 5.3.20 measured): the here-string form — `read` takes its
/// line from the memfd and the parser's `echo B` survives the command.
#[test]
fn a_redirected_read_leaves_the_parsers_tail_to_the_session() {
    let dir = scratch("read");
    let out = run_stdin_session(&dir, "echo A; read X <<< data; echo B\n");
    assert_eq!(
        out.status.code(),
        Some(0),
        "the session ends clean: stderr={}",
        stderr(&out)
    );
    assert_eq!(stdout(&out), "A\nB\n");
    assert_eq!(stderr(&out), "");
}

/// Task #783 (bash 5.3.20 measured): the file form — the session prepares its
/// own source with a redirect of its own, keeping the row self-contained.
#[test]
fn a_file_read_leaves_the_parsers_tail_to_the_session() {
    let dir = scratch("read");
    let out = run_stdin_session(&dir, "printf 'data\\n' > in; echo A; read X < in; echo B\n");
    assert_eq!(
        out.status.code(),
        Some(0),
        "the session ends clean: stderr={}",
        stderr(&out)
    );
    assert_eq!(stdout(&out), "A\nB\n");
    assert_eq!(stderr(&out), "");
}

/// Task #783 (bash 5.3.20 measured): the cap form — the row that pins the
/// restore-replaces half: `read -n 2` leaves `c\n` on the here-string's memfd
/// and stores it under fd 0's key; the scope's restore **replaces** it with
/// the parked parser tail, so the session's next line is `echo [$X]`. Without
/// the replacement the stale tail's identity probe drops the buffer at EOF and
/// the session ends after `A`.
#[test]
fn a_capped_here_string_read_replaces_its_tail_at_restore() {
    let dir = scratch("read");
    let out = run_stdin_session(&dir, "echo A; read -n 2 X <<< abc; echo [$X]\n");
    assert_eq!(
        out.status.code(),
        Some(0),
        "the session ends clean: stderr={}",
        stderr(&out)
    );
    assert_eq!(stdout(&out), "A\n[ab]\n");
    assert_eq!(stderr(&out), "");
}

/// Task #783 (bash 5.3.20 measured): the multi-line file form — the read takes
/// the first line, and the tail it leaves on the file dies with the scope (that
/// descriptor closes with it), as in bash.
#[test]
fn a_multi_line_file_read_leaves_the_parsers_tail_to_the_session() {
    let dir = scratch("read");
    let out = run_stdin_session(
        &dir,
        "printf 'd1\\nd2\\n' > in2; echo A; read X < in2; echo B\n",
    );
    assert_eq!(
        out.status.code(),
        Some(0),
        "the session ends clean: stderr={}",
        stderr(&out)
    );
    assert_eq!(stdout(&out), "A\nB\n");
    assert_eq!(stderr(&out), "");
}

/// Task #783 (bash 5.3.20 measured): the heredoc form — the body lines come
/// from the same fed stream, and the source is the same memfd mechanism the
/// scope parks for.
#[test]
fn a_heredoc_read_leaves_the_parsers_tail_to_the_session() {
    let dir = scratch("read");
    let out = run_stdin_session(&dir, "echo A\nread X << EOF\ndata\nEOF\necho B\n");
    assert_eq!(
        out.status.code(),
        Some(0),
        "the session ends clean: stderr={}",
        stderr(&out)
    );
    assert_eq!(stdout(&out), "A\nB\n");
    assert_eq!(stderr(&out), "");
}

/// Task #783 (bash 5.3.20 measured): the `-u 0` spelling shares stdin's buffer
/// key, so the park covers it too.
#[test]
fn a_u_zero_read_leaves_the_parsers_tail_to_the_session() {
    let dir = scratch("read");
    let out = run_stdin_session(&dir, "echo A; read -u 0 X <<< data; echo B\n");
    assert_eq!(
        out.status.code(),
        Some(0),
        "the session ends clean: stderr={}",
        stderr(&out)
    );
    assert_eq!(stdout(&out), "A\nB\n");
    assert_eq!(stderr(&out), "");
}

/// Task #783 (bash 5.3.20 measured): two consecutive redirected reads — each
/// parks and returns in turn, and the session's tail survives both.
#[test]
fn two_redirected_reads_leave_the_parsers_tail_to_the_session() {
    let dir = scratch("read");
    let out = run_stdin_session(&dir, "echo A\nread X <<< a\nread Y <<< b\necho [$X$Y]\n");
    assert_eq!(
        out.status.code(),
        Some(0),
        "the session ends clean: stderr={}",
        stderr(&out)
    );
    assert_eq!(stdout(&out), "A\n[ab]\n");
    assert_eq!(stderr(&out), "");
}

/// Task #783 (review verdict): a **signed** io-number prefix is a redirect
/// target fdshell accepts where bash rejects the whole word (`-1: command not
/// found`) — a pre-existing parse divergence, out of scope here. The park must
/// not render that negative target into a buffer key: the decimal render
/// overflows `u8` and a debug build panics, killing the fed session (rc 101,
/// no `B`). The target's export still fails `EBADF`, the session continues,
/// rc 0 — master's answer, preserved.
#[test]
fn a_negative_redirect_target_fails_its_export_and_keeps_the_session() {
    let dir = scratch("read");
    let out = run_stdin_session(&dir, "printf 'x\\n' > in; echo A; -1< in; echo B\n");
    assert_eq!(
        out.status.code(),
        Some(0),
        "the session ends clean: stderr={}",
        stderr(&out)
    );
    assert_eq!(stdout(&out), "A\nB\n");
    assert!(
        stderr(&out).contains("Bad file descriptor"),
        "the negative target's export still fails: stderr={}",
        stderr(&out)
    );
}

// ---- task #158: the field split follows `state.ifs` ----

/// Task #158 (bash 5.3.20 measured): a scoped `IFS=` prefix lands in `state.ifs`
/// before `read` runs (task #120's rule), so `a:b:c` into `x y z` answers
/// `x=a y=b z=c` — the split is IFS-driven, not hardcoded space+tab.
#[test]
fn colon_ifs_splits_the_line_for_three_targets() {
    let dir = scratch("read");
    let script = r#"printf 'a:b:c\n' > in; exec < in; IFS=: read x y z; printf "x=%s y=%s z=%s\n" "$x" "$y" "$z""#;
    let out = run(&dir, script);
    assert_eq!(
        out.status.code(),
        Some(0),
        "script={script} stderr={}",
        stderr(&out)
    );
    assert_eq!(stdout(&out), "x=a y=b z=c\n", "script={script}");
}

/// Task #158 (bash 5.3.20 measured): the default `IFS` keeps today's answers —
/// `a··b⇥c` into `x y z` answers `x=a y=b z=c`.
#[test]
fn default_ifs_split_is_unchanged() {
    let dir = scratch("read");
    let script = r#"printf 'a  b\tc\n' > in; exec < in; read x y z; printf "x=%s y=%s z=%s\n" "$x" "$y" "$z""#;
    let out = run(&dir, script);
    assert_eq!(
        out.status.code(),
        Some(0),
        "script={script} stderr={}",
        stderr(&out)
    );
    assert_eq!(stdout(&out), "x=a y=b z=c\n", "script={script}");
}

/// Task #158 (bash 5.3.20 measured): one named target keeps the whole line —
/// no splitting for one target, `IFS=:` included.
#[test]
fn single_target_keeps_the_whole_line_under_colon_ifs() {
    let dir = scratch("read");
    let script = r#"printf 'a:b:c\n' > in; exec < in; IFS=: read x; printf "x=%s\n" "$x""#;
    let out = run(&dir, script);
    assert_eq!(
        out.status.code(),
        Some(0),
        "script={script} stderr={}",
        stderr(&out)
    );
    assert_eq!(stdout(&out), "x=a:b:c\n", "script={script}");
}

/// Task #158 (bash 5.3.20 measured): each non-whitespace `IFS` byte delimits a
/// field, so adjacent colons keep the zero-length field between them —
/// `a::b:c` into `x y z` answers `[a][][b:c]`, the tail kept verbatim.
#[test]
fn colon_ifs_keeps_the_zero_length_field() {
    let dir = scratch("read");
    let script = r#"printf 'a::b:c\n' > in; exec < in; IFS=: read x y z; printf "[%s][%s][%s]\n" "$x" "$y" "$z""#;
    let out = run(&dir, script);
    assert_eq!(
        out.status.code(),
        Some(0),
        "script={script} stderr={}",
        stderr(&out)
    );
    assert_eq!(stdout(&out), "[a][][b:c]\n", "script={script}");
}

/// Task #158 (bash 5.3.20 measured): an empty `IFS` disables splitting, and
/// nothing trims edges it cannot split on — `··a:b·` into `x y` answers
/// `[ a:b ][]`, the whole untrimmed line to the first target.
#[test]
fn empty_ifs_keeps_the_untrimmed_line_for_the_first_target() {
    let dir = scratch("read");
    let script =
        r#"printf ' a:b \n' > in; exec < in; IFS= read x y; printf "[%s][%s]\n" "$x" "$y""#;
    let out = run(&dir, script);
    assert_eq!(
        out.status.code(),
        Some(0),
        "script={script} stderr={}",
        stderr(&out)
    );
    assert_eq!(stdout(&out), "[ a:b ][]\n", "script={script}");
}

/// Task #158 (bash 5.3.20 measured): with the newline in the `IFS` it is IFS
/// whitespace everywhere, so an internal newline splits — `a·b\n·c· d` into
/// `x y z` answers `[a][b][c d]` at rc 1 (the EOF status rule holds).
#[test]
fn internal_newline_splits_under_the_default_ifs() {
    let dir = scratch("read");
    let script = r#"printf 'a b\nc d' > in; exec < in; read -d "" x y z; printf "[%s][%s][%s] rc=%s\n" "$x" "$y" "$z" "$?""#;
    let out = run(&dir, script);
    assert_eq!(
        out.status.code(),
        Some(0),
        "script={script} stderr={}",
        stderr(&out)
    );
    assert_eq!(stdout(&out), "[a][b][c d] rc=1\n", "script={script}");
}

/// The target-name rule (task #166), measured on bash 5.3.20: a rejected target
/// prints the line, the call answers 1, and **assignment stops there** — the order
/// is the whole fact: `read v x-y` fills `v` and reports, `read x-y v` reports and
/// fills nothing. One line names the first rejected target (`read x-y a-b`), where
/// `export` prints one per operand. The accepted row is the plain identifier rule;
/// the `$name` strip and the `%` fd spelling keep their own rules, pinned in
/// `intercept/read/tests.rs`.
#[test]
fn a_rejected_target_prints_the_line_and_stops_the_assignments() {
    let dir = scratch("read");
    for (script, want) in [
        (
            r#"printf 'hi\n' > in; exec < in; read v x-y; printf "[%s] rc=%s\n" "$v" "$?""#,
            "[hi] rc=1\n",
        ),
        (
            r#"printf 'hi\n' > in; exec < in; read x-y v; printf "[%s] rc=%s\n" "$v" "$?""#,
            "[] rc=1\n",
        ),
        (
            r#"printf 'hi\n' > in; exec < in; read x-y a-b; printf "[%s][%s] rc=%s\n" "$v" "$REPLY" "$?""#,
            "[][] rc=1\n",
        ),
        (
            r#"printf 'hi\n' > in; exec < in; read v; printf "[%s] rc=%s\n" "$v" "$?""#,
            "[hi] rc=0\n",
        ),
    ] {
        let out = run(&dir, script);
        assert_eq!(stdout(&out), want, "script={script}");
        if want.contains("rc=1") {
            assert_eq!(
                stderr(&out),
                "sh: read: `x-y': not a valid identifier\n",
                "bash: the same line with its `line 1:` field; script={script}"
            );
        } else {
            assert_eq!(stderr(&out), "", "script={script}");
        }
        assert_eq!(out.status.code(), Some(0), "script={script}");
    }
}

// ---- task #719: the option surface — glued spellings, clusters, the pair ----

/// bash's pair of lines for a getopt complaint: the letter's name, then the
/// usage line bash renders from its own optstring. No `line N:` field, and the
/// script runs on at status 2.
const USAGE_PAIR: &str = "read: usage: read [-Eers] [-a array] [-d delim] [-i text] \
                          [-n nchars] [-N nchars] [-p prompt] [-t timeout] [-u fd] [name ...]\n";

/// The glued spellings (bash 5.3.20 measured): `-n1` is `-n 1`, `-u3` is `-u 3`
/// and `-N1` is `-N 1` under `-n`'s own grammar. Every one reads one byte.
#[test]
fn glued_short_options_are_parsed() {
    let dir = scratch("read");
    for (script, want) in [
        (
            r#"printf 'ab\n' > in; exec < in; read -n1 c; printf "[%s] rc=%s\n" "$c" "$?""#,
            "[a] rc=0\n",
        ),
        (
            r#"printf 'ab\n' > in; exec < in; read -N1 c; printf "[%s] rc=%s\n" "$c" "$?""#,
            "[a] rc=0\n",
        ),
        (
            r#"printf 'hi\n' > in; exec 3< in; read -u3 l; printf "[%s] rc=%s\n" "$l" "$?""#,
            "[hi] rc=0\n",
        ),
    ] {
        let out = run(&dir, script);
        assert_eq!(stdout(&out), want, "script={script}");
        assert_eq!(stderr(&out), "", "script={script}");
        assert_eq!(out.status.code(), Some(0), "script={script}");
    }
}

/// The clusters (bash measured): `-rp P` is `-r` plus `-p P`, `-prP` is `-p` with
/// the **glued** `rP` and so no `-r`, and `-rn1` is `-r` plus `-n 1`. The prompt
/// is not drawn off a terminal, so the rows pin the option parse and the name.
#[test]
fn clusters_split_into_their_letters() {
    let dir = scratch("read");
    for (script, want) in [
        (
            r#"printf 'x\n' > in; exec < in; read -rp P c; printf "[%s] rc=%s\n" "$c" "$?""#,
            "[x] rc=0\n",
        ),
        (
            r#"printf 'x\n' > in; exec < in; read -prP c; printf "[%s] rc=%s\n" "$c" "$?""#,
            "[x] rc=0\n",
        ),
        (
            r#"printf 'ab\n' > in; exec < in; read -rn1 c; printf "[%s] rc=%s\n" "$c" "$?""#,
            "[a] rc=0\n",
        ),
    ] {
        let out = run(&dir, script);
        assert_eq!(stdout(&out), want, "script={script}");
        assert_eq!(stderr(&out), "", "script={script}");
        assert_eq!(out.status.code(), Some(0), "script={script}");
    }
}

/// The unknown letter (bash measured): the pair naming the **letter**, not the
/// word — `-rx` says `-x` — at status 2, and the script runs on.
#[test]
fn an_unknown_option_letter_is_bashs_pair_and_the_script_runs_on() {
    let dir = scratch("read");
    for script in [
        "read -x c; echo \"after rc=$?\"",
        "read -rx c; echo \"after rc=$?\"",
    ] {
        let out = run(&dir, script);
        assert_eq!(
            stderr(&out),
            format!("read: -x: invalid option\n{USAGE_PAIR}"),
            "script={script}"
        );
        assert_eq!(stdout(&out), "after rc=2\n", "script={script}");
        assert_eq!(out.status.code(), Some(0), "script={script}");
    }
}

/// A value letter with no operand left (bash measured): the same pair's shape
/// with getopt's own wording, at status 2, and the script runs on.
#[test]
fn a_missing_operand_is_bashs_pair_and_the_script_runs_on() {
    let dir = scratch("read");
    for (script, letter) in [
        ("read -u; echo \"after rc=$?\"", "-u"),
        ("read -p; echo \"after rc=$?\"", "-p"),
        ("read -a; echo \"after rc=$?\"", "-a"),
        ("read -t; echo \"after rc=$?\"", "-t"),
    ] {
        let out = run(&dir, script);
        assert_eq!(
            stderr(&out),
            format!("read: {letter}: option requires an argument\n{USAGE_PAIR}"),
            "script={script}"
        );
        assert_eq!(stdout(&out), "after rc=2\n", "script={script}");
        assert_eq!(out.status.code(), Some(0), "script={script}");
    }
}

/// `-a` (bash measured): the array takes **all** the fields, the names are never
/// assigned, and only the first name is judged — a later bad name is silent.
#[test]
fn the_a_option_fills_an_array_and_ignores_the_names() {
    let dir = scratch("read");
    let cases = [
        (
            r#"printf 'x y\n' > in; exec < in; read -a arr; printf "[%s][%s] rc=%s\n" "${arr[0]}" "${arr[1]}" "$?""#,
            "[x][y] rc=0\n",
            "",
        ),
        (
            r#"printf 'x\n' > in; exec < in; read -a arr v; printf "[%s] v=%s rc=%s\n" "${arr[0]}" "${v-UNSET}" "$?""#,
            "[x] v=UNSET rc=0\n",
            "",
        ),
        (
            r#"printf 'x y\n' > in; exec < in; read -a arr v w-w; printf "[%s] rc=%s\n" "${arr[*]}" "$?""#,
            "[x y] rc=0\n",
            "",
        ),
        (
            r#"arr=(p q); printf 'x\n' > in; exec < in; read -a arr; printf "[%s] n=%s rc=%s\n" "${arr[*]}" "${#arr[@]}" "$?""#,
            "[x] n=1 rc=0\n",
            "",
        ),
        (
            r#"IFS=":"; printf 'x:y\n' > in; exec < in; read -a arr; printf "[%s] n=%s rc=%s\n" "${arr[*]}" "${#arr[@]}" "$?""#,
            "[x:y] n=2 rc=0\n",
            "",
        ),
        // The invalid first name does not stop the assignment under `-a`: the
        // array still takes the field, where bash leaves it untouched (F2).
        (
            r#"printf 'x\n' > in; exec < in; read -a arr v-w; echo "rc=$? [${arr+x}] n=[${#arr[@]}]""#,
            "rc=1 [x] n=[1]\n",
            "sh: read: `v-w': not a valid identifier\n",
        ),
    ];
    for (script, want, err) in cases {
        let out = run(&dir, script);
        assert_eq!(stdout(&out), want, "script={script}");
        assert_eq!(stderr(&out), err, "script={script}");
        assert_eq!(out.status.code(), Some(0), "script={script}");
    }
}

/// `-a`'s operand is identifier-checked at the assign position (bash measured):
/// an invalid one answers the name rule's message at rc 1 and nothing is assigned.
#[test]
fn the_a_option_operand_is_identifier_checked() {
    let dir = scratch("read");
    let cases = [
        (
            r#"printf 'x\n' > in; exec < in; read -a a-b; echo "rc=$?""#,
            "rc=1\n",
            "sh: read: `a-b': not a valid identifier\n",
        ),
        (
            r#"printf 'x\n' > in; exec < in; read -a ""; echo "rc=$?""#,
            "rc=1\n",
            "sh: read: `': not a valid identifier\n",
        ),
        (
            r#"printf 'x\n' > in; exec < in; read -a "%x"; echo "rc=$?""#,
            "rc=1\n",
            "sh: read: `%x': not a valid identifier\n",
        ),
        // `1abc` is probeable: nothing is assigned, so the name stays unset.
        (
            r#"printf 'x\n' > in; exec < in; read -a 1abc; echo "rc=$? [${1abc-UNSET}]""#,
            "rc=1 [UNSET]\n",
            "sh: read: `1abc': not a valid identifier\n",
        ),
        // The gate's other side: bash's early check precedes the lookup, so the
        // *name* is judged first — a bad name is reported even when the operand is
        // bad too, and the operand's own check never runs (measured, both shells).
        (
            r#"printf 'x\n' > in; exec < in; read -a a-b v-w; echo "rc=$? [${v-UNSET}]""#,
            "rc=1 [UNSET]\n",
            "sh: read: `v-w': not a valid identifier\n",
        ),
        (
            r#"printf 'x\n' > in; exec < in; read -a a-b v; echo "rc=$? [${v-UNSET}]""#,
            "rc=1 [UNSET]\n",
            "sh: read: `a-b': not a valid identifier\n",
        ),
    ];
    for (script, want, err) in cases {
        let out = run(&dir, script);
        assert_eq!(stdout(&out), want, "script={script}");
        assert_eq!(stderr(&out), err, "script={script}");
        assert_eq!(out.status.code(), Some(0), "script={script}");
    }
}

/// The `-a` operand check reaches the **timeout** path too: bash's early check
/// precedes the read, so a read that times out with nothing in it still answers
/// the message at rc 1 (measured: `sleep 3 | read -a a-b -t 0.2` and this fifo
/// row agree in both shells — the fifo is this suite's deterministic timeout).
#[test]
fn the_a_option_operand_is_checked_on_the_timeout_path() {
    let dir = scratch("read");
    let script = "builtin mkfifoat --mode 0600 ch %>%ch; \
                  builtin openat2 --flags O_RDWR ch %>%p; \
                  read -u %p -a a-b -t 0 L; echo \"rc=$?\"";
    let out = run(&dir, script);
    assert_eq!(stdout(&out), "rc=1\n", "script={script}");
    assert_eq!(
        stderr(&out),
        "sh: read: `a-b': not a valid identifier\n",
        "script={script}"
    );
    assert_eq!(out.status.code(), Some(0), "script={script}");
}

/// `read -a`'s array write goes through the **readonly gate** (task #732's):
/// bash refuses the marked name and answers 1, leaving the array alone —
/// `read -a` must not write silently (measured, both rows).
#[test]
fn the_a_option_refuses_a_readonly_array() {
    let dir = scratch("read");
    let cases = [
        (
            r#"printf 'x y\n' > in; exec < in; arr=(p); declare -r arr; read -a arr; printf "[%s] n=%s rc=%s\n" "${arr[*]}" "${#arr[@]}" "$?""#,
            "[p] n=1 rc=1\n",
        ),
        (
            r#"printf 'x y\n' > in; exec < in; declare -r arr; read -a arr; printf "n=%s rc=%s\n" "${#arr[@]}" "$?""#,
            "n=0 rc=1\n",
        ),
    ];
    for (script, want) in cases {
        let out = run(&dir, script);
        assert_eq!(stdout(&out), want, "script={script}");
        assert_eq!(
            stderr(&out),
            "sh: arr: readonly variable\n",
            "script={script}"
        );
        assert_eq!(out.status.code(), Some(0), "script={script}");
    }
}

/// `-a`'s status rule (bash measured): an empty line clears the array at rc 0,
/// and EOF clears it too — `arr=()` exists at rc 1, and data read before the EOF
/// lands in it. The name rule's empty-line bail does not apply here.
#[test]
fn the_a_option_clears_the_array_at_eof_and_on_an_empty_line() {
    let dir = scratch("read");
    let cases = [
        (
            r#"printf '\n' > in; exec < in; read -a arr; printf "[%s] n=%s rc=%s\n" "${arr[*]}" "${#arr[@]}" "$?""#,
            "[] n=0 rc=0\n",
        ),
        (
            r#"printf '' > in; exec < in; read -a arr; echo "rc=$? n=${#arr[@]}""#,
            "rc=1 n=0\n",
        ),
        (
            r#"printf 'x' > in; exec < in; read -a arr; printf "[%s] rc=%s\n" "${arr[*]}" "$?""#,
            "[x] rc=1\n",
        ),
    ];
    for (script, want) in cases {
        let out = run(&dir, script);
        assert_eq!(stdout(&out), want, "script={script}");
        assert_eq!(stderr(&out), "", "script={script}");
        assert_eq!(out.status.code(), Some(0), "script={script}");
    }
}

/// `-a` with `-n1` (bash measured): the cap applies to the read, and the array
/// takes what was read — the name is never assigned.
#[test]
fn the_a_option_honours_a_cap_and_leaves_the_name_alone() {
    let dir = scratch("read");
    let script = r#"printf 'xy\n' > in; exec < in; read -a arr -n1 c; printf "[%s] c=%s rc=%s\n" "${arr[0]}" "${c-UNSET}" "$?""#;
    let out = run(&dir, script);
    assert_eq!(stdout(&out), "[x] c=UNSET rc=0\n", "script={script}");
    assert_eq!(stderr(&out), "", "script={script}");
    assert_eq!(out.status.code(), Some(0), "script={script}");
}

/// bash's readline letters are accepted no-ops (measured): `-e`, `-s` and `-E`
/// leave the read otherwise untouched, and `-i` consumes its operand.
#[test]
fn the_readline_letters_are_accepted_no_ops() {
    let dir = scratch("read");
    for script in [
        r#"printf 'x\n' > in; exec < in; read -e c; printf "[%s] rc=%s\n" "$c" "$?""#,
        r#"printf 'x\n' > in; exec < in; read -s c; printf "[%s] rc=%s\n" "$c" "$?""#,
        r#"printf 'x\n' > in; exec < in; read -E c; printf "[%s] rc=%s\n" "$c" "$?""#,
        r#"printf 'x\n' > in; exec < in; read -i text c; printf "[%s] rc=%s\n" "$c" "$?""#,
    ] {
        let out = run(&dir, script);
        assert_eq!(stdout(&out), "[x] rc=0\n", "script={script}");
        assert_eq!(stderr(&out), "", "script={script}");
        assert_eq!(out.status.code(), Some(0), "script={script}");
    }
}

/// The word boundary (bash measured): `--` ends the options and is consumed, a
/// lone `-` is a name, and the options stop at the first operand — so all three
/// rows end in the name rule's report.
#[test]
fn the_word_boundary_rows_end_in_the_name_rule() {
    let dir = scratch("read");
    let cases = [
        (
            "read -- -x; echo \"rc=$?\"",
            "rc=1\n",
            "sh: read: `-x': not a valid identifier\n",
        ),
        (
            r#"printf 'x\n' > in; exec < in; read - c; echo "rc=$?""#,
            "rc=1\n",
            "sh: read: `-': not a valid identifier\n",
        ),
        (
            r#"printf 'x\n' > in; exec < in; read a -x; echo "rc=$?""#,
            "rc=1\n",
            "sh: read: `-x': not a valid identifier\n",
        ),
    ];
    for (script, want, err) in cases {
        let out = run(&dir, script);
        assert_eq!(stdout(&out), want, "script={script}");
        assert_eq!(stderr(&out), err, "script={script}");
        assert_eq!(out.status.code(), Some(0), "script={script}");
    }
}

/// `-a` on a scalar-named variable (bash measured): the array store takes the
/// name and index 0 answers the bare name, which is the #422 scalar/array bridge.
#[test]
fn the_a_option_reaches_a_scalar_named_variable_through_the_bridge() {
    let dir = scratch("read");
    let script = r#"a=5; printf 'x\n' > in; exec < in; read -a a; printf "[%s] [%s] rc=%s\n" "${a[*]}" "$a" "$?""#;
    let out = run(&dir, script);
    assert_eq!(stdout(&out), "[x] [x] rc=0\n", "script={script}");
    assert_eq!(stderr(&out), "", "script={script}");
    assert_eq!(out.status.code(), Some(0), "script={script}");
}

// ---- `--help` long documentation (task #779): stdout, rc 2, script runs on ----

/// The help text is pinned by its first line, a distinctive tabbed middle
/// line, its last line and its exact byte length (2526, bash 5.3.20).
#[test]
fn help_prints_bashs_long_documentation() {
    let dir = scratch("read");
    let out = run(&dir, "read --help; echo rc=$?");
    let text = stdout(&out);
    assert_eq!(stderr(&out), "");
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(text.len(), 2526 + 5, "help plus `rc=2`");
    assert!(text.starts_with("read: read [-Eers] [-a array] [-d delim] [-i text] [-n nchars] [-N nchars] [-p prompt] [-t timeout] [-u fd] [name ...]\n"));
    assert!(text.contains("      -r\tdo not allow backslashes to escape any characters\n"));
    assert!(
        text.ends_with(
            "    or an invalid file descriptor is supplied as the argument to -u.\nrc=2\n"
        )
    );
    let out = run(&dir, "read -r --help");
    assert_eq!(out.status.code(), Some(2));
    assert!(stdout(&out).starts_with("read: read [-Eers] [-a array] [-d delim] [-i text] [-n nchars] [-N nchars] [-p prompt] [-t timeout] [-u fd] [name ...]\n"));
    assert_eq!(stderr(&out), "");
    // A value letter consumes `--help` as its prompt, not as help.
    let out = run_with_piped_stdin(&dir, "read -p --help; echo rc=$?", "hello\n");
    assert_eq!(
        (stdout(&out).as_str(), stderr(&out).as_str()),
        ("rc=0\n", "")
    );
    // A rejected letter before it wins, and `-h` is not a help word.
    let out = run(&dir, "read -x --help");
    assert_eq!(out.status.code(), Some(2));
    assert_eq!(
        stderr(&out),
        format!("read: -x: invalid option\n{USAGE_PAIR}")
    );
    let out = run(&dir, "read -h");
    assert_eq!(out.status.code(), Some(2));
    assert!(stderr(&out).starts_with("read: -h: invalid option\n"));
    // After `--`, `--help` is a name.
    let out = run_with_piped_stdin(&dir, "read -- --help; echo rc=$?", "hello\n");
    assert_eq!(stdout(&out), "rc=1\n");
    assert!(
        stderr(&out).contains("`--help': not a valid identifier"),
        "stderr={}",
        stderr(&out)
    );
    // A full destination keeps rc 2 and prints nothing on stderr.
    let out = run(&dir, "read --help >/dev/full; echo rc=$?");
    assert_eq!(
        (stdout(&out).as_str(), stderr(&out).as_str()),
        ("rc=2\n", "")
    );
}
