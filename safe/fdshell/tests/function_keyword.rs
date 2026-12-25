#![allow(clippy::unwrap_used)]

use std::process::Command;
use std::str;
use testutil::scratch;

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

/// The bash/ksh `function name { … }` keyword form runs like the POSIX `name() { … }`
/// form: the body is the function, and the call dispatches to it.
#[test]
fn keyword_form_runs_its_body() {
    let (out, err, rc) = run("function f { echo \"in f\"; }; f");
    assert_eq!((out.as_str(), err.as_str(), rc), ("in f\n", "", 0));
}

/// All four definer shapes (glued parens, spaced parens, split parens, no parens)
/// take the same name, as bash.
#[test]
fn definer_shapes_agree() {
    for (script, want) in [
        ("function f { echo paren; }; f", "paren\n"),
        ("function f() { echo paren; }; f", "paren\n"),
        ("function f () { echo paren; }; f", "paren\n"),
        ("function f ( ) { echo paren; }; f", "paren\n"),
    ] {
        let (out, err, rc) = run(script);
        assert_eq!(
            (out.as_str(), err.as_str(), rc),
            (want, "", 0),
            "script={script}"
        );
    }
}

/// The call swaps positional parameters into the body, first-touch.
#[test]
fn call_arguments_reach_the_body() {
    let (out, err, rc) = run("function f { echo \"$1\"; }; f xy");
    assert_eq!((out.as_str(), err.as_str(), rc), ("xy\n", "", 0));
}

/// The keyword form pushes the same call frame, so `local` is scoped to the call.
#[test]
fn local_is_scoped_to_the_keyword_call() {
    let (out, err, rc) = run("function f { local x=1; }; f; echo \"${x:-unset}\"");
    assert_eq!((out.as_str(), err.as_str(), rc), ("unset\n", "", 0));
}

/// Nested keyword blocks: `function` inside a `function` body, and a group, an
/// `if`, and brace expansion in the body.
#[test]
fn keyword_bodies_nest() {
    let (out, err, rc) = run("function f { function g { echo inner; }; g; }; f");
    assert_eq!((out.as_str(), err.as_str(), rc), ("inner\n", "", 0));
    let (out, err, rc) = run("function f { if true; then echo hi; fi; }; f");
    assert_eq!((out.as_str(), err.as_str(), rc), ("hi\n", "", 0));
    let (out, err, rc) = run("function f { { echo nested; }; }; f");
    assert_eq!((out.as_str(), err.as_str(), rc), ("nested\n", "", 0));
    let (out, err, rc) = run("function f { echo {a,b}; }; f");
    assert_eq!((out.as_str(), err.as_str(), rc), ("a b\n", "", 0));
}

/// A heredoc body inside the block is opaque: its `}` lines do not close the block.
#[test]
fn heredoc_body_is_opaque() {
    let (out, err, rc) = run("function f { cat <<EOF\nhi\nEOF\n}; f");
    assert_eq!((out.as_str(), err.as_str(), rc), ("hi\n", "", 0));
}

/// A definition at the start of a cond-list run keeps the run's own parts: the
/// `&&` part runs, and the call runs.
#[test]
fn definition_at_run_start_keeps_the_cond_parts() {
    let (out, err, rc) = run("function f { echo hi; } && echo done; f");
    assert_eq!((out.as_str(), err.as_str(), rc), ("done\nhi\n", "", 0));
}

/// `function` is a reserved word, so `alias function=echo` never replaces the
/// keyword position (as bash).
#[test]
fn function_keyword_is_not_aliased() {
    let (out, err, rc) = run("alias function=echo; function f { echo hi; }; f");
    assert_eq!((out.as_str(), err.as_str(), rc), ("hi\n", "", 0));
}

/// A keyword-form definition is stored in the function table, so `type` reports it.
#[test]
fn type_reports_the_keyword_definition() {
    let (out, err, rc) = run("function f { echo hi; }; type f");
    assert_eq!(
        (out.as_str(), err.as_str(), rc),
        ("f is a shell function\n", "", 0)
    );
}

/// `function f` with no brace on the line claims an open block, and the missing
/// closing brace is a parse error (bash rc 2 syntax error, fdshell rc 1).
#[test]
fn keyword_form_without_a_brace_is_a_parse_error() {
    let (out, err, rc) = run("function f");
    assert_eq!((out.as_str(), rc), ("", 1));
    assert!(err.contains("parse error"), "stderr={err}");
    let (out, rc) = {
        let (out, _, rc) = run("function f; echo after");
        (out, rc)
    };
    assert_eq!((out.as_str(), rc), ("", 1));
}

