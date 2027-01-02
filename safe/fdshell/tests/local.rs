#![allow(clippy::unwrap_used)]

use std::process::{Command, Stdio};
use std::str;
use testutil::{Scratch, scratch};

const BIN: &str = env!("CARGO_BIN_EXE_fdshell");

/// `fdshell -c script` → (stdout, stderr, exit code). Every expectation below
/// was verified against bash on this machine first.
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

/// A script file **inside** a guarded scratch dir: the dir's `Drop` owns the
/// file on every path, panic included, so the file cannot outlive the test
/// (LESSONS: "pid + counter is collision-free only if").
struct TempScript {
    path: std::path::PathBuf,
    _dir: Scratch,
}

impl TempScript {
    fn new(name: &str, content: &str) -> Self {
        let dir = scratch(&format!("it-local-{name}"));
        let path = dir.join(format!("{name}.sh"));
        std::fs::write(&path, content).unwrap();
        Self { path, _dir: dir }
    }
}

#[test]
fn local_variable_does_not_leak_into_the_caller() {
    let (out, err, code) = run("f(){ local x=1; }; f; echo \"${x:-unset}\"");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "unset\n");
}

#[test]
fn local_is_visible_inside_the_call_and_restored_after() {
    let (out, err, code) = run("v=0; f(){ local v=42; echo $v; }; f; echo $v");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "42\n0\n");
}

#[test]
fn declare_form_leaves_the_variable_unset_for_the_call() {
    // `${v+set}` is fdshell syntax now (it answers empty for an unset name, as
    // bash does), and the row keeps reading the state through `${v:-unset}`.
    let (out, err, code) = run("v=pre; f(){ local v; echo \"${v:-unset}\"; }; f; echo $v");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "unset\npre\n");
}

#[test]
fn nested_calls_have_their_own_frames() {
    let (out, err, code) = run(
        "n(){ local z=outer; m(){ local z=inner; echo $z; }; m; echo $z; }; n; echo \"${z:-unset}\"",
    );
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "inner\nouter\nunset\n");
}

#[test]
fn recursion_gives_each_call_its_own_frame() {
    // bash: 0, 1, 2. A cond list (`&&`) is not parsed inside a function body
    // (task #168), so the base case uses `if`.
    let (out, err, code) =
        run("r(){ local r=$1; if [ \"$1\" -gt 0 ]; then r $((r-1)); fi; echo $r; }; r 2");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "0\n1\n2\n");
}

#[test]
fn first_touch_restores_the_caller_value_after_two_locals() {
    let (out, err, code) = run("v=pre; f(){ local v=1; local v=2; echo $v; }; f; echo $v");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "2\npre\n");
}

#[test]
fn a_local_is_exported_to_children_inside_the_call() {
    let (out, err, code) =
        run("export E=env; f(){ local E=loc; env | grep ^E=; }; f; env | grep ^E=");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "E=loc\nE=env\n");
}

#[test]
fn a_declared_local_keeps_the_caller_export_visible() {
    // bash: the export attribute is global, so `local E` leaves `E=env` in the
    // child environment.
    let (out, err, code) = run("export E=env; f(){ local E; env | grep ^E=; }; f; env | grep ^E=");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "E=env\nE=env\n");
}

#[test]
fn local_ifs_splits_words_inside_the_call_and_is_restored_after() {
    let (out, err, code) = run("x=\"a:b c\"; f(){ local IFS=:; echo $x; }; f; echo $x");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "a b c\na:b c\n");
}

#[test]
fn the_value_is_expanded_without_splitting_or_globbing() {
    // The stored value is the raw `*` (no pathname expansion at assignment),
    // and a `$v` value keeps its space (no field splitting).
    let (out, err, code) = run("f(){ local x=*; echo \"$x\"; }; f");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "*\n");
    let (out, err, code) = run("v=\"a b\"; f(){ local v2=$v; echo \"[$v2]\"; }; f");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[a b]\n");
    let (out, err, code) = run("f(){ local q=\"a b\"; echo \"[$q]\"; }; f");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[a b]\n");
}

