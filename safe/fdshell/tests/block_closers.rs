#![allow(clippy::unwrap_used)]

//! The `;`-before-closer rule for `if`/`while`/`until`/`for` blocks (task
//! #301, POSIX #2.9): a block's closing keyword stands behind a command-list
//! terminator (the `;` byte, a newline, the plain `&`) **or** behind the closer
//! of the compound command that is the body's last statement — bash's grammar
//! makes the `;` after a compound command optional, so
//! `while false; do if :; then :; fi done` and `if true; then { echo a; } fi`
//! run (rc 0, bash 5.3.9, measured 2026-10-23; `master` reported the bare
//! *missing closer* error for every one of them). A block keyword written in
//! argument position is word data and never swallows the closer (the class
//! task #236 pinned); a closer glued straight behind a clause keyword reports
//! `expected ';' before 'fi'`/`'done'`.
//!
//! Every rc below is `bash -c` (5.3.9) against `fdshell -c`. Loop rows use a
//! bounded child ([`run_bounded`], the same helper as `tests/block_bodies.rs`):
//! a block whose closer is mis-paired can run the loop forever, and a
//! regression must panic with the script, not stall the suite.

mod common;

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

/// Run `script` under the harness's bounded child: the bound, the tree kill and
/// the panic shape are [`common::run_bounded`]'s; the wording is this file's own.
fn run_bounded(script: &str) -> (String, String, i32) {
    common::run_bounded(script, "its block's closer was mis-paired again")
}

/// rc 0 with this stdout.
fn ok(script: &str, want: &str) {
    let (out, err, code) = run(script);
    assert_eq!((out.as_str(), code), (want, 0), "`{script}` stderr: {err}");
}

/// rc 1 carrying this message.
fn err(script: &str, msg: &str) {
    let (out, err, code) = run(script);
    assert_eq!((out.as_str(), code), ("", 1), "`{script}` stderr: {err}");
    assert!(err.contains(msg), "`{script}` stderr: {err}");
}

/// rc 1 carrying this message, under a bounded child.
fn bounded_err(script: &str, msg: &str) {
    let (out, err, code) = run_bounded(script);
    assert_eq!((out.as_str(), code), ("", 1), "`{script}` stderr: {err}");
    assert!(err.contains(msg), "`{script}` stderr: {err}");
}

/// rc 0 with this stdout, under a bounded child.
fn bounded_ok(script: &str, want: &str) {
    let (out, err, code) = run_bounded(script);
    assert_eq!((out.as_str(), code), (want, 0), "`{script}` stderr: {err}");
}

/// The bash-accepted family: a compound command (an `if`, a group, a function
/// body, a `for`, a `while`, a `case`, a subshell) as the body's last statement
/// closes the block with no `;` in front of the closer. Every row is rc 0 in
/// bash 5.3.9; on `master` every one was rc 1 (`'…' is missing its closing
/// '…'`), because the closer behind a closer was read as an argument.
#[test]
fn a_compound_closer_before_the_closer_is_accepted() {
    for (script, want) in [
        ("while false; do if :; then :; fi done", ""),
        ("until true; do if :; then :; fi done", ""),
        ("while false; do { :; } done", ""),
        ("while false; do f() { :; } done", ""),
        ("while false; do for i in a; do :; done done", ""),
        ("while false; do case x in a) echo c ;; esac done", ""),
        ("while false; do ( : ) done", ""),
        ("while false; do while :; do break; done done", ""),
        ("for i in a; do if :; then echo f; fi done", "f\n"),
        ("for ((i=0;i<1;i++)); do if :; then echo y; fi done", "y\n"),
        ("if true; then if :; then :; fi fi", ""),
        ("if true; then { echo a; } fi", "a\n"),
        ("if true; then case x in a) echo c ;; esac fi", ""),
        ("if true; then for i in a; do :; done fi", ""),
        ("if true; then if :; then echo i; fi fi", "i\n"),
        ("if true; then echo a; else if :; then echo e; fi fi", "a\n"),
        ("until true; do { echo u; } done", ""),
    ] {
        ok(script, want);
    }
    // A `while :` body: bounded, so a mis-paired closer panics with the script.
    let (out, err, code) = run_bounded("if true; then while :; do :; break; done fi");
    assert_eq!((out.as_str(), code), ("", 0), "stderr: {err}");
}

