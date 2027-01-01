#![allow(clippy::unwrap_used)]

//! `declare`, `readonly` and `typeset` (task #732): the three names as
//! intercepted builtins, and the readonly attribute as the semantic core — a
//! later write and `unset` fail with bash's line while the name keeps its value.
//!
//! Every bash column was measured with `bash -c` (5.3.20) on this host and every
//! fdshell column with `target/debug/fdshell -c` on this branch before the row
//! was pinned; `pinned_as_measured` holds the rows where the two differ, each
//! with bash's answer in the comment. `$0` is `sh` in `-c` mode, which is what
//! every report line carries.
//!
//! ```text
//! readonly x=1; x=2              bash `x: readonly variable` rc 1, x keeps 1
//! readonly x=1; unset x          bash `unset: x: cannot unset: readonly variable` rc 1
//! declare -r ro=1; getopts a ro  bash `ro: readonly variable` rc 2
//! a=(1 2); declare -p a          bash `declare -a a=([0]="1" [1]="2")`
//! ```

use std::process::{Command, Stdio};
use std::str;
use testutil::Scratch;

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

/// A row whose report is part of the pin: the call's status (`$?` of the row
/// that reports), its stdout, and the substring the stderr has to contain.
fn check_report(script: &str, want: &str, rc: i32, err_part: &str) {
    let (out, err, code) = run(script);
    assert_eq!(code, rc, "{script:?} stderr={err:?}");
    assert_eq!(out, want, "{script:?}");
    assert!(err.contains(err_part), "{script:?} stderr={err:?}");
}

/// A row that reports at rc 0 — the status it carries is the row's own `echo
/// "rc=$?"`, which is part of `want`.
fn reports(script: &str, want: &str, err_part: &str) {
    check_report(script, want, 0, err_part);
}