/// A definer name with arguments is not a definition; the bare word falls back to
/// the `function` command, which is not found. Task #467: the two rows that carry
/// a `{ …; }` body end on a `}` that closes no open group, so the stray-closer
/// preflight reports first and **nothing runs** — bash 5.3.9 rc 2 there (measured
/// 2026-11-07), fdshell at its house rc 1; the bare word keeps its lookup (bash
/// rc 2 too).
#[test]
fn keyword_form_without_a_definer_name_is_a_command() {
    for script in ["function f(x) { echo hi; }; f", "function { echo hi; }"] {
        let (out, err, rc) = run(script);
        assert_eq!(
            (out.as_str(), rc),
            ("", 1),
            "bash rc 2, nothing run: {script}: stderr={err}"
        );
        assert!(
            err.contains("stray '}' — it closes no open block"),
            "{script}: stderr={err}"
        );
    }
    let (out, err, rc) = run("function");
    assert_eq!((out.as_str(), rc), ("", 1));
    assert!(err.contains(r#""function" not found"#), "stderr={err}");
}

/// Name leniency is inherited from the POSIX form: an option-shaped word is
/// the name (bash rejects it — a documented leniency). A **quoted** name is
/// not a name at all (task #247, POSIX §2.9.1): the definer words are gated
/// on their quote bytes at both granularities. Task #467 moved these rows: the
/// `}` closes no open group, so the stray-closer preflight reports first and
/// **nothing runs** (house rc 1) — bash reports `` `"f"': not a valid
/// identifier `` and its trailing call at rc 127, printing nothing
/// (measured 2026-11-07).
#[test]
fn definer_name_leniency_is_inherited() {
    let (out, err, rc) = run("function -a f { echo hi; }; -a");
    assert_eq!((out.as_str(), err.as_str(), rc), ("hi\n", "", 0));
    for script in [
        r#"function "f" { echo hi; }; f"#,
        "function 'f'() { echo hi; }; f",
        "function 'f' { echo hi; }; f",
    ] {
        let (out, err, rc) = run(script);
        assert_eq!(
            (out.as_str(), rc),
            ("", 1),
            "bash rc 127, nothing run: {script}: stderr={err}"
        );
        assert!(
            err.contains("stray '}' — it closes no open block"),
            "script={script}: stderr={err}"
        );
    }
    // A name that is also a block keyword: the definition wins, and the trailing
    // bare keyword is a parse error (as the POSIX `if() { … }; if` pin).
    let (out, err, rc) = run("function if { echo hi; }; if");
    assert_eq!((out.as_str(), rc), ("", 1));
    assert!(err.contains("parse error"), "stderr={err}");
}

/// The word `function` itself is a POSIX-form name (`function() { … }`), as master
/// accepts it (bash rc 2 syntax error).
#[test]
fn keyword_word_is_a_posix_form_name() {
    let (out, err, rc) = run("function() { echo fn; }; function");
    assert_eq!((out.as_str(), err.as_str(), rc), ("fn\n", "", 0));
}

/// The definer rule stops at the name word, so the POSIX trailing-word leniency
/// carries over, and a trailing run after `}` is dropped (bash rc 2 for both).
#[test]
fn definer_extra_words_and_trailing_run_are_dropped() {
    let (out, err, rc) = run("function f x { echo hi; }; f");
    assert_eq!((out.as_str(), err.as_str(), rc), ("hi\n", "", 0));
    let (out, err, rc) = run("function f { echo hi; } f");
    assert_eq!((out.as_str(), err.as_str(), rc), ("hi\n", "", 0));
    // Task #302: the empty-body spelling of this row (`function f { }; f`) used
    // to define a function whose call ran nothing (rc 0). A definition's body
    // must be a non-empty list, so the shape is a parse error at the definition
    // — the rule's home is `tests/block_bodies.rs`; this row keeps the pin here
    // because the definer *word* rule is what reaches it.
    let (out, err, rc) = run("function f { }; f");
    assert_eq!((out.as_str(), rc), ("", 1), "stderr={err}");
    assert!(
        err.contains("function definition body is empty"),
        "stderr={err}"
    );
}

/// Pathological `}{`: the byte layer claims the span, the token layer sees no `{`
/// token, so the text runs as commands (`function` not found, bash rc 2).
#[test]
fn glued_brace_after_the_name_is_not_a_block() {
    let (out, err, rc) = run("function f }{ echo hi; }");
    assert_eq!((out.as_str(), rc), ("", 1));
    assert!(err.contains(r#""function" not found"#), "stderr={err}");
}

/// The definer rule reads the run's first word, so a `function` word in an
/// argument position is data.
#[test]
fn function_words_in_argument_position_are_data() {
    let (out, err, rc) = run("echo function f { x }");
    assert_eq!(
        (out.as_str(), err.as_str(), rc),
        ("function f { x }\n", "", 0)
    );
}

/// A `)` glued to `function` is the tokenizer's own separator token, so the
/// definer pair is `function` + `)` and no block is claimed — the same tokens
/// as the spaced twin, and the same verdict: the `}` closes no open group, so
/// task #467's stray-closer preflight reports first and **nothing runs** (house
/// rc 1; bash 5.3.9 rc 2 on every row, measured 2026-11-07 — before the rule
/// the words ran as commands and the `&&` part was skipped by the failed first
/// part).
#[test]
fn glued_close_paren_after_the_keyword_runs_as_commands() {
    for script in [
        "function)f g { echo hi; } && echo done",
        "function)f g { echo hi; }; f",
        "function ) f g { echo hi; } && echo done",
        "function ) f g { echo hi; }; f",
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
    }
}

/// The mid-run definition gap (task #168) closed with task #232: a
/// `function name { … }` written after `&&` is a cond part — the segment
/// scanner skips its span inside the run, so the definition parses, the
/// gated call runs it, and bash's behavior is matched exactly.
#[test]
fn mid_run_definition_is_a_cond_part() {
    let (out, err, rc) = run("true && function f { echo hi; }; f");
    assert_eq!((out.as_str(), rc), ("hi\n", 0), "stderr={err}");
    let (out, err, rc) = run("false && function g { echo hi; }; g");
    assert_eq!((out.as_str(), rc), ("", 1), "stderr={err}");
}

/// `set -x` traces the call's body, not the definition (stable, same as the POSIX form).
#[test]
fn xtrace_traces_the_call_not_the_definition() {
    let (out, err, rc) = run("set -x; function f { echo hi; }; f");
    assert_eq!((out.as_str(), rc), ("hi\n", 0));
    assert!(err.contains("+ echo hi"), "stderr={err}");
    assert!(!err.contains("function f"), "stderr={err}");
}

/// A `& ;` inside a function body is rejected at the **call** (task #355):
/// the body text carries the glued `;`, the call's scan marks the split
/// invalid and runs nothing — bash rc 2, fdshell rc 1, no output. A
/// definition that is never called parses lazily: rc 0 (bash parses the body
/// at definition time, rc 2 — the documented lazy-parse divergence of
/// `tests/block_bodies.rs::ampersand_only_body_is_not_an_empty_body`).
#[test]
fn ampersand_then_semicolon_in_a_function_body_is_rejected_at_the_call() {
    let (out, err, rc) = run("f(){ echo a & ; }; f");
    assert_eq!((out.as_str(), rc), ("", 1), "bash rc 2: {err}");
    assert!(err.contains("unexpected character"), "{err}");
    let (out, err, rc) = run("function f { echo a & ; }; f");
    assert_eq!((out.as_str(), rc), ("", 1), "bash rc 2: {err}");
    assert!(err.contains("unexpected character"), "{err}");
    let (out, _err, rc) = run("f(){ echo a & ; }");
    assert_eq!(
        (out.as_str(), rc),
        ("", 0),
        "bash rc 2: lazy-parse divergence"
    );
}

/// The function-body granularity of task #492 (POSIX #2.9): a function body is
/// re-scanned, so a line-ending `&&`/`||` joins the list onto the next physical
/// line. Measured 2026-10-30 against bash 5.3.9 and this build.
#[test]
fn a_line_ending_on_a_cond_operator_continues_a_function_body() {
    for (script, want, rc) in [
        ("f(){ echo a ||\necho b; }; f", "a\n", 0),
        ("f(){ false &&\necho b; }; f", "", 1),
        ("f(){ true ||\necho b; }; f", "", 0),
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), (want, rc), "{script}: {err}");
    }
}

/// A definer word that carries a `$( … )` region is never a name: the production
/// matches the statement, the word lands in the name slot, and bash rejects the
/// name at parse time (`` `$(echo x)': not a valid identifier ``) and — unlike
/// fdshell — keeps going. Task #467 moved these rows: the body's `}` closes no
/// open group, so the stray-closer preflight **reports first** and the name slot
/// is never reached — every row runs nothing at the house rc 1 (bash: rc 1 on
/// the bare rows, and `tail` printed at rc 0 on the continuation row, measured
/// 2026-11-07). The name report itself stays pinned at its own layer
/// (`parse/function_block/tests.rs::a_definer_word_carrying_a_region_is_reported`,
/// task #368).
#[test]
fn a_definer_word_carrying_a_region_reports_the_stray_closer() {
    for script in [
        "f$( echo x )() { :; }",
        "$( echo f )() { :; }",
        "function $( echo x ) { :; }",
    ] {
        let (out, err, rc) = run(script);
        assert_eq!(
            (out.as_str(), rc),
            ("", 1),
            "bash prints nothing, rc 1: {script}: stderr={err}"
        );
        assert!(
            err.contains("stray '}' — it closes no open block"),
            "script={script}: stderr={err}"
        );
        assert!(err.contains("Suggestion"), "script={script}: stderr={err}");
    }
    // The continuation divergence is frozen here: bash keeps going after its own
    // report (`; echo tail` prints `tail` at rc 0), while fdshell's report
    // aborts the script, so the tail never runs.
    let (out, err, rc) = run("$( echo f )() { :; }; echo tail");
    assert_eq!(
        (out.as_str(), rc),
        ("", 1),
        "bash prints tail at rc 0: stderr={err}"
    );
    assert!(
        err.contains("stray '}' — it closes no open block"),
        "stderr={err}"
    );
}

/// A definition must be followed by `;`, a newline or the end of input for bash,
/// never by a word: `f() { echo hi; } $( echo x )` is a syntax error there
/// (rc 2). fdshell accepts the define-and-call idiom, so the trailing word
/// **runs** — pinned on both sides of the boundary: the `;`-twin control runs in
/// both shells at rc 0, the define-and-call spelling prints `hi` at rc 0 (its
/// owner is `definer_extra_words_and_trailing_run_are_dropped`), and this row is
/// pinned as measured (task #368, no behavior change).
#[test]
fn a_definition_behind_a_trailing_word_runs_it() {
    let (out, err, rc) = run("f() { echo hi; } $( echo x )");
    assert_eq!((out.as_str(), rc), ("", 1), "bash rc 2: stderr={err}");
    assert!(err.contains(r#""x" not found"#), "stderr={err}");
    let (out, err, rc) = run("f() { :; }; echo ok");
    assert_eq!((out.as_str(), err.as_str(), rc), ("ok\n", "", 0));
    let (out, err, rc) = run("function f { echo hi; } f");
    assert_eq!((out.as_str(), err.as_str(), rc), ("hi\n", "", 0));
}

/// A redirection word written **between** the definer and its `{` is a syntax error
/// in bash (POSIX #2.9 puts the `{` right behind the definer words; rc 2, naming the
/// token). fdshell reports it at its parse-error rc 1 — README "Errors" — names the
/// word, makes **no** definition, and runs nothing else, so the `echo tail` behind
/// each row stays unprinted. Both definer spellings, the io-number form, and every
/// owner of the prefix in the collection loop's order: the here-doc, the path
/// operator (bare, attached, and the multi-operator row), the here-string, the dup,
/// and the `&>` family (`parse/function_block/definer_prefix.rs`; its unit pins and
/// the message order on `f() <<E { }` are in `parse/function_block/tests.rs`). The
/// quoted-operator control stays word data and the plain-word filler stays the
/// documented leniency (task #247), so both define and run at rc 0.
#[test]
fn a_redirection_before_the_opening_brace_is_a_parse_error() {
    for (script, word) in [
        ("f() <<E { :; }\nE\necho tail", "<<E"),
        ("f() 3<<T { :; }\nT\necho tail", "3<<T"),
        ("f() > /dev/null { :; }; echo tail", ">"),
        ("f() >/dev/null { :; }; echo tail", ">/dev/null"),
        ("f() >>f / >f / <>f { :; }; echo tail", ">>f"),
        ("f() <<<x { :; }; echo tail", "<<<x"),
        ("f() 2>&1 { :; }; echo tail", "2>&1"),
        ("f() &>f { :; }; echo tail", "&>f"),
        ("f() > { echo hi; }; echo tail", ">"),
        ("function f <<E { :; }\nE\necho tail", "<<E"),
        ("function f > /dev/null { :; }; echo tail", ">"),
        ("function f 3<<T { :; }\nT\necho tail", "3<<T"),
        ("function f() <<E { :; }\nE\necho tail", "<<E"),
        // The row task #305 pinned as a measured divergence: the definer now
        // reports it instead of claiming the def body's region.
        (
            "f() <<E { cat <<G; }\nbodyE\nE\nbodyG\nG\nf\necho tail",
            "<<E",
        ),
    ] {
        let (out, err, rc) = run(script);
        assert_eq!(
            (out.as_str(), rc),
            ("", 1),
            "bash rc 2; script={script}: stderr={err}"
        );
        let want = format!("'{word}' cannot be written between the function definer");
        assert!(err.contains(&want), "script={script}: stderr={err}");
    }
    // The message's suggestion is the shape bash accepts (and task #180's trailing
    // form is the accepted spelling of a definition redirect).
    let (out, err, rc) = run("f() <<E { :; }\nE\necho tail");
    assert_eq!((out.as_str(), rc), ("", 1), "stderr={err}");
    assert!(err.contains("Suggestion"), "stderr={err}");
    // The controls that stay definitions: a **quoted** operator word is word data
    // (task #247), and a plain filler word in the prefix is the documented
    // leniency (bash rejects it too, rc 2).
    let (out, err, rc) = run("f() \">\" /dev/null { echo hi; }; f");
    assert_eq!((out.as_str(), err.as_str(), rc), ("hi\n", "", 0));
    let (out, err, rc) = run("function f x { echo hi; }; f");
    assert_eq!((out.as_str(), err.as_str(), rc), ("hi\n", "", 0));
    // The **trailing** definition redirect is the accepted form (task #180): the
    // prefix gate sees no operator word there, and the definition **stores** the
    // redirection and applies it at every call — so bash's answer, nothing printed
    // at rc 0, is what the row gives now.
    let (out, err, rc) = run("f(){ echo hi; } > /dev/null; f");
    assert_eq!(
        (out.as_str(), err.as_str(), rc),
        ("", "", 0),
        "stderr={err}"
    );
}

// ── task #180: the stage arms that answer a function or an intercepted builtin ─
//
// `child/user_function.rs` and `child/intercepted.rs` are the arms a forked
// pipeline stage dispatches through, and what they return is the child's exit code
// — the pipeline's status. Every expectation is bash 5.3.20's answer; the rows
// where fdshell answers differently say so.

/// A function as the last stage runs its body in the child and reports its own
/// status (the child's last status is the code `sys::exit` carries).
#[test]
fn a_function_stage_reports_its_own_status() {
    let (out, err, rc) = run("f() { echo x; return 7; }; true | f");
    assert_eq!((out.as_str(), rc), ("x\n", 7), "stderr={err}");
}

/// An intercepted builtin as the last stage: the handler's status is the code the
/// child exits with. Both shells answer 2 for a malformed `test`; the message is
/// each one's own.
#[test]
fn an_intercepted_stage_reports_its_own_status() {
    let (out, err, rc) = run("true | eval \"test -e /nope -a\"");
    assert_eq!((out.as_str(), rc), ("", 2), "stderr={err}");
    assert!(!err.is_empty(), "both shells report the failure");
}

/// The prefix guard: a `builtin` prefix means the dispatch table, not the intercept
/// arm — so an intercepted name that is not in fdshell's table answers "not a shell
/// builtin" (bash's own table has `eval`, so it prints `hi` at rc 0).
#[test]
fn a_builtin_prefix_does_not_answer_the_intercept_arm() {
    let (out, err, rc) = run("true | builtin eval \"echo hi\"");
    assert_eq!(
        (out.as_str(), rc),
        ("", 1),
        "bash prints `hi` at rc 0; stderr={err}"
    );
    assert!(err.contains("not a shell builtin"), "stderr={err}");
}

/// A user function shadows an intercepted builtin name: the guard's function arm
/// answers before the intercept arm (`cd` is intercepted, and the function wins).
#[test]
fn a_function_shadows_an_intercepted_builtin_in_a_stage() {
    let (out, err, rc) = run("cd() { echo shadow; return 5; }; true | cd");
    assert_eq!((out.as_str(), rc), ("shadow\n", 5), "stderr={err}");
}

// ── task #802: the definer body spelled `( … )` ────────────────────────────────
//
// bash accepts a compound command as the definer body (POSIX's `compound_list`
// behind the name), and the `( … )` subshell is the shape it means: `f() ( echo x ); f`
// prints `x` at rc 0. Every expectation below is bash 5.3.20's measured answer.

/// The acceptance row and its spellings: the body runs, the call dispatches to it.
#[test]
fn a_paren_body_definer_runs_its_body() {
    for script in [
        "f() ( echo x ); f",
        "f() (echo x); f",
        "f()   (   echo x   )   ; f",
        "function f ( echo x ); f",
        "function f ( ) ( echo x ); f",
    ] {
        let (out, err, rc) = run(script);
        assert_eq!(
            (out.as_str(), err.as_str(), rc),
            ("x\n", "", 0),
            "script={script}"
        );
    }
}

/// The brace body is untouched by the new arm.
#[test]
fn the_brace_body_definer_still_runs() {
    let (out, err, rc) = run("f() { echo f; }; f");
    assert_eq!(
        (out.as_str(), err.as_str(), rc),
        ("f\n", "", 0),
        "stderr={err}"
    );
}

/// The paren body **forks**: bash-measured, `f() ( cd /tmp; pwd ); f; pwd` prints the
/// caller's directory, because the stored body keeps its parens and every call
/// re-runs the compound through the subshell arm. The brace arm stores the text
/// *between* the braces and runs in the current shell — the asymmetry is the
/// semantics, not a drift.
#[test]
fn a_paren_body_forks_and_a_brace_body_does_not() {
    let (out, err, rc) = run("f() ( v=leak; echo $v ); v=outer; f; echo $v");
    assert_eq!(
        (out.as_str(), err.as_str(), rc),
        ("leak\nouter\n", "", 0),
        "stderr={err}"
    );
    let (out, err, rc) = run("f() { v=leak; echo $v; }; v=outer; f; echo $v");
    assert_eq!(
        (out.as_str(), err.as_str(), rc),
        ("leak\nleak\n", "", 0),
        "stderr={err}"
    );
}

/// The body's operators are body data, and the body spans lines.
#[test]
fn a_paren_body_keeps_its_operators_and_its_newlines() {
    let (out, err, rc) = run("f() ( echo a && echo b ); f");
    assert_eq!(
        (out.as_str(), err.as_str(), rc),
        ("a\nb\n", "", 0),
        "stderr={err}"
    );
    let (out, err, rc) = run("f() (\necho x\n); f");
    assert_eq!(
        (out.as_str(), err.as_str(), rc),
        ("x\n", "", 0),
        "stderr={err}"
    );
}

/// The definer's redirect applies at every call (POSIX #2.4), behind either closer:
/// the tail claim is redirect-only and closer-agnostic, so the paren body's tail
/// travels inside the span exactly as the brace body's does.
#[test]
fn a_paren_body_takes_the_definition_redirect() {
    let dir = scratch("paren-body-redirect");
    let path = dir.join("out.txt");
    let text = path.to_str().unwrap().to_string();
    let script = format!("f() ( echo x ) > {text}; f");
    let (out, err, rc) = run(&script);
    assert_eq!(
        (out.as_str(), err.as_str(), rc),
        ("", "", 0),
        "stderr={err}"
    );
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "x\n");
    let _ = std::fs::remove_file(&path);
}

/// A here-doc written inside a paren body reaches the stored body: the append /
/// extension discriminator is `part_text`'s, the owner the brace arm uses too.
#[test]
fn a_heredoc_inside_a_paren_body_survives() {
    let (out, err, rc) = run("f() ( cat <<E\nbody\nE\n); f");
    assert_eq!(
        (out.as_str(), err.as_str(), rc),
        ("body\n", "", 0),
        "stderr={err}"
    );
}

/// The missing-closer report keeps naming the definer for every bodyless spelling,
/// and the `((` arithmetic body stays out of the opener shape (bash accepts it as an
/// arithmetic command, and its call arithmetic-errors anyway).
#[test]
fn a_bodyless_definer_still_reports_its_missing_closer() {
    for script in ["f()", "f() (", "f() ( )", "f() ()", "f() (( echo x ))"] {
        let (out, err, rc) = run(script);
        assert_eq!((out.as_str(), rc), ("", 1), "script={script}");
        assert!(
            err.contains("'f()' is missing its closing '}'"),
            "script={script}: stderr={err}"
        );
    }
}

/// The `( )`-filler leniency family: `function f ( ) { … }` is accepted today and
/// stays accepted, and the search reads the filler's `(` as filler, so the body
/// opener behind it is the real one.
#[test]
fn the_filler_paren_is_not_the_body_opener() {
    for (script, want) in [
        ("function f ( ) { echo hi; }; f", "hi\n"),
        ("function f () { echo hi; }; f", "hi\n"),
        ("f( ) { echo hi; }; f", "hi\n"),
        ("f() ( ) ( echo x ); f", "x\n"),
    ] {
        let (out, err, rc) = run(script);
        assert_eq!(
            (out.as_str(), err.as_str(), rc),
            (want, "", 0),
            "script={script}"
        );
    }
}

/// The mid-run and group placements follow the body span: a definer behind `&&`
/// claims its span, and a group body re-scans the inner definer.
#[test]
fn a_paren_body_definer_places_like_its_brace_twin() {
    let (out, err, rc) = run("true && f() ( echo x ); f");
    assert_eq!(
        (out.as_str(), err.as_str(), rc),
        ("x\n", "", 0),
        "stderr={err}"
    );
    let (out, err, rc) = run("{ f() ( echo x ); }; f");
    assert_eq!(
        (out.as_str(), err.as_str(), rc),
        ("x\n", "", 0),
        "stderr={err}"
    );
    // bash answers `f: command not found` rc 127 here — the definition dies in the
    // forked subshell, as in bash; fdshell's command-not-found is rc 1 (README).
    let (out, err, rc) = run("( f() ( echo x ) ); f");
    assert_eq!((out.as_str(), rc), ("", 1), "stderr={err}");
    assert!(err.contains("\"f\" not found"), "stderr={err}");
}

/// A fatal expansion in a user-function pipeline stage dies with the
/// stage's child (task #798): the report prints exactly once and the
/// pipeline's status is 1, while a non-fatal error from the body still
/// prints the `UserFunctionFailed` chain.
#[test]
fn a_fatal_expansion_in_a_function_stage_prints_once() {
    let (out, err, rc) = run("set -u; f(){ echo $undef; echo inner; }; cat | f; echo rc=$?");
    assert_eq!((out.as_str(), rc), ("rc=1\n", 0), "stderr={err:?}");
    assert_eq!(
        err.matches("unbound variable").count(),
        1,
        "the fatal frame must not print a second time: {err:?}"
    );
    assert!(
        !err.contains("already reported once")
            && !err.contains("user function in a pipeline stage failed"),
        "the fatal frame must not print a second time: {err:?}"
    );
    let (out, err, rc) = run("set -o posix; f(){ set -o nosuchopt; }; cat | f; echo rc=$?");
    assert_eq!((out.as_str(), rc), ("rc=1\n", 0), "stderr={err:?}");
    assert!(
        err.contains("user function in a pipeline stage failed")
            && err.contains("unknown option 'nosuchopt'"),
        "a non-fatal body error prints its chain: {err:?}"
    );
}

/// A fatal expansion in an intercepted-builtin pipeline stage dies with
/// the stage's child (task #798): `eval` re-enters the interpreter, so
/// the fatal frame is already printed when the stage arm answers, while a
/// non-fatal handler error still prints the `StageFailed` chain.
#[test]
fn a_fatal_expansion_in_an_intercepted_stage_prints_once() {
    let (out, err, rc) = run("set -u; cat | eval 'echo $undef'; echo rc=$?");
    assert_eq!((out.as_str(), rc), ("rc=1\n", 0), "stderr={err:?}");
    assert_eq!(
        err.matches("unbound variable").count(),
        1,
        "the fatal frame must not print a second time: {err:?}"
    );
    assert!(
        !err.contains("already reported once")
            && !err.contains("compound command in a pipeline stage failed"),
        "the fatal frame must not print a second time: {err:?}"
    );
    let (out, err, rc) = run("cat | cd /nonexistent-xyz; echo rc=$?");
    assert_eq!((out.as_str(), rc), ("rc=1\n", 0), "stderr={err:?}");
    assert!(
        err.contains("compound command in a pipeline stage failed") && err.contains("cd failed"),
        "a non-fatal handler error prints its chain: {err:?}"
    );
}