/// Task #800: `local` claims a glued `NAME=(…)` operand like the other four
/// declaration surfaces, so its words stop leaking to the builtin as identifiers
/// and the elements go through the ordinary per-word pipeline. The frame carries
/// the caller's array and puts it back at the call's return (`state/frames.rs`,
/// task #532). Every row measured against bash 5.3.20 on this host first.
#[test]
fn a_glued_array_region_is_one_operand() {
    for (script, want) in [
        ("f(){ local m=(1 2); echo \"${m[0]}\"; }; f", "1\n"),
        (
            "f(){ local m=(1 2) n=(3 4); echo \"${m[0]}${n[1]}\"; }; f",
            "14\n",
        ),
        ("f(){ local m=(); echo \"${#m[@]}\"; }; f", "0\n"),
        ("f(){ local m=(1 2); echo \"$_\"; }; f", "m\n"),
        (
            "m=(9 9); f(){ local m=(1 2); echo \"[$m]\"; }; f; echo \"[$m]\"",
            "[1]\n[9]\n",
        ),
        ("f(){ local m=(1 2); bash -c 'echo \"[$m]\"'; }; f", "[]\n"),
    ] {
        let (out, err, code) = run(script);
        assert_eq!(code, 0, "{script:?} must succeed, stderr={err:?}");
        assert_eq!(err, "", "{script:?} must stay silent");
        assert_eq!(out, want, "{script:?}");
    }
    // The bare `local` listing keeps its own form: bash renders the array
    // `declare -a m=([0]="1" [1]="2")`, fdshell the scalar-shaped `local m` (the
    // file's doc already records the scalar form's divergence).
    let (out, err, code) = run("f(){ local m=(1 2); local; }; f");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "local m\n");
    // The readonly door keeps `local`'s own labelled wording and **one** line,
    // where bash prints two (`f: x: …` and `local: x: …`) and kills the line
    // remainder; fdshell reports, moves the status and keeps running (#771 family).
    let (out, err, code) =
        run("readonly x=1; f(){ local x=(2); echo \"in:$x\"; }; f; echo \"out:$x\"");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "in:1\nout:1\n");
    assert_eq!(err, "sh: local: x: readonly variable\n");
}

#[test]
fn the_list_form_prints_the_call_locals_sorted() {
    // POSIX/dash form `local NAME=value`; bash prints `declare -- NAME="value"`.
    let (out, err, code) = run("f(){ local q=2 p=1; local; }; f");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "local p=1\nlocal q=2\n");
}

#[test]
fn a_declared_local_lists_without_a_value() {
    let (out, err, code) = run("f(){ local p; local; }; f");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "local p\n");
}

#[test]
fn local_outside_a_function_is_an_error() {
    let (_out, err, code) = run("local o=1");
    assert_eq!(code, 1);
    assert!(err.contains("function"), "stderr={err:?}");
}

#[test]
fn a_local_in_a_sourced_file_at_top_level_is_an_error() {
    let script = TempScript::new("toplevel", "local x=1\n");
    let (_out, err, code) = run(&format!("source {}", script.path.display()));
    assert_eq!(code, 1);
    assert!(err.contains("function"), "stderr={err:?}");
}

#[test]
fn an_fd_var_local_is_scoped_to_the_call() {
    // Task #46: `local %x` declares a scoped fd binding — the caller's
    // binding is hidden for the call and restored at the return, and a
    // fresh `local %x=%src` dies with the call. Pinned end to end in
    // `tests/fd_scope.rs`; here the rc and the binding shape.
    let (_out, _err, code) = run("builtin memfd %>%a; f(){ local %a; }; f; builtin statx %a");
    assert_eq!(code, 0, "the outer binding comes back at the return");
    let (_out, _err, code) = run("builtin memfd %>%a; f(){ local %b=%a; }; f; builtin statx %b");
    assert_eq!(code, 1, "the local name is gone after the call");
    // A non-fd source is still rejected, with the identifier line, and
    // the rejection is the call's status (the call is the last command).
    let (_out, err, code) = run("f(){ local %x=1; }; f");
    assert_eq!(code, 1);
    assert!(err.contains("not a valid"), "stderr={err:?}");
}

#[test]
fn an_option_word_is_rejected_as_a_name() {
    // Accepted divergence: bash takes `local -x` as its own option (rc 0 on
    // this machine); fdshell rejects the word as a name (rc 1).
    let (_out, _err, code) = run("f(){ local -x; }; f");
    assert_eq!(code, 1);
}

