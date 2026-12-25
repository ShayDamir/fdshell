#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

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

/// A pid + counter scratch dir `fdshell-subshell-<tag>-<pid>-<counter>`;
/// returns the path of a `.txt` file in it plus the guard — bind both.
fn temp_path(tag: &str) -> (String, Scratch) {
    let guard = scratch(&format!("subshell-{tag}"));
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

/// The acceptance rows, every one measured against bash 5.3.9 first
/// (2026-12-12): the subshell runs its body in a forked child, so the parent's
/// status is the child's and nothing the body did escapes (task #316).
#[test]
fn the_subshell_runs_its_body_in_a_forked_child() {
    for (script, want) in [
        ("( echo a; echo b )", "a\nb\n"),
        ("( ( echo deep ) )", "deep\n"),
        ("( echo a\n echo b )", "a\nb\n"),
        ("x=$( ( echo hi ) ); echo $x", "hi\n"),
        ("( echo a ) && echo b", "a\nb\n"),
        ("( echo a ) || echo b", "a\n"),
        ("true && ( echo a )", "a\n"),
        ("false || ( echo a )", "a\n"),
        ("if ( true ); then echo y; fi", "y\n"),
        ("( false || echo y )", "y\n"),
        ("( ( echo a ) && echo b )", "a\nb\n"),
        ("( for i in a; do echo $i; done )", "a\n"),
        ("( if true; then echo y; fi )", "y\n"),
        ("( while false; do :; done; echo a )", "a\n"),
        ("( echo a | cat )", "a\n"),
        ("( true && echo y )", "y\n"),
        ("( echo \"quoted (paren)\" )", "quoted (paren)\n"),
    ] {
        let (out, err, rc) = run(script);
        assert_eq!((out.as_str(), rc), (want, 0), "{script}: stderr={err}");
    }
}

/// The child's status is the shell's: `( exit 3 )` exits the child with 3, the
/// script's rc is 3, and the parent runs on (task #316).
#[test]
fn the_child_status_is_the_scripts_status() {
    let (out, err, rc) = run("( exit 3 )");
    assert_eq!((out.as_str(), rc), ("", 3), "{err}");
    let (out, err, rc) = run("( exit 3 ); echo after");
    assert_eq!((out.as_str(), rc), ("after\n", 0), "{err}");
}

/// Nothing the body did escapes the child: an assignment, a `cd` — the fork is
/// the isolation boundary (bash parity, task #316). The cwd row brackets the
/// subshell with the parent's own `pwd`, so it is deterministic wherever the
/// suite runs: the middle line is the child's, the two outer lines equal.
#[test]
fn body_state_dies_with_the_child() {
    let (out, err, rc) = run("( x=1 ); echo \"[$x]\"");
    assert_eq!((out.as_str(), err.as_str(), rc), ("[]\n", "", 0));
    let (out, err, rc) = run("pwd; ( cd /; pwd ); pwd");
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(rc, 0, "{err}");
    assert_eq!(lines.len(), 3, "{err}");
    assert_eq!(lines[1], "/", "{err}");
    assert_eq!(lines[0], lines[2], "{err}");
}

/// The here-doc of the acceptance row: `( cat <<T )` + body + `T` — the region
/// the subshell's body claims feeds `cat` in the child (task #316).
#[test]
fn here_doc_of_the_subshell_body_feeds_the_command() {
    let (out, err, rc) = run("( cat <<T )\nbody\nT");
    assert_eq!((out.as_str(), err.as_str(), rc), ("body\n", "", 0));
}

/// A `break` inside a subshell of a loop dies with the child: the loop runs to
/// its end (bash rc 0 — with its own stderr warning that `break` is "only
/// meaningful in a loop", bash's subshell not inheriting the loop's scope; the
/// warning is the accepted divergence, the rc and stdout are parity).
#[test]
fn break_in_a_subshell_dies_with_the_child() {
    let (out, _err, rc) = run("for i in 1 2; do ( break ); echo $i; done");
    assert_eq!((out.as_str(), rc), ("1\n2\n", 0));
}

/// The tail redirections are the subshell's, applied in the child: the file
/// gets the body and the parent's stdout stays clean (task #316).
#[test]
fn tail_redirect_is_scoped_to_the_child() {
    let (a, _sa) = temp_path("redirect");
    let (out, err, rc) = run(&format!("( echo hi ) > {a}"));
    assert_eq!((out.as_str(), err.as_str(), rc), ("", "", 0));
    assert_eq!(body(&a), "hi\n");
}

/// The bare `&` behind the closer runs the subshell as a background job (the
/// #705 carrier gives it free: the segment's `&` split marks the closed block,
/// and the child's `wait` reaps it — bash parity, measured 2026-12-12).
#[test]
fn bare_ampersand_behind_the_closer_backgrounds_the_subshell() {
    let (out, err, rc) = run("( echo a ) &\nwait");
    assert_eq!((out.as_str(), err.as_str(), rc), ("a\n", "", 0));
}

/// The empty body and the missing closer are the parse-error family at the
/// house rc 1 (bash's rc 2 — the rc-1-vs-2 family), and the unclosed report
/// names the construct (task #277's family, task #316).
#[test]
fn empty_and_unclosed_are_the_parse_errors() {
    let (out, err, rc) = run("( )");
    assert_eq!((out.as_str(), rc), ("", 1), "{err}");
    assert!(err.contains("subshell is empty"), "{err}");
    let (out, err, rc) = run("( echo a");
    assert_eq!((out.as_str(), rc), ("", 1), "{err}");
    assert!(err.contains("'(' is missing its closing ')'"), "{err}");
    // The glued spelling names its own opener word (task #750): the `(` is the
    // operator, so the unclosed span's word is `(echo` and the closer it wants
    // is the subshell's `)`.
    let (out, err, rc) = run("(echo a");
    assert_eq!((out.as_str(), rc), ("", 1), "{err}");
    assert!(err.contains("'(echo' is missing its closing ')'"), "{err}");
}

/// The inner constructs the closer scan must not mistake for the subshell's:
/// a `case` clause's `)`, the arithmetic `(( … ))`, an array literal's `)` and
/// a definer's `()` pair — every one measured against bash 5.3.9 first
/// (2026-12-12), every one rc 0 (task #316).
#[test]
fn inner_constructs_keep_their_own_parens() {
    for (script, want) in [
        ("( case x in x) echo c ;; esac )", "c\n"),
        ("( case x in (a*) echo c ;; esac )", ""),
        ("( ((1)); echo a )", "a\n"),
        ("( ((1)) )", ""),
        ("( m=(1); echo ${m[0]} )", "1\n"),
        ("( m=(1 2); echo ${m[@]} )", "1 2\n"),
        ("( f() { :; }; f )", ""),
        ("( f() { echo f; } )", ""),
    ] {
        let (out, err, rc) = run(script);
        assert_eq!((out.as_str(), rc), (want, 0), "{script}: stderr={err}");
    }
}

/// The subshell as a pipeline stage (task #749), every row measured against
/// bash 5.3.20 first (2026-12-18): the stage's `(` is a block stage — the
/// stage's forked child re-enters the interpreter on the subshell's text — so
/// the body's own operators (`;`, `&&`, a nested pipe) are the stage's data and
/// the pipe behind the `)` splits the stages, exactly as the `{ …; }` group's
/// stage fold does.
#[test]
fn the_subshell_runs_as_a_pipeline_stage() {
    for (script, want) in [
        ("( echo a ) | cat", "a\n"),
        ("( echo a; echo b ) | wc -l", "2\n"),
        ("( echo a | cat ) | wc -l", "1\n"),
        ("echo b | ( cat )", "b\n"),
        ("echo b | ( echo a; echo c ) | cat", "a\nc\n"),
        ("( echo a ) | ( cat )", "a\n"),
        ("echo a | ( cat && echo b )", "a\nb\n"),
        ("( ( echo deep ) ) | cat", "deep\n"),
        ("( echo a ) | cat; echo tail", "a\ntail\n"),
    ] {
        let (out, err, rc) = run(script);
        assert_eq!((out.as_str(), rc), (want, 0), "{script}: stderr={err}");
    }
}

/// The stage's tail redirection is claimed by the family walk and the pipe is
/// still answered: `( echo hi ) > f | cat` writes the body to `f` and runs the
/// pipeline, as bash does (measured 5.3.20: the file gets the body, rc 0).
#[test]
fn a_stage_subshell_keeps_its_tail_redirect() {
    let (a, _sa) = temp_path("stage_redirect");
    let (out, err, rc) = run(&format!("( echo hi ) > {a} | cat"));
    assert_eq!((out.as_str(), err.as_str(), rc), ("", "", 0));
    assert_eq!(body(&a), "hi\n");
}

/// The stage's `break` and `exit` die with the stage's child: the script runs
/// on at rc 0 (bash parity, measured 5.3.20). bash warns "only meaningful in a
/// loop" on stderr for the `break` row — the accepted stderr divergence, the
/// #316 break-pin convention (fdshell reports its own `'break' is not inside a
/// loop` there).
#[test]
fn break_and_exit_die_with_the_stage() {
    let (out, _err, rc) = run("echo a | ( break ); echo tail");
    assert_eq!((out.as_str(), rc), ("tail\n", 0));
    let (out, err, rc) = run("echo a | ( exit 3 ); echo tail");
    assert_eq!((out.as_str(), rc), ("tail\n", 0), "{err}");
}

/// The unclosed stage `( echo a | cat` is the runner's unclosed-closer report at
/// rc 1 (bash's rc 2 syntax error — the rc-1-vs-2 family), the same shape
/// `( echo a` has always had: the `(` stays the statement's block opener, so the
/// report is the span's, not the pipeline's (task #749's measured shape).
#[test]
fn the_unclosed_stage_is_the_missing_closer_report() {
    let (out, err, rc) = run("( echo a | cat");
    assert_eq!((out.as_str(), rc), ("", 1), "{err}");
    assert!(err.contains("'(' is missing its closing ')'"), "{err}");
}

/// The keyword-block opener's subshell (task #751): a `(` written behind `do`/
/// `then`/`else`/`elif` or a `case` clause's glued `)` is the body's own
/// subshell — the byte layer's pair rule nests it and the closer scan does not
/// count it inside the open block — so the block spans the **outer** paren and
/// the body's loop runs in the forked child, every row measured against bash
/// 5.3.20 first (2026-12-19). The working shapes pin the untouched side.
#[test]
fn a_subshell_behind_a_keyword_block_opener_spans_the_outer_paren() {
    for (script, want) in [
        // The reproduction rows: bash's stdout, rc 0.
        ("( for j in 1; do ( echo x ); done )", "x\n"),
        ("( while false; do ( echo x ); done )", ""),
        ("( if true; then ( echo x ); fi )", "x\n"),
        ("( case x in x) ( echo x ) ;; esac )", "x\n"),
        ("( ( for j in 1; do ( echo x ); done ) )", "x\n"),
        (
            "for i in 1; do ( for j in 1; do ( echo x ); done ); done",
            "x\n",
        ),
        ("( for j in 1; do { ( echo x ); }; done )", "x\n"),
        // The working shapes stay green.
        ("( ( echo x ) )", "x\n"),
        ("( echo a; ( echo b ) )", "a\nb\n"),
        ("( for j in 1; do echo x; done )", "x\n"),
        ("( true ) && ( echo y )", "y\n"),
        ("{ for j in 1; do { echo x; }; done; }", "x\n"),
        ("time ( echo x )", "x\n"),
        // A group written at the subshell's run start: the body's own pair.
        ("( { ( echo x ); } )", "x\n"),
    ] {
        let (out, err, rc) = run(script);
        assert_eq!((out.as_str(), rc), (want, 0), "{script}: stderr={err}");
    }
}

/// The **accepted-run** subshell inside a keyword block (task #811): the `(` of
/// #751's rows sits behind the block opener (`do (`), where the byte layer's run
/// is not accepted; a `(` at a command run **inside** the body — after another
/// command, after `;`, behind `&&`/`||`, or at a pipeline stage — is the shape
/// the pair rule used to count and then refuse its `)` for, stranding the outer
/// `(` one level high. The byte layer now nests it (the mirror of the token
/// layer's `open_depth == 0` conjunct), the body's `)` repays the level and the
/// outer `)` closes. Every row measured against bash 5.3.20 first (2026-12-21).
#[test]
fn a_subshell_at_a_command_run_inside_a_keyword_block_spans_the_outer_paren() {
    for (script, want) in [
        // The reproduction rows: bash's stdout, rc 0.
        ("( for j in 1; do echo c; ( echo a ); done )", "c\na\n"),
        ("( for j in 1; do { echo c; }; ( echo a ); done )", "c\na\n"),
        ("( for j in 1; do ( echo a ); ( echo b ); done )", "a\nb\n"),
        ("( for j in 1; do echo c && ( echo a ); done )", "c\na\n"),
        ("( if true; then echo c; ( echo a ); fi )", "c\na\n"),
        (
            "( while true; do echo c; ( echo a ); break; done )",
            "c\na\n",
        ),
        ("( case x in x) echo c; ( echo a ) ;; esac )", "c\na\n"),
        ("( case x in x) ( echo a ); ( echo b ) ;; esac )", "a\nb\n"),
        // The pipeline stage's `(` is an accepted run too, and the span still
        // ends the statement the outer `(` opened.
        (
            "( for j in 1; do echo c; ( echo a ) | cat; done )",
            "c\na\n",
        ),
        // The outer span keeps its tail: the closer feeds the cond run.
        (
            "( for j in 1; do echo c; ( echo a ); done ) && echo ok",
            "c\na\nok\n",
        ),
        // The working shapes stay green.
        ("( for j in 1; do ( echo a ); done )", "a\n"),
        ("( for j in 1; do echo c; { ( echo a); }; done )", "c\na\n"),
        ("( for j in 1; do echo x; done )", "x\n"),
        ("{ for j in 1; do echo c; ( echo a ); done; }", "c\na\n"),
        ("if true; then echo c; ( echo a ); fi", "c\na\n"),
        ("( echo c; ( echo a ) )", "c\na\n"),
        ("( ( echo c; ( echo a ) ) )", "c\na\n"),
        ("( echo a; ( echo b ); ( echo c ) )", "a\nb\nc\n"),
        ("{ echo a; ( echo b ); ( echo c ) }", "a\nb\nc\n"),
    ] {
        let (out, err, rc) = run(script);
        assert_eq!((out.as_str(), rc), (want, 0), "{script}: stderr={err}");
    }
}

/// The **glued** `(echo hi)` is the control operator's own now (task #750):
/// a `(` at a word start ends the word and emits the `(` token, so the body
/// runs in a forked child exactly as the spaced spelling does — bash parity,
/// measured 5.3.20. The subshell as a pipeline stage joined the compound with
/// task #749 — its rows sit in `the_subshell_runs_as_a_pipeline_stage`.
#[test]
fn the_glued_subshell_runs_its_body() {
    for (script, want) in [
        ("(echo hi)", "hi\n"),
        ("(echo a; echo b)", "a\nb\n"),
        ("(echo a) && echo b", "a\nb\n"),
        ("echo a && (echo b)", "a\nb\n"),
        ("(echo a) || echo b", "a\n"),
        ("(echo hi) ; echo x", "hi\nx\n"),
        ("(echo hi) | cat", "hi\n"),
        ("( (echo deep) )", "deep\n"),
        ("(m=(1); echo ${m[0]})", "1\n"),
        ("( ((1)); echo a )", "a\n"),
        ("( case x in x) echo c ;; esac )", "c\n"),
        ("( case x in (a*) echo c ;; esac )", ""),
        ("(f() { :; }; f)", ""),
        ("x=$( (echo hi) ); echo $x", "hi\n"),
    ] {
        let (out, err, rc) = run(script);
        assert_eq!((out.as_str(), rc), (want, 0), "{script}: {err}");
    }
    // The redirect rides the closer's tail, as in the spaced spelling.
    let (out, err, rc) = run("(echo hi) >&2");
    assert_eq!((out.as_str(), rc), ("", 0), "{err}");
    // The background flag's pin is the rc only, never the job's stdout (the
    // job's output is a race with the parent's exit — LESSONS).
    let (_out, _err, rc) = run("(echo hi) &");
    assert_eq!(rc, 0);
    // A word-start `(` in an **argument** position is the operator too, where
    // bash's own parser rejects the line (rc 2) — fdshell's leniency stays
    // lenient, at rc 0.
    let (out, _err, rc) = run("(echo (deep))");
    assert_eq!((out.as_str(), rc), ("( deep )\n", 0));
}

/// Task #765: `scan/advance.rs`'s `b'\\'` arm set `word_active = true` for the
/// word-start pair, so the `)` behind a consumed pair never sat at a word start and
/// the subshell never closed. bash removes the pair before tokenizing, so its effect
/// on word state is **neutral**: a word start stays unstarted and `)` closes.
/// Measured 2026-12-19 against `bash -c` (5.3.20) on this host, without a pipeline.
#[test]
fn a_continuation_pair_before_a_subshell_closer_is_folded() {
    let (out, err, rc) = run("( echo a; \\\n)");
    assert_eq!((out.as_str(), rc), ("a\n", 0), "{err}");
    let (out, err, rc) = run("for i in 1; do ( echo a; \\\n); done");
    assert_eq!((out.as_str(), rc), ("a\n", 0), "{err}");
    // The pair is the run's whole text: an **empty** run, so the closer is the
    // first word of the next one.
    let (out, err, rc) = run("( echo a; \\\n\\\n)");
    assert_eq!((out.as_str(), rc), ("a\n", 0), "{err}");
}

// ── task #802: a definer's `( … )` body inside a subshell and a group ──────────

/// A definer written inside a subshell: the definition dies in the forked child,
/// as in bash (`bash: f: command not found` rc 127 — fdshell's command-not-found
/// is rc 1, the accepted divergence). The row pins that the shape **parses**.
#[test]
fn a_definer_inside_a_subshell_is_the_childs_own() {
    let (out, err, rc) = run("( f() ( echo x ) ); f");
    assert_eq!((out.as_str(), rc), ("", 1), "{err}");
    assert!(err.contains("\"f\" not found"), "{err}");
}

/// The group body re-scans the inner definer, so the definition survives and the
/// call runs it (bash: `x` rc 0).
#[test]
fn a_group_body_keeps_its_inner_definer() {
    let (out, err, rc) = run("{ f() ( echo x ); }; f");
    assert_eq!((out.as_str(), err.as_str(), rc), ("x\n", "", 0), "{err}");
}

/// A fatal expansion in a subshell body dies with the child (task #798):
/// the parent continues, and the already-reported fatal frame is not
/// printed a second time.
#[test]
fn a_fatal_expansion_in_a_subshell_body_prints_once_and_the_parent_continues() {
    let (out, err, rc) = run("( set -u; echo $undef; echo inner ); echo outer");
    assert_eq!((out.as_str(), rc), ("outer\n", 0), "{err}");
    assert_eq!(
        err.matches("unbound variable").count(),
        1,
        "the fatal frame must not print a second time: {err:?}"
    );
    assert!(
        !err.contains("already reported once"),
        "the fatal frame must not print a second time: {err:?}"
    );
}

/// A fatal expansion while opening a subshell's redirect scope dies with
/// the child too (task #798): the parent continues with the child's
/// status 1, and the report prints exactly once.
#[test]
fn a_fatal_expansion_in_a_subshell_redirect_prints_once_and_the_parent_continues() {
    let (out, err, rc) = run("set -u; ( echo inner ) > $undef; echo rc=$?");
    assert_eq!((out.as_str(), rc), ("rc=1\n", 0), "{err}");
    assert_eq!(
        err.matches("unbound variable").count(),
        1,
        "the fatal frame must not print a second time: {err:?}"
    );
    assert!(
        !err.contains("already reported once"),
        "the fatal frame must not print a second time: {err:?}"
    );
}
