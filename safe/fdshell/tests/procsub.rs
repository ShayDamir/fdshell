#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

//! Process substitution `<(cmd)` / `>(cmd)` (task #19): the region runs its body
//! asynchronously in a forked child the shell never waits for, and expands to the
//! path of one end of an anonymous pipe — bash's `/dev/fd/<n>` spelling.
//!
//! Every doc comment states bash 5.3.9's measured answer on this host and
//! fdshell's. **No test pins an fd number**: fdshell's pipes land in the low,
//! script-nameable range (`/dev/fd/4`), bash's start at 63 — the shape
//! `/dev/fd/<digits>` and the data read through it are what is pinned. Ordering of
//! asynchronous output is never pinned either (the repo refuses wall-clock pins).

use std::io::BufRead;
use std::process::Command;
use std::str;
use testutil::scratch;

const BIN: &str = env!("CARGO_BIN_EXE_fdshell");

/// Run `script` (stdin is /dev/null so no row can read the test harness's own
/// input) and return (stdout, stderr, exit code).
fn run(script: &str) -> (String, String, i32) {
    let output = Command::new(BIN)
        .args(["-c", script])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .output()
        .unwrap();
    (
        str::from_utf8(&output.stdout).unwrap().to_string(),
        str::from_utf8(&output.stderr).unwrap().to_string(),
        output.status.code().unwrap_or(-1),
    )
}

/// Normalize every `/dev/fd/<digits>` to `/dev/fd/N`, so a pin can state the whole
/// answer without naming the fd number (task #19's pinning rule).
fn shape(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(pos) = rest.find("/dev/fd/") {
        out.push_str(&rest[..pos]);
        out.push_str("/dev/fd/");
        rest = &rest[pos + "/dev/fd/".len()..];
        // Only a run of digits is an fd number; `/dev/fd/` alone is left as is.
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        if digits > 0 {
            out.push('N');
            rest = &rest[digits..];
        }
    }
    out.push_str(rest);
    out
}

/// The three numbers of a `before=`/`after=`/`after2=` script, as one string.
fn counts(out: &str) -> Vec<&str> {
    out.lines().map(|l| l.split_once('=').unwrap().1).collect()
}

// ---------------------------------------------------------------- the read side

/// `cat <(echo hi)`: bash `hi`, fdshell `hi`.
#[test]
fn the_read_direction_feeds_the_body_output() {
    let (out, err, code) = run("cat <(echo hi)");
    assert_eq!(out, "hi\n", "stderr={err} code={code}");
    assert_eq!(code, 0);
}

/// `echo <(echo hi)`: bash `/dev/fd/63`, fdshell `/dev/fd/8` — the shape is the
/// rule, the number is not.
#[test]
fn the_read_direction_expands_to_a_magic_path() {
    let (out, err, code) = run("echo <(echo hi)");
    assert_eq!(shape(out.trim()), "/dev/fd/N", "stderr={err} code={code}");
    assert_eq!(code, 0);
}

/// `cat < <(echo hi)` — the spaced operator with the region as its operand: bash
/// `hi`, fdshell `hi`. The redirect target is a substitution surface, so the
/// gate that decides "does this word need the pipeline" counts the `<(`/`>(`
/// pair on both surfaces (task #19).
#[test]
fn a_spaced_operator_takes_the_region_as_its_operand() {
    let (out, err, code) = run("cat < <(echo hi)");
    assert_eq!(out, "hi\n", "stderr={err} code={code}");
    assert_eq!(code, 0);
}

/// `cat <(echo a) <(echo b)` — two regions, two words: bash `a` then `b`
/// (arguments are opened in order, so the read order is the argument order).
#[test]
fn two_regions_are_two_words() {
    let (out, err, code) = run("cat <(echo a) <(echo b)");
    assert_eq!(out, "a\nb\n", "stderr={err} code={code}");
    assert_eq!(code, 0);
}

/// `cat <(echo "a) b")` — a `)` inside the body's own quotes is body data: bash
/// `a) b`, fdshell `a) b`.
#[test]
fn a_quoted_paren_inside_the_body_is_body_data() {
    let (out, err, code) = run("cat <(echo \"a) b\")");
    assert_eq!(out, "a) b\n", "stderr={err} code={code}");
    assert_eq!(code, 0);
}