/// Task #699, measured on bash 5.3.20 (2026-12-16): bash validates every
/// `local` operand against the identifier rule — a rejected name prints bash's
/// line (`$0` as given, no `line N:` field), is skipped, the call's status
/// becomes 1 and the script keeps running. bash does **not** stop at the first
/// rejection: every valid operand is still applied, in order, in both orders,
/// and one line is printed per rejected operand. The assignment form is named
/// whole, with its **expanded** value (`x-y=$v` → `x-y=q`) — export's
/// convention. The empty / `%` / leading-`-` names keep the house report above.
#[test]
fn a_rejected_local_name_prints_bashs_line_and_moves_the_status() {
    let (out, err, code) = run("f(){ local x-y; echo rc=$? after-in-f; }; f");
    assert_eq!(err, "sh: local: `x-y': not a valid identifier\n");
    assert_eq!((out.as_str(), code), ("rc=1 after-in-f\n", 0), "bash: same");

    let (out, err, code) = run("f(){ local \"v w\"; echo rc=$?; }; f");
    assert_eq!(err, "sh: local: `v w': not a valid identifier\n");
    assert_eq!((out.as_str(), code), ("rc=1\n", 0), "bash: same");

    let (out, err, code) = run("f(){ local 1abc; echo rc=$?; }; f");
    assert_eq!(err, "sh: local: `1abc': not a valid identifier\n");
    assert_eq!((out.as_str(), code), ("rc=1\n", 0), "bash: same");

    // The assignment form is judged on its name part and named whole.
    let (out, err, code) = run("f(){ local v-=1; echo rc=$?; }; f");
    assert_eq!(err, "sh: local: `v-=1': not a valid identifier\n");
    assert_eq!((out.as_str(), code), ("rc=1\n", 0), "bash: same");

    // Both orders: the valid operand is declared, the caller's value survives.
    for script in [
        "v=pre; f(){ local v x-y; echo \"in:${v:-unset}\"; }; f; echo \"out:$v\"",
        "v=pre; f(){ local x-y v; echo \"in:${v:-unset}\"; }; f; echo \"out:$v\"",
    ] {
        let (out, err, code) = run(script);
        assert_eq!(
            err, "sh: local: `x-y': not a valid identifier\n",
            "{script}"
        );
        assert_eq!(out, "in:unset\nout:pre\n", "{script}");
        assert_eq!(code, 0, "bash: same: {script}");
    }

    let (out, err, code) = run("f(){ local a=1 x-y b=2; echo \"a=$a b=$b rc=$?\"; }; f");
    assert_eq!(err, "sh: local: `x-y': not a valid identifier\n");
    assert_eq!((out.as_str(), code), ("a=1 b=2 rc=1\n", 0), "bash: same");

    // One line per rejected operand.
    let (out, err, code) = run("f(){ local x-y 1abc; echo rc=$?; }; f");
    assert_eq!(
        err,
        "sh: local: `x-y': not a valid identifier\n\
         sh: local: `1abc': not a valid identifier\n"
    );
    assert_eq!((out.as_str(), code), ("rc=1\n", 0), "bash: same");

    // The assignment form is named with its expanded value.
    let (out, err, code) = run("v=q; f(){ local x-y=$v; echo rc=$?; }; f");
    assert_eq!(err, "sh: local: `x-y=q': not a valid identifier\n");
    assert_eq!((out.as_str(), code), ("rc=1\n", 0), "bash: same");
}

/// Task #699: the consumed words include the rejected operands — bash's `$_`
/// is the rejected word after a call that rejected one (measured).
#[test]
fn the_consumed_words_include_the_rejected_operand() {
    let (out, err, code) = run("f(){ local v=1 x-y; echo \"$_\"; }; f");
    assert_eq!(err, "sh: local: `x-y': not a valid identifier\n");
    assert_eq!((out.as_str(), code), ("x-y\n", 0), "bash: same");
}