/// The newline spelling of the same shapes (the newline *is* a `;` token, so
/// these were rc 0 before the rule and stay rc 0): the pins that keep the
/// newline path green.
#[test]
fn a_newline_before_the_closer_stays_accepted() {
    ok("while false; do\nif :; then :; fi\ndone", "");
    ok("if true; then\n{ echo a; }\nfi", "a\n");
    ok("if true; then\nif :; then :; fi\nfi", "");
    ok("for i in a; do\nif :; then echo f; fi\ndone", "f\n");
}

/// The same blocks written mid-run (behind a cond operator) and as a pipeline
/// stage: the byte-level scans read the same command-position rule, so their
/// closer is found there too. bash rc 0, `master` rc 1 (`expected 'done'` /
/// `missing 'fi'`).
#[test]
fn mid_run_and_stage_blocks_close_at_their_own_closer() {
    ok("true && while false; do if :; then echo y; fi done", "");
    ok("echo a | while false; do if :; then echo y; fi done", "");
    ok("true && if true; then { echo g; } fi", "g\n");
    ok("true && for i in a; do if :; then echo k; fi done", "k\n");
}

/// The closer glued straight behind a cond operator: bash rc 2, and the rule
/// owns the message (the `&&`/`||` pair is one word, never the plain `&` of the
/// terminator set).
///
/// Task #358's rc-identity record, in the owner-then-flipper-then-restorer
/// order. Measured 2026-10-20 on `master` `4e45653` / `task354` `69bba51`:
/// #354's body-slice rule flipped the two `||` rows (`echo a || fi`,
/// `echo a || fi; echo after`) from rc 1 to **rc 0** — the body text became
/// `echo a ||`, and a cond list ending on an operator runs its last part and
/// reports the list's rc, 0 — while the `&&` rows stayed rc 0 and the `|`/`>`
/// rows stayed rc 1. Task #301's `ensure_before_closer` (the predecessor gate
/// this file exists for) **restored rc 1 for every row here**, re-measured
/// 2026-10-28 on `f8f2cbab`; bash rc 2 throughout. A tail written behind such a
/// row runs nothing: the parse dies before the first statement, so stdout is
/// empty and `echo a >f fi` opens no file (pinned in
/// [`the_rc_1_family_stays_a_parse_error`]).
///
/// The rows that end in a dangling operator **with a terminator behind it**
/// (`echo a ||; fi`, the newline spelling) are *not* this rule's: the closer's
/// predecessor is then a legal `;`, and the report sits one layer below, in
/// the body's own cond list — owner #367 (through the terminators of #423 and
/// #424), pinned by
/// `tests/cond_blocks.rs::a_dangling_cond_operator_in_an_if_body_is_measured`
/// and `tests/block_bodies.rs::a_dangling_cond_operator_before_a_block_closer_is_measured`.
#[test]
fn a_closer_glued_behind_a_cond_operator_is_a_parse_error() {
    err("if true; then echo a && fi", "expected ';' before 'fi'");
    err("if true; then echo a || fi", "expected ';' before 'fi'");
    err(
        "if false; then :; else echo a && fi",
        "expected ';' before 'fi'",
    );
    bounded_err("while false; do : && done", "expected ';' before 'done'");
    bounded_err("while false; do : | done", "expected ';' before 'done'");
    // The tail behind the row runs nothing (the parse dies first).
    err(
        "if true; then echo a || fi; echo after",
        "expected ';' before 'fi'",
    );
    err("if true; then echo a | fi", "expected ';' before 'fi'");
    err(
        "if true; then echo a || else fi",
        "expected ';' before 'fi'",
    );
    err(
        "if true; then echo a || elif fi",
        "expected ';' before 'fi'",
    );
    // A redirection operand in front of the operator changes nothing.
    err(
        "if true; then echo a 2>&1 || fi",
        "expected ';' before 'fi'",
    );
    // A **compound** command as the last body statement: the compound-closer
    // exception above answers for the body's end, the operator word after it is
    // still no terminator.
    err(
        "if true; then for i in 1; do :; done || fi",
        "expected ';' before 'fi'",
    );
    bounded_err(
        "while false; do { echo a; } || done",
        "expected ';' before 'done'",
    );
    // The operator read by a longer body list, and the row written mid-run.
    err(
        "if true; then echo a && echo b || fi; echo tail",
        "expected ';' before 'fi'",
    );
    err(
        "true && if true; then echo a || fi",
        "expected ';' before 'fi'",
    );
    bounded_err(
        "for i in 1; do echo a || done",
        "expected ';' before 'done'",
    );
    bounded_err(
        "for i in 1; do echo a && done",
        "expected ';' before 'done'",
    );
    bounded_err(
        "while false; do echo a || done",
        "expected ';' before 'done'",
    );
    bounded_err(
        "until true; do echo a || done",
        "expected ';' before 'done'",
    );
    // The group's own closer, same decision at the group builder:
    // `expected ';' before '}'`.
    err("{ echo a || }", "expected ';' before '}'");
    // The **pipeline-stage** twin: rc parity, message family. The stage's span
    // scan never reaches the builder, so the row reports the bare
    // `missing 'fi'` (`parse/semi/closing.rs`) where the plain row above
    // reports `expected ';' before 'fi'`; unifying the two texts is the
    // closing-keyword walk's decision, not this rule's.
    err("echo x | if true; then echo a || fi", "missing 'fi'");
}