/// `cat <(echo a; echo b)` — a `;` inside the region stays data (the region is one
/// unit for the run scanners): bash `a`, `b`; fdshell the same.
#[test]
fn separators_inside_the_region_are_body_data() {
    let (out, err, code) = run("cat <(echo a; echo b)");
    assert_eq!(out, "a\nb\n", "stderr={err} code={code}");
    assert_eq!(code, 0);
}

/// `cat <(echo hi) | cat` — the region and a pipeline on the same line: bash `hi`.
#[test]
fn the_read_direction_through_a_pipeline() {
    let (out, err, code) = run("cat <(echo hi) | cat");
    assert_eq!(out, "hi\n", "stderr={err} code={code}");
    assert_eq!(code, 0);
}

/// Nested regions, three deep — the recursion crosses a process boundary, so no
/// in-process nesting guard applies: bash `hi`, fdshell `hi`.
#[test]
fn nested_regions_run_nested() {
    let (out, err, code) = run("cat <(cat <(echo hi))");
    assert_eq!(out, "hi\n", "stderr={err} code={code}");
    let (out, err, code) = run("cat <(cat <(cat <(echo hi)))");
    assert_eq!(out, "hi\n", "stderr={err} code={code}");
}

/// `cat <(sleep 0.3; echo hi)` — nothing is waited for: the shell reads the pipe
/// while the body is still running (bash `hi`, fdshell `hi`; the sleep is bash's
/// own behavior, so it is allowed as a pin).
#[test]
fn the_body_runs_async_and_the_reader_waits_for_data() {
    let (out, err, code) = run("cat <(sleep 0.3; echo hi)");
    assert_eq!(out, "hi\n", "stderr={err} code={code}");
    assert_eq!(code, 0);
}

/// `cat <()` — an empty body is still a region: bash rc 0 and no output, fdshell
/// the same (the pipe is born empty and EOFs).
#[test]
fn an_empty_body_is_still_a_region() {
    let (out, err, code) = run("cat <()");
    assert_eq!(out, "", "stderr={err}");
    assert_eq!(code, 0);
}

// --------------------------------------------------------------- the write side

/// `echo hi > >(cat)`: bash prints `hi` (the body's output, landing whenever).
#[test]
fn the_write_direction_feeds_the_body_stdin() {
    let (out, err, code) = run("echo hi > >(cat)");
    assert_eq!(out, "hi\n", "stderr={err} code={code}");
    assert_eq!(code, 0);
}

/// `echo hi >(cat)` — a bare `>` glued to the region is a *word*, not a redirect
/// (bash `hi /dev/fd/63`, fdshell `hi /dev/fd/7`); the `x`-prefixed and
/// fd-prefixed spellings stay words too (`echo hi 2>(cat)` is `hi 2/dev/fd/63` in
/// bash, `hi 2/dev/fd/7` in fdshell — the process substitution wins over the
/// fd-number reading of the operator).
#[test]
fn glued_regions_stay_word_data() {
    for (script, want) in [
        ("echo hi >(cat)", "hi /dev/fd/N"),
        ("echo hi x>(cat)", "hi x/dev/fd/N"),
        ("echo hi 2>(cat)", "hi 2/dev/fd/N"),
        ("echo a<(echo hi)b", "a/dev/fd/Nb"),
    ] {
        let (out, err, code) = run(script);
        assert_eq!(
            shape(out.trim()),
            want,
            "script={script} stderr={err} code={code}"
        );
        assert_eq!(code, 0, "script={script}");
    }
}

/// `cat <(echo hi) > >(cat)`: both directions on one command — bash `hi`.
#[test]
fn both_directions_on_one_command() {
    let (out, err, code) = run("cat <(echo hi) > >(cat)");
    assert_eq!(out, "hi\n", "stderr={err} code={code}");
    assert_eq!(code, 0);
}

/// `echo x >> "(cat)"` — a quoted `(` is not the pair, so this is a plain
/// redirection and the file `(cat)` is what gets written (bash writes the file,
/// prints nothing; fdshell the same).
#[test]
fn a_quoted_paren_after_an_operator_writes_a_file() {
    let dir = scratch("procsub");
    let output = Command::new(BIN)
        .current_dir(&*dir)
        .args(["-c", "echo x >> \"(cat)\""])
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(
        std::fs::read(dir.join("(cat)")).unwrap(),
        b"x\n" as &[u8],
        "the quoted word is the file name"
    );
}

