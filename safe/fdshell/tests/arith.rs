#![allow(clippy::unwrap_used)]

use std::process::Command;
use std::str;

const BIN: &str = env!("CARGO_BIN_EXE_fdshell");

fn run(script: &str) -> std::process::Output {
    Command::new(BIN)
        .args(["-c", script])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .output()
        .unwrap()
}

/// Run a script with the child's cwd set, so a relative glob pattern hits a
/// scratch dir (the harness itself runs from the repo root).
fn run_in(cwd: &str, script: &str) -> std::process::Output {
    Command::new(BIN)
        .current_dir(cwd)
        .args(["-c", script])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .output()
        .unwrap()
}

/// `$((…))` is evaluated in-process and replaced with its decimal result;
/// operators keep C precedence (`*` before `+`).
#[test]
fn arith_expansion_uses_c_precedence() {
    let output = run("echo $((2+3*4))");
    assert!(
        output.status.success(),
        "stderr={}",
        str::from_utf8(&output.stderr).unwrap()
    );
    assert_eq!(str::from_utf8(&output.stdout).unwrap().trim(), "14");
}

/// Assignment through `$((x+1))` on the right-hand side: the value is
/// expanded before the variable is set.
#[test]
fn arith_expansion_feeds_assignment() {
    let output = run("x=1; x=$((x+1)); echo $x");
    assert!(output.status.success());
    assert_eq!(str::from_utf8(&output.stdout).unwrap().trim(), "2");
}

/// Assignment inside the expression returns the new value and stores it,
/// so a later word on the same line sees the update.
#[test]
fn arith_internal_assignment_returns_and_stores() {
    let output = run("echo $((y=3)) $y");
    assert!(output.status.success());
    assert_eq!(str::from_utf8(&output.stdout).unwrap().trim(), "3 3");
}

/// The ternary picks the taken branch.
#[test]
fn arith_ternary_branches() {
    let t = run("echo $((1?2:3))");
    assert!(t.status.success());
    assert_eq!(str::from_utf8(&t.stdout).unwrap().trim(), "2");
    let f = run("echo $((0?2:3))");
    assert!(f.status.success());
    assert_eq!(str::from_utf8(&f.stdout).unwrap().trim(), "3");
}

/// An unset variable in arithmetic is 0 when `set -u` is off (no error, no
/// word-splitting). Under `set -u` the read bails; the nounset pins live in
/// `set_opts.rs` and the arith nounset tests below (task #170).
#[test]
fn arith_unset_variable_is_zero() {
    let output = run("echo $((unsetv+1))");
    assert!(
        output.status.success(),
        "stderr={}",
        str::from_utf8(&output.stderr).unwrap()
    );
    assert_eq!(str::from_utf8(&output.stdout).unwrap().trim(), "1");
}

/// Under `set -u` an unbound variable read bails on every arithmetic
/// surface (task #170) and is fatal (task #798): the run ends at the
/// failing statement with status 1 and no tail; bash 5.3.20 prints the
/// same report and its `-c` exits 127 without the tail (the accepted `-c`
/// quirk, LESSONS). Compound ops read their target, and so do `++`/`--`
/// operands.
#[test]
fn arith_nounset_bails_unbound_reads_in_shell() {
    for script in [
        "set -u; ((unsetv)); echo after",
        "set -u; let unsetv+1; echo after",
        "set -u; (( unsetx += 5 )); echo after",
        "set -u; (( unsetx ++ )); echo after",
    ] {
        let output = run(script);
        let stderr = str::from_utf8(&output.stderr).unwrap();
        let name = if script.contains("unsetx") {
            "unsetx"
        } else {
            "unsetv"
        };
        assert!(
            stderr.contains(&format!("{name}: unbound variable")),
            "{script:?} stderr={stderr}"
        );
        assert_eq!(output.status.code(), Some(1), "{script:?} stderr={stderr}");
        assert_eq!(
            str::from_utf8(&output.stdout).unwrap(),
            "",
            "{script:?}: the fatal report ends the run, stdout={}",
            str::from_utf8(&output.stdout).unwrap()
        );
    }
}

/// A pure assignment does not read its target, so it is exempt from the
/// nounset bail — both surfaces give bash's answer (measured 2026-12-07).
#[test]
fn arith_nounset_exempts_pure_assignment() {
    let output = run("set -u; (( q = 5 )); echo $?; echo after");
    assert!(
        output.status.success(),
        "stderr={}",
        str::from_utf8(&output.stderr).unwrap()
    );
    assert_eq!(str::from_utf8(&output.stdout).unwrap().trim(), "0\nafter");

    let output = run("set -u; echo $((q = 5)); echo after");
    assert!(
        output.status.success(),
        "stderr={}",
        str::from_utf8(&output.stderr).unwrap()
    );
    assert_eq!(str::from_utf8(&output.stdout).unwrap().trim(), "5\nafter");
}

/// A name reached through a variable whose value is re-evaluated as an
/// expression: the shared lookup bails the *inner* name, as bash does
/// (measured 2026-12-07). On the `$((…))`-inside-`echo` surface the failure
/// is the forked child's, so the command prints nothing and the fatal tag
/// ends the run at rc 1; bash reports and its `-c` exits 127.
#[test]
fn arith_nounset_names_the_inner_name() {
    let output = run("v2=unsetinner; set -u; echo $((v2)); echo after");
    assert!(
        str::from_utf8(&output.stderr)
            .unwrap()
            .contains("unsetinner: unbound variable"),
        "stderr={}",
        str::from_utf8(&output.stderr).unwrap()
    );
    assert_eq!(str::from_utf8(&output.stdout).unwrap(), "");
    assert_eq!(output.status.code(), Some(1));
}