/// A block keyword in argument position is word data and never swallows the
/// closer (task #236's class, seen from the closer's side): bash rc 2, fdshell
/// rc 1 with the bare unmatched-keyword error — the closer is simply never
/// found, so the block reports it missing.
#[test]
fn a_block_keyword_in_argument_position_never_swallows_the_closer() {
    err(
        "if true; then echo a else fi",
        "'if' is missing its closing 'fi'",
    );
    bounded_err(
        "while false; do echo a else done",
        "'while' is missing its closing 'done'",
    );
    // The argument-position `do` of a `for` list stays the word list's own
    // rule (#273/#306/#310), pinned green: the body's `do` is data.
    ok("for i in a; do echo do; done", "do\n");
}

/// The accepted rc-1-vs-bash-2 family, kept pinned so a future "improvement"
/// cannot move it silently: a closer written behind an argument word, and a
/// closer glued to a redirection (its own word, so no closer predecessor).
/// `master` gives the same rc for every row; the messages are its own.
///
/// Task #309 moved the literal-brace row out of this family: a `}` is the
/// closer of a **brace** block, so in an `if` body it is a word, the body runs
/// to its end and the row is bash parity (rc 0, prints `}`) — pinned by
/// `tests/group.rs::literal_brace_argument_in_a_block_body`.
#[test]
fn the_rc_1_family_stays_a_parse_error() {
    bounded_err(
        "while :; do : done",
        "'while' is missing its closing 'done'",
    );
    err("if true; then b fi", "'if' is missing its closing 'fi'");
    err(
        "for i in a; do echo done",
        "'for' is missing its closing 'done'",
    );
    err(
        "while false; do { :; }>f done",
        "expected ';' before 'done'",
    );
    err(
        "if true; then echo a >f fi",
        "'if' is missing its closing 'fi'",
    );
    // The POSIX builtin `wait` scores the *zero* keyword delta, so it is not a
    // compound command's end and `done` behind it stays an argument (bash rc 2,
    // `master` rc 1 with this same message; the `Some(0)` row of the closer
    // arm's gate is pinned at `keywords/position/tests.rs`).
    bounded_err(
        "while false; do wait done",
        "'while' is missing its closing 'done'",
    );
    // Task #519's blast limit: a completed single-quoted body word is word data
    // (the word gate), so the closer behind it stays an argument — both quote
    // kinds, all four rows measured unchanged across the fix.
    err("if true; then 'a' fi", "'if' is missing its closing 'fi'");
    err("if true; then \"a\" fi", "'if' is missing its closing 'fi'");
    bounded_err(
        "while :; do 'a' done",
        "'while' is missing its closing 'done'",
    );
    bounded_err(
        "while :; do \"a\" done",
        "'while' is missing its closing 'done'",
    );
}