// ------------------------------------------------------- quoting and the pair

/// `echo "<(echo hi)"` and `echo '<(x)'` — a quote before the pair means no
/// process substitution: bash prints the words literally, fdshell does too.
#[test]
fn a_quoted_pair_is_ordinary_word_data() {
    for (script, want) in [
        ("echo \"<(echo hi)\"", "<(echo hi)"),
        ("echo '<(x)'", "<(x)"),
    ] {
        let (out, err, code) = run(script);
        assert_eq!(out.trim(), want, "script={script} stderr={err} code={code}");
        assert_eq!(code, 0, "script={script}");
    }
}

/// `echo \<(echo hi)` — the escape pair breaks the adjacency, so bash rejects the
/// line with a syntax error (rc 2). fdshell's tokenizer keeps the escape pair in
/// the word and the `(` is ordinary content, so the word prints with its spaces
/// (`<(echo hi )`, rc 0); bash's rc 2 for the escape spelling comes from the
/// stray `)` as a metacharacter (task #750's family), not from the operator
/// rule — the glued `>>(`/`>&(`/`<&(`/`<>(` operators are parse errors in
/// fdshell too (task #687), and an escaped `>` is no operator, so they do not
/// reach this word.
#[test]
fn an_escaped_trigger_byte_does_not_open_a_region() {
    let (out, err, code) = run("echo \\<(echo hi)");
    assert_eq!(out, "<(echo hi )\n", "stderr={err} code={code}");
    assert_eq!(code, 0);
}

/// `cat <(echo hi` — no matching `)`: bash reports an unexpected EOF (rc 2);
/// fdshell's own parse-error report answers rc 1 (the `UnclosedParen` family,
/// unchanged by this task).
#[test]
fn an_unclosed_region_is_a_parse_error() {
    let (out, err, code) = run("cat <(echo hi");
    assert_eq!(out, "");
    assert_eq!(code, 1);
    assert!(
        err.contains("parse error") && err.contains("unexpected end of input"),
        "stderr={err}"
    );
}

// ------------------------------------------------------- words, surfaces, fds

/// `set -- <(echo hi) x; echo $#` → `2` in both: the path is one word.
#[test]
fn the_path_is_exactly_one_word() {
    let (out, err, code) = run("set -- <(echo hi) x; echo $#");
    assert_eq!(out, "2\n", "stderr={err} code={code}");
    assert_eq!(code, 0);
}

/// `test -p <(echo hi); echo rc=$?` → `rc=0` in both: the path is a pipe, because
/// the body's end really is one (no FIFO, no temp file).
#[test]
fn the_path_is_a_pipe() {
    let (out, err, code) = run("test -p <(echo hi); echo rc=$?");
    assert_eq!(out, "rc=0\n", "stderr={err} code={code}");
    assert_eq!(code, 0);
}

/// `eval echo <(echo hi)` — a parent-side surface runs the substitution too: bash
/// `/dev/fd/63`, fdshell `/dev/fd/4` (the shape, not the number).
#[test]
fn a_parent_side_surface_expands_the_region() {
    let (out, err, code) = run("eval echo <(echo hi)");
    assert_eq!(shape(out.trim()), "/dev/fd/N", "stderr={err} code={code}");
    assert_eq!(code, 0);
}

/// `printf '%s\n' <(echo hi)` — the path as one argument (bash `/dev/fd/63`), and
/// `printf '[%s]\n' < <(echo hi)` — the region as a redirect operand, so printf
/// gets no arguments and prints one empty line (bash `[]`).
#[test]
fn the_path_reaches_a_builtin_argument_and_a_redirect() {
    let (out, err, code) = run("printf '%s\\n' <(echo hi)");
    assert_eq!(shape(out.trim()), "/dev/fd/N", "stderr={err} code={code}");
    let (out, err, code) = run("printf '[%s]\\n' < <(echo hi)");
    assert_eq!(out, "[]\n", "stderr={err} code={code}");
    assert_eq!(code, 0);
}

