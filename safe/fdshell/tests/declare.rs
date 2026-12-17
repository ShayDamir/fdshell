#![allow(clippy::unwrap_used)]

//! `declare`, `readonly` and `typeset` (task #732): the three names as
//! intercepted builtins, and the readonly attribute as the semantic core — a
//! later write and `unset` fail with bash's line while the name keeps its value.
//!
//! Every bash column was measured with `bash -c` (5.3.20) on this host and every
//! fdshell column with `target/debug/fdshell -c` on this branch before the row
//! was pinned; the `Pinned as measured` test holds the rows where the two differ,
//! each with bash's answer in the comment.
//!
//! ```text
//! readonly x=1; x=2          bash `x: readonly variable` rc 1, x keeps 1
//! readonly x=1; unset x      bash `unset: x: cannot unset: readonly variable` rc 1
//! declare -r ro=1; getopts a ro   bash `ro: readonly variable` rc 2
//! a=(1 2); declare -p a      bash `declare -a a=([0]="1" [1]="2")`
//! ```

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

/// bash-parity row: rc 0, nothing on stderr, and this stdout.
fn check(script: &str, want: &str) {
    let (out, err, code) = run(script);
    assert_eq!(code, 0, "{script:?} must succeed, stderr={err:?}");
    assert_eq!(err, "", "{script:?} must stay silent");
    assert_eq!(out, want, "{script:?}");
}

/// A bash-parity row whose report is part of the pin: rc, stdout and the
/// substring the stderr has to contain.
fn check_report(script: &str, want: &str, rc: i32, err_part: &str) {
    let (out, err, code) = run(script);
    assert_eq!(code, rc, "{script:?} stderr={err:?}");
    assert_eq!(out, want, "{script:?}");
    assert!(err.contains(err_part), "{script:?} stderr={err:?}");
}

/// The three declaration forms (row A): the variable is set, rc 0, and **not**
/// exported — only `-x` exports it.
#[test]
fn the_three_names_declare_without_exporting() {
    check("declare x=1; echo \"$x\";", "1\n");
    check("readonly x=1; echo \"$x\";", "1\n");
    check("typeset x=1; echo \"$x\";", "1\n");
    check("declare x=1; bash -c 'echo \"[$x]\"';", "[]\n");
    check("declare -x y=1; bash -c 'echo \"[$y]\"';", "[1]\n");
}

/// The core (row B): a later write answers bash's bare line at rc 1 and the name
/// keeps its value, on every spelling.
#[test]
fn a_readonly_name_refuses_every_write_spelling() {
    check_report("readonly x=1; x=2; echo \"$x\";", "1\n", 1, "sh: x: readonly variable");
    check_report("readonly x=1; x+=y; echo \"$x\";", "1\n", 1, "sh: x: readonly variable");
    check_report("readonly x=1; x=2 true; echo done;", "done\n", 0, "sh: x: readonly variable");
    check_report("readonly x=1; x=2 && echo ok;", "", 1, "sh: x: readonly variable");
    check_report("declare -r x=1; x=2; echo \"$x\";", "1\n", 1, "sh: x: readonly variable");
    check_report("typeset -r x=1; x=2; echo \"$x\";", "1\n", 1, "sh: x: readonly variable");
}

/// The array writers refuse the same name on every spelling (measured: all three
/// answer `a: readonly variable` at rc 1 in bash).
#[test]
fn a_readonly_name_refuses_the_array_writers() {
    check_report("readonly a; a=(1); echo \"$?\";", "", 1, "sh: a: readonly variable");
    check_report("readonly a; a+=(1); echo \"$?\";", "", 1, "sh: a: readonly variable");
    check_report("readonly a; a[0]=1; echo \"$?\";", "", 1, "sh: a: readonly variable");
}

/// Row C: `unset` refuses the name with its own line and keeps it. The valid
/// operands of a multi-operand `unset` still apply (bash's rule).
#[test]
fn unset_refuses_a_readonly_name_and_keeps_it() {
    check_report(
        "readonly x=1; unset x; echo \"$x\";",
        "1\n",
        0,
        "sh: unset: x: cannot unset: readonly variable",
    );
    check_report(
        "readonly x=1; y=1; unset x y; echo \"$x$y\";",
        "1\n",
        0,
        "sh: unset: x: cannot unset: readonly variable",
    );
    check_report("readonly x=1; unset \"x[0]\";", "", 1, "cannot unset: readonly variable");
}

/// Row L: the getopts epic's row is reachable now. The name write answers bash's
/// bare line at rc **2** and the name keeps its value.
#[test]
fn getopts_refuses_a_readonly_target_at_rc_two() {
    check_report(
        "declare -r ro=1; set -- -a; getopts a ro; echo \"$ro\";",
        "1\n",
        0,
        "sh: ro: readonly variable",
    );
    check("set -- -a; getopts a ro; echo \"$ro\";", "a\n");
}