/// Task **#405**'s landing on this file's boundary: a word written *directly*
/// behind a closer — even one that looks like a keyword (a stray closer, the
/// stray `}` of no group) — is word data where bash demands a separator, so every
/// row reports the keyword-block twin of `group: unexpected word after '}'` at the
/// house rc 1 with nothing run. bash rc 2 and fdshell rc 1 are both measured on
/// 2026-11-03 (bash 5.3.9 and this build). The `;`-separated spellings of the same
/// words stay the accepted family ([`a_compound_closer_before_the_closer_is_accepted`]),
/// and so do the structural braces (`f() { if :; then :; fi }`, `tests/block_bodies.rs`).
#[test]
fn a_closer_shaped_word_directly_behind_a_closer_reports() {
    // Task #436 moved these three messages: the second closer word is in command
    // position with nothing open, and bash refuses the line (rc 2) with
    // `unexpected token` on that word — the stray report is the closer-to-bash
    // message of the house rc-1 family. The last row keeps its old message: the
    // stray word there is the brace, and the group scanner owns the brace.
    err(
        "if :; then :; fi done",
        "stray 'done' — it closes no open block",
    );
    err(
        "case x in x) echo c;; esac fi",
        "stray 'fi' — it closes no open block",
    );
    bounded_err(
        "while :; do echo a; break; done done",
        "stray 'done' — it closes no open block",
    );
    err("if :; then :; fi }", "'fi' must be followed by a separator");
}

/// The **preflight order** of task #436: a line carrying a stray closer *and* one
/// of the two lines the preflight already refuses runs nothing, and the message is
/// the earlier arm's — the `&` split first, the stray `;;` second, the stray closer
/// third (the order `script.rs` states; bash 5.3.9 refuses every row at rc 2).
#[test]
fn a_stray_closer_reports_at_preflight() {
    // A stray closer and a stray `;;`: the `;;` arm rides first.
    err(
        "echo a; fi; echo b;;",
        "stray ';;' — it only separates 'case' clauses",
    );
    // A stray closer and an invalid plain-`&` split: the async arm rides first.
    err(
        "echo a; fi & & echo b",
        "unexpected character in this context",
    );
    // Alone, the stray closer answers with its own message and names its block.
    err("echo a; fi; echo b", "stray 'fi' — it closes no open block");
}

/// The **accepted divergence** this rule opens: a nested block whose own body
/// is unparseable, written inside a body that never runs. A block body is
/// parsed only when it runs, so the compound-closer rule closes the outer block
/// and the inner statement is never parsed — rc 0 here. bash parses the whole
/// script and stops at rc 2 for every row; `master` rejected every one at rc 1
/// with its *missing-closer* error (`'while' is missing its closing 'done'`,
/// `'if' is missing its closing 'fi'`, and `expected 'done'` for the mid-run
/// and stage twins), i.e. these were the false rejections this task set out to
/// remove, and the acceptance is the rule's own side effect.
///
/// The two halves belong to other tasks, named on each row: the `for … do` word
/// list is #273/#306/#310, the opener/closer pairing (a `while` closed by an
/// `if`) is #309, the glued `||` before a `;;` is the `;;` separator rule of
/// #423, and the *message* of a body that is never parsed is the lazy-body-parse
/// family — parse block bodies eagerly and every row here reports its inner
/// error, matching bash. Pinned so a later task can tell this class from a new
/// break; a dedicated sweep (18 invalid inner statements × 8 block spellings)
/// counts 47 such rows.
#[test]
fn a_never_run_body_is_never_parsed() {
    for script in [
        // The inner `for` list has no `;` before its `do` (standalone: rc 1
        // `expected 'do'`) — the word-list rule of #273/#306/#310.
        "while false; do for i in a do :; done done",
        "if false; then for i in a do :; done fi",
        // The inner `if`/`while` has its closer glued behind a clause keyword
        // (standalone: rc 1 `expected ';' before 'fi'`/`'done'`), and an `if`
        // closing a `while` is #309's type-blind pairing.
        "while false; do if true; then fi done",
        "while false; do while true; do done done",
        // The inner arm body ends in a glued `||` before the `;;`, which the
        // `;;` separator rule of #423 accepts on its own already (standalone:
        // rc 0, bash rc 2).
        "while false; do case x in a) echo a || ;; esac done",
        // The same blocks read by the byte-level scans, mid-run and as a
        // pipeline stage: the scans own the span, the body stays unparsed.
        "true && while false; do if true; then fi done",
        "echo a | while false; do if true; then fi done",
    ] {
        let (out, err, code) = run_bounded(script);
        assert_eq!((out.as_str(), code), ("", 0), "`{script}` stderr: {err}");
    }
    // A body that *runs* does report the inner error, so the acceptance here is
    // lazy body parsing and not the closer rule.
    bounded_err(
        "while :; do if true; then fi done",
        "expected ';' before 'fi'",
    );
}

