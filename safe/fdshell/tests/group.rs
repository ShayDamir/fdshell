#![allow(clippy::unwrap_used)]

use std::process::Command;
use std::str;
use testutil::{Scratch, scratch};

const BIN: &str = env!("CARGO_BIN_EXE_fdshell");

fn run(script: &str) -> (String, String, i32) {
    let output = Command::new(BIN)
        .args(["-c", script])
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

/// A pid + counter scratch dir `fdshell-group-<tag>-<pid>-<counter>`;
/// returns the path of a `.txt` file in it plus the guard — bind both.
fn temp_path(tag: &str) -> (String, Scratch) {
    let guard = scratch(&format!("group-{tag}"));
    (
        guard
            .join(format!("{tag}.txt"))
            .to_str()
            .unwrap()
            .to_string(),
        guard,
    )
}

/// Read the redirect target and remove it.
fn body(path: &str) -> String {
    let text = std::fs::read_to_string(path).unwrap();
    let _ = std::fs::remove_file(path);
    text
}

/// POSIX #1.2: the group body runs in the current shell, so its assignment is
/// visible after the group. A subshell fork would lose it, so the persisting `x`
/// is the proof the group is not forked.
#[test]
fn group_body_runs_in_the_current_shell() {
    let (out, err, rc) = run("{ x=1; echo $x; }; echo after:$x");
    assert_eq!((out.as_str(), err.as_str(), rc), ("1\nafter:1\n", "", 0));
}

/// POSIX #1.2 + #2.4: the trailing redirect applies to the group and the shell's
/// own fds come back at the group end, so the next command writes to stdout.
#[test]
fn group_redirect_is_scoped_to_the_group() {
    let ((a, _sa), (b, _sb)) = (temp_path("out"), temp_path("after"));
    let (out, err, rc) = run(&format!("{{ echo a; }} > {a}; echo after > {b}"));
    assert_eq!((out.as_str(), err.as_str(), rc), ("", "", 0));
    assert_eq!(body(&a), "a\n");
    assert_eq!(body(&b), "after\n");
}

/// The group's status is the status of its last body command, and the shell
/// continues with the next statement (`$?` is read after the failing group).
#[test]
fn group_status_is_the_last_body_command() {
    let (out, err, rc) = run("true; { true; }; { false; }; echo rc=$?");
    assert_eq!((out.as_str(), err.as_str(), rc), ("rc=1\n", "", 0));
}

/// A `2>` redirect on the group is scoped, so the process's own stderr stays
/// clean and the target file is what the group wrote to fd 2.
#[test]
fn stderr_redirect_is_scoped() {
    let (a, _sa) = temp_path("err");
    let (out, err, rc) = run(&format!("{{ echo a; }} 2>{a}"));
    assert_eq!((out.as_str(), err.as_str(), rc), ("a\n", "", 0));
    assert_eq!(body(&a), "");
}

/// bash: `{ echo a; } && { echo b; }` — two groups as cond-list parts. The
/// second group runs only when the first succeeds; the group is not a subshell.
#[test]
fn groups_are_cond_list_parts() {
    let (out, err, rc) = run("{ echo a; } && { echo b; }");
    assert_eq!((out.as_str(), err.as_str(), rc), ("a\nb\n", "", 0));
    let (out, err, rc) = run("{ false; } && echo b");
    assert_eq!((out.as_str(), err.as_str(), rc), ("", "", 1));
    let (out, err, rc) = run("{ echo a; } || echo b");
    assert_eq!((out.as_str(), err.as_str(), rc), ("a\n", "", 0));
    let (out, err, rc) = run("false || { echo b; }");
    assert_eq!((out.as_str(), err.as_str(), rc), ("b\n", "", 0));
}

/// The group's `>` redirect is scoped, so a trailing `&&` part after the group
/// writes to the shell's stdout: `b` is printed, `a` is in the file.
#[test]
fn trailing_redirect_then_and_part() {
    let (a, _sa) = temp_path("and");
    let (out, err, rc) = run(&format!("{{ echo a; }}>{a} && echo b"));
    assert_eq!((out.as_str(), err.as_str(), rc), ("b\n", "", 0));
    assert_eq!(body(&a), "a\n");
}

/// Nested groups: the inner group is one body statement, and the outer group's
/// span ends at the statement, past the inner closing brace.
#[test]
fn nested_groups_run_their_bodies() {
    let (out, err, rc) = run("{ { echo a; }; echo b; }");
    assert_eq!((out.as_str(), err.as_str(), rc), ("a\nb\n", "", 0));
}

/// POSIX #1.2: `cd` inside the group persists in the shell, so `pwd` after the
/// group reports the new directory (bash agrees).
#[test]
fn cd_in_the_group_persists() {
    let (out, err, rc) = run("cd /; { cd /tmp; pwd; }; pwd");
    assert_eq!((out.as_str(), err.as_str(), rc), ("/tmp\n/tmp\n", "", 0));
}

/// `exec >file` inside a group is permanent: a group is the current shell, not a
/// subshell, so the redirection is not undone at the group end (bash agrees).
#[test]
fn exec_in_a_group_is_persistent() {
    let (a, _sa) = temp_path("exec");
    let (out, err, rc) = run(&format!("{{ exec >{a} ; }}; echo after"));
    assert_eq!((out.as_str(), err.as_str(), rc), ("", "", 0));
    assert_eq!(body(&a), "after\n");
}

/// `return` in the group body returns from the calling function: the group is a
/// shell construct, not a function boundary.
#[test]
fn return_in_the_group_returns_from_the_function() {
    let (out, err, rc) = run("f() { { return 3; }; }; f; echo rc=$?");
    assert_eq!((out.as_str(), err.as_str(), rc), ("rc=3\n", "", 0));
}

/// `set -e` exits the shell inside the group body, so the next statement never
/// runs and the shell exits with the failing command's status.
#[test]
fn errexit_exits_inside_the_group_body() {
    let (out, err, rc) = run("set -e; { echo a; false; }; echo notreached");
    assert_eq!((out.as_str(), err.as_str(), rc), ("a\n", "", 1));
}

/// `set -x` traces the group's body commands, not the braces: the group line is
/// not a command, and bash prints only the body command traces.
#[test]
fn set_x_traces_the_group_body() {
    let (out, err, rc) = run("set -x; { echo a; }");
    assert_eq!((out.as_str(), rc), ("a\n", 0));
    assert!(err.contains("+ echo a"), "{err}");
    assert!(!err.contains("+ {"), "{err}");
}

/// A here-doc inside the group body is read by the body command (POSIX #2.5).
#[test]
fn here_doc_inside_the_group_body() {
    let (out, err, rc) = run("{ cat <<EOF\nhi\nEOF\n; }");
    assert_eq!((out.as_str(), err.as_str(), rc), ("hi\n", "", 0));
}

/// A here-doc in a **single-line** group body claims its region (task #315): the
/// body command reads it, and a redirect written after `}` still scopes the
/// group — the region bytes the builder appends are heredoc structure, never a
/// tail word, so the tail analysis keeps `> file` (and the glued `}>file`, task
/// #354). bash writes the body to the file in both spellings, rc 0.
#[test]
fn single_line_group_body_heredoc_keeps_the_trailing_redirect() {
    for tail in [" > ", ">", "  > "] {
        let (path, _scratch) = temp_path("heredoc");
        let script = format!("{{ cat <<T; }}{tail}{path}\nbody\nT");
        let (out, err, rc) = run(&script);
        assert_eq!((out.as_str(), rc), ("", 0), "{script}: stderr={err}");
        assert_eq!(body(&path), "body\n", "{script}: stderr={err}");
    }
}

/// The `time [-p]` prefix is part of the group's span, so the claim window carries
/// the body's `<<`; a group behind `&&` is an opaque cond part, so its own run
/// takes the region (task #315). bash prints the body in both rows, rc 0 (its
/// `time` report goes to stderr).
#[test]
fn time_and_chain_part_of_a_group_body_heredoc() {
    for script in [
        "time { cat <<T; }\nbody\nT",
        "{ :; } && { cat <<T; }\nbody\nT",
    ] {
        let (out, err, rc) = run(script);
        assert_eq!((out.as_str(), rc), ("body\n", 0), "{script}: stderr={err}");
    }
}

/// `eval` parses the group from the evaluated text, so the group is recognized
/// in the eval'd statement, not run as a command named `{`.
#[test]
fn eval_runs_a_group() {
    let (out, err, rc) = run("eval \"{ echo evaled; }\"");
    assert_eq!((out.as_str(), err.as_str(), rc), ("evaled\n", "", 0));
}

/// A group inside `$( … )` is a command-substitution body: its stdout is
/// captured, and the group body keeps its own redirect scope.
#[test]
fn group_inside_command_substitution() {
    let (out, err, rc) = run("echo \"$( { echo a; echo b; } )\"");
    assert_eq!((out.as_str(), err.as_str(), rc), ("a\nb\n", "", 0));
}

/// Brace expansion inside the body is an ordinary body command, so the group
/// braces are not brace expansion (bash prints `a b`).
#[test]
fn brace_expansion_inside_the_body() {
    let (out, err, rc) = run("{ echo {a,b}; }");
    assert_eq!((out.as_str(), err.as_str(), rc), ("a b\n", "", 0));
}

/// `{`/`}` are the block-depth `+1`/`-1`, so a keyword block that holds a group
/// closes at its own keyword: the `if` body and the `while` condition group run.
#[test]
fn group_delimiters_keep_block_depth_balanced() {
    let (out, err, rc) = run("if { true; }; then echo yes; fi");
    assert_eq!((out.as_str(), err.as_str(), rc), ("yes\n", "", 0));
    let (out, err, rc) = run("while { echo w; false; }; do echo body; done");
    assert_eq!((out.as_str(), err.as_str(), rc), ("w\n", "", 0));
}

/// A group in a function body, an `if` body and a `case` arm runs its statements
/// in the shell, so the assignment is visible after the block.
#[test]
fn group_in_block_bodies() {
    let (out, err, rc) = run("f() { x=1; { y=2; }; }; f; echo $x $y");
    assert_eq!((out.as_str(), err.as_str(), rc), ("1 2\n", "", 0));
    let (out, err, rc) = run("case x in x) { x=1; };; esac; echo $x");
    assert_eq!((out.as_str(), err.as_str(), rc), ("1\n", "", 0));
    let (out, err, rc) = run("if true; then { v=5; }; echo $v; fi");
    assert_eq!((out.as_str(), err.as_str(), rc), ("5\n", "", 0));
}

/// `{echo` is a command name, not a group opener (the byte after `{` is not a
/// boundary) — the recognition statement stands. But the lone `}` closes no open
/// group, and task #467 implemented bash's rule for it (measured 2026-11-07:
/// bash rc 2, nothing run): the stray-closer preflight reports at the house rc 1
/// and the `{echo` lookup never happens.
#[test]
fn glued_brace_stays_a_command_word() {
    let (out, err, rc) = run("{echo hi; }");
    assert_eq!((out.as_str(), rc), ("", 1));
    assert!(err.contains("stray '}' — it closes no open block"), "{err}");
}

/// A **bare** `{` at the end of input is an opener for the byte rule since task
/// #402, so the statement-level unclosed-check (`script/unclosed.rs`, which
/// fires **before** the parse layer — LESSONS task #394's note) reports
/// `'{' is missing its closing '}'` at fdshell's rc 1, where bash 5.3.9 reports
/// `syntax error: unexpected end of file from '{' command on line 1` and exits
/// 2 — the documented rc-1-vs-2 family. Before the task the brace was a word
/// and the parse layer's `group is missing a closing brace` answered at the
/// same rc 1; the argument-position twin below keeps its word answer.
#[test]
fn a_brace_at_the_end_of_input_reports_its_missing_closer() {
    let (out, err, rc) = run("{");
    assert_eq!((out.as_str(), rc), ("", 1), "bash: rc 2");
    assert!(err.contains("'{' is missing its closing '}'"), "{err}");
}

/// A brace in an **argument** position is a word: `echo {` prints the brace, as bash
/// does. The pipeline-stage twin of this row closed with task #186 — the byte rule
/// now claims a brace behind the tokenizer's pipe as a group (the stage arm folded
/// into `segment/group/prefix.rs::group_at_run`), so the stage half runs in the
/// stage's fork; its parity rows are
/// `the_group_runs_as_a_pipeline_stage`. The glued `{echo`/`{;`/`{}` words stay
/// their own rows, and so does `glued_brace_stays_a_command_word`.
#[test]
fn a_brace_in_an_argument_position_is_a_word() {
    let (out, err, rc) = run("echo {");
    assert_eq!((out.as_str(), err.as_str(), rc), ("{\n", "", 0));
}

/// The group runs as a **pipeline stage**, at bash parity (task #186): every value
/// below is bash 5.3.20's own output, measured 2026-12-08 on this tree, including
/// the headline `echo a | { read l; echo got:$l; }` → `got:a`. The byte rule claims a
/// brace behind the tokenizer's pipe as a group, the parse splitter keeps a group
/// stage one unit (a pipe **inside** the braces is the body's own — the splitter's
/// pins are `parse/pipeline/tests.rs`), and the group's own redirections apply **in
/// the fork**, so a tail redirect files the stage's output and nothing reaches the
/// terminal. Every stage forks, so an assignment written in a stage group dies with
/// the child; bash's "Set -e" clause exempts every stage but the last, and the
/// pipeline reports the last stage's status.
///
/// Two shapes stay pinned as they were: **two groups in one pipeline**
/// (`{ …; } | { …; }`), where the group builder's own tail rule answers the pipe
/// (bash prints `b` at rc 0), and the **multi-line** form — a `|` at the end of a
/// physical line — which the pipeline parser cannot span (bash prints `b` at rc 0;
/// the report is fdshell's, at the house rc 1). The here-doc and `&` tails, the
/// quoted pipes and `time` behind the `|` keep their owners' rows.
#[test]
fn the_group_runs_as_a_pipeline_stage() {
    for (script, want) in [
        ("{ echo a; } | cat", "a\n"),
        ("echo a | { echo b; } | cat", "b\n"),
        ("echo a| { echo b; }", "b\n"),
        ("{ echo a; }|cat", "a\n"),
        ("echo a | { read l; echo got:$l; }", "got:a\n"),
        ("echo a | { echo b | cat; }", "b\n"),
        ("{ echo a | cat; } | wc -l", "1\n"),
        ("true && { echo a; } | cat", "a\n"),
        // The fork: the assignment is visible only inside the stage.
        (
            "echo a | { v=hit; echo $v; }; echo v=${v:-miss}",
            "hit\nv=miss\n",
        ),
        // bash exempts every stage but the last from `set -e`; the pipeline reports
        // the last stage's status, so the second row exits 1 and runs no `echo tail`.
        ("set -e; { false; echo b; } | cat; echo tail", "tail\n"),
    ] {
        let (out, err, rc) = run(script);
        assert_eq!((out.as_str(), rc), (want, 0), "{script}: stderr={err}");
    }

    // A tail redirect is the group's, applied in the fork: the stage's output goes to
    // the file and the terminal sees nothing (bash agrees, measured).
    for script in ["echo a | { cat; } > {f}", "{ echo a; } > {f} | cat"] {
        let (f, _scratch) = temp_path("stage");
        let (out, err, rc) = run(&script.replace("{f}", &f));
        assert_eq!((out.as_str(), rc), ("", 0), "{script}: stderr={err}");
        assert_eq!(body(&f), "a\n", "{script}");
    }

    // `set -e` through a stage group that is the **last** stage: bash exits at rc 1
    // with the failing status and runs nothing after; fdshell matches.
    let (out, err, rc) = run("set -e; echo a | { false; echo b; }; echo tail");
    assert_eq!((out.as_str(), rc), ("", 1), "bash agrees; stderr={err}");

    // The pinned divergences, with bash's measured values in the messages.
    let (out, err, rc) = run("{ echo a; } | { echo b; }");
    assert_eq!((out.as_str(), rc), ("", 1), "bash prints `b` at rc 0");
    assert!(err.contains("unexpected pipe"), "{err}");
    let (out, err, rc) = run("echo a |\n{ echo b; }");
    assert_eq!((out.as_str(), rc), ("", 1), "bash prints `b` at rc 0");
    assert!(err.contains("expected command after pipe"), "{err}");
}

/// A here-doc operator written **before** a pipeline-stage group is the line's
/// layout, not the stage slice's claim (task #710): the group tail's cut keys on
/// the line's regions, so the structure behind `}` is cut and the group parses
/// as a stage. Every value below is bash 5.3.20's own output, measured
/// 2026-12-18 on this tree: the head-only row prints the head heredoc's command's
/// output, the tail here-doc on the same line wins the group's stdin (the pipe is
/// overridden), the group as a middle stage still counts the pipe's output, and a
/// tail redirect files the stage's output in the fork.
#[test]
fn a_head_heredoc_before_a_stage_group_reaches_bash_parity() {
    let (out, err, rc) = run("echo x <<A | { cat; }\nAAA\nA\n");
    assert_eq!((out.as_str(), rc), ("x\n", 0), "stderr={err}");
    let (out, err, rc) = run("echo x <<A | { cat; } <<T\nAAA\nA\nTTT\nT\n");
    assert_eq!((out.as_str(), rc), ("TTT\n", 0), "stderr={err}");
    let (out, err, rc) = run("echo x <<A | { cat; } | wc -l\nAAA\nA\n");
    assert_eq!((out.as_str(), rc), ("1\n", 0), "stderr={err}");
    let (f, _scratch) = temp_path("head");
    let (out, err, rc) = run(&format!("echo x <<A | {{ cat; }} > {f}\nAAA\nA\n"));
    assert_eq!((out.as_str(), rc), ("", 0), "stderr={err}");
    assert_eq!(body(&f), "x\n");
}

/// A **quoted** `|` after `}` is word data, not the pipeline operator: the tail's `|`
/// test reads the token's raw span (`parse::redirect::pipe_token_span`, task #261's ONE
/// pipe-token predicate, moved to the group tail by task #346). The two measured
/// signatures name different arms:
///
/// * `{ true } "|" out` never reaches the tail's pipe test at all — the group's
///   closer is a **keyword**, so the `}` of `{ true }` sits in argument position
///   and no longer closes the group (task #189, POSIX #1.2). Task #193 moves the
///   report one layer down: the byte-level brace counter counts a brace only in
///   command position, so the argument `}` never closes the body and the **scan**
///   layer reports the unclosed group — `'{' is missing its closing '}'` at rc 1
///   (`script/unclosed.rs`), closer to bash 5.3.9's own rc 2 `syntax error:
///   unexpected end of file from '{' command on line 1`.
/// * `{ true; } "|" out` reaches the tail, whose **word** arm fires on the quoted
///   `|`: `group: unexpected word after '}'` at rc 1 (bash 5.3.9: rc 2, `syntax
///   error near unexpected token '"|"'`).
///
/// Both are rc 1 vs bash's rc 2: the parse-error message family, the row task
/// #346 records. The unquoted twin is the pipeline form and is parity now
/// `the_group_runs_as_a_pipeline_stage`).
#[test]
fn a_quoted_pipe_after_brace_is_a_trailing_word() {
    let (out, err, rc) = run(r#"{ true } "|" out"#);
    assert_eq!((out.as_str(), rc), ("", 1));
    assert!(err.contains("'{' is missing its closing '}'"), "{err}");
    let (out, err, rc) = run(r#"{ true; } "|" out"#);
    assert_eq!((out.as_str(), rc), ("", 1));
    assert!(err.contains("group: unexpected word after '}'"), "{err}");
}

/// The bare `&` on the group's closing brace runs the group as a **background
/// job** (POSIX #3.2 / #3.9.4.1, task **#188**): the tail's bare-`&` arm sets the
/// group's background flag, `run/async_job` forks it, and the child runs the group
/// through the identical foreground path with its redirect scope open **in the
/// child**. Every value below is bash 5.3.20's own answer for the same script,
/// measured 2026-12-08; rows that are **not** parity name their owner. The
/// here-doc half of this pinned pair became parity earlier, in task **#187**, and
/// lives in `a_here_doc_or_here_string_after_the_group_closer_runs_the_group`.
/// The `&` is the bare background operator, never a redirect.
#[test]
fn the_bare_ampersand_on_the_group_closer_runs_the_group_as_a_background_job() {
    // The body runs in the child: its output is the file's, and stdout stays clean.
    let (a, _sa) = temp_path("bg_group");
    let (out, err, rc) = run(&format!("{{ builtin echo hi >{a}; }} &\nwait"));
    assert_eq!((out.as_str(), err.as_str(), rc), ("", "", 0), "{err}");
    assert_eq!(body(&a), "hi\n");

    // The job is recorded: `$!` on the **next** line is the background pid, and
    // the body's own output stays in its file so stdout holds nothing but the pid
    // (the child shares the pipe, so its line may land before or after — only the
    // digits of a line are read, never the order).
    let (a, _sa) = temp_path("bg_group_pid");
    let (out, err, rc) = run(&format!("{{ builtin echo hi >{a}; }} &\necho $!\nwait"));
    assert_eq!(err.as_str(), "", "{err}");
    assert_eq!(rc, 0);
    assert!(
        out.lines()
            .any(|l| !l.is_empty() && l.bytes().all(|b| b.is_ascii_digit())),
        "$! is the background pid: stdout={out:?}"
    );
    assert_eq!(body(&a), "hi\n");

    // The child's assignment stays in the child — the group is forked, so the
    // parent's `v` survives (bash parity). `wait` carries its next statement on the
    // **same** line: a word on a following line is the event-`wait` block arm's
    // (`keywords/wait.rs`), which wants a `done` and is no part of this row.
    let (out, err, rc) = run("{ v=inner; } &\nwait; echo v=${v:-outer}");
    assert_eq!(
        (out.as_str(), err.as_str(), rc),
        ("v=outer\n", "", 0),
        "{err}"
    );

    // The tail redirect applies to the group and its scope opens in the child:
    // the file gets the body and stdout stays clean.
    let (a, _sa) = temp_path("bg_group_redirect");
    let (out, err, rc) = run(&format!("{{ echo hi; }} >{a} &\nwait"));
    assert_eq!((out.as_str(), err.as_str(), rc), ("", "", 0), "{err}");
    assert_eq!(body(&a), "hi\n");

    // The **glued** closer `{ … }&` splits at the brace, so the flag fires there
    // too (bash backgrounds it at rc 0).
    let (a, _sa) = temp_path("bg_group_glued");
    let (out, err, rc) = run(&format!("{{ builtin echo hi >{a}; }}&\nwait"));
    assert_eq!((out.as_str(), err.as_str(), rc), ("", "", 0), "{err}");
    assert_eq!(body(&a), "hi\n");
}

/// A **tail behind** the group's `&` is a statement of its own (task **#705**):
/// the group's span stops at the bare `&` and the scanner marks the closed block
/// as the job, so the word behind it runs in the parent. Before this the tail
/// parser bailed `group: unexpected word after '}'` at rc 1 where bash runs both
/// (measured 2026-12-09 against bash 5.3.20). The child writes to **its own**
/// file, so the parent is the pipe's only writer and stdout is deterministic —
/// the family's rule (LESSONS, task #463): a shared pipe can split a line,
/// because `builtin echo` writes its words and its newline separately.
#[test]
fn a_tail_behind_the_groups_ampersand_runs_in_the_parent() {
    for script in [
        "{ builtin echo g >{f}; } & builtin echo after",
        "time { builtin echo g >{f}; } & builtin echo after",
        "for ((i=0; i<1; i=i+1)) { builtin echo g >{f}; } & builtin echo after",
    ] {
        let (f, _sf) = temp_path("bg_group_tail");
        let script = script.replace("{f}", &f);
        let (out, err, rc) = run(&format!("{script}\nwait"));
        assert_eq!(rc, 0, "{script}: {err}");
        assert!(out.contains("after"), "{script}: stdout={out:?}");
        assert_eq!(body(&f), "g\n", "{script}");
    }
    // Two groups, the second behind the first's `&`: both are jobs, each with
    // its own file (a shared pipe would race the two children).
    let (a, _sa) = temp_path("bg_group_tail_a");
    let (b, _sb) = temp_path("bg_group_tail_b");
    let script = format!("{{ builtin echo g >{a}; }} & {{ builtin echo h >{b}; }}\nwait");
    let (out, err, rc) = run(&script);
    assert_eq!(rc, 0, "{err}");
    assert_eq!(out.as_str(), "", "{err}");
    assert_eq!(
        (body(&a), body(&b)),
        (String::from("g\n"), String::from("h\n"))
    );
    // The job record: `$!` reports the group.
    let (f, _sf) = temp_path("bg_group_tail_pid");
    let (out, err, rc) = run(&format!(
        "{{ builtin echo g >{f}; }} & builtin echo pid=$!; wait"
    ));
    assert_eq!(rc, 0, "{err}");
    assert_eq!(body(&f), "g\n");
    assert!(
        out.lines()
            .filter_map(|l| l.strip_prefix("pid="))
            .any(|digits| !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())),
        "stdout={out:?}"
    );
}

/// The statement-level `&` behind a group **condition** (task **#188**), at
/// whole-list parity since task **#716** (owner #352, closed): bash backgrounds
/// the whole AND-list and so does fdshell now — one job whose recorded `cmd`
/// text is the list's, `$!` reports it, and the child runs every part. Measured
/// against bash 5.3.20 on 2026-12-16: rc 0 and the body in the file either way.
#[test]
fn a_group_condition_with_a_trailing_ampersand_is_backgrounded() {
    let (c, _sc) = temp_path("bg_group_cond");
    let (out, err, rc) = run(&format!(
        "true && {{ builtin echo x >{c}; }} & builtin echo pid=$!; wait"
    ));
    assert_eq!((err.as_str(), rc), ("", 0), "{err}");
    assert_eq!(body(&c), "x\n");
    assert!(
        out.lines()
            .filter_map(|l| l.strip_prefix("pid="))
            .any(|digits| !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())),
        "stdout={out:?}"
    );
    // The short-circuited twin records a job too, and creates no file: the
    // AND-list short-circuits **inside the child**, so the group's part never
    // runs — bash agrees (rc 0, no file, one job).
    let (c, _sc) = temp_path("bg_group_cond_false");
    let (out, err, rc) = run(&format!(
        "false && {{ builtin echo x >{c}; }} & builtin echo pid=$!; wait"
    ));
    assert_eq!((err.as_str(), rc), ("", 0), "{err}");
    assert!(
        !std::path::Path::new(&c).exists(),
        "the short-circuited part never runs"
    );
    assert!(
        out.lines()
            .filter_map(|l| l.strip_prefix("pid="))
            .any(|digits| !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())),
        "stdout={out:?}"
    );
}