/// Run `script` with the child's cwd set to `dir` (the `tests/redirect.rs`
/// `run_cwd` pattern), so a redirect target would land in the scratch dir.
fn run_cwd(dir: &str, script: &str) -> (String, String, i32) {
    let output = Command::new(BIN)
        .args(["-c", script])
        .current_dir(dir)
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

/// The three declaration forms (row A): the variable is set at rc 0 and **not**
/// exported — only `-x` exports it (row D).
#[test]
fn the_three_names_declare_without_exporting() {
    check("declare x=1; echo \"$x\";", "1\n");
    check("readonly x=1; echo \"$x\";", "1\n");
    check("typeset x=1; echo \"$x\";", "1\n");
    check("declare x=1; bash -c 'echo \"[$x]\"';", "[]\n");
    check("declare -x y=1; bash -c 'echo \"[$y]\"';", "[1]\n");
    check("declare x=1 x=2; echo \"$x\";", "2\n");
    check("readonly x=1 y=2; echo \"$x $y\";", "1 2\n");
    check("declare -- x=1; echo \"$x\";", "1\n");
}

/// The core (row B): a later write answers bash's bare line and the name keeps
/// its value, on every spelling of an ordinary assignment. The rows are fdshell's
/// own continuation shape: the run-arm write reports and sets status 1 while the
/// run continues, where bash's readonly violation **kills the line remainder**
/// (`readonly x=1; x=2; echo after` prints no `after` in bash, rc 1) — the
/// recorded divergence (attachment 2372's family).
#[test]
fn a_readonly_name_refuses_every_write_spelling() {
    reports(
        "readonly x=1; x=2; echo \"rc=$?\"; echo \"$x\";",
        "rc=1\n1\n",
        "x: readonly variable",
    );
    reports(
        "readonly x=1; x+=y; echo \"rc=$?\"; echo \"$x\";",
        "rc=1\n1\n",
        "x: readonly variable",
    );
    reports(
        "readonly x=1; x=2 true; echo done;",
        "done\n",
        "x: readonly variable",
    );
    check_report(
        "readonly x=1; x=2 && echo ok;",
        "",
        1,
        "x: readonly variable",
    );
    reports(
        "declare -r x=1; x=2; echo \"rc=$?\";",
        "rc=1\n",
        "x: readonly variable",
    );
    reports(
        "typeset -r x=1; x=2; echo \"rc=$?\";",
        "rc=1\n",
        "x: readonly variable",
    );
    reports(
        "readonly x=1; eval 'x=2'; echo \"rc=$?\";",
        "rc=1\n",
        "x: readonly variable",
    );
    reports(
        "readonly x=1; ( x=2 ); echo \"rc=$?\";",
        "rc=1\n",
        "x: readonly variable",
    );
}

/// The array writers refuse the same name on every spelling (bash measures all
/// three at rc 1 with `a: readonly variable`).
#[test]
fn a_readonly_name_refuses_the_array_writers() {
    reports(
        "readonly a; a=(1); echo \"rc=$?\";",
        "rc=1\n",
        "a: readonly variable",
    );
    reports(
        "readonly a; a+=(1); echo \"rc=$?\";",
        "rc=1\n",
        "a: readonly variable",
    );
    reports(
        "readonly a; a[0]=1; echo \"rc=$?\";",
        "rc=1\n",
        "a: readonly variable",
    );
}

/// Each surface answers its **own** wording for a refused operand: `declare`,
/// `typeset`, `local` and `unset` are labelled; `readonly`, `export`, `let`,
/// `((…))`, `for`, `read` and `getopts` are not (every row measured).
#[test]
fn each_surface_keeps_its_own_wording() {
    reports(
        "readonly x=1; declare x=2; echo \"rc=$?\";",
        "rc=1\n",
        "declare: x: readonly",
    );
    reports(
        "readonly x=1; typeset x=2; echo \"rc=$?\";",
        "rc=1\n",
        "typeset: x: readonly",
    );
    reports(
        "readonly x=1; declare -x x=2; echo \"rc=$?\";",
        "rc=1\n",
        "declare: x: readonly",
    );
    reports(
        "readonly x=1; readonly x=2; echo \"rc=$?\";",
        "rc=1\n",
        "x: readonly variable",
    );
    reports(
        "readonly x=1; export x=2; echo \"rc=$?\";",
        "rc=1\n",
        "x: readonly variable",
    );
    reports(
        "readonly x=1; let x=2; echo \"rc=$?\";",
        "rc=1\n",
        "x: readonly variable",
    );
    reports(
        "readonly x=1; ((x=2)); echo \"rc=$?\";",
        "rc=1\n",
        "x: readonly variable",
    );
    check_report(
        "readonly x=1; for x in a; do :; done;",
        "",
        1,
        "x: readonly variable",
    );
    reports(
        "readonly x=1; read x <<< z; echo \"rc=$?\";",
        "rc=1\n",
        "x: readonly variable",
    );
    reports(
        "readonly x=1; f() { local x=2; echo \"$x\"; }; f",
        "1\n",
        "local: x: readonly variable",
    );
}

/// Row C: `unset` refuses the name with its own line at rc 1 and keeps it. The
/// valid operands of a multi-operand `unset` still apply (bash's rule).
#[test]
fn unset_refuses_a_readonly_name_and_keeps_it() {
    reports(
        "readonly x=1; unset x; echo \"rc=$?\"; echo \"$x\";",
        "rc=1\n1\n",
        "unset: x: cannot unset: readonly variable",
    );
    reports(
        "readonly x=1; y=1; unset x y; echo \"rc=$?\"; echo \"$x$y\";",
        "rc=1\n1\n",
        "unset: x: cannot unset: readonly variable",
    );
    reports(
        "readonly x=1; unset \"x[0]\"; echo \"rc=$?\"; echo \"$x\";",
        "rc=1\n1\n",
        "cannot unset: readonly variable",
    );
    check("x=1; unset x; echo \"$?\";", "0\n");
    // Two operands: the refused one reports and the valid one is still unset.
    reports(
        "readonly x=1; y=1; unset x y; echo \"rc=$?\"; echo \"$x$y\";",
        "rc=1\n1\n",
        "unset: x: cannot unset: readonly variable",
    );
}

/// Row L: the getopts epic's row is reachable now. The name write answers bash's
/// bare line at rc **2** and the name keeps its value.
#[test]
fn getopts_refuses_a_readonly_target_at_rc_two() {
    reports(
        "declare -r ro=1; set -- -a; getopts a ro; echo \"$ro\";",
        "1\n",
        "ro: readonly variable",
    );
    check("set -- -a; getopts a ro; echo \"$ro\";", "a\n");
}

/// The gate runs **before** the `PIPESTATUS` anti-sync, so a marked `PIPESTATUS`
/// makes the write report (the promise `state/shell_arrays/pipestatus.rs` makes).
#[test]
fn a_readonly_pipestatus_reports_instead_of_dropping() {
    reports(
        "readonly PIPESTATUS; PIPESTATUS=1; echo \"rc=$?\"; echo \"$PIPESTATUS\";",
        "rc=1\n0\n",
        "PIPESTATUS: readonly variable",
    );
    check("PIPESTATUS=1; echo \"$PIPESTATUS\";", "0\n");
}

/// The name syncs are refused with the write: `IFS`, `OPTIND` and `HISTSIZE`
/// keep their old value and the name reports.
#[test]
fn a_readonly_name_sync_keeps_the_old_value() {
    reports(
        "readonly IFS=z; IFS=:; echo \"rc=$?\"; echo \"$IFS\";",
        "rc=1\nz\n",
        "IFS: readonly",
    );
    reports(
        "readonly OPTIND=9; OPTIND=1; echo \"rc=$?\"; echo \"$OPTIND\";",
        "rc=1\n9\n",
        "OPTIND: readonly",
    );
    reports(
        "readonly HISTSIZE=5; HISTSIZE=1; echo \"rc=$?\"; echo \"$HISTSIZE\";",
        "rc=1\n5\n",
        "HISTSIZE: readonly",
    );
}

/// The internal writers stay silent (bash's own internal writes are silent,
/// measured `readonly CMD_DURATION=1`), `${x:=z}` is silent, and `read` reports
/// through its own target at rc 1.
#[test]
fn the_silent_surfaces_stay_silent() {
    check("readonly CMD_DURATION=1; echo \"$CMD_DURATION\";", "1\n");
    check("readonly x=1; echo \"${x:=z}\"; echo \"$x\";", "1\n1\n");
    reports(
        "readonly REPLY=1; read REPLY <<< z; echo \"rc=$?\";",
        "rc=1\n",
        "REPLY: readonly variable",
    );
    // The no-target branch takes the same door: `read` with no name writes
    // REPLY, and a readonly REPLY refuses it at rc 1.
    reports(
        "readonly REPLY=1; read <<< z; echo \"rc=$?\";",
        "rc=1\n",
        "REPLY: readonly variable",
    );
}

/// Rows E and G: `-a` over a scalar bridges the scalar to index 0, and over an
/// array it leaves the store's elements alone.
#[test]
fn the_array_option_bridges_the_scalar_and_keeps_the_store() {
    check(
        "x=hello; declare -a x; echo \"${x[0]}\"; echo \"${#x[@]}\";",
        "hello\n1\n",
    );
    check("a=(1 2); declare -a a; echo \"${#a[@]}\";", "2\n");
    check("declare -a a=1; echo \"${a[0]}\";", "1\n");
    // The no-operand `-a` form lists every array name, and the shell now carries
    // one (task #772): bash lists `BASH_VERSINFO` in the same place with the same
    // `-ar` prefix (measured, bash 5.3.20), so the row is the shape's own.
    check(
        "declare -a; echo done;",
        "declare -ar BASH_VERSINFO=([0]=\"0\" [1]=\"1\" [2]=\"0\")\ndone\n",
    );
    // `-a` over a readonly name is the one bare form that reports (measured:
    // `declare x`, `declare -x x` and `declare -r x` all answer rc 0).
    reports(
        "readonly a; declare -a a; echo \"rc=$?\";",
        "rc=1\n",
        "declare: a: readonly",
    );
    // A bare `-x` name marks the export attribute with no value; the child sees
    // **no row**, exactly as `export NAME` does (task #768 — bash's exported,
    // unset; the `[]` below holds because the name stays unset either way).
    check("declare -x y; bash -c 'echo \"[$y]\"';", "[]\n");
}

/// Rows F and I: the renderings, byte for byte.
#[test]
fn the_list_forms_render_bashs_lines() {
    check(
        "a=(1 2); declare -p a;",
        "declare -a a=([0]=\"1\" [1]=\"2\")\n",
    );
    check("x=1; declare -p x;", "declare -- x=\"1\"\n");
    check("declare -r x=1; declare -p x;", "declare -r x=\"1\"\n");
    check("x=1; declare -x x; declare -p x;", "declare -x x=\"1\"\n");
    check("readonly x=1; declare -p x;", "declare -r x=\"1\"\n");
    reports(
        "readonly x=1; unset x; declare -p x;",
        "declare -r x=\"1\"\n",
        "cannot unset",
    );
    check(
        "declare -a a; a=(1 2); declare -p a;",
        "declare -a a=([0]=\"1\" [1]=\"2\")\n",
    );
    check(
        "a=(1 2); a[5]=x; declare -p a;",
        "declare -a a=([0]=\"1\" [1]=\"2\" [5]=\"x\")\n",
    );
    check("a=(); declare -p a;", "declare -a a=()\n");
    check("readonly a; declare -p a;", "declare -r a\n");
    check(
        "x=1; declare -p x x;",
        "declare -- x=\"1\"\ndeclare -- x=\"1\"\n",
    );
}

/// The no-operand form lists every variable and the letters filter it; the
/// display form is the prefixed one whenever an attribute letter is given.
#[test]
fn the_no_operand_form_lists_every_variable() {
    check("x=1; declare | grep '^x=';", "x=1\n");
    check(
        "a=(1 2); declare | grep '^a=';",
        "a=([0]=\"1\" [1]=\"2\")\n",
    );
    check("declare -r x=1; declare | grep '^x=';", "x=1\n");
    check(
        "declare -r x=1; declare -rp | grep '^declare -r x';",
        "declare -r x=\"1\"\n",
    );
    check(
        "declare -r x=1; declare -r | grep '^declare -r x';",
        "declare -r x=\"1\"\n",
    );
    check(
        "declare -x x=1; declare -xp | grep '^declare -x x';",
        "declare -x x=\"1\"\n",
    );
    check(
        "declare -x x=1; declare -x | grep '^declare -x x';",
        "declare -x x=\"1\"\n",
    );
    check(
        "declare -x x=1; declare -p | grep -c '^declare -x x=';",
        "1\n",
    );
    check(
        "readonly x=1; readonly | grep '^declare -r x';",
        "declare -r x=\"1\"\n",
    );
    check(
        "readonly x=1; readonly -p | grep '^declare -r x';",
        "declare -r x=\"1\"\n",
    );
    check("x=1; typeset | grep '^x=';", "x=1\n");
    check(
        "x=1; typeset -p | grep '^declare -- x';",
        "declare -- x=\"1\"\n",
    );
    // The listing is sorted by name — the `sed` pair pins the order, which a
    // `grep` cannot see.
    check("a=2; z=1; declare | sed -n '/^a=/p;/^z=/p';", "a=2\nz=1\n");
    check(
        "a=2; z=1; declare -p | sed -n '/^declare -- a=/p;/^declare -- z=/p';",
        "declare -- a=\"2\"\ndeclare -- z=\"1\"\n",
    );
}

/// Row H: `set`'s listing carries the array shape with **no** prefix — bash's two
/// surfaces differ and both are mirrored.
#[test]
fn the_set_listing_carries_the_array_shape_without_a_prefix() {
    check("a=(1 2); set | grep '^a=';", "a=([0]=\"1\" [1]=\"2\")\n");
    check("a=(); set | grep '^a=';", "a=()\n");
    check(
        "a=(1 2); a[5]=x; set | grep '^a=';",
        "a=([0]=\"1\" [1]=\"2\" [5]=\"x\")\n",
    );
    check("x=hello; set | grep '^x=';", "x=hello\n");
    check("declare -r x=1; set | grep '^x=';", "x=1\n");
    check("declare -x x=1; set | grep '^x=';", "x=1\n");
}

/// Rows J and K, and the whole-word rejection message (task #166's rule): the
/// invalid-option pair at rc 2, the identifier line at rc 1, and every other
/// operand still applied.
#[test]
fn the_rejected_option_and_name_move_the_status() {
    reports(
        "declare -Z; echo \"rc=$?\";",
        "rc=2\n",
        "declare: -Z: invalid option",
    );
    reports(
        "readonly -Z; echo \"rc=$?\";",
        "rc=2\n",
        "readonly: usage: readonly",
    );
    reports(
        "typeset -Z; echo \"rc=$?\";",
        "rc=2\n",
        "typeset: usage: typeset",
    );
    reports(
        "declare x-y; echo \"rc=$?\";",
        "rc=1\n",
        "declare: `x-y': not a valid identifier",
    );
    reports(
        "declare %x=1; echo \"rc=$?\";",
        "rc=1\n",
        "`%x=1': not a valid identifier",
    );
    reports(
        "declare - x=1; echo \"rc=$?\";",
        "rc=1\n",
        "`-': not a valid identifier",
    );
    reports(
        "declare x-y a-b; echo \"rc=$?\";",
        "rc=1\n",
        "`a-b': not a valid identifier",
    );
    reports(
        "readonly x-y a-b; echo \"rc=$?\";",
        "rc=1\n",
        "readonly: `x-y': not a valid identifier",
    );
    reports(
        "declare x-y z=1; echo \"$z\";",
        "1\n",
        "`x-y': not a valid identifier",
    );
    reports(
        "declare -p nosuch; echo \"rc=$?\";",
        "rc=1\n",
        "declare: nosuch: not found",
    );
    reports(
        "declare -p x y; echo \"rc=$?\";",
        "rc=1\n",
        "declare: y: not found",
    );
    reports(
        "x=1; declare -p x nosuch; echo \"rc=$?\";",
        "declare -- x=\"1\"\nrc=1\n",
        "declare: nosuch: not found",
    );
    reports(
        "f() { :; }; declare -p f; echo \"rc=$?\";",
        "rc=1\n",
        "declare: f: not found",
    );
}

/// Task #776: the append form stays a rejection on `declare`/`typeset`/
/// `readonly` (only `local` and `export` adopt it) — the identifier line,
/// naming the whole word with its `+`, rc 1, and no store, byte-identical to
/// the `a+`-name rejection this surface had before. Bash appends there
/// (`declare a+=x` → `a=[x]`); this pin records the divergence.
#[test]
fn an_append_operand_stays_a_rejection() {
    reports(
        "declare a+=x; echo \"rc=$? a=[$a]\";",
        "rc=1 a=[]\n",
        "declare: `a+=x': not a valid identifier",
    );
    reports(
        "typeset a+=x; echo \"rc=$? a=[$a]\";",
        "rc=1 a=[]\n",
        "typeset: `a+=x': not a valid identifier",
    );
    reports(
        "readonly a+=x; echo \"rc=$? a=[$a]\";",
        "rc=1 a=[]\n",
        "readonly: `a+=x': not a valid identifier",
    );
    reports(
        "readonly x=1; declare x+=y; echo \"rc=$? x=$x\";",
        "rc=1 x=1\n",
        "declare: `x+=y': not a valid identifier",
    );
    // A valid operand still applies in order.
    reports(
        "declare a+=x z=1; echo \"rc=$? z=$z\";",
        "rc=1 z=1\n",
        "declare: `a+=x': not a valid identifier",
    );
}

/// `$_` is the last **expanded** operand (task #712's rule, which declare lands
/// on from day one), and the invalid-option row leaves the command word.
#[test]
fn the_last_argument_is_the_expanded_operand() {
    check("declare w=1; echo \"$_\";", "w=1\n");
    check("v=hi; declare \"w=$v\"; echo \"$_\";", "w=hi\n");
    reports("declare -Z; echo \"$_\";", "declare\n", "invalid option");
}

/// Task #800: a glued `NAME=(w1 w2 …)` operand is **one** operand of the
/// declaration surface, so the words behind the `=` stop leaking to the builtin
/// as identifiers. The claim is the statement arm's own rule — the same word
/// predicates (`parse/array_literal/words.rs`) over the same borrowed word view —
/// and the elements go through the ordinary per-word pipeline. Every row was
/// measured against bash 5.3.20 on this host first.
#[test]
fn a_glued_array_region_is_one_operand() {
    let cases: &[(&str, &str)] = &[
        // The four surfaces, and the region implies the array with or without `-a`.
        ("declare -a m=(1 2); echo \"${m[0]}\";", "1\n"),
        ("declare m=(1 2); echo \"${m[0]}\";", "1\n"),
        ("typeset -a m=(1 2); echo \"${m[1]}\";", "2\n"),
        ("readonly m=(1 2); echo \"${m[0]}\";", "1\n"),
        ("export m=(1 2); echo \"${m[0]}\";", "1\n"),
        // Two regions, one call.
        (
            "declare -a m=(1 2) n=(3 4); echo \"${m[0]}${n[1]}\";",
            "14\n",
        ),
        // The region implies `-a` in the listing, and the attributes compose.
        (
            "declare -a m=(1 2); declare -p m; echo \"rc=$?\";",
            "declare -a m=([0]=\"1\" [1]=\"2\")\nrc=0\n",
        ),
        (
            "declare m=(1 2); declare -p m;",
            "declare -a m=([0]=\"1\" [1]=\"2\")\n",
        ),
        (
            "declare -x m=(1 2); declare -p m;",
            "declare -ax m=([0]=\"1\" [1]=\"2\")\n",
        ),
        // The empty region, a quoted element, the `--` terminator.
        ("declare -a m=(); echo \"${#m[@]}\";", "0\n"),
        (
            "declare -a m=( \"a b\" c ); echo \"[${m[0]}][${m[1]}]\";",
            "[a b][c]\n",
        ),
        ("declare -- m=(1 2); echo \"${m[0]}\";", "1\n"),
        // Every element word runs the argument pipeline on its own.
        ("n=\"1 2\"; declare -a m=($n); echo \"${#m[@]}\";", "2\n"),
        ("n=5; declare -a m=($n); echo \"${m[0]}\";", "5\n"),
    ];
    for (script, want) in cases {
        check(script, want);
    }
    // `$_` is the region's **name**, not the whole word (R8).
    check("declare -a m=(1 2); echo \"$_\";", "m\n");
    // The region's end is an **unquoted** `)` word (R6): a quoted one is element
    // data, which bash measures as two elements too.
    check("declare -a m=(1 \")\"); echo \"${#m[@]}\";", "2\n");
    // The marks land on the region as they do on the scalar: `-r` marks the name
    // (so a later write is refused) and `-x` the export attribute.
    check(
        "declare -rx m=(1 2); declare -p m;",
        "declare -arx m=([0]=\"1\" [1]=\"2\")\n",
    );
    reports(
        "declare -r m=(1 2); declare -a m=(3 4); echo \"rc=$?\"; echo \"${m[0]}\";",
        "rc=1\n1\n",
        "sh: m: readonly variable",
    );
    reports(
        "readonly m=(1 2); declare -a m=(3 4); echo \"rc=$?\"; echo \"${m[0]}\";",
        "rc=1\n1\n",
        "sh: m: readonly variable",
    );
    // A region whose name the rule rejects reports **the name** (R8): bash has no
    // row for the shape — it is a parse error there.
    reports(
        "declare -a 1abc=(1 2); echo \"rc=$?\";",
        "rc=1\n",
        "declare: `1abc'",
    );
    reports(
        "declare x-y=(1 2); echo \"rc=$?\";",
        "rc=1\n",
        "declare: `x-y'",
    );
    // The words *behind* a closed region are ordinary operands again (R1): the
    // leak stays for them, and the array is still assigned.
    reports(
        "declare -a m=(1 2) 2 3; echo \"rc=$?\"; echo \"${m[0]}\";",
        "rc=1\n1\n",
        "declare: `2': not a valid identifier",
    );
}

/// A redirect word inside a declaration-surface region stays the command's
/// redirection, not a parse error (task #778's residual): bash 5.3.20 rejects
/// `declare -a m=(1 2 >f)` as a syntax error at rc 1, but `collect_tail`
/// strips the redirect into `CommandLine.redirects` before any intercept
/// sees the operands, so the in-region position is already lost here — the
/// region claims `1 2`, `f` is opened, rc 0. The bare statement arm
/// (`a=(1 >f 2)`, `tests/arrays.rs`) does reject it. All five declaration
/// surfaces share the stripping, so one row pins the family.
#[test]
fn an_in_region_redirect_on_a_declaration_surface_stays_the_commands() {
    let guard: Scratch = testutil::scratch("declare-in-region-redirect");
    let dir = guard.to_str().unwrap().to_string();
    let (out, err, code) = run_cwd(&dir, r#"declare -a m=(1 2 >f); echo "[${m[@]}] rc=$?""#);
    assert_eq!(code, 0, "{err:?}");
    assert_eq!(err, "");
    assert_eq!(out, "[1 2] rc=0\n");
    assert!(guard.join("f").exists(), "the redirect is the command's");
}

/// Pinned **as measured** (fdshell's answer; bash's in the comment, so the
/// divergence is on record). Every row here was measured against bash 5.3.20.
#[test]
fn pinned_as_measured() {
    // bash `declare: x: readonly variable` — one line. fdshell's `word_class`
    // makes `+r` a data word, so it is rejected as a name first and the readonly
    // write reports as well (the plan's out-of-scope row).
    check_report(
        "readonly x=1; declare +r x=2; echo \"rc=$?\"; echo \"$x\";",
        "rc=1\n1\n",
        0,
        "declare: x: readonly variable",
    );
    // bash `[0]` — `-i` carries no semantics here (no integer store).
    check("declare -i xi=abc; echo \"$xi\";", "abc\n");
    // bash `declare -a a` for a bare `-a` name; fdshell leaves no store entry,
    // so the name answers `not found` — and `set -u` then reports `a: unbound
    // variable`, which is what bash measures too.
    reports(
        "declare -a a; declare -p a; echo \"rc=$?\";",
        "rc=1\n",
        "declare: a: not found",
    );
    check_report(
        "declare -a a; set -u; echo \"${#a[@]}\";",
        "",
        1,
        "a: unbound variable",
    );
    // bash `declare -ar x="1"` — `$'…'` is bash's rendering; fdshell renders the
    // value verbatim inside `"` (the plan's out-of-scope row).
    check(
        "declare -- IFS=$' \\t\\n'; declare -p IFS;",
        "declare -- IFS=\" \t\n\"\n",
    );
    // bash `[9]` — its `local -a` carries the array; fdshell's `local` rejects
    // the option words (#699's surface), so `-a` is the bad name, the region is
    // never assembled, and the report converts (task #771): the echo runs.
    check_report(
        "f() { local -a a=(9 8); echo \"[$a]\"; }; f",
        "[]\n",
        0,
        "local: '-a' is not a valid variable name",
    );
    // The **array door's** wording (task #800 R9): bash prints the bare line on
    // every surface, so the region arm does too — while the scalar door under
    // `declare`/`typeset` keeps the labelled one above. bash then **kills the line
    // remainder**; fdshell reports, moves the status to 1 and keeps running (the
    // #771 family, already on record for the statement arm).
    check_report(
        "readonly x=1; declare -a x=(2); echo \"rc=$?\"; echo \"$x\"; echo after;",
        "rc=1\n1\nafter\n",
        0,
        "sh: x: readonly variable",
    );
    check_report(
        "readonly x=1; typeset -a x=(2); echo after;",
        "after\n",
        0,
        "sh: x: readonly variable",
    );
    check_report(
        "readonly x=1; readonly x=(2); echo after;",
        "after\n",
        0,
        "sh: x: readonly variable",
    );
    // An **unclosed** region is not claimed (R5): the words stay ordinary
    // operands. bash refuses the shape at parse time (rc 2, `unexpected EOF while
    // looking for matching `)``), and these surfaces run after parsing succeeded.
    reports(
        "declare -a m=(1 2; echo \"rc=$?\";",
        "rc=1\n",
        "declare: `2'",
    );
    // The `-p` form assigns nothing, so a region contributes its **name** to the
    // list and the name no store holds is reported — the same shape the scalar
    // operand already answers (`declare -p x=1` → `declare: x: not found`, where
    // bash names `x=1`). Pre-existing, unchanged by the claim.
    check_report(
        "declare -p m=(1 2); echo \"rc=$?\";",
        "rc=1\n",
        0,
        "declare: m: not found",
    );
    // bash `declare: -r: invalid option` — `-r` is not in readonly's optstring.
    reports(
        "readonly -r x=1; echo \"rc=$?\";",
        "rc=2\n",
        "readonly: -r: invalid option",
    );
    // bash answers rc 2 for a refused name in a two-target `read`; fdshell
    // answers 1, the status its own rejected-name rule carries. The second
    // target is still assigned, which is the row that matters.
    reports(
        "readonly x=1; read x y <<< \"1 2\"; echo \"rc=$?\"; echo \"$y\";",
        "rc=1\n2\n",
        "x: readonly variable",
    );
    // bash reports one line for a `for` list of any length and leaves the loop
    // at rc 1; fdshell reports one per refused word — the binding is attempted
    // per iteration — and the loop's own status carries the refusal (a run-arm
    // write, not a converted frame), so the row keeps its rc 1.
    check_report(
        "readonly x=1; for x in a b c; do :; done",
        "",
        1,
        "x: readonly variable",
    );
}

/// Bare `declare`'s listing propagates a failing write at rc 1 through
/// `CmdError::ListingWriteFailed` — the `set` precedent (#578). `X=1` makes
/// the listing non-empty (`write_all(&[])` makes no syscall), the failing
/// statement is **last**, and the row pins text and rc, never an `at …` frame.
#[test]
fn declare_listing_write_failure_is_reported() {
    let (out, err, code) = run("X=1; declare > /dev/full");
    assert_eq!(
        code, 1,
        "the write failure is reported, not dropped: stderr={err:?}"
    );
    assert!(out.is_empty(), "nothing reaches stdout: {out:?}");
    assert!(
        err.contains("declare: failed to write to standard output"),
        "the variant's own text: {err:?}"
    );
}