/// The gate runs **before** the `PIPESTATUS` anti-sync, so a marked `PIPESTATUS`
/// makes the write report (the promise `state/shell_arrays/pipestatus.rs` makes).
#[test]
fn a_readonly_pipestatus_reports_instead_of_dropping() {
    check_report(
        "readonly PIPESTATUS; PIPESTATUS=1; echo \"$PIPESTATUS\";",
        "0\n",
        1,
        "sh: PIPESTATUS: readonly variable",
    );
    check("PIPESTATUS=1; echo \"$PIPESTATUS\";", "0\n");
}

/// The name syncs are refused with the write: `IFS`, `OPTIND` and `HISTSIZE`
/// keep their old value and the name reports.
#[test]
fn a_readonly_name_sync_keeps_the_old_value() {
    check_report("readonly IFS=z; IFS=:; echo \"$IFS\";", "z\n", 1, "sh: IFS: readonly variable");
    check_report("readonly OPTIND=9; OPTIND=1; echo \"$OPTIND\";", "9\n", 1, "OPTIND: readonly");
    check_report(
        "readonly HISTSIZE=5; HISTSIZE=1; echo \"$HISTSIZE\";",
        "5\n",
        1,
        "sh: HISTSIZE: readonly variable",
    );
}

/// The internal writers stay silent (bash's own internal writes are silent,
/// measured `readonly CMD_DURATION=1`), and `${x:=z}` is silent too.
#[test]
fn the_silent_surfaces_stay_silent() {
    check("readonly CMD_DURATION=1; echo \"$CMD_DURATION\";", "1\n");
    check("readonly x=1; echo \"${x:=z}\"; echo \"$x\";", "1\n1\n");
    check("readonly REPLY=1; read REPLY <<< z; echo \"$REPLY\";", "1\n");
}

/// Rows E and G: `-a` over a scalar bridges the scalar to index 0, and over an
/// array it leaves the store's elements alone.
#[test]
fn the_array_option_bridges_the_scalar_and_keeps_the_store() {
    check("x=hello; declare -a x; echo \"${x[0]}\"; echo \"${#x[@]}\";", "hello\n1\n");
    check("a=(1 2); declare -a a; echo \"${#a[@]}\";", "2\n");
    check("declare -a a=1; echo \"${a[0]}\";", "1\n");
    check("declare -a; echo done;", "done\n");
}

/// Rows F and I: the renderings, byte for byte.
#[test]
fn the_list_forms_render_bashs_lines() {
    check("a=(1 2); declare -p a;", "declare -a a=([0]=\"1\" [1]=\"2\")\n");
    check("x=1; declare -p x;", "declare -- x=\"1\"\n");
    check("declare -r x=1; declare -p x;", "declare -r x=\"1\"\n");
    check("x=1; declare -x x; declare -p x;", "declare -x x=\"1\"\n");
    check("readonly x=1; declare -p x;", "declare -r x=\"1\"\n");
    check("readonly x=1; unset x; declare -p x;", "declare -r x=\"1\"\n");
    check("declare -a a; a=(1 2); declare -p a;", "declare -a a=([0]=\"1\" [1]=\"2\")\n");
    check("a=(1 2); a[5]=x; declare -p a;", "declare -a a=([0]=\"1\" [1]=\"2\" [5]=\"x\")\n");
    check("a=(); declare -p a;", "declare -a a=()\n");
    check("readonly a; declare -p a;", "declare -r a\n");
    check("x=hello; declare; echo \"$?\" | grep -c .", "1\n");
}

/// The no-operand form lists every variable, and the letters filter it.
#[test]
fn the_no_operand_form_lists_every_variable() {
    check("x=1; declare | grep '^x';", "x=1\n");
    check("a=(1 2); declare | grep '^a';", "a=([0]=\"1\" [1]=\"2\")\n");
    check("declare -r x=1; declare | grep '^x';", "x=1\n");
    check("declare -x x=1; declare -xp | grep '^x';", "declare -x x=\"1\"\n");
    check("declare -x x=1; declare -p | grep -c '^declare -x x=';", "1\n");
    check("declare -r x=1; declare -rp | grep '^x';", "declare -r x=\"1\"\n");
    check("readonly x=1; readonly | grep '^x';", "declare -r x=\"1\"\n");
    check("x=1; typeset | grep '^x';", "x=1\n");
    check("x=1; typeset -p | grep '^x';", "declare -- x=\"1\"\n");
}