/// `read -r line < <(echo hi); echo read=$line` → `read=hi` in both, and
/// `echo < <(echo hi)` prints the empty line both print.
#[test]
fn the_read_builtin_takes_the_region_as_its_redirect() {
    let (out, err, code) = run("read -r line < <(echo hi); echo read=$line");
    assert_eq!(out, "read=hi\n", "stderr={err} code={code}");
    assert_eq!(code, 0);
    let (out, err, code) = run("echo < <(echo hi)");
    assert_eq!(out, "\n", "stderr={err} code={code}");
}

/// `cat < <(echo hi) < <(echo y)` — two spaced regions, the last redirect wins for
/// stdin: bash `y`, fdshell `y`.
#[test]
fn the_last_spaced_region_wins() {
    let (out, err, code) = run("cat < <(echo hi) < <(echo y)");
    assert_eq!(out, "y\n", "stderr={err} code={code}");
    assert_eq!(code, 0);
}

/// `<(echo hi)` as word 0: bash tries to execute `/dev/fd/63` and reports
/// "Permission denied" (its rc 126); fdshell's exec of a non-executable file is
/// its own report with rc 1 (a pre-existing convention, not this task's) — the
/// substitution's path is what reaches the exec either way.
#[test]
fn word_zero_goes_through_the_substitution_too() {
    let (out, err, code) = run("<(echo hi); echo rc=$?");
    assert_eq!(out, "rc=1\n", "the exec attempt used the rendered path");
    assert!(err.contains("Permission denied"), "stderr={err}");
    assert_eq!(code, 0, "the failing command is not the shell's last one");
}

/// `x=<(echo hi); cat "$x"` — the assignment stores the **text**, and the fd dies
/// with the command that created it, so the read fails: bash
/// `cat: /dev/fd/63: No such file or directory` (rc 1), fdshell
/// `cat: /dev/fd/4: No such file or directory` (rc 1) — the shape plus the failure.
#[test]
fn an_assignment_keeps_the_text_not_the_descriptor() {
    let (out, err, code) = run("x=<(echo hi); echo \"x=$x\"; cat \"$x\"; echo rc=$?");
    assert_eq!(
        shape(out.trim()),
        "x=/dev/fd/N\nrc=1",
        "stderr={err} code={code}"
    );
    assert!(
        shape(&err).contains("/dev/fd/N: No such file or directory"),
        "stderr={err}"
    );
}

/// The fd table does not grow across 20 parent-side substitutions: each command's
/// boundary closes the pipes it opened (bash measures 4 before and after; fdshell
/// measures its own baseline, equal on both sides).
#[test]
fn parent_side_pipes_close_at_the_command_boundary() {
    let script = "echo \"before=$(ls /proc/self/fd | wc -l)\"; \
                  for i in 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20; do : <(true); done; \
                  echo \"after=$(ls /proc/self/fd | wc -l)\"";
    let (out, err, code) = run(script);
    let c = counts(out.trim());
    assert_eq!(c.len(), 2, "out={out} stderr={err}");
    assert_eq!(
        c[0], c[1],
        "the fd table must not grow; stderr={err} code={code}"
    );
    assert_eq!(code, 0);
}

/// The body child sees only its own end of the pipe: the end it uses is its
/// stdin/stdout, and the end it does not use is closed — so the child's fd count
/// is the shell's own (bash 4/4/4; fdshell 7/7/7, its own baseline).
#[test]
fn the_body_child_holds_no_extra_descriptor() {
    let script = "echo \"before=$(ls /proc/self/fd | wc -l)\"; \
                  echo \"after=$(cat <(ls /proc/self/fd | wc -l))\"; \
                  echo \"after2=$(cat <(ls /proc/self/fd | wc -l))\"";
    let (out, err, code) = run(script);
    let c = counts(out.trim());
    assert_eq!(c.len(), 3, "out={out} stderr={err}");
    assert_eq!(c[0], c[1], "the body must not inherit the other end; {out}");
    assert_eq!(c[1], c[2], "stderr={err} code={code}");
    assert_eq!(code, 0);
}

// ----------------------------------------------------------- what is not waited

/// `cat <(exit 7); echo status=$?` → `status=0` in both: the body's status is
/// discarded, because the body is never waited for.
#[test]
fn the_body_status_never_reaches_the_shell() {
    let (out, err, code) = run("cat <(exit 7); echo status=$?");
    assert_eq!(out, "status=0\n", "stderr={err} code={code}");
    assert_eq!(code, 0);
}