/// A here-doc or here-string written **after** the group's closing brace belongs to
/// the whole group (task **#187**): the tail's arms are the shared ones —
/// `block_tail::heredoc::def_at` and `here_string::parse_here_string` — reading the
/// claim from the text the scan layer reconstructs (`cmd + "\n" + bodies`), exactly as
/// the keyword block's tail does (tasks #408/#409). Every value below is bash 5.3.20's
/// own output for the same script, measured 2026-12-08; rows that are **not** parity
/// name their owner. Rows that read the shell's inherited stdin, or assert an fd's
/// openness, stay out of this file — they are harness-sensitive (the mutation sweep is
/// where their determinism gets tested), so the io-number spellings live in the unit
/// arm matrix `parse/group_block/tail/tests.rs`.
#[test]
fn a_here_doc_or_here_string_after_the_group_closer_runs_the_group() {
    for (script, want) in [
        ("{ cat; } <<T\nbody\nT", "body\n"),
        ("{ cat; } << T\nbody\nT", "body\n"),
        ("{ cat; } <<-T\n\tbody\n\tT", "body\n"),
        ("{ cat; } <<<hi", "hi\n"),
        (r#"{ cat; } <<<"hi""#, "hi\n"),
        ("{ cat; } 0<<<hi", "hi\n"),
        ("{ cat; } <<T; echo tail\nbody\nT", "body\ntail\n"),
        ("{ cat; } <<T; cat <<U\nbT\nT\nbU\nU", "bT\nbU\n"),
        ("{ cat; } <<T; { cat; } <<U\nbT\nT\nbU\nU", "bT\nbU\n"),
        ("{ cat <<T; } <<EOF\nbT\nT\nbEOF\nEOF", "bT\n"),
        ("{ cat; } <<T\n}\nT", "}\n"),
        ("for x in a; do { cat; } <<T; done\nbody\nT", "body\n"),
    ] {
        let (out, err, rc) = run(script);
        assert_eq!(
            (out.as_str(), rc),
            (want, 0),
            "script={script:?} stderr={err}"
        );
    }

    // Source order of the two redirects is observable either way: the file gets the
    // body, and the group's own stdout is the redirect's.
    for script in ["{ cat; } <<T > {f}\nbody\nT", "{ cat; } > {f} <<T\nbody\nT"] {
        let (f, _scratch) = temp_path("tail_body");
        let (out, err, rc) = run(&script.replace("{f}", &f));
        assert_eq!(
            (out.as_str(), rc),
            ("", 0),
            "script={script:?} stderr={err}"
        );
        assert_eq!(body(&f), "body\n", "{script}");
    }

    // A `<<` glued inside the closer's word opens no word, so the byte scan counts no
    // operator and the tail's **word** arm reports — the row the unit pin
    // `parse/group_block/tail/tests.rs` keeps. bash 5.3.20 prints `a` at rc 0 (the
    // keyword block's glued twin is `tests/block_redirect.rs`).
    let (out, err, rc) = run("{ echo a; }<<T\nbody\nT");
    assert_eq!((out.as_str(), rc), ("", 1), "bash: `a` at rc 0");
    assert!(err.contains("group: unexpected word after '}'"), "{err}");

    // The rc-1-vs-2 family (the house parse-error convention), the unit rows'
    // integration twins: a word behind the tail operator, then an operator with no
    // delimiter word. bash stops on the whole construct at rc 2.
    let (out, err, rc) = run("{ cat; } <<T x\nbody\nT");
    assert_eq!((out.as_str(), rc), ("", 1), "bash: rc 2");
    assert!(err.contains("group: unexpected word after '}'"), "{err}");
    let (out, err, rc) = run("{ cat; } <<");
    assert_eq!((out.as_str(), rc), ("", 1), "bash: rc 2");
    assert!(err.contains("invalid redirect syntax"), "{err}");

    // Task #364's rule at this granularity, accepted: an operator whose delimiter line
    // never arrived is accepted with the empty claim it covers, at rc 0 — but fdshell
    // warns **twice** where bash warns once, the warning-**count** family #364 owns (the
    // keyword-block twin `while :; do cat; break; done <<T` warns twice for the same
    // reason).
    let (out, err, rc) = run("{ cat; } <<T");
    assert_eq!((out.as_str(), rc), ("", 0), "bash agrees: stdout and rc");
    assert_eq!(
        err.matches("here-doc delimited by end-of-file").count(),
        2,
        "bash warns once: stderr={err}"
    );
}

/// The `&>` family written after the group's closing brace (task **#409**): the
/// family's redirect arms are the one parser the simple-command collector and the
/// keyword block's tail also drive, so `{ …; } &> f` files **both** streams through
/// the one open and the shell's own fds are back at the group's end (`echo tail`
/// prints). Every value below is bash 5.3.9's own output for the same script,
/// measured 2026-11-03 on this build; the rows that are **not** parity name their
/// owner. The bare `&` on the closer is the group's background flag since task
/// **#188** (`the_bare_ampersand_on_the_group_closer_runs_the_group_as_a_background_job`);
/// `&&` and the `<<EOF` bails stay their owners' (see
/// `ampersand_does_not_loosen_the_group_closer_rule`); the unit rows naming
/// `extra_to` are `parse/group_block/tail/tests.rs`.
#[test]
fn the_combined_redirect_family_on_the_group_closer() {
    for (script, want_file) in [
        ("{ echo g; } &> {f}; echo tail", "g\n"),
        ("{ echo g; echo e >&2; } &> {f}; echo tail", "g\ne\n"),
        ("{ echo g; echo e >&2; } &>> {f}; echo tail", "g\ne\n"),
        ("{ echo g; echo e >&2; }&>{f}; echo tail", "g\ne\n"),
    ] {
        let (f, _scratch) = temp_path("fam");
        let (out, err, rc) = run(&script.replace("{f}", &f));
        assert_eq!((out.as_str(), rc), ("tail\n", 0), "stderr={err}");
        assert_eq!(body(&f), want_file, "{script}");
    }

    // The source order of two redirects is observable either way: the bare operator
    // consumes its operand token, so both spellings apply in the order they were
    // written (POSIX #2.5, `bg_redirect::insert_redirect`).
    for (script, want_f, want_g) in [
        (
            "{ echo g; echo e >&2; } &> {f} 2> {g}; echo tail",
            "g\n",
            "e\n",
        ),
        (
            "{ echo g; echo e >&2; } 2> {g} &> {f}; echo tail",
            "g\ne\n",
            "",
        ),
    ] {
        let (f, _scratch) = temp_path("fam_f");
        let (g, _scratch2) = temp_path("fam_g");
        let script = script.replace("{f}", &f).replace("{g}", &g);
        let (out, err, rc) = run(&script);
        assert_eq!((out.as_str(), rc), ("tail\n", 0), "{script}: stderr={err}");
        assert_eq!(body(&f), want_f, "{script}");
        assert_eq!(body(&g), want_g, "{script}");
    }

    // The shapes that stay reports — the family's pidvar half (bash rejects it
    // behind a `}`; the pidvar is a simple-command position) and the
    // rc-1-vs-2 pair (no operand, a word behind the operator).
    for (script, want_err) in [
        (
            "{ echo g; } &>&job; echo tail",
            "unexpected character in this context",
        ),
        (
            "{ echo g; } &>|&job; echo tail",
            "unexpected character in this context",
        ),
        ("{ echo g; } &>|f; echo tail", "invalid redirect syntax"),
        ("{ echo g; } &> ; echo tail", "invalid redirect syntax"),
        (
            "{ echo g; } &> f x; echo tail",
            "group: unexpected word after '}'",
        ),
    ] {
        let (out, err, rc) = run(script);
        assert_eq!((out.as_str(), rc), ("", 1), "bash rc 2; {script}: {err}");
        assert!(err.contains(want_err), "{script}: {err}");
    }

    // The `%var` target is the documented fd-variable divergence
    // (POSIX_COMPATIBILITY, ">`%var` and `&>%var` redirect to the descriptor"):
    // the lookup runs, `%v` is unbound, the failing open converts to a command
    // failure (task #179) so `tail` prints at rc 0 like bash, and no file named
    // `%v` is created — bash writes that file.
    let (out, err, rc) = run("{ echo g; } &>%v; echo tail");
    assert_eq!(
        (out.as_str(), rc),
        ("tail\n", 0),
        "bash writes the file named %v: {err}"
    );
    assert!(err.contains("fd variable 'v' is not set"), "{err}");
}

/// bash requires the `;` before `}`, an empty group is a syntax error, and a word
/// after the closing brace is not part of the group. Task #189 moved the first
/// row's message: the group's closer is a **keyword**, so the `}` of `{ echo a }`
/// is an argument and the group is left unclosed. Task #193 moves it one layer
/// down: the byte-level brace counter counts a brace only in command position, so
/// the argument `}` never closes the body and the **scan** layer reports the
/// unclosed group (`script/unclosed.rs`) — still rc 1, and closer to bash's own
/// rc 2 `syntax error: unexpected end of file from '{' command`.
#[test]
fn malformed_groups_are_parse_errors() {
    let (out, err, rc) = run("{ echo a }");
    assert_eq!((out.as_str(), rc), ("", 1));
    assert!(err.contains("'{' is missing its closing '}'"), "{err}");
    let (out, err, rc) = run("{ }");
    assert_eq!((out.as_str(), rc), ("", 1));
    assert!(err.contains("group is empty"), "{err}");
    let (out, err, rc) = run("{ echo a; } echo b");
    assert_eq!((out.as_str(), rc), ("", 1));
    assert!(err.contains("unexpected word after '}'"), "{err}");
}

/// An unclosed group reaches the end of input: the script-level parse error,
/// not a command named `{`.
#[test]
fn unclosed_group_is_a_parse_error() {
    let (out, err, rc) = run("{ echo a");
    assert_eq!((out.as_str(), rc), ("", 1));
    assert!(err.contains("parse error"), "{err}");
}

/// Task #401: the tail group's unclosedness rides on the closed group's span for
/// the **REPL** only — the script runner is inert to it and keeps the documented
/// run-what-it-can-then-report divergence: `echo a` prints and the missing closer
/// reports rc 1, where bash parses first, runs nothing and exits 2. With the
/// closer written, the shape runs whole and bash agrees (rc 0).
#[test]
fn the_tail_group_flag_is_inert_for_the_runner() {
    let (out, err, rc) = run("{ echo a; } && { echo b");
    assert_eq!((out.as_str(), rc), ("a\n", 1));
    assert!(err.contains("group is missing a closing brace"), "{err}");
    let (out, err, rc) = run("{ echo a; } && { echo b\n}");
    assert_eq!((out.as_str(), err.as_str(), rc), ("a\nb\n", "", 0));
}

/// A body command that writes to stderr lands its message in the group's `2>`
/// file, and the process's own stderr stays clean.
#[test]
fn body_stderr_goes_to_the_group_file() {
    let (f, _sf) = temp_path("body_err");
    let (out, err, rc) = run(&format!("{{ cat missing; }} 2>{f}"));
    assert_eq!((out.as_str(), err.as_str(), rc), ("", "", 1));
    assert!(
        body(&f).contains("cat: missing"),
        "the message is in the file"
    );
}

/// `break` in the group body breaks the enclosing loop, and the shell continues
/// after the loop (the group is not the loop boundary).
#[test]
fn break_in_the_group_body_breaks_the_loop() {
    let (out, err, rc) = run("while :; do { break; }; done; echo after");
    assert_eq!((out.as_str(), err.as_str(), rc), ("after\n", "", 0));
}

/// A nested group in a function body runs in the shell at call time.
#[test]
fn nested_group_in_a_function_body() {
    let (out, err, rc) = run("f() { { echo nested; }; }; f");
    assert_eq!((out.as_str(), err.as_str(), rc), ("nested\n", "", 0));
}

/// `||` after the group: the group's failing status selects the right part.
#[test]
fn or_after_the_group() {
    let (out, err, rc) = run("{ false; } || echo c");
    assert_eq!((out.as_str(), err.as_str(), rc), ("c\n", "", 0));
}

/// The glued `}>out` form writes the group's output to the file — and so does a
/// glued `>` with a **quoted** operand (task #413): bash splits the word at the
/// operator byte, and the brace word keeps its keyword.
#[test]
fn glued_redirect_after_the_brace_writes_the_file() {
    let (a, _sa) = temp_path("glued");
    let (out, err, rc) = run(&format!("{{ echo a; }}>{a}"));
    assert_eq!((out.as_str(), err.as_str(), rc), ("", "", 0));
    assert_eq!(body(&a), "a\n");
    let (q, _sq) = temp_path("glued-quoted");
    let (out, err, rc) = run(&format!("{{ echo a; }}>\"{q}\""));
    assert_eq!((out.as_str(), err.as_str(), rc), ("", "", 0), "{err}");
    assert_eq!(body(&q), "a\n");
}

/// Task #819: a pair glued to the closing brace is no word byte, so
/// `{ echo a; }\<newline>` runs the group (measured bash parity).
#[test]
fn a_pair_glued_to_the_closing_brace_runs_the_group() {
    let (out, err, rc) = run("{ echo a; }\\\n");
    assert_eq!((out.as_str(), rc), ("a\n", 0), "{err}");
    let (a, _sa) = temp_path("pair-glued");
    let mut script = String::from("{ echo a; }\\");
    script.push('\n');
    script.push_str(&format!(">{a}"));
    let (out, err, rc) = run(&script);
    assert_eq!((out.as_str(), rc), ("", 0), "{err}");
    assert_eq!(body(&a), "a\n");
}

/// A brace-shaped word at top level stays a word: `echo {}` prints the braces
/// (brace expansion leaves `{}` literal), as bash prints `{}`.
#[test]
fn brace_shaped_words_at_top_level_are_data() {
    let (out, err, rc) = run("echo {} ; echo { ; echo }");
    assert_eq!((out.as_str(), err.as_str(), rc), ("{}\n{\n}\n", "", 0));
}

/// The lone-closer family, decided by task #467: a `}` word in **command
/// position** that closes no open group is what bash refuses (measured 2026-11-07:
/// bash 5.3.9 rc 2, syntax error, nothing run on every row), and task #436's
/// preflight reports it at the house rc 1 with the standard message and
/// `Suggestion` — nothing runs. The assignment prefix is incidental (bash's rule
/// is the lone closer, not the prefix: `A=1 fi`-shaped prefixes stay command
/// words, pinned in `tests/env_assign.rs`); glued opener words keep their own
/// recognition (`glued_brace_stays_a_command_word`), and the argument-position
/// and claimed-span rows above keep theirs.
#[test]
fn a_lone_brace_closer_reports_like_the_other_closers() {
    for script in [
        "}",
        "};",
        "} && echo b",
        "} echo b",
        "time }",
        "echo a; }",
        "echo a; echo b; }",
        "echo a{ b; }",
        "{echo hi; }",
        "f(){ echo in; }; f; echo a; }",
    ] {
        let (out, err, rc) = run(script);
        assert_eq!(
            (out.as_str(), rc),
            ("", 1),
            "bash rc 2, nothing run: {script}: stderr={err}"
        );
        assert!(
            err.contains("stray '}' — it closes no open block"),
            "script={script}: stderr={err}"
        );
        assert!(err.contains("Suggestion"), "script={script}: stderr={err}");
    }
}

/// A literal brace **argument** inside a block body prints the brace, as bash
/// does. Task #309's pairing removed the accepted divergence this pin carried:
/// the body scan is seeded with the **enclosing** block's closer, and a brace
/// word is a closer of a *brace* block only, so a literal `}` in an `if`/`while`
/// body is data — the body runs to its end and the row is bash's rc 0 (on
/// `master` the `}` counted as the block depth, **was** the closer, and the
/// closer rule of task #301 rejected the closer glued behind an argument word:
/// rc 1 `expected ';' before 'fi'`).
///
/// **Task #189 closes the rest of it** (POSIX #1.2): the brace word is gated by
/// the same clause rule as every other keyword, so a `{`/`}` in argument position
/// is word data and never moves the depth. The rows below are measured against
/// bash 5.3.20; the nested-group rows keep their own answers because a
/// command-position brace still opens.
///
/// **Task #193 reaches the byte-level counter**: `brace/block.rs::scan_brace_block`
/// counted every bare brace byte whatever the place, so an argument brace inside a
/// **group** or a definer body moved the depth and the block closed at the wrong
/// brace. The counter now reads the same clause rule
/// (`segment/group/depth.rs`), so those rows are bash's rc 0 too.
#[test]
fn literal_brace_argument_in_a_block_body() {
    let (out, err, rc) = run("if true; then echo {; fi");
    assert_eq!((out.as_str(), err.as_str(), rc), ("{\n", "", 0));
    let (out, err, rc) = run("if true; then echo }; fi");
    assert_eq!((out.as_str(), err.as_str(), rc), ("}\n", "", 0));
    let (out, err, rc) = run("while :; do echo }; break; done; echo after");
    assert_eq!((out.as_str(), err.as_str(), rc), ("}\nafter\n", "", 0));
    let (out, err, rc) = run("case x in x) echo {;; esac");
    assert_eq!((out.as_str(), err.as_str(), rc), ("{\n", "", 0));
    // The rows task #189 fixes: an argument brace behind a multi-word argument,
    // and a comment-terminated body line (the tokenizer emits the separator its
    // newline earned).
    let (out, err, rc) = run("if true; then echo { x; fi");
    assert_eq!((out.as_str(), err.as_str(), rc), ("{ x\n", "", 0));
    let (out, err, rc) = run("for i in a; do echo }; done");
    assert_eq!((out.as_str(), err.as_str(), rc), ("}\n", "", 0));
    let (out, err, rc) = run("{ echo a # c\n}");
    assert_eq!((out.as_str(), err.as_str(), rc), ("a\n", "", 0));
    // The rows task #193 fixes: the same argument brace inside a **group** body
    // and a definer body, where the byte counter used to count it.
    let (out, err, rc) = run("{ echo x{; }");
    assert_eq!((out.as_str(), err.as_str(), rc), ("x{\n", "", 0));
    let (out, err, rc) = run("{ echo }; echo b; }");
    assert_eq!((out.as_str(), err.as_str(), rc), ("}\nb\n", "", 0));
    let (out, err, rc) = run("{ echo {; }");
    assert_eq!((out.as_str(), err.as_str(), rc), ("{\n", "", 0));
    let (out, err, rc) = run("{ echo { && echo b; }");
    assert_eq!((out.as_str(), err.as_str(), rc), ("{\nb\n", "", 0));
    let (out, err, rc) = run("{ echo } && echo b; }");
    assert_eq!((out.as_str(), err.as_str(), rc), ("}\nb\n", "", 0));
    let (out, err, rc) = run("f() { echo {; }; f");
    assert_eq!((out.as_str(), err.as_str(), rc), ("{\n", "", 0));
    // The nested group keeps opening: a command-position brace is a clause start.
    let (out, err, rc) = run("if true; then { echo a; }; fi");
    assert_eq!((out.as_str(), err.as_str(), rc), ("a\n", "", 0));
    // The definition carve-out: a keyword-form definer body brace sits in
    // argument position, and the definer head claims it.
    let (out, err, rc) = run("function f { echo a; }; f");
    assert_eq!((out.as_str(), err.as_str(), rc), ("a\n", "", 0));
    let (out, err, rc) = run("function f { function g { echo inner; }; g; }; f");
    assert_eq!((out.as_str(), err.as_str(), rc), ("inner\n", "", 0));
    let (out, err, rc) = run("f() { function g { echo inner; }; g; }; f");
    assert_eq!((out.as_str(), err.as_str(), rc), ("inner\n", "", 0));
}

/// `wait` at the end of a line absorbs the group on the next line as an
/// event-case body, so the group never runs: rc 1 parse error, where bash prints
/// `a` (accepted divergence, pinned).
#[test]
fn wait_line_absorbs_the_next_line_group() {
    let (out, err, rc) = run("wait\n{ echo a; }");
    assert_eq!((out.as_str(), rc), ("", 1));
    assert!(err.contains("parse error"), "{err}");
}

/// A brace in an argument position, and a `}` that closes nothing, leave the
/// cond-list group depth at 0, so `&&` / `||` split the line as bash and `master`
/// do — the operator is never swallowed into the command's arguments. Every case
/// is measured against bash.
#[test]
fn argument_position_braces_do_not_swallow_the_cond_operators() {
    let (out, err, rc) = run("echo { && echo b");
    assert_eq!((out.as_str(), err.as_str(), rc), ("{\nb\n", "", 0));
    let (out, err, rc) = run("echo x} && echo y");
    assert_eq!((out.as_str(), err.as_str(), rc), ("x}\ny\n", "", 0));
    let (out, _, rc) = run("echo {a,b} && echo ok");
    assert_eq!((out.as_str(), rc), ("a b\nok\n", 0));
    let (out, _, rc) = run("echo {1..3} && echo ok");
    assert_eq!((out.as_str(), rc), ("1 2 3\nok\n", 0));
    let (out, _, rc) = run("echo x{ && echo y");
    assert_eq!((out.as_str(), rc), ("x{\ny\n", 0));
    let (out, _, rc) = run("echo -n x{ && echo y");
    assert_eq!((out.as_str(), rc), ("x{y\n", 0));
    let (out, _, rc) = run("echo -n x} && echo y");
    assert_eq!((out.as_str(), rc), ("x}y\n", 0));
    // `||` short-circuits on the successful part, so only `{` is printed.
    let (out, err, rc) = run("echo { || echo b");
    assert_eq!((out.as_str(), err.as_str(), rc), ("{\n", "", 0));
    let (out, _, rc) = run("x=1; echo { && echo $x");
    assert_eq!((out.as_str(), rc), ("{\n1\n", 0));
}

/// `&&` / `||` inside a group body is the body's own cond list: the group's span
/// keeps the operator inside, so the split is the operator after the closing
/// brace, and a trailing redirect on a nested group stays with that group.
#[test]
fn cond_operator_inside_the_group_body_is_the_bodys() {
    let (out, err, rc) = run("{ echo a && echo b; }");
    assert_eq!((out.as_str(), err.as_str(), rc), ("a\nb\n", "", 0));
    let (out, _, rc) = run("{ echo a && false; echo c; }");
    assert_eq!((out.as_str(), rc), ("a\nc\n", 0));
    let (a, _sa) = temp_path("nested_and");
    let (out, _, rc) = run(&format!("{{ echo a; }} && {{ echo b; }}>{a}; echo c"));
    assert_eq!((out.as_str(), rc), ("a\nc\n", 0));
    assert_eq!(body(&a), "b\n");
    let (out, _, rc) = run("{ echo a; } && { echo b; } && echo c");
    assert_eq!((out.as_str(), rc), ("a\nb\nc\n", 0));
    let (f, _sf) = temp_path("tail_and");
    let (out, _, rc) = run(&format!("{{ echo a; }}>{f} && echo b"));
    assert_eq!((out.as_str(), rc), ("b\n", 0));
    assert_eq!(body(&f), "a\n");
}

/// The group opener needs a word start, so a quoted brace, a brace inside
/// `$( … )`, a brace glued to a word, and a brace inside a backtick body are all
/// word data and never open a group.
#[test]
fn group_opener_needs_a_word_start() {
    let (out, err, rc) = run("echo \"{ echo a; }\" && echo b");
    assert_eq!(
        (out.as_str(), err.as_str(), rc),
        ("{ echo a; }\nb\n", "", 0)
    );
    // The group inside `$( … )` is the substitution's own body; `&& echo c` is
    // text inside the double quotes, so bash and fdshell print the same line.
    let (out, _, rc) = run("echo \"$( { echo a; echo b; } ) && echo c\"");
    assert_eq!((out.as_str(), rc), ("a\nb && echo c\n", 0));
    // A brace glued to a word is that word's data (the recognition stands); the
    // `}` after `;` is the lone closer of task #467's rule — bash 5.3.9 rc 2,
    // nothing run (measured 2026-11-07), so the stray report answers at the
    // house rc 1 and `a{ b` never prints.
    let (out, err, rc) = run("echo a{ b; }");
    assert_eq!((out.as_str(), rc), ("", 1));
    assert!(err.contains("stray '}' — it closes no open block"), "{err}");
    // A brace inside a backtick body is data for this shell's scan: the region
    // is one word, the brace never opens a *parent* group and `&& echo c` stays
    // outside it. The body is the child's own text, so the child runs the group
    // (task #216; measured against `bash -c` 5.3.9: `a`, `b`, `c`).
    let (out, _, rc) = run("echo `{ echo a; echo b; }` && echo c");
    assert_eq!((out.as_str(), rc), ("a b\nc\n", 0));
}

/// A function name that is also a block keyword wins the scan: `if()` / `case()`
/// are function definitions, and the bare keyword after `;` is a command (both
/// rc 1, as `master` and bash agree, bash rc 2).
#[test]
fn function_def_beats_the_block_keyword() {
    let (out, err, rc) = run("if() { echo iffunc; }; if");
    assert_eq!((out.as_str(), rc), ("", 1));
    assert!(err.contains("parse error"), "{err}");
    let (out, err, rc) = run("case() { echo casefunc; }; case");
    assert_eq!((out.as_str(), rc), ("", 1));
    assert!(err.contains("parse error"), "{err}");
}

/// The same family for the other keyword names (task **#396**): the `(` ends a
/// keyword word, so `done()`/`fi()`/`in()`/`then()` are no longer definer words
/// — `master` defined the function and ran it (`d`, `e`, `f`, `g`, rc 0) — and
/// every row now reports the keyword word not found at rc 1. bash rejects the
/// whole shape with a syntax error rc 2, so the
/// recognition (not the definer) is what the boundary rule decides; the
/// glued-`(` definer token of a **non**-keyword name (`f'oo'()`,
/// `function 'f'`) is untouched, as the pins of that rule insist.
#[test]
fn a_keyword_named_definer_stops_being_a_definer() {
    // Task #436 moves the two closer-named rows: the definer word is a closing
    // keyword with nothing open, so the preflight names it — bash rc 2 with a
    // syntax error, fdshell rc 1 (and the message now *is* the recognition the
    // test's name claims). The non-closer names keep their lookup message.
    for (script, msg) in [
        (
            "done() { echo d; }; done",
            "stray 'done' — it closes no open block",
        ),
        (
            "fi() { echo e; }; fi",
            "stray 'fi' — it closes no open block",
        ),
        ("in() { echo f; }; in", "\"in\" not found"),
        ("then() { echo g; }; then", "\"then\" not found"),
    ] {
        let (out, err, rc) = run(script);
        assert_eq!((out.as_str(), rc), ("", 1), "{script}: {err}");
        assert!(err.contains(msg), "{script}: {err}");
    }
}

/// `fdshell` has no bad-substitution diagnostic: `${{a}` expands to an empty
/// word, so the line prints an empty line then `b` rc 0 where bash reports
/// `bad substitution` rc 1 (accepted divergence; `master` agrees).
#[test]
fn bad_substitution_has_no_diagnostic() {
    let (out, err, rc) = run("echo ${{a} && echo b");
    assert_eq!((out.as_str(), err.as_str(), rc), ("\nb\n", "", 0));
}

/// Nesting is capped at 100 groups per construct: 100 nested groups run, 101
/// report `nesting too deep` with rc 1, as the other nested constructs do.
#[test]
fn nesting_cap_applies_to_groups() {
    let open = "{ ";
    let close = "; }";
    let ok = format!("{}echo deep{}", open.repeat(100), close.repeat(100));
    let (out, err, rc) = run(&ok);
    assert_eq!((out.as_str(), err.as_str(), rc), ("deep\n", "", 0));
    let deep = format!("{}echo deep{}", open.repeat(101), close.repeat(101));
    let (out, err, rc) = run(&deep);
    assert_eq!((out.as_str(), rc), ("", 1));
    assert!(err.contains("nesting too deep"), "{err}");
}

/// A group opener after `&&` inside a command substitution must not truncate the
/// statement flushed before it: the substitution's inner text starts with a
/// space, so the run's offset has to skip that whitespace. Pins the offset fix;
/// output matches bash.
#[test]
fn substitution_group_after_operator_keeps_the_run_before_it() {
    let (out, err, rc) = run("echo \"$( echo inner && { echo g; } )\"");
    assert_eq!((out.as_str(), err.as_str(), rc), ("inner\ng\n", "", 0));
}

/// The same truncation after a separator: `inner` survives whole and the group
/// runs, so three lines print (the run cut at the trailing `&` parses as a
/// statement ending in `&` — an error).
#[test]
fn separator_before_the_group_keeps_the_run_offset() {
    let (out, err, rc) = run("echo a;  echo inner && { echo g; }");
    assert_eq!((out.as_str(), err.as_str(), rc), ("a\ninner\ng\n", "", 0));
}

/// A group is a cond part, so the `&&` / `||` short-circuit applies to it: a
/// failing left side skips the group, a failing left side before `||` runs it.
#[test]
fn group_part_respects_the_cond_short_circuit() {
    let (out, err, rc) = run("false && { echo g; }");
    assert_eq!((out.as_str(), err.as_str(), rc), ("", "", 1));
    let (out, err, rc) = run("true && { echo g; }");
    assert_eq!((out.as_str(), err.as_str(), rc), ("g\n", "", 0));
    let (out, err, rc) = run("false || { echo g; } && echo d");
    assert_eq!((out.as_str(), err.as_str(), rc), ("g\nd\n", "", 0));
}

/// The group depth in the cond-boundary scan must stay **positive** across a
/// nested open, because the `max(0)` clamp is applied per closer, not to the
/// running total: an open that `-= 1` runs negative, and the next closer resets
/// it to `0` while the true counter is still positive. That divergence is only
/// observable on the *counted-open, counted-open, closer, then operator*
/// sequence, so the split must land on the operator after the outer `}`. `&&`
/// runs every part; `||` short-circuits after `echo a` succeeds, so only `a`
/// prints. Both are measured against bash 5.3.9 and kill the `+=`→`-=` mutant
/// on `cond/boundary.rs:30` (the mutant splits at the inner `&&`/`||` and
/// reports `group is missing a closing brace` rc 1).
#[test]
fn nested_group_at_a_cond_part_start_keeps_the_body_depth() {
    let (out, err, rc) = run("{ echo a && { echo b; } && echo c; } && echo d");
    assert_eq!((out.as_str(), err.as_str(), rc), ("a\nb\nc\nd\n", "", 0));
    let (out, err, rc) = run("{ echo a || { echo b; } || echo c; } || echo d");
    assert_eq!((out.as_str(), err.as_str(), rc), ("a\n", "", 0));
}

/// **Task #193**, the cond-walk twin of
/// [`nested_group_at_a_cond_part_start_keeps_the_body_depth`]: a nested group
/// written at the group or definer **body start** saw the enclosing `{` inside its
/// own run, so the run rule answered "not a clause" and the opener never counted.
/// The depth then went to 0 at the inner `}` and the `&&` behind it split the
/// line, so the first part was an unclosed group. A counted opener now restarts
/// the run, so the nested group is a run start and counts. Every row is measured
/// against bash 5.3.20 (rc 0, printing `a` and `b`); on `master` all three were
/// rc 1 `group is missing a closing brace`.
#[test]
fn nested_group_at_the_body_start_keeps_the_depth() {
    let (out, err, rc) = run("{ { echo a; } && { echo b; }; }");
    assert_eq!((out.as_str(), err.as_str(), rc), ("a\nb\n", "", 0));
    let (out, err, rc) = run("{ { echo a; } && echo b; }");
    assert_eq!((out.as_str(), err.as_str(), rc), ("a\nb\n", "", 0));
    let (out, err, rc) = run("f() { { echo a; } && echo b; }; f");
    assert_eq!((out.as_str(), err.as_str(), rc), ("a\nb\n", "", 0));
}

/// **Task #193**, the clause rows of the byte counter's gate: a brace written
/// behind a clause keyword **inside** a group body counts, because the walk
/// restarts the run at every `;`/newline and the tail there *is* the keyword —
/// `then`/`else`/`do` open a body, `elif` a fresh clause. The whole tail is read
/// rather than its last word, so `echo then {` keeps its brace as argument data
/// while these do count. Every row is measured against bash 5.3.20 (rc 0).
#[test]
fn a_group_behind_a_clause_keyword_counts() {
    let (out, err, rc) = run("{ if :; then { echo a; }; fi; }");
    assert_eq!((out.as_str(), err.as_str(), rc), ("a\n", "", 0));
    let (out, err, rc) = run("{ if :; then { :; } fi; }");
    assert_eq!((out.as_str(), err.as_str(), rc), ("", "", 0));
    let (out, err, rc) = run("{ while false; do { echo a; } done; }");
    assert_eq!((out.as_str(), err.as_str(), rc), ("", "", 0));
    let (out, err, rc) = run("{ if :; then { echo a; }; elif :; then { echo b; }; fi; }");
    assert_eq!((out.as_str(), err.as_str(), rc), ("a\n", "", 0));
    let (out, err, rc) = run("{ for i in 1; do { echo a; } done; }");
    assert_eq!((out.as_str(), err.as_str(), rc), ("a\n", "", 0));
}

/// **Task #803**, the condition-opener twin of
/// [`a_group_behind_a_clause_keyword_counts`]: the clause keyword set gains the
/// condition-taking openers (`if`/`while`/`until`, LESSONS: "A word-list rule
/// lives at **two granularities**" — the set feeds the place machine and the
/// byte counter alike), so a compound written **as a block's condition** is
/// transparent to the byte counter's clause rule and the parse layer owns the
/// condition. Every row is measured against bash 5.3.20; on `master` the group
/// rows below were rc 1 stray reports (stray `fi`/`done`/`}`).
#[test]
fn a_group_behind_a_condition_opener_counts() {
    // The acceptance row and its while/until twins.
    let (out, err, rc) = run("{ if { echo y; }; then echo z; fi; }");
    assert_eq!((out.as_str(), err.as_str(), rc), ("y\nz\n", "", 0));
    let (out, err, rc) = run("{ while { echo y; break; }; do :; done; }");
    assert_eq!((out.as_str(), err.as_str(), rc), ("y\n", "", 0));
    let (out, err, rc) = run("{ until { echo y; }; do break; done; }");
    assert_eq!((out.as_str(), err.as_str(), rc), ("y\n", "", 0));
    // The cond-operator shapes: the group is a list part, and its span still
    // reaches the real closer.
    let (out, err, rc) = run("{ if { echo y; }; then echo z; fi; } && echo after");
    assert_eq!((out.as_str(), err.as_str(), rc), ("y\nz\nafter\n", "", 0));
    let (out, err, rc) = run("{ if { echo y; }; then echo z; fi; } || echo after");
    assert_eq!((out.as_str(), err.as_str(), rc), ("y\nz\n", "", 0));
    let (out, err, rc) = run("echo a && { if { echo b; }; then echo c; fi; }");
    assert_eq!((out.as_str(), err.as_str(), rc), ("a\nb\nc\n", "", 0));
    let (out, err, rc) = run("true && { if { echo y; }; then echo z; fi; }");
    assert_eq!((out.as_str(), err.as_str(), rc), ("y\nz\n", "", 0));
    // `time` stats ride stderr in both shells: pin stdout + rc.
    let (out, _err, rc) = run("{ if time { echo y; }; then echo z; fi; }");
    assert_eq!((out.as_str(), rc), ("y\nz\n", 0));
    // The group written as the *then* arm's body too.
    let (out, err, rc) = run("{ if { echo y; }; then { echo z; }; fi; }");
    assert_eq!((out.as_str(), err.as_str(), rc), ("y\nz\n", "", 0));
    // The subshell twin — green before the fix (#751's token-layer scan), the
    // regression pin that the clause-set join does not move it.
    let (out, err, rc) = run("( if ( true ); then echo y; fi )");
    assert_eq!((out.as_str(), err.as_str(), rc), ("y\n", "", 0));
    // The top-level guards: the block claims the line, the parse layer has
    // always owned the condition.
    let (out, err, rc) = run("if ( true ); then echo y; fi");
    assert_eq!((out.as_str(), err.as_str(), rc), ("y\n", "", 0));
    let (out, err, rc) = run("while ( false ); do echo y; done");
    assert_eq!((out.as_str(), err.as_str(), rc), ("", "", 0));
    let (out, err, rc) = run("if { echo y; }; then echo z; fi");
    assert_eq!((out.as_str(), err.as_str(), rc), ("y\nz\n", "", 0));
    let (out, err, rc) = run("while { echo y; }; do break; done");
    assert_eq!((out.as_str(), err.as_str(), rc), ("y\n", "", 0));
    let (out, err, rc) = run("until { echo y; }; do break; done");
    assert_eq!((out.as_str(), err.as_str(), rc), ("y\n", "", 0));
    // The opener as word data, and the two distinct rules the set must not
    // reach: the arith-`for` head and the definer.
    let (out, err, rc) = run("echo if");
    assert_eq!((out.as_str(), err.as_str(), rc), ("if\n", "", 0));
    let (out, err, rc) = run("for ((i=0;i<2;i++)) { echo x; }");
    assert_eq!((out.as_str(), err.as_str(), rc), ("x\nx\n", "", 0));
    let (out, err, rc) = run("f() { echo d; }; f");
    assert_eq!((out.as_str(), err.as_str(), rc), ("d\n", "", 0));
    let (out, err, rc) = run("echo then {");
    assert_eq!((out.as_str(), err.as_str(), rc), ("then {\n", "", 0));
    let (out, err, rc) = run("echo if {");
    assert_eq!((out.as_str(), err.as_str(), rc), ("if {\n", "", 0));
    // The closer-side edge the join shifts (`closes` reads the same set): the
    // span is now claimed, so the group parse answers instead of the unclosed
    // report — bash rejects the line too (rc 2), fdshell keeps its rc 1.
    let (out, err, rc) = run("{ if }");
    assert_eq!((out.as_str(), rc), ("", 1), "{err}");
    assert!(err.contains("group is missing a closing brace"), "{err}");
}

/// **Task #858**, the cond-operator twin of
/// [`a_group_behind_a_condition_opener_counts`]: a condition opener behind a
/// cond operator puts the brace in command position, so the brace counter's
/// clause rule reads the post-operator segment (`true && if { …; }`) as a
/// clause. Every row is measured against bash 5.3.20; on `master` the `if`
/// rows were rc 1 stray reports (stray `fi`).
#[test]
fn a_group_behind_a_cond_operator_condition_opener_counts() {
    // The acceptance rows.
    let (out, err, rc) = run("{ true && if { echo y; }; then echo z; fi; }");
    assert_eq!((out.as_str(), err.as_str(), rc), ("y\nz\n", "", 0));
    let (out, err, rc) = run("{ true || if { echo y; }; then echo z; fi; }");
    assert_eq!((out.as_str(), err.as_str(), rc), ("", "", 0));
    // `x` is not found and the `&&` chain stops: the line **parses** (bash
    // gives rc 127 here; fdshell maps not-found to rc 1, as for a bare `x`),
    // with no stray-'fi' parse error.
    let (out, err, rc) = run("{ x && if { echo y; }; then echo z; fi; }");
    assert_eq!((out.as_str(), rc), ("", 1));
    assert!(err.contains("not found"), "{err}");
    assert!(!err.contains("stray"), "{err}");
    // The while/until twins (terminating conditions: `false` short-circuits
    // the `while`, a true condition skips the `until` body).
    let (out, err, rc) = run("{ false && while { echo y; }; do echo z; done; }");
    assert_eq!((out.as_str(), err.as_str(), rc), ("", "", 1));
    let (out, err, rc) = run("{ true || while { echo y; }; do echo z; done; }");
    assert_eq!((out.as_str(), err.as_str(), rc), ("", "", 0));
    let (out, err, rc) = run("{ true && until { true; }; do echo z; done; }");
    assert_eq!((out.as_str(), err.as_str(), rc), ("", "", 0));
    // Last operator wins on a chain: `a` fails, `b` fails, the `||` runs the `if`
    // (the `a` not-found error rides stderr, as in bash).
    let (out, err, rc) = run("{ a && b || if { echo y; }; then echo z; fi; }");
    assert_eq!((out.as_str(), rc), ("y\nz\n", 0));
    assert!(err.contains("not found"), "{err}");
    assert!(!err.contains("stray"), "{err}");
    // `time` stats ride stderr in both shells: pin stdout + rc.
    let (out, _err, rc) = run("{ true && time if { echo y; }; then echo z; fi; }");
    assert_eq!((out.as_str(), rc), ("y\nz\n", 0));
    // The opener as word data behind an operator, and the body keyword that is
    // not a bare opener: both stay word data, so bash rejects the lines
    // (rc 2) and fdshell answers rc 1 — the same shape as #803's `{ if }`.
    let (out, _err, rc) = run("{ true && echo if { echo y; } }");
    assert_eq!((out.as_str(), rc), ("", 1));
    let (out, _err, rc) = run("{ true && then { echo y; } }");
    assert_eq!((out.as_str(), rc), ("", 1));
    // The two distinct rules the post-operator arm must not subsume: the
    // arith-`for` head and the definer behind a cond operator.
    let (out, err, rc) = run("{ true && for ((i=0;i<2;i++)) { echo x; } }");
    assert_eq!((out.as_str(), err.as_str(), rc), ("x\nx\n", "", 0));
    let (out, err, rc) = run("{ true && f() { echo d; }; f; }");
    assert_eq!((out.as_str(), err.as_str(), rc), ("d\n", "", 0));
}

// Task #130: a quoted region is one unit inside a group and inside an `if`
// condition — its `;` and `&&` are region data, so the group's body and the
// condition stay intact.
#[test]
fn quoted_region_inside_groups_and_conditions() {
    let cases: &[(&str, &str)] = &[
        (
            r#"{ echo "$(echo "a; b")"; echo second; }"#,
            "a; b\nsecond\n",
        ),
        (
            r#"if echo "$(echo "a; b")"; then echo yes; fi"#,
            "a; b\nyes\n",
        ),
        (
            r#"if echo "${u:-"a && b"}"; then echo yes; fi"#,
            "a && b\nyes\n",
        ),
        (
            r#"{ echo "$(printf "x && y")"; } && echo after"#,
            "x && y\nafter\n",
        ),
        (r#"echo "$(echo "a; b")" > /dev/null; echo done"#, "done\n"),
    ];
    for (script, want) in cases {
        let (out, err, code) = run(script);
        assert_eq!(code, 0, "{script:?} must succeed, stderr={err}");
        assert_eq!(err, "", "{script:?} must report nothing, stderr={err}");
        assert_eq!(&out, want, "{script:?}");
    }
}

/// Task #235, the definer twin of
/// [`nested_group_at_a_cond_part_start_keeps_the_body_depth`]: the definer's
/// body brace is the outer counted open (`opens_group`'s definer arm), the
/// body's inner group is the second one, and the split that must not happen is
/// the `&&` between the inner `}` and `echo d`. The mutated `group_depth`
/// (opener `-=`) reaches 0 at that `&&` and reports a missing closing brace.
/// Measured against bash 5.3.9.
#[test]
fn definer_body_keeps_the_nested_group_depth() {
    let (out, err, rc) = run("f() { echo a; { echo b && echo c; } && echo d; }; f");
    assert_eq!((out.as_str(), err.as_str(), rc), ("a\nb\nc\nd\n", "", 0));
}

/// The plain `&` is a command-list terminator **inside the group's text** (task
/// #354): the single-line group whose `}` follows the `&` parses, and its body
/// statement runs as a background job — `wait` reaps it, and the body's file is
/// the pin, not stdout order (LESSONS).
#[test]
fn ampersand_in_the_group_body_is_a_background_job() {
    let (a, _sa) = temp_path("bg");
    let (out, err, rc) = run(&format!("{{ builtin echo hi >{a} & }}\nwait"));
    assert_eq!((out.as_str(), err.as_str(), rc), ("", "", 0), "{err}");
    assert_eq!(body(&a), "hi\n");
    // Two `&` in one body are two jobs.
    let (b, _sb) = temp_path("bg2");
    let (out, err, rc) = run(&format!(
        "{{ builtin echo a >{a} & builtin echo b >{b} & }}\nwait"
    ));
    assert_eq!((out.as_str(), err.as_str(), rc), ("", "", 0), "{err}");
    assert_eq!((body(&a), body(&b)), ("a\n".into(), "b\n".into()));
    // A group as a cond part: the same rule reaches the body.
    let (c, _sc) = temp_path("bg3");
    let (out, err, rc) = run(&format!("true && {{ builtin echo x >{c} & }}\nwait"));
    assert_eq!((out.as_str(), err.as_str(), rc), ("", "", 0), "{err}");
    assert_eq!(body(&c), "x\n");
}

/// The `&` does not loosen the closer rule: a word before `}` that is no
/// list terminator is still the pinned parse error, and the invalid splits
/// (`& &`, `& ;`, and the `& ;` forms with more statements) run nothing —
/// bash rc 2, fdshell rc 1 (task #355: the group body slice has always
/// carried the `;`, its scan is what rejects the split).
///
/// Task #189 moved the first row's message: the group's closer is a **keyword**,
/// so the `}` of `{ echo a }` sits in argument position and no longer closes the
/// group — the group is simply unclosed. Task #193 moves it one layer down: the
/// byte-level brace counter counts a brace only in command position, so the
/// argument `}` never closes the body and the **scan** layer reports the unclosed
/// group (`script/unclosed.rs`) at the same rc 1. The invalid splits keep their
/// own answer, untouched by the rule.
#[test]
fn ampersand_does_not_loosen_the_group_closer_rule() {
    let (out, err, rc) = run("{ echo a }");
    assert_eq!((out.as_str(), rc), ("", 1));
    assert!(err.contains("'{' is missing its closing '}'"), "{err}");
    for script in [
        "{ echo a & & echo b; }",
        "{ echo hi & ; }",
        "{ echo a & ;}",
        "{ echo a & ; echo b; }",
    ] {
        let (out, err, rc) = run(script);
        assert_eq!((out.as_str(), rc), ("", 1), "{script}");
        assert!(
            err.contains("unexpected character in this context"),
            "{script}: {err}"
        );
    }
}

/// The group-body granularity of task #492 (POSIX #2.9): a `{ …; }` body is
/// re-scanned, so a line-ending `&&`/`||` joins the list onto the next physical
/// line. Measured 2026-10-30 against bash 5.3.9 and this build.
#[test]
fn a_line_ending_on_a_cond_operator_continues_a_group_body() {
    for (script, want, rc) in [
        ("{ echo a ||\necho b; }", "a\n", 0),
        ("{ false &&\necho b; }", "", 1),
        ("{ true ||\necho b; }", "", 0),
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), (want, rc), "{script}: {err}");
    }
}