/// The rule is checked **after** the condition and **before** the bodies, so a
/// real `;`/newline in front of the closer keeps the empty-body message and an
/// empty condition keeps its own error (the message contract of tasks
/// #233/#299, unchanged by #301).
#[test]
fn a_real_terminator_keeps_the_empty_body_and_condition_messages() {
    err("if true; then; fi", "'then' body is empty");
    err("if true; then ; fi", "'then' body is empty");
    err("if true\nthen\nfi", "'then' body is empty");
    err("if true; then\n# c\nfi", "'then' body is empty");
    bounded_err("while true; do; done", "'do' body is empty");
    err("for i in a; do; done", "'do' body is empty");
    err("if ; then; fi", "missing condition");
    bounded_err("while ; do done", "expected condition");
    // The glued-closer rows of the same shapes: the `;` rule speaks first.
    err("if true; then fi", "expected ';' before 'fi'");
    err("if a; then b; else fi", "expected ';' before 'fi'");
    bounded_err("while true; do done", "expected ';' before 'done'");
    err("for i in a; do done", "expected ';' before 'done'");
}

/// The `;;` rows are the separator-side residual task #233 leaves behind: an
/// empty *token range* is what #233 rejects, and a `;;` token is not empty, so
/// these forms stay accepted here (bash rc 2). Task #423 owns that parity;
/// pinned so the split of ownership is visible.
#[test]
fn a_double_semi_body_is_the_separator_rule_not_this_one() {
    ok("if true; then echo a ;; fi", "a\n");
    err("if true; then b ;; fi", "\"b\" not found");
}

/// The glued-`(` keyword family of task **#396**'s boundary rule: `fi(x)` and
/// its five siblings split at the `(` — bash's tokenizer ends a word at a
/// metacharacter, and the one boundary rule now does too — so the keyword is
/// **recognized** and bash rejects every row with rc 2. The top level here runs
/// a lone keyword word as a command (fdshell's standing rule, rc 1), so each
/// row is pinned with its measured `"word" not found`; the split itself is the
/// change, and `wait(x)`/`time (x)` stay whole because `wait`/`time` are not on
/// the reserved list (task **#316** owns the general break).
#[test]
fn a_glued_keyword_word_is_recognized_at_the_boundary() {
    // Task #436 moved the three closer rows to the stray report: a glued keyword
    // word IS recognized at the boundary (the point of this test), and bash 5.3.9
    // refuses the line at rc 2 because nothing is open. The three non-closer
    // reserved words run as command words and keep their lookup message.
    for (script, msg) in [
        ("fi(x)", "stray 'fi' — it closes no open block"),
        ("done(x)", "stray 'done' — it closes no open block"),
        ("esac(x)", "stray 'esac' — it closes no open block"),
        ("then(x)", "\"then\" not found"),
        ("do(x)", "\"do\" not found"),
        ("in(x)", "\"in\" not found"),
    ] {
        err(script, msg);
    }
}