/// `jobs` after a parent-side substitution: bash lists nothing, fdshell lists
/// nothing (no jobs-table entry — a jobs entry would change `wait`).
#[test]
fn the_body_is_not_a_job() {
    let (out, err, code) = run(": <(true); jobs; echo end");
    assert_eq!(out, "end\n", "stderr={err} code={code}");
    assert_eq!(code, 0);
}

/// `$!`: bash sets it to the body's pid, fdshell leaves it untouched (`bang=[]`) —
/// a documented divergence, README "Process substitution".
#[test]
fn fdshell_does_not_set_the_bang_for_a_body() {
    let (out, err, code) = run(": <(true); echo \"bang=[$!]\"");
    assert_eq!(
        out, "bang=[]\n",
        "bash answers bang=<pid>; stderr={err} code={code}"
    );
    assert_eq!(code, 0);
}

/// `exec cat <(echo hi)` — in the shell process the pipe ends are `CLOEXEC`
/// (STYLE §5), so the `exec`ed command gets a path whose fd died at the `exec()`:
/// bash answers `hi`, fdshell `cat: /dev/fd/4: No such file or directory`. The
/// documented divergence of README "Process substitution".
#[test]
fn exec_diverges_because_the_pipe_end_is_cloexec() {
    let (out, err, code) = run("exec cat <(echo hi)");
    assert_ne!(out, "hi\n", "bash answers hi");
    assert!(
        shape(&err).contains("/dev/fd/N: No such file or directory"),
        "stderr={err} code={code}"
    );
    assert_ne!(code, 0);
}

/// The redirect target's own glob step runs on the expansion: a region glued
/// inside a word becomes `a/dev/fd/Nb`, and nothing matches that name, so the
/// redirect fails — bash reports the expanded name, fdshell its own report.
#[test]
fn a_mid_word_region_in_a_redirect_target_is_the_expanded_name() {
    let (out, err, code) = run("cat < a<(echo hi)b");
    assert_eq!(out, "", "bash prints nothing either");
    assert_ne!(code, 0, "stderr={err}");
    assert!(err.contains("redirection"), "stderr={err} code={code}");
}

/// Run `script` in the scratch dir `dir` with **every inherited fd above 2 closed**
/// before the spawn, so fdshell's own allocation starts at 3 whatever the harness
/// leaked (LESSONS: "A pin that asserts "the parent's fd N is closed" must close it
/// in the child's start state (task #276)").
fn run_clobber_scratch(dir: &std::path::Path, script: &str) -> (String, String, i32) {
    let output = Command::new("sh")
        .args([
            "-c",
            "for f in /proc/self/fd/*; do n=${f##*/}; [ \"$n\" -gt 2 ] && eval \"exec $n>&-\"; done; exec \"$0\" -c \"$1\"",
            BIN,
            script,
        ])
        .current_dir(dir)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .output()
        .unwrap();
    (
        str::from_utf8(&output.stdout).unwrap().to_string(),
        str::from_utf8(&output.stderr).unwrap().to_string(),
        output.status.code().unwrap_or(-1),
    )
}

/// The fd number the path names is in the **low, script-nameable range** (bash's
/// substitution fds start at 63), so a redirection of the *same* command can name
/// the same number. fdshell's own bookkeeping owns **fd 5** — the last-argument
/// report channel — and that number has always been clobberable
/// (`echo hi 5>z` fails today with no process substitution in sight); bash answers
/// `hi` for both rows. Pin of the documented divergence in README "Process
/// substitution".
#[test]
fn a_same_command_redirection_of_the_low_range_can_clobber_fdshells_own_fd() {
    // `5>z` is a bare-relative target, so it resolves against the child's CWD:
    // `run()` leaves that at the crate root, and the empty `z` the kernel makes
    // before the clobber lands there — a tracked stray that ships in the build
    // input (task #722). Scratch-root the run like
    // `a_quoted_paren_after_an_operator_writes_a_file` so the artifact dies in the
    // temp dir; the script stays byte-identical and the clobber is CWD-independent.
    //
    // The row pins fdshell's *own* low-fd allocation, so it runs through
    // [`run_clobber_scratch`] (LESSONS: "A pin that asserts "the parent's fd N is
    // closed" must close it in the child's start state (task #276)"): any leaked
    // harness fd shifts every subsequent allocation, so the wrapper closes all of
    // them before the spawn and the clobber lands on the report channel whatever
    // the harness holds (task #740).
    let dir = scratch("procsub-clobber");
    let (out, err, code) = run_clobber_scratch(&dir, "cat <(echo hi) 5>z");
    assert_ne!(out, "hi\n", "bash answers hi");
    assert!(err.contains("last argument"), "stderr={err} code={code}");
    assert_ne!(code, 0);
}