/// Task #404: a `#` comment closing a line **inside** a `{ …; }` body is the body's
/// terminator — bash's **brace-group** grammar reads the newline that ends such a
/// comment as the `;` before `}`, while its keyword closers do not: bash stops at rc 2
/// for `if true; then # c` + newline + `fi` (pinned in
/// `tests/block_bodies.rs::empty_then_body_is_a_parse_error`), so the rule is the
/// group arm's own. What the comment hides is never run, and a brace named in it is
/// comment text. Every row measured 2026-11-02 against bash 5.3.9 and this build.
#[test]
fn a_comment_line_inside_the_body_terminates_the_group() {
    for (script, want) in [
        ("{ echo g # c && echo z\n} && echo w", "g\nw\n"),
        ("{ echo a # {\n} && echo b", "a\nb\n"),
        ("{ echo a # }\n} && echo b", "a\nb\n"),
        ("{ echo a && echo b # {\n} && echo c", "a\nb\nc\n"),
        ("{ echo a \"b # c\" # d\n} && echo b", "a b # c\nb\n"),
    ] {
        let (out, err, rc) = run(script);
        assert_eq!((out.as_str(), rc), (want, 0), "{script}: stderr={err}");
    }
    // The group's status is the body's last command, so the `&&` tail is skipped — an
    // rc now **earned by running**, not by the old parse error: the message is gone, so
    // a regression that errors on every comment-terminated body would show up here.
    let (out, err, rc) = run("{ false # c\n} && echo w");
    assert_eq!((out.as_str(), err.as_str(), rc), ("", "", 1));
    // The single-line shape, where the comment eats the closer: no group is parsed, so
    // the unclosed-block report is the documented rc-1-vs-2 family (bash rc 2, README
    // "Accepted divergences").
    let (out, err, rc) = run("{ echo a # c; } && echo b");
    assert_eq!((out.as_str(), rc), ("", 1), "{err}");
    assert!(err.contains("'{' is missing its closing '}'"), "{err}");
    // The closer's redirection still belongs to the group.
    let (f, _sf) = temp_path("comment_body");
    let (out, err, rc) = run(&format!("{{ echo a # c\n}} > {f} && echo w"));
    assert_eq!((out.as_str(), err.as_str(), rc), ("w\n", "", 0), "{err}");
    assert_eq!(body(&f), "a\n");
}