/// Row H: `set`'s listing carries the array shape with **no** prefix — bash's two
/// surfaces differ and both are mirrored.
#[test]
fn the_set_listing_carries_the_array_shape_without_a_prefix() {
    check("a=(1 2); set | grep '^a';", "a=([0]=\"1\" [1]=\"2\")\n");
    check("a=(); set | grep '^a';", "a=()\n");
    check("a=(1 2); a[5]=x; set | grep '^a';", "a=([0]=\"1\" [1]=\"2\" [5]=\"x\")\n");
    check("x=hello; set | grep '^x';", "x=hello\n");
    check("declare -r x=1; set | grep '^x';", "x=1\n");
}

/// Rows J and K, and the whole-word rejection message (task #166's rule): the
/// invalid-option pair at rc 2, the identifier line at rc 1, and every other
/// operand still applied.
#[test]
fn the_rejected_option_and_name_move_the_status() {
    check_report("declare -Z; echo done;", "done\n", 2, "declare: -Z: invalid option");
    check_report("readonly -Z;", "", 2, "readonly: usage: readonly");
    check_report("typeset -Z;", "", 2, "typeset: usage: typeset");
    check_report("declare x-y; echo done;", "done\n", 1, "declare: `x-y': not a valid identifier");
    check_report("declare %x=1; echo done;", "done\n", 1, "`%x=1': not a valid identifier");
    check_report("declare - x=1;", "", 1, "`-': not a valid identifier");
    check_report("declare x-y a-b; echo done;", "done\n", 1, "`x-y': not a valid identifier");
    check_report("readonly x-y a-b; echo done;", "done\n", 1, "readonly: `x-y': not a valid identifier");
    check("declare x-y z=1; echo \"$z\";", "1\n");
    check_report("declare -p nosuch;", "", 1, "declare: nosuch: not found");
    check_report("declare -p x y;", "", 1, "declare: y: not found");
    check("x=1; declare -p x nosuch; echo done;", "declare -- x=\"1\"\ndone\n");
    check_report("f() { :; }; declare -p f;", "", 1, "declare: f: not found");
}

/// `$_` is the last **expanded** operand (task #712's rule, which declare lands
/// on from day one), and the invalid-option row leaves the command word.
#[test]
fn the_last_argument_is_the_expanded_operand() {
    check("declare w=1; echo \"$_\";", "w=1\n");
    check("v=hi; declare \"w=$v\"; echo \"$_\";", "w=hi\n");
    check("declare -Z; echo \"$_\";", "-Z\n");
}

/// Pinned **as measured** (fdshell's answer; bash's in the comment, so the
/// divergence is on record). Every row here was measured against bash 5.3.20.
#[test]
fn pinned_as_measured() {
    // bash `declare: x: readonly variable` — one line. fdshell's `word_class`
    // makes `+r` a data word, so it is rejected as a name first and the readonly
    // write reports as well (the plan's out-of-scope row).
    check_report(
        "readonly x=1; declare +r x=2; echo \"$x\";",
        "1\n",
        0,
        "declare: x: readonly variable",
    );
    // bash `declare -a a=([0]="1" [1]="2")` at rc 0. `word 0` is `declare`, so
    // `parse/array_literal.rs` does not claim the statement and the intercept
    // sees `a=(1`, `2`, `)` — the tokenizer-side fix is #750's.
    check_report(
        "declare -a a=(1 2); declare -p a;",
        "declare -a a=([0]=\"(1\")\n",
        0,
        "`2': not a valid identifier",
    );
    // bash `[0]` — `-i` carries no semantics here (no integer store).
    check("declare -i xi=abc; echo \"$xi\";", "abc\n");
    // bash `declare -a a` for an empty name; fdshell reports it, because a
    // bare `-a` name leaves no store entry behind (and `set -u` then answers
    // `a: unbound variable`, which is what bash measures too).
    check_report("declare -a a; declare -p a;", "", 1, "declare: a: not found");
    // bash `declare -ar x="1"` — `$'…'` is bash's rendering; fdshell renders the
    // value verbatim inside `"` (the plan's out-of-scope row).
    check("declare -- IFS=$' \\t\\n'; declare -p IFS;", "declare -- IFS=\" \t\n\"\n");
    // bash `local -a a=(9 8)` answers `[9 8]`; fdshell's `local` rejects the
    // option words (#699's surface), so `a=(9` stores the scalar `(9`.
    check_report(
        "f() { local -a a=(9 8); echo \"[$a]\"; }; f",
        "[(9]\n",
        0,
        "not a valid identifier",
    );
    // bash `declare: -r: invalid option` — `-r` is not in readonly's optstring.
    check_report("readonly -r x=1;", "", 2, "readonly: -r: invalid option");
    // bash aborts at rc 1 in posix mode; fdshell's non-classifying reports end
    // the run in both modes (#179 family, #771 owns the decision).
    check_report(
        "set -o posix; readonly x=1; x=2; echo done;",
        "",
        1,
        "sh: x: readonly variable",
    );
}