// ------------------------------------------------------- reaping (task #841)

// The zombie count of `pid`'s children: the `children` list of each of
// its threads names its child processes, and a child's state is the
// token after the closing paren of its `comm` in `/proc/<child>/stat`.
// (`/proc/<pid>/task/*` itself lists threads, not children.)
fn zombie_children(pid: u32) -> usize {
    let Ok(entries) = std::fs::read_dir(format!("/proc/{pid}/task")) else {
        return 0;
    };
    let mut children = Vec::new();
    for entry in entries.flatten() {
        if let Ok(content) = std::fs::read_to_string(entry.path().join("children")) {
            children.extend(
                content
                    .split_whitespace()
                    .filter_map(|p| p.parse::<u32>().ok()),
            );
        }
    }
    children
        .into_iter()
        .filter(|child| {
            let Ok(content) = std::fs::read_to_string(format!("/proc/{child}/stat")) else {
                return false;
            };
            content
                .rfind(')')
                .and_then(|end| content[end + 1..].split_whitespace().next())
                .is_some_and(|state| state == "Z")
        })
        .count()
}

/// Spawn `script` through the fd-closing wrapper (LESSONS #740/#786), read
/// one `done` marker line from its stdout — the script's own ordering
/// guarantees the loop finished and every body had a boundary after it
/// exited — and count zombie children. The shell is killed afterwards.
///
/// The scripts put a *waited* launch (`sh -c 'sleep 1'`) after the last
/// body before the marker, and another after it: a boundary reaps
/// non-blockingly, so a body still running when its own boundary polls
/// is retained for the next one, and only a waited launch's 1 s outlasts
/// a body that EOF does not guarantee has exited (task #912). Counting
/// right after the marker without those launches raced the last body's
/// exit — and the marker itself flushes before its own statement's
/// boundary reap runs.
fn assert_no_zombies(script: &str) {
    let mut child = Command::new("sh")
        .args([
            "-c",
            "for f in /proc/self/fd/*; do n=${f##*/}; [ \"$n\" -gt 2 ] && eval \"exec $n>&-\"; done; exec \"$0\" -c \"$1\"",
            BIN,
            script,
        ])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let mut stdout = std::io::BufReader::new(child.stdout.take().unwrap());
    let mut line = String::new();
    let read = stdout.read_line(&mut line).unwrap();
    assert_eq!(read, 5, "the script reached the marker, got {line:?}");
    assert_eq!(line.trim(), "done", "the script reached the marker");
    // The marker flushes as soon as `echo done` writes it, before the
    // echo statement's own boundary reap has run — so poll, boundedly,
    // until the count drains: the trailing `sleep 1` launch in the
    // scripts gives that reap (and the launch's own) a second to run.
    let mut zombies = zombie_children(child.id());
    for _ in 0..60 {
        if zombies == 0 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
        zombies = zombie_children(child.id());
    }
    let _ = child.kill();
    let _ = child.wait();
    assert_eq!(zombies, 0, "in-shell bodies must be reaped at a boundary");
}

/// 300 parent-side bodies, each consumed by a `read` that waits for EOF,
/// followed by a waited launch that outlasts every body and a second one
/// after the marker, must leave no zombie (task #841's repro shape;
/// task #912: EOF does not guarantee a body has exited before its own
/// drain, so the waited launches — not the last `read` — are what make
/// the count deterministic).
#[test]
fn in_shell_bodies_do_not_accumulate_as_zombies() {
    assert_no_zombies(
        "i=0; while [ $i -lt 300 ]; do read -r _ < <(true); i=$((i+1)); done; \
         sh -c 'sleep 1'; echo done; sh -c 'sleep 1'; sleep 30",
    );
}