/// The clause keyword behind a **compound command's closer** (task #711): the
/// optional `;` this file pins for a block's *closing* keyword applies to the
/// *clause* keywords too — bash accepts `if :; then { echo a; } else { echo b; } fi`
/// and its `;`-terminated twin, the `else echo b` spelling and the `} elif`
/// spelling all at rc 0 (bash 5.3.9, measured 2026-12-09). `master` read the
/// group's `}` as the end of the `then` body and reported a stray `}` /
/// `group: unexpected word after '}'`, because [`find_preceded_by`] looked for
/// `else`/`elif` behind a `;` or a plain `&` only.
///
/// The rule is the **place** the clause keyword sits in, not the predecessor
/// byte alone: a `}` written as a command's word keeps the keyword behind it a
/// word, so `if :; then echo a } else echo b; fi` is one `echo` (bash rc 0,
/// prints `} else echo b`). The `} then` / `} do` spellings stay the accepted
/// rc-1-vs-bash-2 family — those words are not valid continuations there.
#[test]
fn a_clause_keyword_behind_a_compound_closer_is_accepted() {
    ok("if :; then { echo a; } else { echo b; } fi", "a\n");
    ok("if :; then { echo a; } else { echo b; }; fi", "a\n");
    ok("if :; then { echo a; } else echo b; fi", "a\n");
    ok("if :; then { echo a; } elif :; then { echo b; }; fi", "a\n");
    ok("if :; then echo a } else echo b; fi", "a } else echo b\n");
    bounded_err(
        "while true; do { echo a; } do echo b; done",
        "group: unexpected word after '}'",
    );
    err(
        "if :; then { echo a; } then echo b; fi",
        "group: unexpected word after '}'",
    );
}

/// A `\`+newline pair at a block's **closing** keyword is bash's plain spelling
/// (task #573): bash removes every pair *before tokenizing*, so the pair is never
/// word bytes and the closer scores. `master` reported `'…' is missing its closing
/// '…'` (`script/unclosed.rs`) for every row below, and the mid-run row ran
/// **silent** at rc 0 — the unclosed block swallowed its trailing statement.
///
/// Every row measured against `bash -c` (5.3.20) on this host, 2026-12-14, without
/// a pipeline (`$?` after `cmd | tr` is `tr`'s). Loop rows go through
/// [`run_bounded`]: a mis-paired closer must panic with the script, not stall the
/// suite. The head-gap family (a pair before `do`/`then`, task #570) is pinned in
/// `tests/cond_blocks.rs`/`tests/loops.rs`; the surfaces the keyword table does not
/// own (opener side, brace group, subshell, mid-word pairs) are task #765's.
#[test]
fn a_line_continuation_pair_at_a_closing_keyword_matches_bash() {
    // The pair in front of the closer, one row per block keyword, and the pair
    // glued to the closer's own end (the spelling #570's word-start tokenizer join
    // does not reach — the pair is mid-word there).
    bounded_ok("for i in 1 2; do echo a; \\\ndone", "a\na\n");
    bounded_ok("for i in 1 2; do echo a;\\\ndone", "a\na\n");
    bounded_ok("if true; then echo a; \\\nfi", "a\n");
    bounded_ok("while false; do echo a; \\\ndone", "");
    bounded_ok("case x in x) echo a;; \\\nesac", "a\n");
    bounded_ok("for i in 1 2; do echo a; done\\\n; echo b", "a\na\nb\n");
    bounded_ok("for i in 1 2; do echo a; done\\\n", "a\na\n");
    bounded_ok("while false; do echo a; break; done\\\n", "");
    // Both edges at once, a trailing statement behind the closer, and the
    // `until`/`fi`/`esac` twins.
    bounded_ok("for i in 1 2; do echo a; \\\ndone\\\n; echo b", "a\na\nb\n");
    bounded_ok("for i in 1 2; do echo a; \\\ndone; echo b", "a\na\nb\n");
    bounded_ok("until false; do echo a; break; \\\ndone", "a\n");
    bounded_ok("if true; then echo a; \\\nfi; echo b", "a\nb\n");
    bounded_ok("if true; then echo a; fi\\\n; echo b", "a\nb\n");
    bounded_ok("case x in x) echo a;; \\\nesac; echo b", "a\nb\n");
    bounded_ok("case x in x) echo a;; esac\\\n; echo b", "a\nb\n");
    // Nesting, the head+closer combo, and the mid-run row whose trailing
    // statement the unclosed block used to swallow.
    bounded_ok("if true; then if true; then echo a; \\\nfi; fi", "a\n");
    bounded_ok(
        "while :; do if true; then echo a; \\\nfi; break; done",
        "a\n",
    );
    bounded_ok("for i in 1 2; \\\ndo echo a; \\\ndone", "a\na\n");
    bounded_ok("true && while false; do echo a; \\\ndone; echo b", "b\n");
    // Spelling variants and the guard already at parity: a blank row, and a
    // comment row (its real newline breaks the run, so the closer is the plain
    // word the next run starts with).
    bounded_ok("for i in 1 2; do echo a; \\\n\ndone", "a\na\n");
    bounded_ok("for i in 1 2; do echo a; \\\n# c\ndone", "a\na\n");
}

