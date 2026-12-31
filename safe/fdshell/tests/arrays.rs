#![allow(clippy::unwrap_used)]

//! The shell array assignment `name=(words)` and its element reads (task #422):
//! the region is assembled at the token level (`parse/array_literal.rs`), the
//! elements live in their own store (`state/shell_arrays.rs`), and the reads are
//! the array twins of the positional machinery (`substitute/array_fields.rs` —
//! whole-word fast path and embedded arm, which LESSONS "`$@` has two join
//! rules" requires to agree).
//!
//! Every bash column below was measured with `bash -c` (5.3.9) and every
//! fdshell column with `target/debug/fdshell -c` on this task's branch before
//! the rows were pinned; the `Pinned as measured` test holds the rows where the
//! two differ, each with bash's answer in the comment. The `set -u` rows keep
//! fdshell's own report and rc (the rc-1-vs-127 family of `tests/positional.rs`).
//!
//! ```text
//! m=(1); echo "${m[@]}"                    bash `1`       fdshell `1`      <- the task's symptom
//! case x in x) m=(1); echo done ;; esac    bash `done`    fdshell `done`   (+ clean stderr)
//! x=(1 2); echo "${x[1]}"                  bash `2`       fdshell `2`
//! m=(); echo "${#m[@]}"                    bash `0`       fdshell `0`
//! a=("b c" d); printf "[%s]" "${a[@]}"     bash `[b c][d]`                 <- two fields
//! a=("b c" d); printf "[%s]" "x ${a[@]} y" bash `[x b c][d y]`             <- the boundary model
//! a=(); printf "[%s]" "${a[@]}"; echo      bash `[]`                        <- no field at all (#219)
//! a=hello; echo "${a[0]}"                  bash `hello`                     <- the scalar is index 0
//! a=(1 2)y; echo "[${a[@]}]"               bash `[(1 2)y]` fdshell `[]` + a report <- the region ends at `)`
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