/// Array subscripts in arithmetic (task #872): the subscript is a full
/// expression, reads and writes go through the array store, and under
/// `set -u` an unbound *index* name bails naming that name.
#[test]
fn arith_array_subscript_reads_and_writes() {
    let output = run("a=(10 20); echo $((a[1])) $((a[0+1]))");
    assert!(output.status.success());
    assert_eq!(str::from_utf8(&output.stdout).unwrap().trim(), "20 20");

    let output = run("a=(10 20); ((a[1]=42)); echo ${a[1]}");
    assert!(output.status.success());
    assert_eq!(str::from_utf8(&output.stdout).unwrap().trim(), "42");

    let output = run("a=(10 20); ((a[1]+=5)); ((a[1]++)); ((++a[1])); echo ${a[1]}");
    assert!(output.status.success());
    assert_eq!(str::from_utf8(&output.stdout).unwrap().trim(), "27");

    let output = run(r#"a=(10 20); let "a[1]=42"; echo rc=$? a1=${a[1]}"#);
    assert!(output.status.success());
    assert_eq!(str::from_utf8(&output.stdout).unwrap().trim(), "rc=0 a1=42");

    let output = run("a=(10 20); for ((i=a[1]; i<30; i+=10)); do echo $i; done");
    assert!(output.status.success());
    assert_eq!(str::from_utf8(&output.stdout).unwrap().trim(), "20");
}

/// Arithmetic subscripts are signed keys (task #872): `a[-1]=99` stores key
/// -1, while a braced `[-1]` still counts from the end.
#[test]
fn arith_array_subscript_negative_keys() {
    let output = run(r#"a=(10 20); ((a[-1]=99)); echo "${!a[@]} ${a[@]} ${a[-1]} $((a[-1]))""#);
    assert!(output.status.success());
    assert_eq!(
        str::from_utf8(&output.stdout).unwrap().trim(),
        "-1 0 1 99 10 20 20 99"
    );
}

/// `a[]` stays an arithmetic syntax error at rc 1 (pinned divergence: bash
/// prints `a: bad array subscript` and answers 0 at rc 0, task #872).
#[test]
fn arith_array_subscript_empty_brackets_are_a_syntax_error() {
    let output = run("a=(10 20); echo $((a[]))");
    assert!(!output.status.success());
    assert!(
        str::from_utf8(&output.stderr)
            .unwrap()
            .contains("arithmetic expression has a syntax error"),
        "stderr={}",
        str::from_utf8(&output.stderr).unwrap()
    );
}

/// Under `set -u` an unbound index name bails naming it, and an unset
/// element bails naming the array (task #872).
#[test]
fn arith_nounset_bails_on_subscript_reads() {
    for (script, name) in [
        (
            "set -u; a=(10 20); echo $((a[unsetidx]+1)); echo after",
            "unsetidx",
        ),
        ("set -u; a=(10 20); echo $((a[5])); echo after", "a"),
    ] {
        let output = run(script);
        assert!(
            str::from_utf8(&output.stderr)
                .unwrap()
                .contains(&format!("{name}: unbound variable")),
            "{script:?} stderr={}",
            str::from_utf8(&output.stderr).unwrap()
        );
        assert_eq!(output.status.code(), Some(1), "{script:?}");
        assert_eq!(str::from_utf8(&output.stdout).unwrap(), "");
    }
}

/// A pure element assignment does not read its target, so it is exempt
/// from the nounset bail (task #872).
#[test]
fn arith_nounset_exempts_element_assignment() {
    let output = run("set -u; (( a[5] = 1 )); echo $?");
    assert!(output.status.success());
    assert_eq!(str::from_utf8(&output.stdout).unwrap().trim(), "0");
}

/// `$((…))` inside a quoted word expands in place, keeping the word whole.
#[test]
fn arith_expansion_inside_quoted_word() {
    let output = run("echo \"a$((1+1))b\"");
    assert!(output.status.success());
    assert_eq!(str::from_utf8(&output.stdout).unwrap().trim(), "a2b");
}

/// Hex and leading-0 octal literals, like bash.
#[test]
fn arith_hex_and_octal_literals() {
    let output = run("echo $((0xff)) $((010))");
    assert!(output.status.success());
    assert_eq!(str::from_utf8(&output.stdout).unwrap().trim(), "255 8");
}

/// `base#number` literals (POSIX #5.3), like bash: `16#ff` is 255. The
/// `((…))` keyword form shares the lexer, and a digit outside the base is a
/// clean syntax error.
#[test]
fn arith_radix_literals() {
    let output = run("echo $((16#ff)) $((2#1010)) $((8#17)) $((36#zz))");
    assert!(
        output.status.success(),
        "stderr={}",
        str::from_utf8(&output.stderr).unwrap()
    );
    assert_eq!(
        str::from_utf8(&output.stdout).unwrap().trim(),
        "255 10 15 1295"
    );

    let bad = run("echo $((2#2))");
    let stderr = str::from_utf8(&bad.stderr).unwrap();
    assert!(
        stderr.contains("arithmetic expression has a syntax error"),
        "stderr={stderr}"
    );
    assert!(!bad.status.success());

    let kw = run("((16#ff)); echo $?");
    assert!(kw.status.success());
    assert_eq!(str::from_utf8(&kw.stdout).unwrap().trim(), "0");
}

/// Compound assignment returns the new value and updates the variable.
#[test]
fn arith_compound_assignment_updates_variable() {
    let output = run("x=7; echo $((x+=3)) $x");
    assert!(output.status.success());
    assert_eq!(str::from_utf8(&output.stdout).unwrap().trim(), "10 10");
}

/// A whole-word `$((…))` in a `for … in` list expands to its value, and the
/// body runs once per expanded word.
#[test]
fn arith_expansion_in_for_list() {
    let output = run("for i in $((1+2)) $((3*3)); do echo $i; done");
    assert!(output.status.success());
    assert_eq!(str::from_utf8(&output.stdout).unwrap().trim(), "3\n9");
}

// --- in-body substitution: `$(…)` and nested `$((…))` ---

/// `$(…)` inside a `$((…))` body runs a child and splices its output, which is
/// re-parsed as part of the arithmetic expression.
#[test]
fn arith_cmd_subst_in_body() {
    let output = run("echo $(( $(echo 1) + 1 ))");
    assert!(
        output.status.success(),
        "stderr={}",
        str::from_utf8(&output.stderr).unwrap()
    );
    assert_eq!(str::from_utf8(&output.stdout).unwrap().trim(), "2");
}

/// A nested `$((…))` inside a `$((…))` body is evaluated and spliced in place.
#[test]
fn arith_nested_arith_in_body() {
    let output = run("echo $(( $((1+2)) * 3 ))");
    assert!(
        output.status.success(),
        "stderr={}",
        str::from_utf8(&output.stderr).unwrap()
    );
    assert_eq!(str::from_utf8(&output.stdout).unwrap().trim(), "9");
}

/// A whole-word `$(( $(…)))` in a `for … in` list expands through the for-list
/// path (the word arrives with both closers intact).
#[test]
fn arith_cmd_subst_in_for_list() {
    let output = run("for i in $(( $(echo 1) + 1 )); do echo $i; done");
    assert!(
        output.status.success(),
        "stderr={}",
        str::from_utf8(&output.stderr).unwrap()
    );
    assert_eq!(str::from_utf8(&output.stdout).unwrap().trim(), "2");
}

/// A `$((…))` glued to other text inside a `for … in` word expands like it
/// does in a command argument (task #131, closes #215): `1$((1+2))` is `13`,
/// `$((1+2))x` is `3x`, and two glued forms are one word `24`.
#[test]
fn for_list_mid_word_arith_expands() {
    let output = run("for i in 1$((1+2)); do printf \"[%s]\\n\" \"$i\"; done");
    assert!(
        output.status.success(),
        "stderr={}",
        str::from_utf8(&output.stderr).unwrap()
    );
    assert_eq!(str::from_utf8(&output.stdout).unwrap().trim(), "[13]");
    let output = run("for i in $((1+2))x; do printf \"[%s]\\n\" \"$i\"; done");
    assert!(
        output.status.success(),
        "stderr={}",
        str::from_utf8(&output.stderr).unwrap()
    );
    assert_eq!(str::from_utf8(&output.stdout).unwrap().trim(), "[3x]");
    let output = run("for i in $((1+1))$((2+2)); do printf \"[%s]\\n\" \"$i\"; done");
    assert!(
        output.status.success(),
        "stderr={}",
        str::from_utf8(&output.stderr).unwrap()
    );
    assert_eq!(str::from_utf8(&output.stdout).unwrap().trim(), "[24]");
}

/// Command output as an operand: the ternary picks the taken branch.
#[test]
fn arith_cmd_subst_as_operand() {
    let output = run("echo $(( $(echo 7) > 2 ? 10 : 20 ))");
    assert!(
        output.status.success(),
        "stderr={}",
        str::from_utf8(&output.stderr).unwrap()
    );
    assert_eq!(str::from_utf8(&output.stdout).unwrap().trim(), "10");
}

/// Exceeding the capture limit inside an arithmetic substitution is a clean
/// error that names both the arithmetic substitution and the limit.
#[test]
fn arith_cmd_subst_capture_limit_fails() {
    let output = run("set --stdout-capture-limit 3; echo $(( $(printf abcd) + 1 ))");
    let stderr = str::from_utf8(&output.stderr).unwrap();
    assert!(stderr.contains("arithmetic"), "stderr={stderr}");
    assert!(stderr.contains("capture limit"), "stderr={stderr}");
    assert!(!output.status.success());
}

/// `$(…)` inside a `$((…))` also works in a double-quoted word.
#[test]
fn arith_cmd_subst_in_quoted_word() {
    let output = run("echo \"$(( $(echo 1) + 1 ))\"");
    assert!(
        output.status.success(),
        "stderr={}",
        str::from_utf8(&output.stderr).unwrap()
    );
    assert_eq!(str::from_utf8(&output.stdout).unwrap().trim(), "2");
}

/// A NUL byte in a `$(…)` capture spliced into an arithmetic body answers the
/// substitution frame the word path names for the same bytes (task #763;
/// LESSONS: "A NUL byte is reachable only at the entry points that ingest
/// outside bytes" — the #527 word-path row is
/// `tests/cmd_subst.rs::a_nul_in_captured_output_names_the_substitution`).
/// bash 5.3.20 warns `command substitution: ignored null byte in input` and
/// evaluates the rest at rc 0; fdshell reports at rc 1 on every surface that
/// enters through `arith::eval` — the word expansion, the assignment form and
/// the `((…))` command (measured 2026-12-18). The regression pin is the
/// absence of the bare syntax error: the lexer has no NUL arm, so nothing may
/// fall through to it for this input.
#[test]
fn a_nul_in_a_capture_inside_an_arith_body_names_the_substitution() {
    for script in [
        "echo $(( $(printf 'a\\0b') ))",
        "x=$(( $(printf 'a\\0b') ))",
        "(( $(printf 'a\\0b') ))",
    ] {
        let output = run(script);
        let stderr = str::from_utf8(&output.stderr).unwrap();
        assert!(!output.status.success(), "{script:?} must fail");
        assert!(
            stderr.contains("NUL byte in command-substitution output"),
            "{script:?} must name the captured output, stderr={stderr}"
        );
        assert!(
            !stderr.contains("arithmetic expression has a syntax error"),
            "{script:?} must not fall through to the lexer, stderr={stderr}"
        );
    }
}

/// A `${…}` region joins the in-body substitution pass (task #397): the region
/// is rebuilt as the tokenizer's word and run through the word path's non-split
/// substitution entry, so the braced forms — plain, default, strip, length, and
/// a nested `$(…)` inside the region — answer bash's rows on every surface that
/// enters through `arith::eval`: `$((…))`, the `((…))` command and `let` (bash
/// 5.3.9 measured 2026-11-02; the arithmetic-`for` shape is pinned in
/// `tests/loops.rs`). `${1}` is bash parity for free: the braced region
/// resolves positionals on the word path.
#[test]
fn arith_brace_region_matches_bash_on_every_surface() {
    for (script, want) in [
        ("n=2; echo $(( ${n} ))", "2"),
        ("n=2; echo $(( ${n} * 10 ))", "20"),
        ("n=2; echo $(( i<${n:-2} ))", "1"),
        ("n=2; (( i<${n:-2} )); echo rc=$?", "rc=0"),
        ("n=2; let \"i<${n:-2}\"; echo rc=$?", "rc=0"),
        ("n=2; echo $(( ${#n} ))", "1"),
        ("n=ab; echo $(( ${n#a} ))", "0"),
        ("n=2; echo $(( ${n:-$(echo 3)} + ${#n} ))", "3"),
        ("set -- 3 4; echo $(( ${1} ))", "3"),
    ] {
        let out = run(script);
        assert!(
            out.status.success(),
            "{script}: stderr={}",
            str::from_utf8(&out.stderr).unwrap()
        );
        assert_eq!(
            str::from_utf8(&out.stdout).unwrap().trim(),
            want,
            "{script}"
        );
    }
}

/// The unbraced positional and special parameters splice through the word path
/// (task #517), so every surface that enters through `arith::eval` answers
/// bash's rows: `$((…))`, the `((…))` command, `let` and the arithmetic `for`
/// (the last also pinned in `tests/loops.rs`). bash 5.3.20 measured 2026-12-14.
#[test]
fn arith_unbraced_specials_match_bash_on_every_surface() {
    for (script, want) in [
        ("set -- 3 4; echo $(( $1 + 1 ))", "4"),
        ("set -- 3 4; echo $(( $1$2 ))", "34"),
        // `$10` is `$1` then a literal `0`: the splice word is the trigger byte
        // and nothing after it, so it is never positional 10 — the same
        // one-digit rule the word path's digit arm takes since task #762.
        ("set -- 3 4; echo $(( $10 ))", "30"),
        ("set -- 3 4; echo $(( $# ))", "2"),
        ("false; echo $(( $? + 1 ))", "2"),
        // The spliced text is re-parsed, not read as a value.
        ("set -- 1+1; echo $(( $1 ))", "2"),
        ("set -- a; echo $(( $1 ))", "0"),
        // The three `IFS` shapes of the `$*` join.
        ("IFS=,; set -- 3 4; echo $(( $* ))", "4"),
        ("IFS=; set -- 3 4; echo $(( $* ))", "34"),
        // The same on the other surfaces.
        ("set -- 3 4; (( r = $1 + $2 )); echo $r", "7"),
        ("set -- 3 4; let \"r = $1 + $2\"; echo $r", "7"),
        ("set -- 3 4; for ((i=$1; i<$2; i++)); do echo $i; done", "3"),
    ] {
        let out = run(script);
        assert!(
            out.status.success(),
            "{script}: stderr={}",
            str::from_utf8(&out.stderr).unwrap()
        );
        assert_eq!(
            str::from_utf8(&out.stdout).unwrap().trim(),
            want,
            "{script}"
        );
    }
}

/// The empty-splice rows are bash parity now (task #785): an unset
/// positional and an empty `$-` splice to a zero-token body, which answers
/// `0` at rc 0 with no report — bash's empty-expression rule. The
/// remaining divergences are the `set -- 08` number-lexer row and the
/// `set -u` nounset row (whose message still names the index verbatim).
#[test]
fn arith_unbraced_specials_empty_splice_is_zero() {
    for script in ["set --; echo $(( $1 ))", "echo $(( $- ))"] {
        let out = run(script);
        assert!(
            out.status.success(),
            "{script}: stderr={}",
            str::from_utf8(&out.stderr).unwrap()
        );
        assert_eq!(str::from_utf8(&out.stdout).unwrap().trim(), "0", "{script}");
        assert!(str::from_utf8(&out.stderr).unwrap().is_empty(), "{script}");
    }
    for (script, message) in [
        // bash: `set -- 08; echo $(( $1 ))` → `value too great for base`.
        (
            "set -- 08; echo $(( $1 ))",
            "arithmetic expression has a syntax error",
        ),
        // `set -u` answers through the word path's nounset rule, naming the
        // index verbatim as bash does.
        ("set -u; echo $(( $1 ))", "1: unbound variable"),
    ] {
        let out = run(script);
        let stderr = str::from_utf8(&out.stderr).unwrap();
        assert!(stderr.contains(message), "{script}: stderr={stderr}");
        assert!(!out.status.success(), "{script}");
    }
}

/// An unset variable in a `${…}` region splices to empty, landing on
/// bash's empty-expression rule: `0` at rc 0 (task #785).
#[test]
fn arith_brace_unset_var_splices_to_zero() {
    let out = run("echo $(( ${x} ))");
    assert!(
        out.status.success(),
        "stderr={}",
        str::from_utf8(&out.stderr).unwrap()
    );
    assert_eq!(str::from_utf8(&out.stdout).unwrap().trim(), "0");
    assert!(str::from_utf8(&out.stderr).unwrap().is_empty());
}

/// An empty expression is `0` with no report (task #785, bash 5.3.20
/// measured): `let`/`(( ))` derive status 1 from the value silently, and
/// `$(( ))` prints `0`.
#[test]
fn arith_empty_expression_is_silent_zero() {
    for script in [
        r#"let ""; echo "rc=$?""#,
        r#"let "" ""; echo "rc=$?""#,
        r#"let " "; echo "rc=$?""#,
        r#"(( )); echo "rc=$?""#,
    ] {
        let out = run(script);
        assert_eq!(
            str::from_utf8(&out.stdout).unwrap().trim(),
            "rc=1",
            "{script}"
        );
        assert!(str::from_utf8(&out.stderr).unwrap().is_empty(), "{script}");
    }
    let out = run("echo $(( ))");
    assert!(out.status.success());
    assert_eq!(str::from_utf8(&out.stdout).unwrap().trim(), "0");
    assert!(str::from_utf8(&out.stderr).unwrap().is_empty());
    // An empty argument is `0`, so later arguments still run and the
    // status comes from the last one.
    let out = run(r#"let "" "x=5"; echo "rc=$? x=$x""#);
    assert_eq!(str::from_utf8(&out.stdout).unwrap().trim(), "rc=0 x=5");
    let out = run(r#"let "x=5" ""; echo "rc=$? x=$x""#);
    assert_eq!(str::from_utf8(&out.stdout).unwrap().trim(), "rc=1 x=5");
}

/// A user-written bare `( )` is not the `$((…))` scan's empty wrapper: it
/// stays a syntax error on `let` and `((…))`, and a bounded arithmetic `for`
/// reports it without running a body (bash 5.3.20 measured).
#[test]
fn arith_bare_paren_body_is_a_syntax_error() {
    for script in [r#"let "( )"; echo "rc=$?""#, r#"(( ( ) )); echo "rc=$?""#] {
        let out = run(script);
        assert_eq!(
            str::from_utf8(&out.stdout).unwrap().trim(),
            "rc=1",
            "{script}"
        );
        let stderr = str::from_utf8(&out.stderr).unwrap();
        assert!(
            stderr.contains("arithmetic expression has a syntax error"),
            "{script}: stderr={stderr}"
        );
    }
    // The condition bounds a regression that answers `0` for the init: the
    // body runs once and the loop ends, never spins forever.
    let out = run(r#"for (( ( ) ; i++ < 1 ; )); do echo body; done"#);
    let stderr = str::from_utf8(&out.stderr).unwrap();
    assert!(!out.status.success(), "stderr={stderr}");
    assert!(str::from_utf8(&out.stdout).unwrap().is_empty());
    assert!(
        stderr.contains("arithmetic expression has a syntax error"),
        "stderr={stderr}"
    );
}

/// Trailing tokens evaluate the complete prefix first: the side effects
/// stand, then the syntax error is reported (task #785).
#[test]
fn arith_trailing_tokens_evaluate_the_prefix() {
    let out = run(r#"v="1 2"; let "x = $v"; echo "rc=$? x=$x""#);
    assert_eq!(str::from_utf8(&out.stdout).unwrap().trim(), "rc=1 x=1");
    assert!(
        str::from_utf8(&out.stderr)
            .unwrap()
            .contains("syntax error")
    );
    let out = run(r#"set -- 3 4; let "x = ${*}"; echo "rc=$? x=$x""#);
    assert_eq!(str::from_utf8(&out.stdout).unwrap().trim(), "rc=1 x=3");
    assert!(
        str::from_utf8(&out.stderr)
            .unwrap()
            .contains("syntax error")
    );
    let out = run(r#"((x = 1 2)); echo "rc=$? x=$x""#);
    assert_eq!(str::from_utf8(&out.stdout).unwrap().trim(), "rc=1 x=1");
    assert!(
        str::from_utf8(&out.stderr)
            .unwrap()
            .contains("syntax error")
    );
    // The arithmetic `for`'s init prefix stands too, pinned at unit level
    // (`run/for_run/tests.rs`): a clause error aborts the loop as a resolve
    // error there, so no following `echo` runs to show it end-to-end.
    // A parse failure inside the expression leaves nothing to evaluate.
    let out = run(r#"let "x = 1 +"; echo "rc=$? x=${x-unset}""#);
    assert_eq!(str::from_utf8(&out.stdout).unwrap().trim(), "rc=1 x=unset");
}

/// The `parse_ternary` else-descent depth cap bites in a branch `&&`
/// short-circuits past, where only the parse cap can: 499 nested
/// else-parens parse and answer `0`, 500 reports `nested too deeply`
/// (mutation gate: kills the `depth + 1` → `depth * 1` mutant at that
/// site). The row lives here, not in the unit suite, because 500 paren
/// levels overflow a test thread's stack.
#[test]
fn arith_parse_depth_cap_bites_in_a_short_circuited_branch() {
    let tern = |n: usize| {
        let mut s = String::from("2");
        for _ in 0..n {
            s = format!("0 ? 1 : ({s})");
        }
        format!("let \"0 && ({s})\"; echo rc=$?")
    };
    let ok = run(&tern(499));
    assert_eq!(str::from_utf8(&ok.stdout).unwrap().trim(), "rc=1");
    assert!(str::from_utf8(&ok.stderr).unwrap().is_empty());
    let deep = run(&tern(500));
    assert_eq!(str::from_utf8(&deep.stdout).unwrap().trim(), "rc=1");
    assert!(
        str::from_utf8(&deep.stderr)
            .unwrap()
            .contains("nested too deeply"),
        "stderr={}",
        str::from_utf8(&deep.stderr).unwrap()
    );
}

/// The first bad `let` argument stops the rest, but its prefix stands.
#[test]
fn arith_let_stops_at_the_first_bad_argument() {
    let out = run(r#"let "x = 1 2" "y = 9"; echo "rc=$? x=$x y=${y-unset}""#);
    assert_eq!(
        str::from_utf8(&out.stdout).unwrap().trim(),
        "rc=1 x=1 y=unset"
    );
    assert!(
        str::from_utf8(&out.stderr)
            .unwrap()
            .contains("syntax error")
    );
}

/// A splice to an empty word list piece answers the empty-expression `0`
/// silently (the `set -- a ""` row): `x = a` is 0 and the empty piece is 0.
#[test]
fn arith_empty_positional_word_in_let_is_zero() {
    for script in [
        r#"set -- a ""; let "x = $@"; echo "rc=$? x=$x""#,
        r#"set -- a ""; let "x = ${@}"; echo "rc=$? x=$x""#,
    ] {
        let out = run(script);
        assert_eq!(
            str::from_utf8(&out.stdout).unwrap().trim(),
            "rc=1 x=0",
            "{script}"
        );
        assert!(str::from_utf8(&out.stderr).unwrap().is_empty(), "{script}");
    }
    // A lone empty piece leaves `x = ` — a parse failure inside, not empty.
    let out = run(r#"set -- ""; let "x = $@"; echo "rc=$? x=${x-unset}""#);
    assert_eq!(str::from_utf8(&out.stdout).unwrap().trim(), "rc=1 x=unset");
    assert!(
        str::from_utf8(&out.stderr)
            .unwrap()
            .contains("syntax error")
    );
}

/// Division by zero is a clean error that fails the command.
#[test]
fn arith_division_by_zero_fails_command() {
    let output = run("echo $((1/0))");
    let stderr = str::from_utf8(&output.stderr).unwrap();
    assert!(
        stderr.contains("division or modulo by zero"),
        "stderr={stderr}"
    );
    assert!(!output.status.success());
}

/// A malformed expression is a clean syntax error that fails the command.
#[test]
fn arith_malformed_expression_fails_command() {
    let output = run("echo $((1+))");
    let stderr = str::from_utf8(&output.stderr).unwrap();
    assert!(
        stderr.contains("arithmetic expression has a syntax error"),
        "stderr={stderr}"
    );
    assert!(!output.status.success());
}

/// A digit outside its base (the octal `08`, the radix `2#102`) is rejected by
/// the parser's trailing-input rule: the out-of-base digit ends the digit run
/// and lexes as its own number token. The contract at this surface is the
/// message and the exit status (the source-location line names the rejecting
/// rule, and it is not part of the promise).
#[test]
fn arith_digit_outside_base_reports_the_syntax_error_and_fails_the_command() {
    for script in [
        "echo $((08))",
        "echo $((09))",
        "echo $((0109))",
        "echo $((0109+1))",
        "echo $((2#102))",
        "echo $((2#18))",
        "echo $((9#19))",
    ] {
        let out = run(script);
        let stderr = str::from_utf8(&out.stderr).unwrap();
        assert!(
            stderr.contains("arithmetic expression has a syntax error"),
            "{script:?} stderr={stderr}"
        );
        assert_eq!(out.status.code(), Some(1), "{script:?} stderr={stderr}");
    }
}

// --- `++`/`--` and the comma operator ---

/// Post-fix `x++` yields the old value and writes the new one back; the side
/// effect is visible to the rest of the same command's words.
#[test]
fn arith_post_increment_expansion() {
    let output = run("x=3; echo $((x++)) $x");
    assert!(
        output.status.success(),
        "stderr={}",
        str::from_utf8(&output.stderr).unwrap()
    );
    assert_eq!(str::from_utf8(&output.stdout).unwrap().trim(), "3 4");
}

/// Pre-fix `++y` yields the new value.
#[test]
fn arith_pre_increment_expansion() {
    let output = run("y=3; echo $((++y)) $y");
    assert!(output.status.success());
    assert_eq!(str::from_utf8(&output.stdout).unwrap().trim(), "4 4");
}

/// Post-fix yields the old value, pre-fix the new one, and both write back.
#[test]
fn arith_decrement_expansion() {
    let output = run("x=3; echo $((x--)) $((--x)) $x");
    assert!(output.status.success());
    assert_eq!(str::from_utf8(&output.stdout).unwrap().trim(), "3 1 1");
}

/// The comma operator yields its last operand; the earlier ones run for their
/// side effects.
#[test]
fn arith_comma_operator_expansion() {
    let output = run("echo $(( (i=1, j=2, i+j) ))");
    assert!(
        output.status.success(),
        "stderr={}",
        str::from_utf8(&output.stderr).unwrap()
    );
    assert_eq!(str::from_utf8(&output.stdout).unwrap().trim(), "3");
}

/// A comma chain of assignments runs every operand, so the last one sees them.
#[test]
fn arith_comma_side_effects_persist() {
    let output = run("echo $((x=5, x*=2, x))");
    assert!(output.status.success());
    assert_eq!(str::from_utf8(&output.stdout).unwrap().trim(), "10");
}

/// `((…))` runs in-process, so an increment persists; its exit status is
/// `value == 0` (`x++` on unset `x` yields 0 → status 1).
#[test]
fn arith_increment_in_arith_command() {
    let out = run("x=0; ((x++)); echo $? $x");
    assert!(out.status.success());
    assert_eq!(str::from_utf8(&out.stdout).unwrap().trim(), "1 1");

    let comma = run("((1,2)); echo $?");
    assert!(comma.status.success());
    assert_eq!(str::from_utf8(&comma.stdout).unwrap().trim(), "0");
}

/// `let` evaluates its argument with the new operators and takes its exit
/// status from the value.
#[test]
fn arith_increment_in_let() {
    let out = run("x=3; let x++; echo $? $x");
    assert!(out.status.success());
    assert_eq!(str::from_utf8(&out.stdout).unwrap().trim(), "0 4");

    let comma = run("let \"1,2\"; echo $?");
    assert!(comma.status.success());
    assert_eq!(str::from_utf8(&comma.stdout).unwrap().trim(), "0");
}

/// Postfix `++` in a `while` condition: the loop runs while the old value is
/// below the bound, so the body sees 1, 2, 3. The loop's own exit status is the
/// body's last command — the `echo`, 0 — not the failing condition's (task
/// #164's rule; bash agrees).
#[test]
fn arith_increment_in_loop() {
    let out = run("i=0; while ((i++ < 3)); do echo $i; done");
    assert_eq!(str::from_utf8(&out.stdout).unwrap().trim(), "1\n2\n3");
    assert!(out.status.success(), "bash: rc 0 (task #164's rule)");
}

/// A `++`/`--` spaced away from its operand is still the increment token, so the
/// four spaced spellings do their side effect exactly like the glued ones on all
/// three surfaces (`$((…))`, `((…))`, `let`) — bash parity, measured 5.3.9. The
/// lexer joins the operand and the operator across whitespace on both sides: the
/// postfix reads the token stream, the prefix uses a whitespace-skipping
/// lookahead. Every row's value is distinct, so a mutant moving one row cannot
/// hide behind another.
#[test]
fn arith_spaced_increment_spellings_match_bash() {
    for (script, want) in [
        ("i=1; echo $((i ++)) $i", "1 2"),
        ("i=3; echo $((++ i)) $i", "4 4"),
        ("i=2; echo $((i --)) $i", "2 1"),
        ("i=0; echo $((-- i)) $i", "-1 -1"),
        ("i=5; ((i ++)); echo \"$? $i\"", "0 6"),
        ("i=6; ((++ i)); echo \"$? $i\"", "0 7"),
        ("i=0; ((i --)); echo \"$? $i\"", "1 -1"),
        ("i=-1; ((-- i)); echo \"$? $i\"", "0 -2"),
        ("i=8; let \"i ++\"; echo \"$? $i\"", "0 9"),
        ("i=9; let \"++ i\"; echo \"$? $i\"", "0 10"),
        ("i=1; let \"i --\"; echo \"$? $i\"", "0 0"),
        ("i=0; let \"-- i\"; echo \"$? $i\"", "0 -1"),
    ] {
        let out = run(script);
        assert!(
            out.status.success(),
            "{script}: stderr={}",
            str::from_utf8(&out.stderr).unwrap()
        );
        assert_eq!(
            str::from_utf8(&out.stdout).unwrap().trim(),
            want,
            "{script}"
        );
    }
}

/// A `++`/`--` with no operand, or a number glued after a postfix, is a clean
/// syntax error that fails the command.
#[test]
fn arith_malformed_increment_is_syntax_error() {
    for script in ["echo $((x--1))", "echo $((x++++))", "echo $((x++ +))"] {
        let out = run(script);
        let stderr = str::from_utf8(&out.stderr).unwrap();
        assert!(
            stderr.contains("arithmetic expression has a syntax error"),
            "{script:?} stderr={stderr}"
        );
        assert!(!out.status.success(), "{script:?} should fail");
    }
}

/// Deviation (pinned): a command's arguments are substituted in the forked
/// child, so a `$((…))` side effect does not reach the next statement. The
/// same-command form above (`echo $((x++)) $x`) sees it.
///
/// The fork boundary, not the spacing, is what loses the write: the spaced
/// spelling of the headline example lands on the same pinned `3\n3` (bash
/// answers `3\n4`), and both spellings stay bash parity whenever the
/// observation is inside the same command — see
/// `arith_spaced_increment_spellings_match_bash`.
#[test]
fn arith_increment_side_effect_stays_in_the_command() {
    let out = run("x=3; echo $((x++)); echo $x");
    assert!(out.status.success());
    assert_eq!(str::from_utf8(&out.stdout).unwrap().trim(), "3\n3");

    let spaced = run("x=3; echo $((x ++)); echo $x");
    assert!(spaced.status.success());
    assert_eq!(str::from_utf8(&spaced.stdout).unwrap().trim(), "3\n3");
}

/// Deviation (pinned): the `$((…))` body scan closes at the first `)` that
/// brings the depth back to 2, so an inner `(` stays inside the body and
/// fdshell accepts bodies where bash reports a command-substitution syntax
/// error. The `+` form (`$((1+2)*3)` → 9) is verified pre-existing on master;
/// the comma forms extend the same leniency.
#[test]
fn arith_inner_paren_body_is_accepted_by_paren_scan() {
    for (script, want) in [
        ("echo $((1,2)+3)", "5"),
        ("echo $((1,2)*3)", "6"),
        ("echo $((1,2,3)+1)", "4"),
        ("echo $((1+2)*3)", "9"),
    ] {
        let out = run(script);
        assert!(
            out.status.success(),
            "{script} stderr={}",
            str::from_utf8(&out.stderr).unwrap()
        );
        assert_eq!(
            str::from_utf8(&out.stdout).unwrap().trim(),
            want,
            "{script}"
        );
    }
}

/// Deviation (pinned): the leniency is confined to `$((…))` bodies. The
/// `((…))` keyword form stays strict — trailing words after the closing `))`
/// are a parse error, as in bash — and `let` reports the raw trailing-garbage
/// body as the syntax error bash also reports.
#[test]
fn arith_paren_leniency_leaves_strict_forms() {
    let cmd = run("((1,2)+3)");
    let cmd_err = str::from_utf8(&cmd.stderr).unwrap();
    assert!(
        cmd_err.contains("arithmetic command must be `((expr))` with no trailing words"),
        "stderr={cmd_err}"
    );
    assert!(!cmd.status.success());

    let out = run("let \"1,2,3)+1\"");
    let stderr = str::from_utf8(&out.stderr).unwrap();
    assert!(
        stderr.contains("arithmetic expression has a syntax error"),
        "stderr={stderr}"
    );
    assert!(!out.status.success());
}

// --- `((expr))` arithmetic command (keyword) ---

/// `((expr))` is a shell keyword: it evaluates `expr` in-process and sets the
/// exit status to `expr == 0` (0 when the value is non-zero, 1 when it is 0).
#[test]
fn arith_command_sets_exit_status() {
    let ok = run("((1+2)); echo $?");
    assert!(
        ok.status.success(),
        "stderr={}",
        str::from_utf8(&ok.stderr).unwrap()
    );
    assert_eq!(str::from_utf8(&ok.stdout).unwrap().trim(), "0");

    let zero = run("((0)); echo $?");
    assert_eq!(str::from_utf8(&zero.stdout).unwrap().trim(), "1");
}

/// `((…))` participates in `&&` / `||` cond lists.
#[test]
fn arith_command_in_cond_list() {
    let big = run("x=5; ((x>3)) && echo big");
    assert!(big.status.success());
    assert_eq!(str::from_utf8(&big.stdout).unwrap().trim(), "big");

    let no = run("((0)) || echo no");
    assert_eq!(str::from_utf8(&no.stdout).unwrap().trim(), "no");
}

/// `||` / `&&` inside the expression belong to the expression, not the cond
/// list (the cond-list splitter must not cut them).
#[test]
fn arith_command_inner_logical_operators() {
    let or = run("((1||0)); echo $?");
    assert!(
        or.status.success(),
        "stderr={}",
        str::from_utf8(&or.stderr).unwrap()
    );
    assert_eq!(str::from_utf8(&or.stdout).unwrap().trim(), "0");

    let and = run("((1&&1)); echo $?");
    assert!(and.status.success());
    assert_eq!(str::from_utf8(&and.stdout).unwrap().trim(), "0");
}

/// `|` inside the expression is a bitwise or, not a pipeline split.
#[test]
fn arith_command_inner_pipe_is_bitwise() {
    let pipe = run("((3|4)); echo $?");
    assert!(
        pipe.status.success(),
        "stderr={}",
        str::from_utf8(&pipe.stderr).unwrap()
    );
    assert_eq!(str::from_utf8(&pipe.stdout).unwrap().trim(), "0");

    let var = run("x=6; ((x|1)); echo $?");
    assert!(var.status.success());
    assert_eq!(str::from_utf8(&var.stdout).unwrap().trim(), "0");
}

/// An assignment inside the expression updates the variable (side effect).
#[test]
fn arith_command_assignment_side_effect() {
    let out = run("x=2; ((x=3)); echo $x");
    assert!(out.status.success());
    assert_eq!(str::from_utf8(&out.stdout).unwrap().trim(), "3");
}

// --- `let` builtin ---

/// `let` evaluates each argument as an arithmetic expression; the exit status
/// comes from the last one.
#[test]
fn let_builtin_evaluates_and_sets_status() {
    let val = run("let x=3+4; echo $x");
    assert!(
        val.status.success(),
        "stderr={}",
        str::from_utf8(&val.stderr).unwrap()
    );
    assert_eq!(str::from_utf8(&val.stdout).unwrap().trim(), "7");

    let ok = run("let x=3+4; echo $?");
    assert_eq!(str::from_utf8(&ok.stdout).unwrap().trim(), "0");

    let zero = run("let 0; echo $?");
    assert_eq!(str::from_utf8(&zero.stdout).unwrap().trim(), "1");
}

/// `let` takes several expressions and a quoted single-argument form.
#[test]
fn let_builtin_multiple_and_quoted_args() {
    let multi = run("let i=1 j=2; echo $i$j");
    assert!(multi.status.success());
    assert_eq!(str::from_utf8(&multi.stdout).unwrap().trim(), "12");

    let quoted = run("let \"a = 2 + 3\"; echo $a");
    assert!(quoted.status.success());
    assert_eq!(str::from_utf8(&quoted.stdout).unwrap().trim(), "5");
}

/// `let` with no argument is a clean "expression expected" error.
#[test]
fn let_builtin_no_args_is_error() {
    let out = run("let");
    let stderr = str::from_utf8(&out.stderr).unwrap();
    assert!(stderr.contains("expression expected"), "stderr={stderr}");
    assert!(!out.status.success());
}

/// A malformed expression in `((…))` or `let` is a clean syntax error.
#[test]
fn arith_command_malformed_expression_is_error() {
    let cmd = run("((1+))");
    let stderr = str::from_utf8(&cmd.stderr).unwrap();
    assert!(
        stderr.contains("arithmetic expression has a syntax error"),
        "stderr={stderr}"
    );
    assert!(!cmd.status.success());

    let let_out = run("let 1+");
    let let_stderr = str::from_utf8(&let_out.stderr).unwrap();
    assert!(
        let_stderr.contains("arithmetic expression has a syntax error"),
        "stderr={let_stderr}"
    );
    assert!(!let_out.status.success());
}

/// `((…))` works as a block condition (`while` / `if`); the body round-trips.
#[test]
fn arith_command_as_block_condition() {
    let loop_out = run("i=0; while ((i<3)); do i=$((i+1)); done; echo $i");
    assert!(
        loop_out.status.success(),
        "stderr={}",
        str::from_utf8(&loop_out.stderr).unwrap()
    );
    assert_eq!(str::from_utf8(&loop_out.stdout).unwrap().trim(), "3");

    let if_out = run("if ((1)); then echo t; fi");
    assert!(if_out.status.success());
    assert_eq!(str::from_utf8(&if_out.stdout).unwrap().trim(), "t");
}

/// A `#` comment after a `((…))` command is stripped before the parse.
#[test]
fn arith_command_with_trailing_comment() {
    let out = run("((1)) # comment");
    assert!(
        out.status.success(),
        "stderr={}",
        str::from_utf8(&out.stderr).unwrap()
    );
    assert_eq!(str::from_utf8(&out.stdout).unwrap().trim(), "");
}

/// `((x)) foo` is a clean parse error that mentions the arithmetic form.
#[test]
fn arith_command_trailing_words_is_parse_error() {
    let out = run("((x)) foo");
    let stderr = str::from_utf8(&out.stderr).unwrap();
    assert!(stderr.contains("arithmetic command"), "stderr={stderr}");
    assert!(!out.status.success());
}

/// `((1)) | cat` runs as a pipeline whose first stage is the arithmetic
/// command (task #823): the last stage's status is `$?`.
#[test]
fn arith_command_pipe_first_stage_status() {
    let one = run("((1)) | cat; echo rc=$?");
    assert_eq!(str::from_utf8(&one.stdout).unwrap().trim(), "rc=0");
    let zero = run("((0)) | cat; echo rc=$?");
    assert_eq!(str::from_utf8(&zero.stdout).unwrap().trim(), "rc=0");
    let pipe = run("((0)) | cat; echo ${PIPESTATUS[0]}");
    assert_eq!(str::from_utf8(&pipe.stdout).unwrap().trim(), "1");
}

#[test]
fn arith_command_pipe_multi_stage() {
    let out = run("((1)) | cat | wc -l; echo ${PIPESTATUS[*]}");
    let stdout = str::from_utf8(&out.stdout).unwrap();
    assert!(stdout.trim_end().ends_with("0 0 0"), "stdout={stdout:?}");
}

/// A `((x++))` first stage dies in its forked child: the write does not
/// leak into the parent (task #823).
#[test]
fn arith_command_pipe_side_effect_dies_in_the_child() {
    let out = run("x=1; ((x++)) | cat; echo ${x:-unset}");
    assert_eq!(str::from_utf8(&out.stdout).unwrap().trim(), "1");
}

/// `builtin let` bypasses the lookup and runs the `let` intercept.
#[test]
fn builtin_prefix_runs_let() {
    let out = run("builtin let x=1; echo $x");
    assert!(
        out.status.success(),
        "stderr={}",
        str::from_utf8(&out.stderr).unwrap()
    );
    assert_eq!(str::from_utf8(&out.stdout).unwrap().trim(), "1");
}

/// Depth-fix regression: `&&` / `||` inside `$(…)` / `$((…))` no longer split
/// the statement (these failed before the paren-depth scan).
#[test]
fn paren_depth_keeps_substitution_intact() {
    let or = run("x=0; y=5; echo $((x||y))");
    assert!(
        or.status.success(),
        "stderr={}",
        str::from_utf8(&or.stderr).unwrap()
    );
    assert_eq!(str::from_utf8(&or.stdout).unwrap().trim(), "1");

    let cmd = run("echo $(echo a && echo b)");
    let stdout = str::from_utf8(&cmd.stdout).unwrap();
    assert!(
        cmd.status.success(),
        "stderr={}",
        str::from_utf8(&cmd.stderr).unwrap()
    );
    assert!(
        stdout.contains('a') && stdout.contains('b'),
        "stdout={stdout}"
    );
}

/// Tasks #288 and #744: a quoted `"$@"` in a `let` argument keeps its **word
/// list**. `let`'s arguments are ordinary words, so the argument pipeline's
/// `Join::Args` boundaries are cut by `substitute/split.rs::split_word` — one
/// piece per positional — and `let "x = $@"` over `3 4` evaluates `x = 3`, then
/// `4`: bash's `x` is 3 at rc 0 (measured bash 5.3.20 — the literal one-text
/// reading `x = 3 4` is a syntax error in bash too). The numbered spellings are
/// ordinary expansions.
#[test]
fn quoted_dollar_at_in_let_keeps_the_word_list() {
    let out = run(r#"set -- 3 4; let "x = $@"; echo "rc=$? x=$x""#);
    assert!(out.status.success());
    assert_eq!(
        str::from_utf8(&out.stdout).unwrap().trim(),
        "rc=0 x=3",
        "bash: two arguments `x = 3` and `4`"
    );
    // The word-list cut also drives the status rule: with `IFS=:` over `a b`
    // the pieces are `x = a` (0) and `b` (0) — bash's rc 1, `x=0`.
    let status = run(r#"set -- a b; IFS=:; let "x = $@"; echo "rc=$? x=$x""#);
    assert_eq!(str::from_utf8(&status.stdout).unwrap().trim(), "rc=1 x=0");
    // Guard: `$1`/`$2` are ordinary expansions — one piece (`x = 3 + 4`),
    // bash's value — and `$_` is the last **expanded** piece of the list.
    let guard = run(r#"set -- 3 4; let "x = $1 + $2"; echo "$x|$_""#);
    assert!(guard.status.success());
    assert_eq!(str::from_utf8(&guard.stdout).unwrap().trim(), "7|x = 3 + 4");
}

/// Task #795: the braced `"${@}"` on `let`'s arguments reaches the **same** word
/// list as the unbraced `"$@"` of the test above — `at_star::braced_arm` routes
/// it to `modes::args_arm`, the arm the bare spelling already used, so the two
/// spellings cannot drift. The D1 join (task #177) made this row the one word
/// `x = 3 4`, an arithmetic syntax error with `x` unset; bash's row is `x = 3`
/// at rc 0 (measured bash 5.3.20). The `IFS=:` row is the word list `x = a` and
/// `b` in both spellings.
#[test]
fn braced_dollar_at_in_let_keeps_the_word_list() {
    let out = run(r#"set -- 3 4; let "x = ${@}"; echo "rc=$? x=$x""#);
    assert!(out.status.success());
    assert_eq!(
        str::from_utf8(&out.stdout).unwrap().trim(),
        "rc=0 x=3",
        "bash: two arguments `x = 3` and `4`"
    );
    let status = run(r#"set -- a b; IFS=:; let "x = ${@}"; echo "rc=$? x=$x""#);
    assert!(status.status.success());
    assert_eq!(
        str::from_utf8(&status.stdout).unwrap().trim(),
        "rc=1 x=0",
        "the pieces are `x = a` (0) and `b` (0)"
    );
}

/// Task #744: `let`'s arguments are **ordinary words** — field splitting and
/// pathname expansion included, as on every other command (measured bash
/// 5.3.20). An unquoted `$@`/`$v` splits each positional, so `set -- "1 2"; let
/// $@` and `v="1 2"; let $v` both reach the word list `1`, `2` at rc 0 with `x`
/// unset, and a `let` argument with wildcard bytes globs like any word. A
/// **quoted** argument stays one word, so its inner space is a syntax error in
/// both shells. An expansion that yields no words at all — an empty `"$@"`, a
/// `nullglob` no-match, a bare `let` — is bash's `let: expression expected`.
#[test]
fn let_arguments_are_ordinary_words() {
    for script in [
        r#"set -- 3 4; let $@; echo "rc=$? x=[$x]""#,
        r#"set -- "1 2"; let $@; echo "rc=$? x=[$x]""#,
        r#"v="1 2"; let $v; echo "rc=$? x=[$x]""#,
    ] {
        let out = run(script);
        let err = str::from_utf8(&out.stderr).unwrap();
        assert!(out.status.success(), "{script:?} stderr={err}");
        assert_eq!(
            str::from_utf8(&out.stdout).unwrap().trim(),
            "rc=0 x=[]",
            "{script:?}"
        );
    }
    // The quoted argument is one word `1 2`: both shells reject it, and
    // fdshell's report converts (task #771) — the status line carries 1.
    let quoted = run(r#"v="1 2"; let "$v"; echo "rc=$?""#);
    assert_eq!(quoted.status.code(), Some(0));
    let err = str::from_utf8(&quoted.stderr).unwrap();
    assert!(err.contains("syntax error"), "stderr={err}");
    assert_eq!(str::from_utf8(&quoted.stdout).unwrap().trim(), "rc=1");
    // bash: `expression expected` — an empty expansion and a `nullglob`
    // no-match answer the same usage error, and so does a bare `let`;
    // fdshell's report converts (task #771), the status line carries 1.
    for script in [
        r#"set --; let "$@"; echo "rc=$?""#,
        // The braced spelling (task #854): `"${@}"` with no positionals is no
        // word at all, so `let` gets zero arguments like the bare one.
        r#"set --; let "${@}"; echo "rc=$?""#,
        r#"shopt -s nullglob; let nope*; echo "rc=$?""#,
        r#"let; echo "rc=$?""#,
    ] {
        let out = run(script);
        assert_eq!(out.status.code(), Some(0), "{script:?}");
        let err = str::from_utf8(&out.stderr).unwrap();
        assert!(
            err.contains("expression expected"),
            "{script:?} stderr={err}"
        );
        assert_eq!(
            str::from_utf8(&out.stdout).unwrap().trim(),
            "rc=1",
            "{script:?}"
        );
    }
    // `let *` globs like any command word: the files `1` and `2` are the words
    // `1` and `2`, both non-zero, so rc 0 and `x` unset — bash's row.
    let scratch = testutil::scratch("arith-let-glob");
    for name in ["1", "2"] {
        std::fs::write(scratch.join(name), name.as_bytes()).unwrap();
    }
    let out = run_in(scratch.to_str().unwrap(), r#"let *; echo "rc=$? x=[$x]""#);
    let err = str::from_utf8(&out.stderr).unwrap();
    assert!(out.status.success(), "stderr={err}");
    assert_eq!(
        str::from_utf8(&out.stdout).unwrap().trim(),
        "rc=0 x=[]",
        "the globbed words are `1` and `2`"
    );
}

/// Task #743, updated by tasks #744 and #795: the braced `${@}`/`${*}` spellings
/// still reach the `Join::Text` arm on the **arithmetic-expansion** surfaces —
/// the `$(( … ))` splice runs `substitute_arg`, which stores one text and never
/// splits it (bash 5.3.20). `let` left that surface at #744, and #795 gave its
/// braced `${@}` the **word list** the bare spelling has
/// (`tests/arith.rs::braced_dollar_at_in_let_keeps_the_word_list`,
/// `tests/positional.rs::braced_dollar_at_on_the_word_surface_takes_the_unbraced_word_list`):
/// `IFS=:; let "x = ${@}"` over `a b` is the words `x = a` and `b` — bash's
/// `x=0` at rc 1, no syntax error.
#[test]
fn braced_dollar_at_on_the_arithmetic_surfaces_matches_bash() {
    let out = run(r#"IFS=:; set -- a b; let "x = ${@}"; echo "rc=$? x=$x""#);
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(str::from_utf8(&out.stdout).unwrap().trim(), "rc=1 x=0");
    // `$*` with an empty `IFS` concatenates into the splice: `34`, the text
    // arm's `$*` rule (join on the first `IFS` byte, concatenate on an empty
    // one) — not a word list, which this surface never builds.
    let glued = run(r#"IFS=; set -- 3 4; echo $(( ${*} ))"#);
    assert!(glued.status.success());
    assert_eq!(str::from_utf8(&glued.stdout).unwrap().trim(), "34");
    // A non-empty `IFS` makes the `${*}` text `3:4`, which the evaluator
    // rejects — and `${@}`'s space join `3 4` is rejected the same way.
    for script in [
        r#"IFS=:; set -- 3 4; echo $(( ${*} ))"#,
        r#"IFS=:; set -- 3 4; echo $(( ${@} ))"#,
        r#"IFS=; set -- 3 4; echo $(( ${@} ))"#,
    ] {
        let out = run(script);
        assert_eq!(out.status.code(), Some(1), "{script:?}");
        let err = str::from_utf8(&out.stderr).unwrap();
        assert!(err.contains("syntax error"), "{script:?} stderr={err}");
    }
}

/// Deep **data** reaching the evaluator is capped by the shared guard
/// (`depth.rs`): the flat chain's depth is the AST walk's, so 1 000 operators
/// compute as bash computes them, and one operator past the cap is a clean
/// converted report (task #771) — the script answers instead of aborting on a
/// stack overflow.
#[test]
fn arith_flat_chain_from_data_is_capped() {
    let script = |ops: usize| format!("d='{}1'; let \"$d\"; echo AFTER", "1+".repeat(ops));
    for ops in [900, 1000, 1001] {
        let out = run(&script(ops));
        assert_eq!(
            str::from_utf8(&out.stdout).unwrap(),
            "AFTER\n",
            "{ops} operators"
        );
        assert_eq!(out.status.code(), Some(0), "{ops} operators");
        let err = str::from_utf8(&out.stderr).unwrap();
        assert!(!err.contains("stack overflow"), "{err}");
        if ops == 1001 {
            assert!(err.contains("nested too deeply"), "{err}");
        } else {
            assert!(err.is_empty(), "{err}");
        }
    }
}

/// The other shape of the same source: nested parens make the **parse**
/// recursion linear. The parse guard counts the parser's own entry, so its
/// boundary sits one input level earlier than the eval one.
#[test]
fn arith_paren_nesting_is_capped() {
    let script = |levels: usize| {
        format!(
            "echo $(( {}1{} ))",
            "( ".repeat(levels),
            " )".repeat(levels)
        )
    };
    for (levels, want, want_rc) in [(900, "1\n", 0), (999, "1\n", 0), (1000, "", 1)] {
        let out = run(&script(levels));
        assert_eq!(
            str::from_utf8(&out.stdout).unwrap(),
            want,
            "{levels} levels"
        );
        assert_eq!(out.status.code(), Some(want_rc), "{levels} levels");
        let err = str::from_utf8(&out.stderr).unwrap();
        assert!(!err.contains("stack overflow"), "{err}");
        if want_rc == 1 {
            assert!(err.contains("nested too deeply"), "{err}");
        }
    }
}

/// A `\<newline>` pair inside a raw arithmetic body folds before expansion
/// and lexing: bash removes every pair before tokenizing, so a pair between
/// operands, inside a number or a name, or after a `;` in an arith-`for`
/// head joins the text rather than erroring. Measured on bash 5.3.20.
#[test]
fn arith_pair_inside_body_folds_before_lexing() {
    let cases = [
        ("echo $((1+\\\n2))", "3"),
        ("echo $((1\\\n+2))", "3"),
        ("echo $((1\\\n2))", "12"),
        ("xy=42; echo $((x\\\ny))", "42"),
        ("echo \"$((1+\\\n2))\"", "3"),
        ("((x=1+\\\n2)); echo $x", "3"),
        ("for ((i=0; i<2;\\\ni++)); do echo $i; done", "0\n1"),
    ];
    for (script, expected) in cases {
        let output = run(script);
        assert!(
            output.status.success(),
            "{script:?} stderr={}",
            str::from_utf8(&output.stderr).unwrap()
        );
        assert_eq!(
            str::from_utf8(&output.stdout).unwrap().trim(),
            expected,
            "script: {script:?}"
        );
    }
    // A lone backslash (not a pair) stays a syntax error, as in bash.
    let output = run(r"echo $((1\2))");
    assert!(!output.status.success());
    assert!(str::from_utf8(&output.stdout).unwrap().is_empty());
}

/// The fold is a raw-text rule only: a `\<newline>` pair that bash has
/// already tokenized — inside a single-quoted `let` word, a variable's
/// value re-evaluated by `eval_var`, an already-expanded `[[ … ]]`
/// operand, or output spliced in from a `$(…)` — is literal bytes and
/// stays a syntax error (bash 5.3.20). Error wording is unasserted: the
/// rc-1/error-shape family is the accepted divergence.
#[test]
fn arith_pair_in_tokenized_data_stays_literal() {
    // Single-quoted `let` word: `let` fails, `a` stays unset.
    let output = run("let 'a=1+\\\n2'; echo \"rc=$? a=$a\"");
    assert_eq!(
        str::from_utf8(&output.stdout).unwrap().trim(),
        "rc=1 a=",
        "stderr={}",
        str::from_utf8(&output.stderr).unwrap()
    );
    // A pair inside a nested `$((…))` of a single-quoted `let` word is
    // literal too: the nested expansion re-enters the no-fold entry.
    let output = run("let 'a=$((1+\\\n2))'; echo \"rc=$? a=$a\"");
    assert_eq!(
        str::from_utf8(&output.stdout).unwrap().trim(),
        "rc=1 a=",
        "stderr={}",
        str::from_utf8(&output.stderr).unwrap()
    );
    // A variable's value carrying a pair is not an integer expression.
    let output = run("x='1+\\\n2'; echo $((x))");
    assert!(!output.status.success());
    assert!(str::from_utf8(&output.stdout).unwrap().is_empty());
    // An expanded `[[ … ]]` operand carrying a pair reads as false.
    let output = run("x='1+\\\n2'; if [[ $x -eq 3 ]]; then echo yes; else echo no; fi");
    assert!(
        output.status.success(),
        "stderr={}",
        str::from_utf8(&output.stderr).unwrap()
    );
    assert_eq!(str::from_utf8(&output.stdout).unwrap().trim(), "no");
    // Command-substitution output spliced into a `$(( ))` body stays
    // literal: the pair inside the single quotes survives `echo`.
    let output = run("echo $(( $(echo '1+\\\n2') ))");
    assert!(!output.status.success());
    assert!(str::from_utf8(&output.stdout).unwrap().is_empty());
}

/// Task #777: an unquoted `${ … }` inside `(( … ))` is one unit for the
/// byte scanner, so a `;` or `(` inside it never closes the arithmetic
/// body early. Both rows measured against bash 5.3.20.
#[test]
fn brace_region_metacharacters_inside_arith_command() {
    for (script, want) in [
        ("a=5; (( x = ${a#;} + 1 )); echo x=$x", "x=6"),
        ("a=5; (( x = ${a#(x)} )); echo x=$x", "x=5"),
    ] {
        let output = run(script);
        assert!(
            output.status.success(),
            "{script:?} stderr={}",
            str::from_utf8(&output.stderr).unwrap()
        );
        assert_eq!(
            str::from_utf8(&output.stdout).unwrap().trim(),
            want,
            "{script:?}"
        );
    }
}
