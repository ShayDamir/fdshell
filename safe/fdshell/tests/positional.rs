#![allow(clippy::unwrap_used)]

use std::io::Write;
use std::process::{Command, Stdio};
use std::str;
use testutil::{Scratch, scratch};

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

/// A file **inside** a guarded scratch dir: the dir's `Drop` owns the file on
/// every path, panic included, so the file cannot outlive the test (LESSONS:
/// "pid + counter is collision-free only if").
struct TempFile {
    path: std::path::PathBuf,
    _dir: Scratch,
}

impl TempFile {
    fn new(name: &str, content: &str) -> Self {
        let dir = scratch(&format!("it-positional-{name}"));
        let path = dir.join(format!("{name}.sh"));
        std::fs::write(&path, content).unwrap();
        Self { path, _dir: dir }
    }

    fn path(&self) -> &str {
        self.path.to_str().unwrap()
    }
}

/// Symptom A of task #134: the `set --` words are `$1..$N` in order (bash:
/// `[a][b][c][3][a b c][a b c]`).
#[test]
fn set_dash_dash_positionals_are_one_based() {
    let (out, err, code) = run(r#"set -- a b c; echo "[$1][$2][$3][$#][$@][$*]""#);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[a][b][c][3][a b c][a b c]\n");
}

/// Symptom B of task #134: a function call rebinds `$1..` only, so its name
/// never reaches `$#`, `$@`, `$*` (bash: `a b` / `2` / `a` / `b`).
#[test]
fn function_call_does_not_expose_its_name() {
    let (out, err, code) = run(r#"f() { echo "$@"; echo $#; echo "$1"; echo "$2"; }; f a b"#);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "a b\n2\na\nb\n");
}

/// Concatenation makes every `±1` of the index map observable. The braced
/// form is a documented divergence (task #177), so the words run bare.
#[test]
fn positional_concatenation_is_in_order() {
    let (out, err, code) = run(r#"set -- a b c; echo "[$1$2$3]""#);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[abc]\n");
}

/// Task #600: bash parses `shift`'s count with its `legal_number` grammar —
/// surrounding whitespace is skipped and a sign is allowed (bash 5.3.9
/// measured: each shape below shifts exactly one; `-0` is zero).
#[test]
fn shift_accepts_legal_number_shapes() {
    let (out, err, code) =
        run(r#"set -- a b c; shift " 1"; shift "+1"; shift -0; echo "[$#][$1]""#);
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[1][c]\n");
}

/// Task #632 (bash 5.3.20 measured 2026-12-15: `[1][c]`): the count word is
/// expanded before the grammar reads it, so `shift $n` shifts what `n` names.
#[test]
fn the_shift_count_word_expands_before_the_grammar_reads_it() {
    let (out, err, code) = run(r#"set -- a b c; n=1; shift $n; echo "[$#][$1]""#);
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[2][b]\n");
}

/// Task #926 (bash 5.3.20 measured): `shift` takes at most one count word.
/// Extra words answer `shift: too many arguments` at rc 1 and the
/// parameters stay put. The numeric form is judged first (`shift abc
/// extra` → invalid count), then the arity, then the range (`shift -1
/// extra` → too many arguments, not out of range).
#[test]
fn shift_with_extra_words_is_too_many_arguments() {
    let (out, err, code) = run(r#"set -- a b c; shift 1 extra; echo "rc=$? #=$# 1=$1""#);
    assert_eq!(
        (out.as_str(), code),
        ("rc=1 #=3 1=a\n", 0),
        "stderr={err:?}"
    );
    assert!(err.contains("shift: too many arguments"), "stderr={err:?}");
    let (out, err, code) = run(r#"set -- a b c; shift abc extra; echo "rc=$? 1=$1""#);
    assert_eq!((out.as_str(), code), ("rc=1 1=a\n", 0), "stderr={err:?}");
    assert!(err.contains("invalid shift count"), "stderr={err:?}");
    let (out, err, code) = run(r#"set -- a b c; shift -1 extra; echo "rc=$? 1=$1""#);
    assert_eq!((out.as_str(), code), ("rc=1 1=a\n", 0), "stderr={err:?}");
    assert!(err.contains("shift: too many arguments"), "stderr={err:?}");
}

/// `shift` moves `$1..` and never `$0` (bash: `[bash][2][b][c]`).
#[test]
fn shift_keeps_program_name_and_rebases_positionals() {
    let (out, err, code) = run(r#"set -- a b c; shift; echo "[$0][$#][$1][$2]""#);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[sh][2][b][c]\n");
}

/// `set -u` reports an out-of-range `$N` and names the index (bash:
/// `4: unbound variable`). fdshell's `-c` mode exits 1 where bash exits 127
/// (docs/lessons/ accepts the rc asymmetry).
#[test]
fn nounset_out_of_range_positional_bails() {
    let (out, err, code) = run(r#"set -- a; set -u; echo "${4}""#);
    assert_eq!(out, "");
    assert_eq!(code, 1, "stderr={err:?}");
    assert!(
        err.contains("4: unbound variable"),
        "the report must name the index, got {err:?}"
    );
}

/// `$0` is always bound, so `set -u` never reports it (bash prints it).
#[test]
fn nounset_zero_is_always_bound() {
    let (out, err, code) = run(r#"set -u; echo "[$0]""#);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[sh]\n");
}

/// bash: `source f x y` gives the extras as `$1`/`$2`, keeps `$0`, and the
/// caller's positionals are restored when the source returns.
#[test]
fn source_extras_are_positionals_and_the_callers_survive() {
    let file = TempFile::new("source", "S1=$1\nS2=$2\nS0=$0\n");
    let script = format!(
        "set -- A B; source {} x y; echo \"[$S1][$S2][$S0][$1][$2]\"",
        file.path()
    );
    let (out, err, code) = run(&script);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[x][y][sh][A][B]\n");
}

/// Script mode seeds `$0` with the script path (argv[1]) and `$1..` with the
/// words after it — the only shape that reaches the seed pop in `main.rs`.
/// Measured against `bash <path> a b`, which prints the same line.
#[test]
fn script_mode_zero_is_the_script_path() {
    let file = TempFile::new("script", "echo \"[$0][$1][$2][$#]\"\n");
    let output = Command::new(BIN)
        .arg(file.path())
        .args(["a", "b"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .unwrap();
    let out = str::from_utf8(&output.stdout).unwrap().to_string();
    let err = str::from_utf8(&output.stderr).unwrap().to_string();
    assert_eq!(output.status.code().unwrap_or(-1), 0, "stderr={err:?}");
    assert_eq!(out, format!("[{}][a][b][2]\n", file.path()));
}

/// `--fd` mode has no path argument, so the seed must not pop: `$0` keeps the
/// invocation name and the words after `--fd N` are `$1..`.
#[test]
fn fd_mode_keeps_the_default_program_name() {
    let mut child = Command::new(BIN)
        .args(["--fd", "0", "a", "b"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(b"echo \"[$0][$1][$#]\"\n")
        .unwrap();
    child.stdin.take().unwrap();
    let output = child.wait_with_output().unwrap();
    let out = str::from_utf8(&output.stdout).unwrap().to_string();
    let err = str::from_utf8(&output.stderr).unwrap().to_string();
    assert_eq!(output.status.code().unwrap_or(-1), 0, "stderr={err:?}");
    assert_eq!(out, "[fdshell][a][2]\n");
}

// --- task #177: positional and special parameters inside `${…}` ---

/// The braced forms resolve exactly the parameters the bare `$` path does
/// (bash 5.3.9: `[a][b][c][][][a][bash][0][a b c][a b c]`), so a digit run is
/// never a variable named `1`. `fdshell`'s `${0}` is `sh` in `-c` mode, the
/// README's `$0` divergence.
#[test]
fn braced_positionals_and_specials_are_parameters() {
    let (out, err, code) = run(
        r#"set -- a b c; r0=${1}; r1=${2}; r2=${3}; r3=${4}; r4=${10}; r5=${01}; r6=${0}; r7=${?}; r8=${@}; r9=${*}; printf "[%s]" "$r0" "$r1" "$r2" "$r3" "$r4" "$r5" "$r6" "$r7" "$r8" "$r9""#,
    );
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[a][b][c][][][a][sh][0][a b c][a b c]");
}

/// `set -u` bails an out-of-range positional in every family that needs its
/// value, naming the index; `$0` and the specials are always bound (bash prints
/// them all at rc 0). Task #259 resolves the length arm, so `${#}` is the
/// positional **count** and now matches bash's `3`; fdshell's `${-}` is its own
/// flag bytes, where bash's are `huBc`.
#[test]
fn braced_positional_nounset_bails_and_specials_stay_bound() {
    let (out, err, code) = run(r#"set -- a; set -u; printf "[%s]" "${2}""#);
    assert_eq!(out, "", "stderr={err:?}");
    assert_eq!(code, 1, "stderr={err:?}");
    assert!(
        err.contains("2: unbound variable"),
        "the report must name the index, got {err:?}"
    );
    let (out, err, code) = run(
        r#"set -- a b c; set -u; r0=${0}; r1=${?}; r2=${@}; r3=${*}; r4=${-}; r5=${1}; r6=${#}; printf "[%s]" "$r0" "$r1" "$r2" "$r3" "$r4" "$r5" "$r6""#,
    );
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[sh][0][a b c][a b c][u][a][3]");
}

/// A positional parameter has no slot to assign to: `:=` reports bash's
/// `cannot assign in this way` and the report converts (task #771), leaving no
/// variable named `5` behind. A parameter that holds a value keeps it (bash
/// `${1:=q}` prints `$1`).
#[test]
fn assign_to_positional_is_rejected() {
    for script in [
        r#"set -- a b c; r=${5:=q}; printf "never""#,
        r#"set --; r=${@:=q}; printf "never""#,
        r#"set -- ""; r=${1:=q}; printf "never""#,
    ] {
        let (out, err, code) = run(script);
        assert_eq!(code, 0, "{script:?} stderr={err:?}");
        assert_eq!(out, "never", "{script:?}: nothing was assigned");
        assert!(
            err.contains("cannot assign in this way"),
            "{script:?} stderr={err:?}"
        );
    }
    let (out, err, code) = run(r#"set -- a b c; r=${1:=q}; printf "[%s][%s]" "$r" "$1""#);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[a][a]");
}

/// Parity (task #795, superseding the task #177 D1 pin): the braced
/// `${@}`/`${*}` on the **word/argument** surface take the unbraced spelling's
/// word list — one arm serves both (`at_star::modes::args_arm`), so a quoted
/// `"${@}"` pushes one positional per field with a word boundary between them
/// and an unquoted `${@}` joins on the first `IFS` byte for the splitter to cut
/// (bash 5.3.20, every row below measured on this host). What is left of the
/// one-string D1 join is the pattern-op face
/// (`tests/pattern.rs::pattern_operator_on_a_braced_join_strips_the_joined_string`)
/// and the nested `:=`/`:?` operator words (task #853).
#[test]
fn braced_dollar_at_on_the_word_surface_takes_the_unbraced_word_list() {
    for (script, want) in [
        // The two rows task #177 pinned as the accepted divergence.
        (
            r#"IFS=; set -- "a b" c; printf "[%s]\n" "${@}""#,
            "[a b]\n[c]\n",
        ),
        (
            r#"IFS=,; set -- a b c; printf "[%s]" "${@}" "${*}""#,
            "[a][b][c][a,b,c]",
        ),
        // The glue rows: a quoted braced expansion keeps the literal bytes that
        // touch it and the field boundaries between the positionals.
        (
            r#"IFS=,; set -- a b; printf "[%s]\n" "x${@}y""#,
            "[xa]\n[by]\n",
        ),
        (r#"IFS=,; set -- a ""; printf "[%s]" "${@}""#, "[a][]"),
        // The unquoted spelling: the join is the splitter's to cut, so an
        // embedded positional splits like a bare `$@` does.
        (r#"set -- "a b" c; printf "[%s]\n" ${@}"#, "[a]\n[b]\n[c]\n"),
        (r#"IFS=,; set -- a b; printf "[%s]\n" x${@}"#, "[xa]\n[b]\n"),
    ] {
        let (out, err, code) = run(script);
        assert_eq!(code, 0, "{script:?} stderr={err:?}");
        assert_eq!(out, want, "{script:?}");
    }
}

/// Task #743: the **text** surfaces — an assignment value, a `case` word, a
/// here-doc body — join the braced `${@}`/`${*}` in `Join::Text`, the arm the
/// unbraced spelling uses, so a non-default `IFS` no longer changes the join
/// (bash 5.3.20: `IFS=:; v="${@}"` → `[a b]`, `IFS=:; v="${*}"` → `[a:b]`,
/// `IFS=; v="${*}"` → `[ab]`). Neither path nounset-checks `@`/`*`, and a single
/// positional joins separator-free, so both guards are unchanged.
///
/// Task #744 moved `let` off this surface — its arguments are ordinary words —
/// and task #795 gave its braced `${@}` the **word list** as well, so
/// `IFS=:; let "x = ${@}"` over `a b` is the two words `x = a` and `b`: bash's
/// `x=0` at rc 1 and no syntax error. The `${*}` spelling of that row is not
/// pinned: fdshell drops bash's partial assignment there (task #785's shape).
#[test]
fn braced_dollar_at_on_text_surfaces_joins_like_the_unbraced_spelling() {
    for (script, want) in [
        (
            r#"IFS=:; set -- a b; v="${@}"; printf "[%s]" "$v""#,
            "[a b]",
        ),
        (
            r#"IFS=:; set -- a b; v="${*}"; printf "[%s]" "$v""#,
            "[a:b]",
        ),
        (r#"IFS=; set -- a b; v="${*}"; printf "[%s]" "$v""#, "[ab]"),
        (r#"IFS=; set -- a b; v="${@}"; printf "[%s]" "$v""#, "[a b]"),
        (r#"IFS=:; set -- a; v="${@}"; printf "[%s]" "$v""#, "[a]"),
        (
            r#"set --; set -u; v="${@}"; echo "rc=$? [$v]""#,
            "rc=0 []\n",
        ),
    ] {
        let (out, err, code) = run(script);
        assert_eq!(code, 0, "{script:?} must succeed, stderr={err}");
        assert_eq!(out, want, "{script:?}");
    }
    // `let`'s arguments are words: the word list `x = a` and `b` evaluates `x =
    // a` (0), then `b` (0) — bash's rc 1 with `x=0`.
    let (out, err, code) = run(r#"IFS=:; set -- a b; let "x = ${@}"; echo "rc=$? x=$x""#);
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "rc=1 x=0\n");
}

/// Task #854: the braced whole-word spellings take the same fast path as the
/// bare ones, so the empty-deque contract (task #219) holds for them: a
/// fully quoted `"${@}"` with no positionals yields **no** words, `"${*}"`
/// its single empty word, an empty positional is kept, and glued or
/// partially quoted spellings stay on the generic path. Every row is bash
/// 5.3.20 measured. The redirect rows pin the shared `word_fields` seam:
/// bash reports `"${@}"` as an ambiguous redirect and `"${*}"` as the empty
/// path — both rc 1, as fdshell now does.
#[test]
fn braced_whole_word_empty_deque_matches_the_bare_spelling() {
    for (script, want) in [
        (r#"set --; printf "[%s]" "${@}" "${*}" "#, "[]"),
        (r#"set --; set -- "${@}"; echo $#"#, "0\n"),
        (r#"set --; set -- "${*}"; echo $#"#, "1\n"),
        (r#"set -- a ""; printf "[%s]" "${@}""#, "[a][]"),
        (
            r#"IFS=,; set -- "a b" "" c; printf "[%s]" "${@}""#,
            "[a b][][c]",
        ),
        (r#"set --; printf "[%s]" x"${@}""#, "[x]"),
        (r#"set --; printf "[%s]" ""${@}"#, "[]"),
        (r#"set --; set -u; printf "[%s]" "${@}""#, "[]"),
        (r#"set --; set -u; printf "[%s]" "${@}" "${*}" "#, "[]"),
        (r#"set --; set -- ${@}; echo $#"#, "0\n"),
        (r#"set --; set -- ${*}; echo $#"#, "0\n"),
        (r#"set --; >"${@}"; echo rc=$?"#, "rc=1\n"),
        (r#"set --; >"${*}"; echo rc=$?"#, "rc=1\n"),
    ] {
        let (out, err, code) = run(script);
        assert_eq!(code, 0, "{script:?} must succeed, stderr={err}");
        assert_eq!(out, want, "{script:?}");
    }
}

/// Task #223: the digit run of a positional parameter ends at the closing
/// quote of its trigger byte's region, exactly as a variable name does —
/// `"$1"2` is `$1` plus the literal `2` (bash `[A2]`), never positional 12,
/// which is unbound and printed `[]` before the fix.
#[test]
fn quoted_positional_glued_to_literal_text_keeps_the_literal() {
    let (out, err, code) = run(r#"set -- A B; set -- "$1"2; printf "[%s]\n" "$@""#);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[A2]\n");
    let (out, err, code) = run(r#"set -- A B; set -- "$1"abc; printf "[%s]\n" "$@""#);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[Aabc]\n");
    // One word, and its bytes are the parameter plus the literal text.
    let (out, err, code) = run(r#"set -- A B; set -- "$1"abc; echo "$#/$1""#);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "1/Aabc\n");
    // The same cap on an unquoted parameter glued to a quoted literal: the
    // region of the digit is the digit itself (`$1"2"` is `$1` plus `2`).
    let (out, err, code) = run(r#"set -- A B; set -- $1"2"; echo "$#/$1""#);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "1/A2\n");
}

/// Task #223 (review F1): a positional digit run ends at the first **name**
/// byte, so `"$1a"` is `$1` plus the literal `a` (bash 5.3.9 `[Aa]`) and the
/// parameter `1a` is never the reading — it does not exist, and under `set -u`
/// reading it is a bail fdshell must not produce.
///
/// Every pin above glues its literal **outside** the trigger byte's region, so
/// the region cap truncates the run to one digit and the shell's digit arm of
/// `dollar_subst` cannot be told apart from a scan that reads the whole name —
/// that is why `cargo mutants` survived deleting the arm. These shapes put the
/// name byte inside the region, where only the digit arm agrees with bash, so
/// they are the pin that keeps the arm from being deleted as a "redundant"
/// mutant (LESSONS: "`dollar_subst`'s digit arm is load-bearing").
#[test]
fn positional_digit_run_ends_at_a_name_byte() {
    let cases: &[(&str, &str)] = &[
        (r#"set -- A B; printf "[%s]" "$1a""#, "[Aa]"),
        (r#"set -- A B; printf "[%s]" "$1abc""#, "[Aabc]"),
        (r#"set -- A B; printf "[%s]" $1a"#, "[Aa]"),
        (r#"set -- A B; printf "[%s]" "$1_2""#, "[A_2]"),
        (r#"set -- A B; set -u; printf "[%s]" "$1a""#, "[Aa]"),
        (
            r#"set -- A B; set -- "$1a"; printf "[%s]\n" "$@""#,
            "[Aa]\n",
        ),
    ];
    for (script, want) in cases {
        let (out, err, code) = run(script);
        assert_eq!(code, 0, "{script:?} must succeed, stderr={err}");
        assert_eq!(out, *want, "{script:?}");
    }
}

/// Task #222: `$@` inside a larger word goes through the arm's spans and word
/// boundaries (`substitute/dollar/at_star.rs`), a whole-word `$@` through
/// `substitute::positional::expand_positional_word`. Two code paths, one rule:
/// every positional is its own field, glued to the literal bytes that touch
/// it. Pinned side by side (`"$@"`, `""$@`, `"$@"y`, `x"$@"y`, `x$@y`,
/// `x"$@"`) with the word count and the values, `IFS=,`. bash 5.3.9 values;
/// the accepted divergence of the whole-word `""$@` over an empty positional
/// is pinned in `tests/wordsplit.rs`.
#[test]
fn whole_word_and_embedded_dollar_at_paths_agree() {
    let cases: &[(&str, &str)] = &[
        (
            r#"IFS=,; set -- a b; set -- "$@"; echo $#; printf "[%s]" "$@""#,
            "2\n[a][b]",
        ),
        (
            r#"IFS=,; set -- a b; set -- ""$@; echo $#; printf "[%s]" "$@""#,
            "2\n[a][b]",
        ),
        (
            r#"IFS=,; set -- a b; set -- "$@"y; echo $#; printf "[%s]" "$@""#,
            "2\n[a][by]",
        ),
        (
            r#"IFS=,; set -- a b; set -- x"$@"y; echo $#; printf "[%s]" "$@""#,
            "2\n[xa][by]",
        ),
        (
            r#"IFS=,; set -- a b; set -- x$@y; echo $#; printf "[%s]" "$@""#,
            "2\n[xa][by]",
        ),
        (
            r#"IFS=,; set -- a b; set -- x"$@"; echo $#; printf "[%s]" "$@""#,
            "2\n[xa][b]",
        ),
        // The empty positional: kept by the quoted spellings (its own field),
        // dropped by the unquoted join (delimiter at the expansion's end).
        (
            r#"IFS=,; set -- a ""; set -- "$@"; echo $#; printf "[%s]" "$@""#,
            "2\n[a][]",
        ),
        (
            r#"IFS=,; set -- a ""; set -- x"$@"; echo $#; printf "[%s]" "$@""#,
            "2\n[xa][]",
        ),
        (
            r#"IFS=,; set -- a ""; set -- x$@; echo $#; printf "[%s]" "$@""#,
            "1\n[xa]",
        ),
    ];
    for (script, want) in cases {
        let (out, err, code) = run(script);
        assert_eq!(code, 0, "{script:?} must succeed, stderr={err}");
        assert_eq!(out, *want, "{script:?}");
    }
}

/// Task #762: an **unbraced** positional is **one digit** — POSIX and bash read
/// `$1`..`$9` and nothing else, so `$10` is `${1}0` and `$01` is `${0}1`. The
/// bytes after the first digit stay in the stream and the word loop copies them
/// as literals, the mechanism `$1a` already uses (the test above). Every row is
/// bash 5.3.20 measured 2026-12-19; the braced rows are the unchanged controls
/// that the **braced** path still collects its whole body.
///
/// This row used to pin the opposite rule: `x$12y` over twelve positionals
/// printed `[xVALy]`, the greedy digit run `resolve_positional_index` used to
/// collect. bash measures `[xa2y]`, and that is the pin now.
#[test]
fn unbraced_multi_digit_is_one_digit_plus_literals() {
    let cases: &[(&str, &str)] = &[
        (r#"set -- a b c d e f g h i; echo "[$10]""#, "[a0]\n"),
        (r#"set -- a b c d e f g h i; echo "[$11]""#, "[a1]\n"),
        (r#"set -- a b c d e f g h i j; echo "[x$10y]""#, "[xa0y]\n"),
        (
            r#"set -- a b c d e f g h i j k VAL; printf "[%s]" x$12y"#,
            "[xa2y]",
        ),
        // `$0` is `sh` in fdshell's `-c` mode where bash's is `bash` (the
        // README's `$0` divergence); the rule — `${0}` plus a literal `1` — is
        // both shells'.
        (r#"echo "[$01]""#, "[sh1]\n"),
        // The task's own row: a run that looks like an index is `$1` plus `0`.
        (r#"set -- 3 4 5 6 7 8 9 10 11; echo $10"#, "30\n"),
        // Braced controls: the run is the body, in both shells.
        (r#"set -- a b c d e f g h i j; echo "[${10}]""#, "[j]\n"),
        (r#"set -- a b c; echo "[${01}]""#, "[a]\n"),
    ];
    for (script, want) in cases {
        let (out, err, code) = run(script);
        assert_eq!(code, 0, "{script:?} must succeed, stderr={err}");
        assert_eq!(out, *want, "{script:?}");
    }
    // The nounset rows follow the same one digit: an **in-range** `$1` never
    // bails (bash `[a0]` rc 0, where fdshell used to report `10: unbound
    // variable`), and an unset one names the single digit. bash's message
    // carries a `$` prefix (`$1: unbound variable`) and its `-c` mode exits 127
    // where fdshell exits 1 — both long-standing report divergences, not new.
    let (out, err, code) = run(r#"set -- a b c; set -u; echo "[$10]""#);
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[a0]\n");
    let (out, err, code) = run(r#"set --; set -u; echo "[$10]""#);
    assert_eq!(out, "", "stderr={err}");
    assert_eq!(code, 1);
    assert!(err.contains("1: unbound variable"), "stderr={err}");
}

/// Task #574: `shift N` with `N` greater than `$#` leaves the parameters
/// unchanged (bash 5.3.9 and its documented rule for `shift n`; POSIX XCU
/// *shift* agrees the parameters are not touched), before and inside a
/// function, which the same intercept serves. The status half is fdshell's
/// accepted divergence (rc 0, pinned in `tests/redirect_scope.rs`). The last
/// three rows are the controls that already matched before the fix.
#[test]
fn shift_beyond_the_list_leaves_the_positionals_alone() {
    let cases: &[(&str, &str)] = &[
        (
            r##"set -- a b c; shift 5; echo "#=$#|$1|$2|$3""##,
            "#=3|a|b|c\n",
        ),
        (r##"set -- a; shift 2; echo "#=$#|$1""##, "#=1|a\n"),
        (r##"set -- a b; shift 3; echo "#=$#|$1|$2""##, "#=2|a|b\n"),
        (r#"f(){ shift 3; echo "fn #=$#|$1"; }; f a b"#, "fn #=2|a\n"),
        (r##"set -- a b; shift 2; echo "#=$#|$1""##, "#=0|\n"),
        (r##"set -- a b; shift 0; echo "#=$#|$1""##, "#=2|a\n"),
        (r##"set -- a b c; shift 2; echo "#=$#|$1""##, "#=1|c\n"),
    ];
    for (script, want) in cases {
        let (out, err, code) = run(script);
        assert_eq!(code, 0, "{script:?} must succeed, stderr={err}");
        assert_eq!(out, *want, "{script:?}");
    }
}

/// Task #906: unquoted `$@`/`$@` with an `IFS` of no whitespace byte keeps
/// a non-final empty (or delimiter-trailing) positional as a field — the
/// split runs once over the positionals with their boundaries carried.
/// Whitespace `IFS` and a final empty positional keep the old vanishing
/// rule, and a single expansion's trailing delimiter stays trimmed.
#[test]
fn unquoted_dollar_at_keeps_non_final_empties_without_whitespace_ifs() {
    let cases: &[(&str, &str)] = &[
        (
            r##"IFS=,; set -- "" a; set -- $@; echo "#=$#|$1|$2""##,
            "#=2||a\n",
        ),
        (
            r##"IFS=,; set -- a "" b; set -- $@; echo "#=$#|$1|$2|$3""##,
            "#=3|a||b\n",
        ),
        (
            r##"IFS=,; set -- a "," b; set -- $@; echo "#=$#|$1|$2|$3|$4""##,
            "#=4|a|||b\n",
        ),
        (
            r##"IFS=,; set -- "a," "b,"; set -- $@; echo "#=$#|$1|$2|$3""##,
            "#=3|a||b\n",
        ),
        (
            r##"IFS=,; set -- "" "" b; set -- $@; echo "#=$#|$1|$2|$3""##,
            "#=3|||b\n",
        ),
        (
            r##"IFS=,; set -- ",," b; set -- $@; echo "#=$#|$1|$2|$3|$4""##,
            "#=4||||b\n",
        ),
        (
            r##"IFS=,; set -- "a b" "" c; printf "[%s]" ${@}"##,
            "[a b][][c]",
        ),
        (
            r##"IFS=,; set -- "a b" "" c; printf "[%s]" $@"##,
            "[a b][][c]",
        ),
        (
            r##"IFS=,; set -- "a,b" "" c; printf "[%s]" ${@}"##,
            "[a][b][][c]",
        ),
        (
            r##"IFS=,; set -- "a,b" "" c; printf "[%s]" $@"##,
            "[a][b][][c]",
        ),
        (
            r##"IFS=,; set -- "" ""; set -- $@; echo "#=$#|$1""##,
            "#=1|\n",
        ),
        // The braced spelling agrees with the bare one.
        (
            r##"IFS=,; set -- "" a; set -- ${@}; echo "#=$#|$1|$2""##,
            "#=2||a\n",
        ),
        // Guards: whitespace in IFS, a final empty, and the single
        // expansion's trailing delimiter all vanish as before.
        (
            r##"IFS=" ,"; set -- a "" b; set -- $@; echo "#=$#""##,
            "#=2\n",
        ),
        (r##"IFS=,; set -- a ""; set -- $@; echo "#=$#""##, "#=1\n"),
        (r##"IFS=,; v="a,"; printf "[%s]\n" $v"##, "[a]\n"),
    ];
    for (script, want) in cases {
        let (out, err, code) = run(script);
        assert_eq!(code, 0, "{script:?} must succeed, stderr={err}");
        assert_eq!(out, *want, "{script:?}");
    }
}

/// Task #906, the `$*` twin of the test above: unquoted `$*` / `${*}` with
/// an `IFS` of no whitespace byte keeps a non-final empty positional too.
/// Bash joins `$*` with the first `IFS` byte before splitting; measured
/// against bash 5.3.20 the boundary-carrying pass gives the same fields
/// on these shapes, so no separate `$*` arm is needed. The whitespace
/// guard and the final-empty / trailing-delimiter guards keep the old
/// vanishing rule.
#[test]
fn unquoted_dollar_star_keeps_non_final_empties_without_whitespace_ifs() {
    let cases: &[(&str, &str)] = &[
        (
            r##"IFS=,; set -- "" a; set -- $*; echo "#=$#|$1|$2""##,
            "#=2||a\n",
        ),
        (
            r##"IFS=,; set -- a "" b; set -- $*; echo "#=$#|$1|$2|$3""##,
            "#=3|a||b\n",
        ),
        (r##"IFS=,; set -- ",," b; set -- $*; echo "#=$#""##, "#=4\n"),
        (
            r##"IFS=,; set -- "a,b" "" c; printf "[%s]" $*"##,
            "[a][b][][c]",
        ),
        (
            r##"IFS=,; set -- "a,b" "" c; printf "[%s]" ${*}"##,
            "[a][b][][c]",
        ),
        (
            r##"IFS=" ,"; set -- a "" b; set -- $*; echo "#=$#""##,
            "#=2\n",
        ),
        (r##"IFS=,; set -- a ""; set -- $*; echo "#=$#""##, "#=1\n"),
        (r##"IFS=,; set -- "a,"; set -- $*; echo "#=$#""##, "#=1\n"),
    ];
    for (script, want) in cases {
        let (out, err, code) = run(script);
        assert_eq!(code, 0, "{script:?} must succeed, stderr={err}");
        assert_eq!(out, *want, "{script:?}");
    }
}