/// Task #425: the terminator after a **compound command** is optional — the rule
/// task #301 measured for the keyword blocks (README "A block's closing keyword
/// has a rule of its own") — and the group's `}` now reads the shared
/// closer-predecessor set, so a body ending in `fi`/`done`/`esac`/`}`/`)` closes
/// straight at its own keyword. Every accepted row is measured against bash 5.3.9;
/// the arith-`for` twin shares `tokens_to_group` (task #394's brace body), so it
/// lives here with the rest of the family. The run-side divergence that stays
/// keeps its owner: the predecessor-only rule answers only the closer's
/// predecessor question (README); the subshell row joined the parity family
/// with task #316.
#[test]
fn a_compound_closer_before_the_group_brace_is_accepted() {
    for (script, want) in [
        ("{ if :; then echo A; fi }", "A\n"),
        ("{ { echo A; } }", "A\n"),
        ("{ case x in x) echo A ;; esac }", "A\n"),
        ("{ for i in a; do echo A; done }", "A\n"),
        ("{ while false; do echo A; done }", ""),
        ("{ f() { echo A; } }", ""),
    ] {
        let (out, err, rc) = run(script);
        assert_eq!((out.as_str(), err.as_str(), rc), (want, "", 0), "{script}");
    }
    // Cond part, mid-run, and the arith-`for` twin: the scan side already
    // accepted these shapes (task #301's lesson), so only the parse-side rule
    // was missing.
    let (out, err, rc) = run("true && { if :; then echo A; fi }");
    assert_eq!((out.as_str(), err.as_str(), rc), ("A\n", "", 0), "{err}");
    let (out, err, rc) = run("{ if :; then echo A; fi } && echo T");
    assert_eq!((out.as_str(), err.as_str(), rc), ("A\nT\n", "", 0), "{err}");
    let (out, err, rc) = run("if :; then { if :; then echo A; fi }; fi");
    assert_eq!((out.as_str(), err.as_str(), rc), ("A\n", "", 0), "{err}");
    let (out, err, rc) = run("for ((i=0;i<1;i++)) { if :; then echo A; fi }");
    assert_eq!((out.as_str(), err.as_str(), rc), ("A\n", "", 0), "{err}");
    // The closer keeps the group's own redirect: rc 0, the file written.
    let (f, _sf) = temp_path("closer");
    let (out, err, rc) = run(&format!("{{ if :; then echo A; fi }} > {f}"));
    assert_eq!((out.as_str(), err.as_str(), rc), ("", "", 0), "{err}");
    assert_eq!(body(&f), "A\n");
    // The rule answers only the closer's **predecessor** question (README).
    // The subshell behind it is parity since task #316: `( echo A )` runs in
    // the forked child, so the group prints `A` at rc 0 (bash agrees).
    let (out, err, rc) = run("{ ( echo A ) }");
    assert_eq!((out.as_str(), rc), ("A\n", 0), "{err}");
    // The rule answers only the closer's **predecessor** question (README): the
    // parse accepts `{ echo A; fi }`, the body runs, and its `fi` reports like
    // top-level `echo A; fi` — bash rejects this line at parse (rc 2). Task #436
    // moved the row to the preflight; task #189 moves it again: the group's
    // closer is a **keyword**, so the `}` behind the stray `fi` is an argument
    // and no longer closes the group — the group is missing its closer, and
    // nothing runs. bash's shape, at fdshell's house rc 1.
    let (out, err, rc) = run("{ echo A; fi }");
    assert_eq!((out.as_str(), rc), ("", 1), "{err}");
    assert!(err.contains("group is missing a closing brace"), "{err}");
}