/// A prefix body on an external launch is reaped by the statement sweep,
/// not by a scope drain (there is none on the launch path): the body is
/// forked in the shell, and the `sh -c 'sleep 2'` launch that follows
/// outlasts it, so the body has exited before that launch returns. The
/// `sh -c 'sleep 30'` that follows must find no zombie. Waiting for the
/// `sleep 30` child in `/proc` is the ordering guarantee — the sweep
/// for the launch statement runs before the next statement forks. The
/// wait is 240 × 50 ms, not the 60 × 50 ms of the other `/proc` polls:
/// under 8 concurrent suite runs the `sleep 2` launch alone starved
/// past 3 s once (LESSONS: "The procsub zombie-reap rows' loaded wall
/// time is CPU ÷ share"), so the event bound needs the same load
/// margin as the kill in `.config/nextest.toml`.
#[test]
fn a_prefix_body_is_reaped_before_the_next_statement() {
    let mut child = Command::new("sh")
        .args([
            "-c",
            "for f in /proc/self/fd/*; do n=${f##*/}; [ \"$n\" -gt 2 ] && eval \"exec $n>&-\"; done; exec \"$0\" -c \"$1\"",
            BIN,
            "FOO=<(echo hi) cat /dev/null; sh -c 'sleep 2'; sh -c 'sleep 30'",
        ])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let mut asleep = false;
    for _ in 0..240 {
        let mut children = Vec::new();
        if let Ok(entries) = std::fs::read_dir(format!("/proc/{}/task", child.id())) {
            for entry in entries.flatten() {
                if let Ok(content) = std::fs::read_to_string(entry.path().join("children")) {
                    children.extend(
                        content
                            .split_whitespace()
                            .filter_map(|p| p.parse::<u32>().ok()),
                    );
                }
            }
        }
        if children.iter().any(|pid| {
            std::fs::read_to_string(format!("/proc/{pid}/cmdline")).is_ok_and(|c| {
                let mut fields = c.split('\0');
                fields.next().is_some_and(|prog| prog == "sleep")
                    && fields.next().is_some_and(|arg| arg == "30")
            })
        }) {
            asleep = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert!(asleep, "the sleep 30 statement launched");
    let zombies = zombie_children(child.id());
    let _ = child.kill();
    let _ = child.wait();
    assert_eq!(zombies, 0, "the launch statement's sweep reaped the body");
}

/// A procsub body reseeds `$RANDOM` like every other fork (task #651):
/// with the parent seeded to 5, the parent's draws are pinned, and the
/// body's draws come from a fresh seed, so they differ (1 in 2^45 by
/// chance). Without the reseed the body would draw the pinned tuple.
#[test]
fn a_procsub_body_reseeds_random() {
    let script = "RANDOM=5; cat <(printf \"%s %s %s\\n\" \"$RANDOM\" \"$RANDOM\" \"$RANDOM\"); \
                  printf \"P %s %s %s\\n\" \"$RANDOM\" \"$RANDOM\" \"$RANDOM\"";
    let (out, err, code) = run(script);
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines.len(), 2, "stderr={err} code={code}");
    assert_eq!(lines[1], "P 14187 32549 29024", "the parent's seeded draws");
    assert_ne!(
        lines[0], "14187 32549 29024",
        "the body reseeded; out={out}"
    );
    assert_eq!(code, 0);
}

/// The surfaces with no redirect scope — a bare assignment, a scoped
/// prefix on an external launch, and a parent-side `:` — reap at the
/// statement boundary too: 100 rounds of each, then a one-second launch
/// (which outlasts every loop body), a consuming `read`, a second
/// one-second launch (which outlasts the `read`'s body) before the
/// marker, and a third after it, leave no zombie.
#[test]
fn assignment_and_prefix_bodies_do_not_accumulate_as_zombies() {
    assert_no_zombies(
        "i=0; while [ $i -lt 100 ]; do : <(true); x=<(true); FOO=<(true) cat /dev/null; i=$((i+1)); done; sh -c 'sleep 1'; read -r _ < <(true); sh -c 'sleep 1'; echo done; sh -c 'sleep 1'; sleep 30",
    );
}