/// What stays rejected, pinned so the fold's boundary is visible (bash rc 2,
/// fdshell rc 1 — the house parse-error family): the pair gluing the closer to the
/// word behind it, a quoted closer, the head-gap negatives task #570 leaves to the
/// gap rule, and the three `\` spellings that are **not** a line continuation —
/// a `\` at end of input, an escaped space and an escaped backslash. Bash's syntax
/// error there is the reason the fold reads the byte *behind* the word
/// ([`crate::bytes::continuation::continuation_free`]) instead of dropping every trailing `\`.
#[test]
fn a_closer_pair_that_is_not_a_line_continuation_stays_rejected() {
    bounded_err(
        "while false; do echo a; done\\\necho b",
        "'while' is missing its closing 'done'",
    );
    bounded_err(
        "for i in 1 2; do echo a; \"done\"",
        "'for' is missing its closing 'done'",
    );
    bounded_err("for i in 1 2 \\\ndo echo a; done", "expected 'do'");
    bounded_err("for i in 1 2; \\\n;do echo a; done", "expected 'do'");
    bounded_err(
        "for i in 1 2; do echo a; done\\",
        "'for' is missing its closing 'done'",
    );
    bounded_err(
        "while :; do echo a; break; done\\ ",
        "'while' is missing its closing 'done'",
    );
    bounded_err(
        "while :; do echo a; break; done\\\\",
        "'while' is missing its closing 'done'",
    );
}

/// Task #765's carried-over rows, both about the pair as the run's **first** word.
///
/// **c1** — the place machine (`keywords/position::after` through
/// `comment/depth_delta/word_step`) read the **raw** fragment, so the pair left the
/// place Data and the closer behind it never scored: a space or tab between the pair
/// and the closer kept the pair and the closer in one run. A fragment whose fold is
/// empty is not a word — it scores nothing and leaves the place unchanged.
///
/// **c2** — surface 3's own symptom: the consumed pair made the `#` word data instead
/// of a comment, the run swallowed it and the closer ended up glued to the comment's
/// last word. With the pair word-neutral the `#` is a comment again, it ends at the
/// pair's own newline, and `done` starts a fresh run.
///
/// Measured 2026-12-19 against `bash -c` (5.3.20) on this host, without a pipeline.
#[test]
fn a_pair_as_a_runs_first_word_leaves_the_place_unchanged() {
    bounded_ok("for i in 1 2; do echo a; \\\n done", "a\na\n");
    bounded_ok("for i in 1 2; do echo a; \t\\\n done", "a\na\n");
    bounded_ok("for i in 1 2; do echo a; \\\n# c\\\ndone", "a\na\n");
}

/// Task #765's surface 5 — the raw-span gate: `parse/semi/preceded.rs`'s predecessor
/// read through `parse::word_quoted::keyword_word` took the raw span, so the
/// predecessor token text `fi\<NL>` was not `fi` and the compound closer behind it
/// never scored. The predecessor read now folds every bare pair.
#[test]
fn a_pair_glued_to_a_compound_closer_is_a_predecessor() {
    bounded_ok("for i in 1; do if :; then :; fi\\\n done", "");
    bounded_ok("for i in 1; do if :; then :; fi \\\ndone", "");
    // The guard: a mid-word glue is `fidone`, one word — bash reports a syntax error,
    // fdshell its house parse error.
    bounded_err(
        "for i in 1; do if :; then :; fi\\\ndone",
        "'for' is missing its closing 'done'",
    );
}