/// Task #801: a `{ …; }` group written as a **case arm's body** spans the outer
/// brace. The byte-level brace counter's run rule carried the clause-keyword arm
/// (`do`/`then`/`else`/`elif`) but not the case clause's glued `)`, so the walk
/// reached the arm body's own `}` on a run that ends at the `;` — an *empty* run,
/// which `closes` reads — dropped the depth to 0 and ended the span there; the
/// leftover `;; esac; }` then marked a stray closer at preflight. The place
/// machine already read the glued `)` as a command restart (`keywords/position.rs`),
/// so the byte counter was the straggler of one rule at two granularities (LESSONS:
/// "A word-list rule lives at **two granularities**"). Every row measured 2026-12-21
/// against `bash -c` (5.3.20) on this host.
#[test]
fn a_case_arm_brace_group_inside_a_group_spans_the_outer_brace() {
    for (script, want) in [
        // The acceptance row, and the cond part / tail / gate / stage readers.
        ("{ case x in x) { echo x; } ;; esac; }", "x\n"),
        ("true && { case x in x) { echo a; } ;; esac; }", "a\n"),
        ("{ case x in x) { echo a; } ;; esac; } && echo T", "a\nT\n"),
        (
            "echo a || { case x in x) { echo b; } ;; esac; }; echo T",
            "a\nT\n",
        ),
        ("{ case x in x) { echo a; } ;; esac; } | cat", "a\n"),
        // The nested case, and the three pattern words whose last byte is not a
        // bare `)`: leading-paren, glob and quoted (the quote bytes sit inside
        // the word, so the clause's `)` stays last).
        (
            "{ case x in x) { case y in y) { echo z; } ;; esac; } ;; esac; }",
            "z\n",
        ),
        ("{ case x in (x) { echo x; } ;; esac; }", "x\n"),
        ("{ case x in *) { echo star; } ;; esac; }", "star\n"),
        ("{ case x in \"x\") { echo x; } ;; esac; }", "x\n"),
        // The run resets at every newline, so the `x)` row reads its own run.
        ("{ case x in\nx) { echo x; } ;;\nesac; }", "x\n"),
    ] {
        let (out, err, rc) = run(script);
        assert_eq!((out.as_str(), err.as_str(), rc), (want, "", 0), "{script}");
    }
    // The lenient pin the fix must not move: `echo x) { echo y; }` is bash's
    // syntax error (rc 2), and fdshell's stray-`}` report is unchanged — the
    // top-level segment layer decides a group's opener through
    // `segment/group/prefix.rs::group_at_run`, never through the depth counter,
    // so the arm-closer row is not reached on this shape.
    let (out, err, rc) = run("echo x) { echo y; }");
    assert_eq!((out.as_str(), rc), ("", 1), "{err}");
    assert!(err.contains("stray '}' — it closes no open block"), "{err}");
}