/// Task #776, measured on bash 5.3.20: `local NAME+=value` appends to the
/// frame's current value — a first touch starts from nothing (the caller's
/// value is not the base), a repeat touch appends onto the shadowed one —
/// and the caller's value comes back at the return.
#[test]
fn a_local_append_starts_fresh_and_appends_on_a_repeat() {
    for (script, want) in [
        ("a=(1 2); f(){ local a+=x; echo \"[$a]\"; }; f", "[x]\n"),
        ("v=pre; f(){ local v+=1; echo \"$v\"; }; f", "1\n"),
        ("f(){ local v=x; local v+=y; echo \"$v\"; }; f", "xy\n"),
        ("f(){ local v+=x; local v+=y; echo \"$v\"; }; f", "xy\n"),
        (
            "a=orig; f(){ local a+=x; echo \"in [$a]\"; }; f; echo \"caller [$a]\"",
            "in [x]\ncaller [orig]\n",
        ),
        ("f(){ local a+=; echo \"[$a]\"; }; f", "[]\n"),
        // A frame array appends to element 0; a first touch over a caller
        // array leaves no array behind.
        (
            "f(){ local a=(1 2); local a+=x; echo \"${a[0]} ${a[1]} ${#a[@]}\"; }; f",
            "1x 2 2\n",
        ),
        (
            "a=(1 2); f(){ local a; local a+=x; echo \"[$a] ${#a[@]}\"; }; f; echo \"caller ${a[0]}\"",
            "[x] 1\ncaller 1\n",
        ),
        // The environ fallback is not the fresh local's base.
        ("f(){ local HOME+=x; echo \"[$HOME]\"; }; f", "[x]\n"),
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), (want, 0), "{script:?} stderr={err:?}");
        assert_eq!(err, "", "{script:?}: bash is silent");
    }
    // The environ-backed row, with the variable actually inherited.
    let (out, _err, code) = {
        use std::process::{Command, Stdio};
        let output = Command::new(BIN)
            .args(["-c", "f(){ local FOO+=x; echo \"[$FOO]\"; }; f"])
            .env("FOO", "envval")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .unwrap();
        (
            String::from_utf8_lossy(&output.stdout).into_owned(),
            String::new(),
            output.status.code().unwrap_or(-1),
        )
    };
    assert_eq!((out.as_str(), code), ("[x]\n", 0));
}

#[test]
fn a_local_append_rejects_an_invalid_base_and_keeps_going() {
    let (out, err, code) = run("f(){ local x-y+=1; echo \"in rc=$?\"; }; f; echo \"after rc=$?\"");
    assert_eq!(err, "sh: local: `x-y+=1': not a valid identifier\n");
    assert_eq!((out.as_str(), code), ("in rc=1\nafter rc=0\n", 0));

    let (out, err, code) = run("f(){ local a++=x; echo \"in rc=$?\"; }; f; echo \"after rc=$?\"");
    assert_eq!(err, "sh: local: `a++=x': not a valid identifier\n");
    assert_eq!((out.as_str(), code), ("in rc=1\nafter rc=0\n", 0));

    // The bare `+` name and the empty base are rejected too.
    let (_out, err, code) = run("f(){ local a+; echo rc=$?; }; f");
    assert_eq!(err, "sh: local: `a+': not a valid identifier\n");
    assert_eq!(code, 0);
    let (_out, err, code) = run("f(){ local +=x; echo rc=$?; }; f");
    assert_eq!(err, "sh: local: `+=x': not a valid identifier\n");
    assert_eq!(code, 0);

    // A bad operand does not stop a valid append, in order.
    let (out, err, code) = run("f(){ local 1bad=1 v+=2; echo \"in rc=$? v=$v\"; }; f");
    assert_eq!(err, "sh: local: `1bad=1': not a valid identifier\n");
    assert_eq!((out.as_str(), code), ("in rc=1 v=2\n", 0));

    // `$_` keeps the `+` spelling.
    let (out, _err, code) = run("f(){ local a+=x; echo \"[$_] [$a]\"; }; f");
    assert_eq!((out.as_str(), code), ("[a+=x] [x]\n", 0));
}

#[test]
fn a_local_append_over_a_readonly_name_is_refused() {
    // bash's line names the base, not the whole word, as the plain form's.
    let (out, err, code) = run("readonly x=1; f(){ local x+=y; echo \"rc=$? val=$x\"; }; f");
    assert_eq!(err, "sh: local: x: readonly variable\n");
    assert_eq!((out.as_str(), code), ("rc=1 val=1\n", 0));
}

#[test]
fn restore_is_visible_in_the_set_listing() {
    let (out, err, code) = run("v=pre; f(){ local v=1; }; f; set");
    assert_eq!(code, 0, "stderr={err:?}");
    assert!(out.lines().any(|l| l == "v=pre"), "stdout={out:?}");
    assert!(!out.lines().any(|l| l == "v=1"), "stdout={out:?}");
}