/// A bash-parity row whose report is part of the pin: rc, stdout and the
/// substring the stderr has to contain.
fn check_report(script: &str, want: &str, rc: i32, err_part: &str) {
    let (out, err, code) = run(script);
    assert_eq!(code, rc, "{script:?} stderr={err:?}");
    assert_eq!(out, want, "{script:?}");
    assert!(err.contains(err_part), "{script:?} stderr={err:?}");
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

/// The task's symptom: `m=(1)` used to run the tokenizer's `)` as a command
/// (`")` not found`).
#[test]
fn the_literal_stops_being_a_command() {
    check(r#"m=(1); echo "${m[@]}";"#, "1\n");
}

/// Task #300's parse rule plus this task's run: the arm's `m=(1)` is an
/// assignment, so the arm prints `done` and nothing else (bash, rc 0, and
/// no stderr — the plan asks for that assertion explicitly).
#[test]
fn a_case_arm_run_keeps_its_stderr_clean() {
    check("case x in x) m=(1); echo done ;; esac", "done\n");
}

/// `x=(1 2); echo "${x[1]}"` — the read of the task's title.
#[test]
fn a_bracket_read_is_an_element() {
    check(r#"x=(1 2); echo "${x[1]}";"#, "2\n");
}

/// `m=()` used to be a parse error (`'m=()' is missing its closing '}`).
#[test]
fn an_empty_array_has_no_elements() {
    check(r#"m=(); echo "${#m[@]}";"#, "0\n");
}

/// The whole-word fast path in `substitute/fields.rs` and the embedded arm
/// in `substitute/brace.rs`, pinned side by side — the LESSONS rule for the
/// positional pair applies verbatim.
#[test]
fn the_whole_word_and_embedded_arms_agree() {
    let cases: &[(&str, &str)] = &[
        (r#"a=(1 2); printf "[%s]\n" "${a[@]}";"#, "[1]\n[2]\n"),
        (
            r#"a=("b c" d); printf "[%s]" "${a[@]}"; echo"#,
            "[b c][d]\n",
        ),
        (r#"a=("b c" d); printf "[%s]" ${a[@]}; echo"#, "[b][c][d]\n"),
        (r#"a=("b c" d); printf "[%s]" "${a[*]}"; echo"#, "[b c d]\n"),
        (
            r#"a=("b c" d); printf "[%s]" "x ${a[@]} y"; echo"#,
            "[x b c][d y]\n",
        ),
        (
            r#"a=("b c" d); printf "[%s]" "x ${a[*]} y"; echo"#,
            "[x b c d y]\n",
        ),
        // The empty-array contract is the positional one (task #219).
        (r#"a=(); printf "[%s]" "${a[@]}"; echo"#, "[]\n"),
        (r#"a=(); echo "x ${a[*]} y";"#, "x  y\n"),
        // The glue of a quoted arm stays with the element it touches.
        (r#"a=(b c); printf "[%s]" "${a[@]}x"; echo"#, "[b][cx]\n"),
        (r#"a=(b c); printf "[%s]" "x${a[@]}"; echo"#, "[xb][c]\n"),
        (r#"a=(b c); printf "[%s]" x"${a[@]}"; echo"#, "[xb][c]\n"),
        (r#"a=(b ""); printf "[%s]" "${a[@]}"; echo"#, "[b][]\n"),
        (r#"a=(""); printf "[%s]" "x${a[@]}y"; echo"#, "[xy]\n"),
        // `IFS` decides the `[*]` join: the first byte, or nothing at all.
        (
            r#"IFS=; a=("b c" d); printf "[%s]" "${a[*]}"; echo"#,
            "[b cd]\n",
        ),
        (
            r#"IFS=,; a=("b c" d); printf "[%s]" "x ${a[*]} y"; echo"#,
            "[x b c,d y]\n",
        ),
        // Two arms in one word: the fast path claims one substitution only.
        (r#"a=(b c); echo "${a[@]}${a[@]}";"#, "b cb c\n"),
    ];
    for (script, want) in cases {
        check(script, want);
    }
}

/// The two statements the task exists for: a `for` list and `set --`.
#[test]
fn for_and_set_take_the_element_list() {
    let cases: &[(&str, &str)] = &[
        (
            r#"m=(a "b c"); for i in "${m[@]}"; do echo "[$i]"; done"#,
            "[a]\n[b c]\n",
        ),
        (
            r#"a=("b c" d); for x in ${a[@]}; do echo "[$x]"; done"#,
            "[b]\n[c]\n[d]\n",
        ),
        (
            r#"a=("b c" d); for x in "${a[@]}"; do echo "[$x]"; done"#,
            "[b c]\n[d]\n",
        ),
        (r#"a=(1 2); set -- "${a[@]}"; echo "$#";"#, "2\n"),
    ];
    for (script, want) in cases {
        check(script, want);
    }
}

/// The writers: `name=(…)`, `name+=(…)`, `name[idx]=value`, a plain write to
/// a name the store holds, and `unset` — and the one-namespace rule that puts
/// the scalar at index 0 (`state/shell_arrays.rs`).
#[test]
fn the_writers_and_the_one_namespace_rule() {
    let cases: &[(&str, &str)] = &[
        (r#"m=(1); m+=(3); echo "${m[@]}";"#, "1 3\n"),
        (r#"a=(1 2); a+=(); echo "${#a[@]}";"#, "2\n"),
        (r#"a[1]=x; echo "${a[1]}|${a[@]}|${#a[@]}";"#, "x|x|1\n"),
        (r#"a=(p q); a[1]=z; echo "${a[@]}";"#, "p z\n"),
        (r#"a=1; a[0]=x; echo "${a[@]}";"#, "x\n"),
        (
            r#"a=(1 2); a=scalar; echo "${a[@]}|${a}";"#,
            "scalar 2|scalar\n",
        ),
        (
            r#"a=(1 2); a[5]=x; printf "[%s]" "${a[@]}"; echo "${#a[@]}";"#,
            "[1][2][x]3\n",
        ),
        (r#"a=(1) b=(2); echo "${a[@]}-${b[@]}";"#, "1-2\n"),
        (r#"a=hello; echo "${a[0]}|${a[1]}";"#, "hello|\n"),
        (r#"a=hello; echo "${#a[@]}";"#, "1\n"),
        (r#"a=hello; a+=(x); echo "${a[@]}";"#, "hello x\n"),
        (r#"a=(1 2); echo "$a";"#, "1\n"),
        (r#"a=(1 2); unset a; echo "${#a[@]}";"#, "0\n"),
        (r#"a=(1 2); unset a; echo "[${a[@]}]";"#, "[]\n"),
    ];
    for (script, want) in cases {
        check(script, want);
    }
}

/// The declaration surfaces claim a glued `NAME=(…)` operand (task #800), so the
/// `local` arm of the shape reaches the array store instead of leaking its words
/// to the builtin — the statement's own element rule, through the same word
/// predicates (`parse/array_literal/words.rs`).
#[test]
fn a_local_region_is_the_statement_arms_own() {
    // bash `[9]` inside and `[1]` outside: the frame carries the caller's array
    // and puts it back at the call's return (`state/frames.rs`, task #532).
    check(
        r#"a=(1 2); f(){ local a=(9 8); echo "[$a]"; }; f; echo "[$a]";"#,
        "[9]\n[1]\n",
    );
    // bash `0` — the empty region is one operand with no elements.
    check(r#"f(){ local m=(); echo "${#m[@]}"; }; f"#, "0\n");
}

/// Each element word goes through the ordinary per-word pipeline
/// (substitution, `IFS` splitting, glob), so bash's element semantics come
/// free; the out-of-range reads keep the ordinary answers.
#[test]
fn every_element_word_is_expanded_on_its_own() {
    let cases: &[(&str, &str)] = &[
        (r#"a=($(echo 1 2)); echo "${#a[@]}";"#, "2\n"),
        (r#"a=("$(echo hi)"); echo "${a[@]}";"#, "hi\n"),
        (r#"a=("*"); echo "${#a[@]}";"#, "1\n"),
        (r#"a=(*.nonexistent); echo "${a[@]}";"#, "*.nonexistent\n"),
        (r#"a=("x y"); printf "[%s]" "${a[@]}"; echo"#, "[x y]\n"),
        (r#"a=("b c" d); echo "${#a} ${#a[1]}";"#, "3 1\n"),
        (r#"a=(1 2); echo "${a[0]}-${a[1]}-${a[2]}";"#, "1-2-\n"),
        (
            r#"a=(1 2); echo "${#a[0]}${#a[1]}${#a[2]}${#a[@]}";"#,
            "1102\n",
        ),
        // The plan wrote `3x` for this row; bash 5.3.9 measures `x`.
        (r#"a=(1 2); echo "${a[2]}${a[9]}x";"#, "x\n"),
    ];
    for (script, want) in cases {
        check(script, want);
    }
}

/// The neighbours the task must not move: task #300's `case`-arm pins, the
/// arithmetic and command-substitution regions the tokenizer keeps whole,
/// and the `%` namespace that owns fd-valued arrays (README "Variables").
#[test]
fn the_neighbours_stay_green() {
    let cases: &[(&str, &str)] = &[
        ("case a in a) ((1)) ;; esac", ""),
        ("case x in a) m=(1) ;; esac", ""),
        (
            "case x in x) for ((i=0;i<2;i++)); do echo $i; done;; esac",
            "0\n1\n",
        ),
        (r#"m=$((1)); echo "ok $m";"#, "ok 1\n"),
        ("echo $((1+1))", "2\n"),
        // The shell array never answers to the `%` spelling.
        (r#"a=(1 2); echo "[%a]";"#, "[%a]\n"),
        // bash exports element 0; the child sees nothing (both agree).
        (r#"a=(1 2); export a; echo "$a";"#, "1\n"),
        (
            r#"a=(1 2); export a; sh -c 'echo "[child $a]"'"#,
            "[child ]\n",
        ),
    ];
    for (script, want) in cases {
        check(script, want);
    }
}

/// A negative subscript counts **elements** from the end (bash 5.3.20, task
/// #532), and the count is the element list's length — not the highest index —
/// so a sparse store still lands on its last element. A negative past the start
/// is unresolved, and a mere scalar has no elements to count at all: bash
/// reports `a: bad array subscript` and answers nothing at rc 0 there, which is
/// fdshell's answer without the report.
#[test]
fn a_negative_subscript_counts_elements() {
    let cases: &[(&str, &str)] = &[
        (r#"a=(b c); echo "[${a[-1]}]";"#, "[c]\n"),
        (r#"a=(b c); echo "[${a[-2]}]";"#, "[b]\n"),
        (r#"a=(b c); echo "[${#a[-1]}]";"#, "[1]\n"),
        (r#"a=(1); a[3]=x; echo "[${a[-1]}] ${#a[@]}";"#, "[x] 2\n"),
        (r#"a=(b c); echo "[${a[-3]}]";"#, "[]\n"),
        (r#"a=(); echo "[${a[-1]}]";"#, "[]\n"),
        (r#"a=hello; echo "[${a[-1]}]";"#, "[]\n"),
        (r#"a=hello; echo "[${a[-1]}${a[0]}]";"#, "[hello]\n"),
    ];
    for (script, want) in cases {
        check(script, want);
    }
}

/// Rule 1 (task #532): a scalar **is** index 0, so an element write to a
/// scalar-named name materializes it — `a=hello; a[1]=x` answers `hello x`, and
/// the store then owns index 0 like any other element.
#[test]
fn an_element_write_materializes_the_scalar() {
    let cases: &[(&str, &str)] = &[
        (r#"a=hello; a[1]=x; echo "[${a[@]}]";"#, "[hello x]\n"),
        (r#"a=hello; a[0]=x; echo "[${a[@]}] [$a]";"#, "[x] [x]\n"),
        (r#"a=hello; a[1]=x; echo "$a";"#, "hello\n"),
    ];
    for (script, want) in cases {
        check(script, want);
    }
}

/// bash 5.3.9 answers an unset name's `[@]`/`[*]` with an empty expansion at
/// rc 0, and bails for an out-of-range element; fdshell agrees on the outputs
/// and keeps its own report and rc for the bail (the rc-1-vs-127 family).
#[test]
fn nounset_keeps_the_list_reads_and_bails_on_an_element() {
    check(r#"set -u; echo "${q[@]}";"#, "\n");
    check(r#"set -u; echo "${q[*]}";"#, "\n");
    check(r#"set -u; q=(); echo "${q[@]}";"#, "\n");
    check(
        r#"set -u; a=(1); echo "${a[@]} ${a[*]} ${#a[@]}";"#,
        "1 1 1\n",
    );
    // bash bails for an out-of-range element; the message is the same,
    // fdshell's report and rc are its own.
    check_report(
        r#"set -u; a=(1); echo "${a[3]}";"#,
        "",
        1,
        "a[3]: unbound variable",
    );
}

/// Pinned **as measured** (fdshell's answer; bash's in the comment, so the
/// divergence is on record). All of them are the tokenizer's segmentation, the
/// `set -u` reporting convention, and the bash features task #422 leaves to the
/// follow-up task (scoped arrays/`local`, slices, `${!name[@]}`, `declare`,
/// scalar `+=`).
#[test]
fn pinned_as_measured() {
    // bash `-1: substring expression < 0` — bash's list slice refuses a negative
    // length where its scalar and element slices accept it.
    check(r#"a=(1 2); echo "[${a[@]:0:-1}]";"#, "[1]\n");
    // bash `[1][2]` — the pattern family on a list-shaped name is the residual
    // `array_fields/op.rs` leaves to the ordinary arms.
    check(r#"a=(1 2); echo "[${a[@]#1}]";"#, "[]\n");
    // bash `1x 2` — `+=` on an **array** name appends to element 0, which is
    // `a[0]+=x`; both stay the ordinary name here.
    check(r#"a=(1 2); a+=x; echo "[${a[@]}]";"#, "[1 2]\n");
    // bash `[(1 2)y]`: bash's word is a scalar assignment, since its region
    // ends at `)`; here the trailing `y` gives the statement back to the
    // ordinary walk and the tokenizer's `2` becomes a command word.
    check_report(r#"a=(1 2)y; echo "[${a[@]}]";"#, "[]\n", 0, "not found");
    // bash `hi` (an assignment scoped to the command); same segmentation.
    check_report("a=(1 2) echo hi", "", 1, "not found");
    // bash `[]` — `${!name[idx]}` is not the `[@]` shape, so it keeps the
    // indirect report.
    check_report(
        r#"a=(1 2); echo "[${!a[0]}]";"#,
        "",
        1,
        "a[0]: invalid indirect expansion",
    );
    // bash `2` — the `declare -a` intercept takes the name and leaves the
    // store's elements alone (task #732 lands the row #532 pinned).
    check(r#"a=(1 2); declare -a a; echo "${#a[@]}";"#, "2\n");
    // bash `declare -a a=([0]="1" [1]="2")`.
    check(
        "a=(1 2); declare -p a",
        "declare -a a=([0]=\"1\" [1]=\"2\")\n",
    );
    // bash rc 2 `unexpected EOF while looking for matching ')'`; a newline
    // splitter cuts here, so this task reports its own message at rc 1.
    check_report("a=(1", "", 1, "array assignment is missing its closing ')'");
    // bash rc 2 `syntax error near unexpected token ';'`; the statement
    // splitter cuts here, so this task reports its own message at rc 1.
    check_report(
        "a=(1 2 ; echo x)",
        "",
        1,
        "array assignment is missing its closing ')'",
    );
    // bash rc 1 `a[@]: bad array subscript` (and `a[*]: …`, and `q[@]: …` for a
    // name that is no array at all), no field and no write: bash refuses to
    // **write** a **list** shape whose join is empty, while the gate's rule stores
    // the word into the slot the shape denotes — the whole list for `[@]`/`[*]`.
    check(r#"a=(); : "${a[@]:=q}"; echo "[${a[@]}]";"#, "[q]\n");
    check(r#"a=(); : "${a[*]=q}"; echo "[${a[@]}]";"#, "[q]\n");
    check(r#"unset q; : "${q[@]:=z}"; echo "[${q[@]}]";"#, "[z]\n");
    // The same write inside the plain-launch child's own expansion does not
    // reach the parent: task #153's report channel replays a write through
    // `set_var`, a **scalar** store, so an array `:=` stays with the child.
    check(
        r#"a=(); printf "[%s]" "${a[@]:=q}"; echo "[${a[@]-UNSET}]";"#,
        "[q][UNSET]\n",
    );
    // bash rc 1 `a[@]: bad array subscript`, the run aborts and prints no `[x]`:
    // a one-element list whose join is empty gets no write from bash either — the
    // same empty-join rule as the `a=()` cells above, a cell of its own spelling.
    check(r#"a=(""); : "${a[@]:=x}"; echo "[${a[@]}]";"#, "[x]\n");
    // bash adds `a: bad array subscript` on stderr and answers the same `z` at
    // rc 0: an out-of-range negative subscript is the negative-index family's
    // one report the operator arms omit (the read and the `:=` write agree).
    check(r#"a=(1 2); echo "[${a[-3]-z}]";"#, "[z]\n");
    // bash rc 1 `a: bad array subscript` + `a[-3]: bad array subscript`, the run
    // aborts and prints no `[1 2]`: the **write** face of that out-of-range
    // negative subscript has no slot, so bash refuses it outright — unlike the
    // read above, which drops only the report at rc 0.
    check(r#"a=(1 2); : "${a[-3]:=z}"; echo "[${a[@]}]";"#, "[1 2]\n");
}

/// Scalar `+=` (task #532): a trailing `+` appends to the name's scalar, and an
/// unset name starts from nothing. `a+=(…)` keeps the array append.
#[test]
fn scalar_append_concatenates() {
    let cases: &[(&str, &str)] = &[
        (r#"a=hello; a+=x; echo "$a";"#, "hellox\n"),
        (r#"a+=x; echo "$a";"#, "x\n"),
        (r#"a=hello; a+=x; a+=y; echo "$a";"#, "helloxy\n"),
        (r#"a=hello; a+="x y"; echo "[$a]";"#, "[hellox y]\n"),
        (r#"a=hello; a+=(x); echo "${a[@]}";"#, "hello x\n"),
    ];
    for (script, want) in cases {
        check(script, want);
    }
}

/// Task #776: the declaration surfaces' scalar `+=` appends to element 0
/// when the name holds an array, and a first-touch `local` starts from
/// nothing instead of the caller's array (bash 5.3.20 measured on this host).
#[test]
fn declaration_append_appends_to_element_zero() {
    for (script, want) in [
        (
            r#"a=(1 2); export a+=x; echo "[${a[@]}] ${a[0]} ${a[1]} ${#a[@]}";"#,
            "[1x 2] 1x 2 2\n",
        ),
        (
            r#"a=(1 2); f(){ local a=(1 2); local a+=x; echo "${a[0]} ${a[1]} ${#a[@]}"; }; f"#,
            "1x 2 2\n",
        ),
        // The first touch ignores the caller's array entirely.
        (
            r#"a=(1 2); f(){ local a+=x; echo "[$a] ${a[0]} ${#a[@]}"; }; f; echo "caller:${a[0]} ${#a[@]}""#,
            "[x] x 1\ncaller:1 2\n",
        ),
        (
            r#"a=(); export a+=x; echo "[${a[@]}] ${#a[@]}";"#,
            "[x] 1\n",
        ),
    ] {
        check(script, want);
    }
}

/// Task #776, out of scope by design: the `NAME+=(…)` **region** append on
/// the declaration surfaces is still not claimed — bash appends the element
/// (`a=[9]` rc 0), fdshell falls to the scalar word path and rejects the
/// `a+` name (and the `)` word), storing nothing.
#[test]
fn declaration_region_append_still_rejects_the_plus_name() {
    check_report(
        r#"f(){ local a+=(9); echo "in rc=$? a=[$a]"; }; f"#,
        "in rc=1 a=[]\n",
        0,
        "not a valid identifier",
    );
    check_report(
        r#"export a+=(9); echo "after rc=$? a=[$a]""#,
        "after rc=1 a=[]\n",
        0,
        "not a valid identifier",
    );
}

/// The operator arms on an array-shaped name (task #532): `[@]`/`[*]` slice the
/// **element list**, `[idx]` slices the element's **bytes**, and the
/// word-carrying arms take the shape's element list as their value — the same
/// `arm_value` policy the scalar arms use, so `a=()` answers the word to `-z`
/// and nothing to `+z` while `a=("")` answers nothing to `-z` and `z` to `+z`.
#[test]
fn the_operator_arms_read_the_shape() {
    let cases: &[(&str, &str)] = &[
        // Rows C and D: an index slice against a byte slice.
        (r#"a=(1 2 3); echo "[${a[@]:1:1}]";"#, "[2]\n"),
        (r#"a=(1 2 3); echo "[${a[@]:1}]";"#, "[2 3]\n"),
        (r#"a=(1 2 3); echo "[${a[@]: -1}]";"#, "[3]\n"),
        (r#"a=(b c); echo "[${a[1]:1:1}]";"#, "[]\n"),
        // An unresolved element answers nothing without `set -u`; the bail is
        // the nounset rule's, not the arm's.
        (r#"a=(1); echo "[${a[5]:1}]";"#, "[]\n"),
        (r#"a=(bc); echo "[${a[0]:1:1}]";"#, "[c]\n"),
        (r#"a=(b c); printf "[%s]" "${a[*]:1:1}"; echo"#, "[c]\n"),
        // Row E: the element and the word, per the arm's rule.
        (r#"a=(1 2); echo "x${a[1]-z}";"#, "x2\n"),
        (r#"a=(1 2); echo "x${a[5]-z}";"#, "xz\n"),
        (r#"a=(1 2); echo "x${a[1]+z}";"#, "xz\n"),
        (r#"a=(1 2); echo "x${a[5]+z}";"#, "x\n"),
        (r#"a=(1 2); echo "x${a[1]:?e}";"#, "x2\n"),
        (r#"a=(""); echo "x${a[0]-z}";"#, "x\n"),
        (r#"a=(""); echo "x${a[0]:-z}";"#, "xz\n"),
        // Row F: word ops on the whole list, and the `[@]` join rules.
        (r#"a=(1 2); echo "${a[@]:-x}";"#, "1 2\n"),
        (r#"a=(); echo "${a[@]:-x}";"#, "x\n"),
        (r#"a=(); echo "${a[@]+x}"; echo"#, "\n\n"),
        (r#"a=(); echo "${a[@]:+x}"; echo"#, "\n\n"),
        (r#"a=(""); printf "[%s]" "${a[@]-x}"; echo"#, "[]\n"),
        (r#"a=(""); printf "[%s]" "${a[@]:-x}"; echo"#, "[x]\n"),
        (r#"a=(""); printf "[%s]" "${a[@]+x}"; echo"#, "[x]\n"),
        (r#"a=(1 2); printf "[%s]" "${a[@]:+x}"; echo"#, "[x]\n"),
        (
            r#"a=("b c" d); printf "[%s]" "${a[@]:z}"; echo"#,
            "[b c][d]\n",
        ),
        (
            r#"a=("b c" d); printf "[%s]" ${a[@]:z}; echo"#,
            "[b][c][d]\n",
        ),
        (
            r#"a=("b c" d); printf "[%s]" "${a[*]:z}"; echo"#,
            "[b c d]\n",
        ),
    ];
    for (script, want) in cases {
        check(script, want);
    }
}

/// `:=` / `=` over an array-shaped name (task #532's verdict round): the
/// has-value path is `:-`'s own, and the no-value path pushes the word **and**
/// stores it into the slot the shape denotes — the **whole list** for
/// `[@]`/`[*]`, **that one element** for `[idx]`. The `:` prefix keeps the write
/// out of a plain-launch child's expansion, which is where a scalar `:=`'s write
/// travels through task #153's report channel instead.
#[test]
fn the_assign_arm_writes_the_shapes_slot() {
    let cases: &[(&str, &str)] = &[
        // The value wins, for both spellings, exactly as `:-` does.
        (r#"a=(1 2); printf "[%s]" "${a[@]:=q}"; echo"#, "[1][2]\n"),
        (r#"a=(1 2); printf "[%s]" "${a[@]=q}"; echo"#, "[1][2]\n"),
        (r#"a=(1 2); echo "${a[0]:=z}";"#, "1\n"),
        (r#"a=(1 2); echo "${a[-1]:=z}";"#, "2\n"),
        (r#"a=(1 2); echo "${a[*]:=z}";"#, "1 2\n"),
        (r#"a=(1 2); : "${a[0]:=z}"; echo "[${a[@]}]";"#, "[1 2]\n"),
        // The word wins, and the slot takes it.
        (r#"a=(); : "${a[@]:=q}"; echo "[${a[@]}]";"#, "[q]\n"),
        (r#"a=(); : "${a[@]=q}"; echo "[${a[@]}]";"#, "[q]\n"),
        (r#"a=(); : "${a[*]=q}"; echo "[${a[@]}]";"#, "[q]\n"),
        (r#"a=(1 2); : "${a[5]:=z}"; echo "[${a[@]}]";"#, "[1 2 z]\n"),
        (r#"a=(b c); : "${a[5]=z}"; echo "[${a[@]}]";"#, "[b c z]\n"),
        // An element write materializes the scalar first, as every write does.
        (
            r#"a=hello; : "${a[1]:=z}"; echo "[$a] [${a[@]}]";"#,
            "[hello] [hello z]\n",
        ),
        (r#"a=hello; : "${a[0]:=z}"; echo "[${a[@]}]";"#, "[hello]\n"),
    ];
    for (script, want) in cases {
        check(script, want);
    }
}

/// Subscripted special and digit names (task #764): bash refuses every one with
/// `bad substitution` at rc 1, read and write faces alike. fdshell keeps the
/// read faces' store answer (the `${#name}`/`${:1}`/`${^x}` keep-and-pin family)
/// and refuses the **write slot** with the scalar writer's own rule — `?: cannot
/// assign in this way` at the same rc 1 — while a registered `RANDOM` (bash's
/// identifier rule accepts `${RANDOM[@]}`) and a non-identifier name keep the
/// store answer on both faces. Every cell measured on bash 5.3.20 and this
/// branch's build before pinning.
#[test]
fn the_special_names_keep_the_store_answer_and_refuse_the_slot() {
    // The read family: bash `bad substitution` rc 1 on every one; fdshell reads
    // the empty store, so the operator's word wins at rc 0.
    check(r#"echo "[${?[@]-z}]";"#, "[z]\n");
    check(r#"echo "[${0[@]-z}]";"#, "[z]\n");
    check(r#"echo "[${*[@]-z}]";"#, "[z]\n");
    check(r#"set -- p q; echo "[${1[@]-z}][${@[*]-z}]";"#, "[z][z]\n");
    // The quoted `[@]` of an empty list yields no field at all (task #219).
    check(r#"echo "[${?[@]}]";"#, "[]\n");
    // The write face is the guard: bash `bad substitution` rc 1, fdshell the
    // scalar writer's `cannot assign in this way` at the same rc 1, no stdout.
    check_report(
        r#"echo "[${?[@]:=x}]";"#,
        "",
        1,
        "?: cannot assign in this way",
    );
    check_report(
        r#"echo "[${0[@]:=x}]";"#,
        "",
        1,
        "0: cannot assign in this way",
    );
    check_report(
        r#"set -- p q; echo "[${1[@]:=z}]";"#,
        "",
        1,
        "1: cannot assign in this way",
    );
    // No store entry: a stored `w` would make the second read answer `[w]`, and
    // it answers `[z]` — the bail leaves nothing behind.
    check_report(
        r#"set -- p q; echo "[${1[@]=w}]"; echo "[${1[@]-z}]";"#,
        "[z]\n",
        0,
        "1: cannot assign in this way",
    );
    // The run continues (per-command failure) and `${?}` reads the status, not
    // the store; bash aborts at the first expansion (rc 1, no output).
    check_report(
        r#"echo "[${?[@]=w}]"; echo "[${?}]";"#,
        "[1]\n",
        0,
        "?: cannot assign in this way",
    );
    // No corruption: the status and `PIPESTATUS` survive the refused write.
    check_report(
        r#"false; echo "[${?[@]:=x}]"; echo "[${?}]"; false | true; echo "[${PIPESTATUS[0]}]";"#,
        "[1]\n[1]\n",
        0,
        "?: cannot assign in this way",
    );
    // Kept divergences of the same shape, each measured (bash in the comment).
    // A registered `RANDOM` is bash's identifier, so the guard excludes it:
    // bash answers the draw at rc 0 where fdshell answers the empty store.
    check(r#"echo "[${RANDOM[@]-z}]";"#, "[z]\n");
    // The seeded value is the stored scalar, stable across runs (seed first per
    // LESSONS: "Only a seeded generator has pinnable numbers"); bash draws.
    check(r#"RANDOM=5; echo "[${RANDOM[@]-z}]";"#, "[5]\n");
    // bash answers the draw at rc 0; fdshell's writer takes the word — the
    // guard's exclusion made visible: rc parity, stdout divergence.
    check(r#"echo "[${RANDOM[@]=w}]";"#, "[w]\n");
    // bash `RANDOM[@]: bad array subscript` rc 1 once the name is unregistered;
    // fdshell stores the ordinary variable's element at rc 0.
    check(r#"unset RANDOM; echo "[${RANDOM[@]=w}]";"#, "[w]\n");
    // The non-identifier family (`a b[@]`, the #706 edge's write-face sibling):
    // bash `bad substitution` rc 1 on both faces, fdshell answers and stores.
    check(r#"echo "[${a b[@]-z}]";"#, "[z]\n");
    check(r#"echo "[${a b[@]=w}]";"#, "[w]\n");
}

/// A **negative** subscript through every operator spelling (plan risk 2: pin
/// each one as measured). Every row is parity on stdout — the operator arms take
/// the subscript through the shared `element_value`, so the spelling bit never
/// reaches the subscript — and the out-of-range one is the family's single
/// divergence, bash's extra `a: bad array subscript` on stderr, pinned in
/// `pinned_as_measured`.
#[test]
fn a_negative_subscript_takes_the_operator_arms() {
    let cases: &[(&str, &str)] = &[
        (r#"a=(1 2); echo "[${a[-1]-z}]";"#, "[2]\n"),
        (r#"a=(1 2); echo "[${a[-1]+z}]";"#, "[z]\n"),
        (r#"a=(1 2); echo "[${a[-1]:1:1}]";"#, "[]\n"),
        (r#"a=(1 2); echo "[${a[-1]:?e}]";"#, "[2]\n"),
        (r#"a=(1 2); echo "x${a[-2]-z}";"#, "x1\n"),
        (r#"a=(1 2); echo "x${a[-3]-z}";"#, "xz\n"),
    ];
    for (script, want) in cases {
        check(script, want);
    }
}

/// `:?` and `set -u` on an array-shaped name keep fdshell's own report and rc
/// (the rc-1-vs-127 family); bash's message text is the same.
#[test]
fn the_reports_name_the_whole_subscript() {
    check_report(r#"a=(1 2); echo "x${a[5]:?e}";"#, "", 1, "a[5]: e");
    check_report(r#"a=(); echo "x${a[@]:?e}";"#, "", 1, "a[@]: e");
    check_report(
        r#"a=(); echo "x${a[@]:?}";"#,
        "",
        1,
        "a[@]: parameter null or not set",
    );
    check_report(
        r#"set -u; a=(1); echo "${a[5]:1}";"#,
        "",
        1,
        "a[5]: unbound variable",
    );
    check_report(
        r#"set -u; echo "${q[0]:1}";"#,
        "",
        1,
        "q[0]: unbound variable",
    );
    // The list shapes never bail, under `set -u` or not.
    check(r#"set -u; echo "[${q[@]:1}]";"#, "[]\n");
    check(r#"set -u; a=(1 2); echo "[${a[@]:1}]";"#, "[2]\n");
    check(r#"set -u; a=(1); echo "[${a[5]-z}]";"#, "[z]\n");
}

/// `local` scopes the array store the way it scopes the string (task #532): the
/// declare form leaves the name answering nothing inside the call, the value form
/// shadows it, and the call's return puts the caller's array back.
#[test]
fn local_scopes_the_array_store() {
    let cases: &[(&str, &str)] = &[
        (
            r#"a=(1 2); f() { local a; echo "[$a]"; }; f; echo "[${a[@]}]";"#,
            "[]\n[1 2]\n",
        ),
        (
            r#"a=(1 2); f() { local a; echo "[${a[@]}] [${#a[@]}]"; }; f"#,
            "[] [0]\n",
        ),
        (
            r#"a=(1 2); f() { local a; a+=(9); echo "[$a] [${a[@]}]"; }; f; echo "[${a[@]}]";"#,
            "[9] [9]\n[1 2]\n",
        ),
        (
            r#"a=(1 2); f() { local a=zz; echo "[$a] [${a[@]}]"; }; f; echo "[${a[@]}]";"#,
            "[zz] [zz]\n[1 2]\n",
        ),
        (
            r#"a=(1 2); f() { local a; unset a; echo "[${a[@]}]"; }; f; echo "[${a[@]}]";"#,
            "[]\n[1 2]\n",
        ),
        (
            r#"a=(1 2); f() { local a; echo "[${a[1]}]"; }; f; echo "[${a[1]}]";"#,
            "[]\n[2]\n",
        ),
        // The scalar half is unchanged, and two locals in one call both restore.
        (
            r#"a=hello; f() { local a; echo "[$a]"; }; f; echo "[$a]";"#,
            "[]\n[hello]\n",
        ),
    ];
    for (script, want) in cases {
        check(script, want);
    }
}

/// `unset name[idx]` (task #532): one element out, the array left in place, and
/// a negative subscript counts elements like the read does.
#[test]
fn unset_one_element_leaves_the_array() {
    let cases: &[(&str, &str)] = &[
        (
            r#"a=(1 2); unset "a[1]"; echo "[${a[@]}] ${#a[@]}";"#,
            "[1] 1\n",
        ),
        (
            r#"a=(1 2); unset "a[0]"; echo "[${a[@]}] ${#a[@]}";"#,
            "[2] 1\n",
        ),
        (r#"a=(1 2); unset "a[-1]"; echo "[${a[@]}]";"#, "[1]\n"),
        (r#"a=(1 2); unset "a[9]"; echo "[${a[@]}]";"#, "[1 2]\n"),
        // A scalar's index 0 **is** the scalar, so taking it away leaves the
        // name unset — export attribute included.
        (
            r#"a=hello; unset "a[0]"; echo "[$a] [${a[@]}] ${#a[@]}";"#,
            "[] [] 0\n",
        ),
    ];
    for (script, want) in cases {
        check(script, want);
    }
}

/// The `${#…}` arm's nounset rule (task #532, row J): it demands a **real
/// array**, so a mere scalar bails — naming the name for `[@]`/`[*]` and the
/// whole subscript for `[idx]` — while a real array answers `0` for an
/// out-of-range element where the expansion arm bails. fdshell keeps its own rc 1.
#[test]
fn the_length_arm_demands_a_real_array() {
    check_report(r#"set -u; echo "${#q[@]}";"#, "", 1, "q: unbound variable");
    check_report(r#"set -u; echo "${#q[*]}";"#, "", 1, "q: unbound variable");
    check_report(
        r#"set -u; a=hello; echo "${#a[@]}";"#,
        "",
        1,
        "a: unbound variable",
    );
    check_report(
        r#"set -u; a=hello; echo "${#a[0]}";"#,
        "",
        1,
        "a[0]: unbound variable",
    );
    check_report(
        r#"set -u; a=hello; echo "${#a[1]}";"#,
        "",
        1,
        "a[1]: unbound variable",
    );
    check(r#"set -u; a=(1); echo "${#a[5]}";"#, "0\n");
    check(r#"set -u; a=(1); echo "${#a[0]}";"#, "1\n");
    check(r#"set -u; a=(); echo "${#a[@]}";"#, "0\n");
    // Without `set -u` the ordinary answers stand.
    check(r#"a=hello; echo "${#a[@]} ${#a[0]} ${#a[1]}";"#, "1 5 0\n");
    check(r#"echo "${#q[@]} ${#q[0]}";"#, "0 0\n");
}

/// `${!name[@]}` / `${!name[*]}` answer the array's **indices**, in the order the
/// elements are answered (task #532, bash `[0 1]`), and `set -u` does not bail
/// there. Only the two list shapes: `${!name[idx]}` keeps the indirect report
/// (`pinned_as_measured`).
#[test]
fn the_indirect_shape_answers_the_indices() {
    let cases: &[(&str, &str)] = &[
        (r#"a=(b c); echo "[${!a[@]}]";"#, "[0 1]\n"),
        (r#"a=(b c); echo "[${!a[*]}]";"#, "[0 1]\n"),
        (r#"a=hello; echo "[${!a[@]}]";"#, "[0]\n"),
        (r#"a=(); echo "[${!a[@]}]"; echo"#, "[]\n\n"),
        (r#"a=(1); a[3]=x; echo "[${!a[@]}]";"#, "[0 3]\n"),
        (r#"a=("b c" d); printf "[%s]" "${!a[@]}"; echo"#, "[0][1]\n"),
        (r#"set -u; echo "[${!q[@]}]";"#, "[]\n"),
    ];
    for (script, want) in cases {
        check(script, want);
    }
}

/// A redirect word **inside** a region is a parse error, not an element
/// (task #778): bash 5.3.20 answers `syntax error near unexpected token
/// '>'` at rc 1 for `a=(1 >f 2)`, and the same for `>>` and `<`; fdshell
/// reports `redirection inside an array assignment` at rc 1. The trailing
/// `a=(1) >f` stays the statement's own redirection (task #612, pinned in
/// `parse/array_literal/tests.rs`), and a quoted `'>f'` stays an element
/// in both shells.
#[test]
fn a_redirect_word_inside_a_region_is_a_parse_error() {
    for script in [
        r#"a=(1 >f 2); echo "[${a[@]}] rc=$?""#,
        r#"a=(1 >>f 2); echo "[${a[@]}] rc=$?""#,
        r#"a=(1 <f 2); echo "[${a[@]}] rc=$?""#,
    ] {
        check_report(script, "", 1, "redirection inside an array assignment");
    }
    check(r#"a=(1 '>f' 2); echo "[${a[@]}]""#, "[1 >f 2]\n");
}

/// The in-region parse error fires before any assignment or open, so no
/// target file is created (bash creates none either).
#[test]
fn an_in_region_redirect_creates_no_file() {
    let guard: Scratch = testutil::scratch("arrays-in-region-redirect");
    let dir = guard.to_str().unwrap().to_string();
    let (out, err, code) = run_cwd(&dir, r#"a=(1 >f 2); echo "[${a[@]}] rc=$?""#);
    assert_eq!(code, 1, "{err:?}");
    assert_eq!(out, "");
    assert!(
        err.contains("redirection inside an array assignment"),
        "{err:?}"
    );
    assert!(!guard.join("f").exists(), "no file must be created");
}

/// An array write retires the scalar in every carrier (task #792, bash
/// 5.3.20): the empty store is a real store, so `a=5; a=()` answers the
/// unset name, not the surviving `5` — through the statement arm, `read
/// -a`, the declaration surfaces and the export attribute alike.
#[test]
fn an_empty_array_replaces_the_scalar() {
    check(
        r#"a=5; a=(); echo "[$a] [${a[*]}] [${#a[@]}]""#,
        "[] [] [0]\n",
    );
    check(
        r#"a=5; a=(); printf "[%s][%s][%s]\n" "${a+x}" "${a:-z}" "${a+z}""#,
        "[][z][]\n",
    );
    check(
        r#"a=5; a=(1 2); unset "a[0]"; echo "[$a] [${a[@]}] ${#a[@]}""#,
        "[] [2] 1\n",
    );
    check(
        r#"a=5; read -a a <<< ""; echo "rc=$? [$a] [${a[*]}] [${#a[@]}]""#,
        "rc=0 [] [] [0]\n",
    );
    // `check` demands rc 0; the EOF row is rc 1.
    let (out, err, code) = run(r#"a=5; read -a a < /dev/null; echo "rc=$? [$a] [${#a[@]}]""#);
    assert_eq!(code, 0, "{err:?}");
    assert_eq!(out, "rc=1 [] [0]\n");
    check(
        r#"m=5; declare -a m=(); echo "[$m] ${#m[@]}"; declare -p m"#,
        "[] 0\ndeclare -a m=()\n",
    );
    check(
        r#"m=5; f(){ local m=(); echo "in [$m] ${#m[@]}"; }; f; echo "out [$m]""#,
        "in [] 0\nout [5]\n",
    );
    check(
        r#"export FOO=bar; FOO=(); echo "[$FOO] ${#FOO[@]}""#,
        "[] 0\n",
    );
    check(
        r#"export FOO=bar; FOO=(); sh -c 'echo "[child $FOO]"'"#,
        "[child ]\n",
    );
    // The export attribute survives as attribute-only: `export FOO`, no `=`.
    let (out, err, code) = run("export FOO=bar; FOO=(); export");
    assert_eq!(code, 0, "{err:?}");
    assert!(
        out.lines().any(|line| line == "export FOO"),
        "attribute-only row: {out:?}"
    );
    // The `set -u` rows bail one per call, so each gets its own `check`.
    check(r#"set -u; a=5; a=(); echo "${#a[@]}""#, "0\n");
    check(r#"set -u; a=5; a=(); echo "[${a[@]}]""#, "[]\n");
    check_report(
        r#"set -u; a=5; a=(); echo "[$a]""#,
        "",
        1,
        "a: unbound variable",
    );
}

/// Arithmetic subscripts are signed keys (task #872), so writing `a[-1]`
/// through `((…))` leaves the braced from-the-end reads alone: `${a[-1]}`
/// still answers the last element and `${a[-3]}` has no element to answer.
/// `unset "a[-1]"` removes that last non-negative element, not the key -1.
#[test]
fn arithmetic_negative_write_keeps_braced_negatives() {
    check(
        r#"a=(10 20); ((a[-1]=99)); echo "${!a[@]} ${a[@]} ${a[-1]} [${a[-3]}] ${#a[@]}""#,
        "-1 0 1 99 10 20 20 [] 3\n",
    );
    check(
        r#"a=(10 20); ((a[-1]=99)); unset "a[-1]"; echo "${!a[@]} ${a[@]}""#,
        "-1 0 99 10\n",
    );
}

/// The `:=` write on a braced negative lands on the last non-negative key,
/// including an empty element (task #872).
#[test]
fn the_assign_arm_writes_a_braced_negative_slot() {
    check(r#"a=(1 ""); : "${a[-1]:=q}"; echo "[${a[@]}]""#, "[1 q]\n");
}