/// Task #765: bash removes every `\<newline>` pair **before tokenizing**, so a pair
/// inside a brace group's body is gone before the group's closer is read — the `}`
/// closes the group and the body runs. `master` reported `'{' is missing its closing
/// '}'` for both rows. Measured 2026-12-19 against `bash -c` (5.3.20) on this host,
/// without a pipeline (`$?` after `cmd | tr` is `tr`'s).
#[test]
fn a_continuation_pair_inside_a_group_body_is_folded() {
    let (out, err, rc) = run("f() { echo a; \\\n}; f");
    assert_eq!((out.as_str(), rc), ("a\n", 0), "{err}");
    let (out, err, rc) = run("{ echo a; \\\n}; echo b");
    assert_eq!((out.as_str(), rc), ("a\nb\n", 0), "{err}");
}

/// The guard the fold must not cross: a pair whose run **tail** is a word leaves
/// that word scoring nothing as a group closer, so the group stays open — bash
/// reports a syntax error (rc 2), fdshell its house parse error (rc 1). Measured
/// the same day, same host.
#[test]
fn a_group_body_pair_followed_by_a_word_stays_open() {
    let (out, err, rc) = run("{ echo a; b \\\n}");
    assert_eq!((out.as_str(), rc), ("", 1), "{err}");
    assert!(err.contains("'{' is missing its closing '}'"), "{err}");
}