#[test]
fn return_keeps_its_status_and_restores_the_frame() {
    let (out, err, code) = run("v=pre; f(){ local v=1; return 3; }; f; echo $?; echo $v");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "3\npre\n");
}

#[test]
fn local_works_through_eval_inside_a_call() {
    // Single quotes are literal bytes in fdshell, so the eval word is double-quoted.
    let (out, err, code) = run("f(){ eval \"local z=1\"; echo $z; }; f; echo \"${z:-unset}\"");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "1\nunset\n");
}

#[test]
fn a_fork_inside_a_call_accepts_local() {
    // Accepted divergence: the frame is inherited by the `$(…)` child, so
    // `local` works inside a command substitution; bash refuses in a subshell.
    let (out, err, code) = run("f(){ x=$(local y=7; echo $y); echo $x; }; f");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "7\n");
}

#[test]
fn builtin_and_command_prefixes_run_local() {
    let (out, err, code) = run("f(){ builtin local v=1; echo $v; }; f");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "1\n");
    let (out, err, code) = run("f(){ command local v=1; echo $v; }; f");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "1\n");
}

#[test]
fn the_command_word_folds_its_escape_pair() {
    // POSIX #4.1: `lo\cal` folds to `local` at word 0, so the builtin runs.
    let (out, err, code) = run("f(){ lo\\cal v=1; echo $v; }; f");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "1\n");
}

#[test]
fn xtrace_prints_the_local_command() {
    let (_out, err, code) = run("set -x; f(){ local v=1; }; f");
    assert_eq!(code, 0, "stderr={err:?}");
    assert!(err.contains("+ local v=1"), "stderr={err:?}");
}

#[test]
fn a_user_function_named_local_shadows_the_builtin() {
    // fdshell resolves functions before intercepts (its standing convention).
    let (out, err, code) = run("local(){ echo shadow; }; f(){ local; }; f");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "shadow\n");
}

#[test]
fn scoping_is_dynamic() {
    // bash: `g` sees the caller-call's local `v`, since `g` does not shadow it.
    let (out, err, code) = run("v=1; g(){ echo $v; }; f(){ local v=2; g; }; f");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "2\n");
}

#[test]
fn a_scoped_prefix_restores_under_the_local_frame() {
    // `v=mid` applies for the whole call, `local` restores `mid` on return,
    // then the prefix restore puts back the caller's `v`.
    let (out, err, code) = run("v=pre; f(){ local v=1; echo $v; }; v=mid f; echo $v");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "1\npre\n");
}

#[test]
fn a_local_value_keeps_a_quoted_escape_pair() {
    // Task #217: `local`'s value goes through the same mask-carrying path as
    // the other assignment surfaces, so a `\<char>` pair written inside double
    // quotes keeps its backslash (bash prints `[a\ b]`).
    let (out, err, code) = run(r#"f(){ local q="a\ b"; printf "[%s]\n" "$q"; }; f"#);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[a\\ b]\n");
}

#[test]
fn help_lists_local() {
    let (out, err, code) = run("help");
    assert_eq!(code, 0, "stderr={err:?}");
    assert!(
        out.lines()
            .any(|l| l.starts_with("local") && l.contains("Declare function-scoped variables")),
        "stdout={out:?}"
    );
}

#[test]
fn a_local_value_glues_a_quoted_expansion_to_literal_text() {
    // Task #223: `local` shares the substitution path, so the quoted
    // expansion keeps its bytes and the glued literal is not read as part of
    // the name (`vb` is bound; bash prints `[qbc]`).
    let (out, err, code) = run(r#"v=q; vb=VB; f(){ local w="$v"bc; printf "[%s]" "$w"; }; f"#);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[qbc]");
}

/// Task #288: `local` shares the assignment rule — it stores the substituted
/// text whole and never splits it — so the `$@` arm space-joins the
/// positionals into the value, whatever `IFS` is and however the trigger byte
/// is quoted (bash 5.3.20, the `Join::Text` rows).
#[test]
fn quoted_dollar_at_in_a_local_value_space_joins() {
    let (out, err, code) = run(r#"f(){ local v="$@"; printf "[%s]\n" "$v" "x$v"; }; f "a b" c"#);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[a b c]\n[xa b c]\n");
    // Guard: the unquoted spelling space-joins too (bash: `IFS=:; local v=$@`
    // stores the space-joined text — the wrapper's `Join::Text` rule).
    let (out, err, code) = run(r#"f(){ local v=$@; printf "[%s]" "$v"; }; f "a b" c"#);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[a b c]");
}

/// Task #743: `local` runs the text pass, so the braced `${@}`/`${*}` spellings
/// reach the `Join::Text` arm too and a non-default `IFS` no longer changes
/// their join (bash 5.3.20: `IFS=:; local v="${@}"` → `[a b]`).
#[test]
fn braced_dollar_at_in_a_local_value_matches_bash() {
    for (script, want) in [
        (
            r#"IFS=:; f(){ local v="${@}"; printf "[%s]" "$v"; }; f a b"#,
            "[a b]",
        ),
        (
            r#"IFS=:; f(){ local v="${*}"; printf "[%s]" "$v"; }; f a b"#,
            "[a:b]",
        ),
        (
            r#"IFS=:; f(){ local v="${@}"; printf "[%s]" "$v"; }; f "a b" c"#,
            "[a b c]",
        ),
    ] {
        let (out, err, code) = run(script);
        assert_eq!(code, 0, "{script:?} must succeed, stderr={err}");
        assert_eq!(out, want, "{script:?}");
    }
}

/// Task #281: a `local` value carries its own quote mask, so a quoted character
/// in its tilde-prefix suppresses tilde expansion (POSIX #2.6.1) — bash's
/// `local w=~"/*"` stores `~/*`, never `$HOME/*`.
#[test]
fn local_value_with_quoted_tilde_prefix_stays_literal() {
    let (out, err, code) = run(r#"f(){ local w=~"/*"; printf "[%s]\n" "$w"; }; f"#);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[~/*]\n", "bash stores [~/*]");
    // Contrast: the quote after the `/` leaves the prefix unquoted, and bash
    // stores `[<HOME>/x]` — read in-shell, never a hardcoded home path.
    let (home, _err, code) = run(r#"printf "%s" "$HOME""#);
    assert_eq!(code, 0);
    let (out, err, code) = run(r#"f(){ local w=~/"x"; printf "[%s]\n" "$w"; }; f"#);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, format!("[{home}/x]\n"), "bash stores [{home}/x]");
}

/// Task #282: `local HOME=…` shadows the shell variable that drives `~`, so
/// inside the call the tilde follows the local value and after the frame
/// pops it follows the caller's (`$HOME` behaves identically; bash 5.3.9).
#[test]
fn local_home_drives_the_tilde_inside_the_call() {
    let (out, err, code) =
        run(r#"f(){ local HOME=/tmp/H; printf "[%s]\n" ~; printf "[%s]\n" "$HOME"; }; f"#);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(
        out, "[/tmp/H]\n[/tmp/H]\n",
        "bash prints the local HOME twice"
    );
    // After the frame the caller's HOME is back and drives the tilde again —
    // read in-shell, never a hardcoded home path.
    let (home, _err, code) = run(r#"printf "%s" "$HOME""#);
    assert_eq!(code, 0);
    let (out, err, code) =
        run(r#"f(){ local HOME=/tmp/H; printf "[%s]\n" ~/x; }; f; printf "[%s]\n" ~/x"#);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, format!("[/tmp/H/x]\n[{home}/x]\n"));
}

/// Task #578: a full destination is a fact about the user's environment they can
/// act on (§4.7), so bare `local`'s listing propagates its write failure at rc 1
/// through `CmdError::ListingWriteFailed` — the `hash`/`jobs` precedent, and the
/// class rule is fdshell's own here: bash prints nothing for bare `local` and so
/// has no row to mirror. The failing statement is **last** (the task #179 family),
/// the listing is non-empty (`write_all(&[])` makes no syscall), and the row pins
/// text and rc, never an `at …` frame — debug builds add them.
#[test]
fn local_listing_write_failure_is_reported() {
    let (out, err, code) = run("f(){ local x; local; }; f > /dev/full");
    assert_eq!(
        code, 1,
        "the write failure is reported, not dropped: stderr={err:?}"
    );
    assert!(out.is_empty(), "nothing reaches stdout: {out:?}");
    assert!(
        err.contains("local: failed to write to standard output"),
        "the variant's own text: {err:?}"
    );
}
