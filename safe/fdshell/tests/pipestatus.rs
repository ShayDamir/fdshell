#![allow(clippy::unwrap_used)]

//! `PIPESTATUS`: bash's read-only array of the last pipeline's statuses, measured
//! end to end (task #652). It is one of the two values the reference decorator's
//! init script saves **first** — the prompt's `--status=… --pipestatus=…` call is
//! the shape this file pins first, because it is the reason the name exists.
//!
//! Every bash column was measured with `bash -c` (5.3.9) and every fdshell column
//! with `target/debug/fdshell -c` on this task's branch before the rows were
//! pinned; the `pinned_as_measured` test holds the rows where the two differ, each
//! with bash's answer in the comment. A row that reads the array puts the pipeline
//! on one line and the read on the next, because bash regenerates the array **after
//! every command** — which is also why a write to the name is unobservable.
//!
//! The read side is task #422's array machinery (`state/shell_arrays.rs`,
//! `substitute/array_fields.rs`), so the spellings are pinned side by side with the
//! two join rules (LESSONS: "`$@` has two join rules"); the status side is the
//! single funnel in `state/setters.rs`. The array is never empty (a single command
//! is a one-element pipeline), so task #219's empty-array readings never arise here.

use std::process::{Command, Stdio};
use std::str;

const BIN: &str = env!("CARGO_BIN_EXE_fdshell");

/// Runs `script` with the inherited `_` scrubbed: bash sets `_` in every
/// spawned command's environment, and the sync
/// (`state/setters/vars.rs::sync_exported_row`, task #594) gives the inherited
/// `_` the export attribute, so `$_` bookkeeping then writes the script's
/// last word into it (`export _=PIPESTATUS`, `export _=FOO=bar`) and the
/// unanchored `grep -c` rows count a phantom row (task #793; LESSONS: "The
/// harness environment's `_` rides into `exports` through the sync, so an
/// exact-count unit row scrubs it (task #793)"). bash lists no `_` row, and
/// the nix sandbox carries none, so the scrubbed child is the parity shape.
fn run(script: &str) -> (String, String, i32) {
    let output = Command::new(BIN)
        .args(["-c", script])
        .env_remove("_")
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

/// A bash-parity row whose report is part of the pin: rc, stdout and the substring
/// the stderr has to contain (fdshell keeps its own rc 1 where bash's `-c` mode
/// exits 127 — the family of `tests/arrays.rs`).
fn check_report(script: &str, want: &str, rc: i32, err_part: &str) {
    let (out, err, code) = run(script);
    assert_eq!(code, rc, "{script:?} stderr={err:?}");
    assert_eq!(out, want, "{script:?}");
    assert!(err.contains(err_part), "{script:?} stderr={err:?}");
}

// --- the statuses, one per stage ---

/// The reason the name exists: bash's own decorator contract, one status per stage,
/// with `$?` staying the last element.
#[test]
fn the_decorators_call_shape() {
    check(
        "true | false\nprintf \"[%s]\" \"--status=$? --pipestatus=${PIPESTATUS[*]}\"",
        "[--status=1 --pipestatus=0 1]",
    );
    // Unquoted, the `[*]` join is split into words: the same facts, one word each.
    check(
        "true | false\nprintf \"[%s]\" --status=$? --pipestatus=${PIPESTATUS[*]}",
        "[--status=1][--pipestatus=0][1]",
    );
}

#[test]
fn a_two_stage_pipeline_reports_one_status_per_stage() {
    check(
        "true | false\nprintf \"[%s]\" \"${PIPESTATUS[@]}\"",
        "[0][1]",
    );
    check(
        "false | true\nprintf \"[%s]\" \"${PIPESTATUS[@]}\"",
        "[1][0]",
    );
}

/// A `[[ … ]]` / `((expr))` first stage reports its own status as
/// `PIPESTATUS[0]` (task #823).
#[test]
fn keyword_command_first_stage_reports_its_status() {
    check(
        "[[ a ]] | cat\nprintf \"[%s]\" \"${PIPESTATUS[@]}\"",
        "[0][0]",
    );
    check(
        "[[ a == b ]] | cat\nprintf \"[%s]\" \"${PIPESTATUS[@]}\"",
        "[1][0]",
    );
    check(
        "((1)) | cat\nprintf \"[%s]\" \"${PIPESTATUS[@]}\"",
        "[0][0]",
    );
    check(
        "((0)) | cat\nprintf \"[%s]\" \"${PIPESTATUS[@]}\"",
        "[1][0]",
    );
}

#[test]
fn a_single_command_is_a_one_element_pipeline() {
    check("true\nprintf \"[%s]\" \"${PIPESTATUS[@]}\"", "[0]");
    check("false\nprintf \"[%s]\" \"${PIPESTATUS[@]}\"", "[1]");
    check("false\nprintf \"[%s]\" \"${PIPESTATUS[*]}\"", "[1]");
}

/// `!` negates `$?` only: `PIPESTATUS` keeps the raw stage statuses
/// (task #96, bash 5.3.20 measured).
#[test]
fn a_negated_pipeline_keeps_pipestatus_raw() {
    check(
        "! false | true\nprintf \"[%s]\" \"--status=$? --pipestatus=${PIPESTATUS[*]}\"",
        "[--status=1 --pipestatus=1 0]",
    );
    check(
        "! true | false\nprintf \"[%s]\" \"--status=$? --pipestatus=${PIPESTATUS[*]}\"",
        "[--status=0 --pipestatus=0 1]",
    );
    check("! true\nprintf \"[%s]\" \"${PIPESTATUS[@]}\"", "[0]");
    check("! false\nprintf \"[%s]\" \"${PIPESTATUS[@]}\"", "[1]");
}

#[test]
fn a_three_stage_pipeline_keeps_stage_order() {
    check(
        "true | false | true\nprintf \"[%s]\" \"${PIPESTATUS[@]}\"",
        "[0][1][0]",
    );
    check(
        "false | false | false\nprintf \"[%s]\" \"${PIPESTATUS[@]}\"",
        "[1][1][1]",
    );
    check(
        "true | false | true\nprintf \"[%s]\\n\" \"${PIPESTATUS[@]}\"\nprintf \"[%s]\\n\" \"$?\"",
        "[0]\n[1]\n[0]\n[0]\n",
    );
}

#[test]
fn a_signal_death_reports_128_plus_the_signal() {
    // The self-kill keeps the row deterministic; bash reports `130` for `SIGINT`.
    check(
        "true | bash -c 'kill -INT $$' | true\nprintf \"[%s]\" \"${PIPESTATUS[@]}\"",
        "[0][130][0]",
    );
    check(
        "bash -c 'kill -INT $$' | true\nprintf \"[%s]\" \"${PIPESTATUS[@]}\"",
        "[130][0]",
    );
}

/// A stage that is a function runs in its own child in both shells, so its status
/// is a real wait status — the row is the pipeline machinery's, not a builtin's.
#[test]
fn a_pipeline_stage_may_be_a_function_or_a_builtin() {
    check(
        "f(){ false; }\ntrue | f\nprintf \"[%s]\" \"${PIPESTATUS[@]}\"",
        "[0][1]",
    );
    check(
        "f(){ false; }\ntrue | f\nprintf \"[%s]\" \"${PIPESTATUS[*]}\"",
        "[0 1]",
    );
    check(
        "printf 'q\\n' | read PIPESTATUS\nprintf \"[%s]\" \"${PIPESTATUS[@]}\"",
        "[0][0]",
    );
}

/// The array is rebuilt after **every** command, so the shape that runs last owns
/// the single element — including the command shapes that never fork.
#[test]
fn every_command_rebuilds_the_array() {
    check(
        "true | false\n:\nprintf \"[%s]\" \"${PIPESTATUS[@]}\"",
        "[0]",
    );
    check(
        "true | false\nfor i in x; do :; done\nprintf \"[%s]\" \"${PIPESTATUS[@]}\"",
        "[0]",
    );
    check(
        "true | false\nif true; then :; fi\nprintf \"[%s]\" \"${PIPESTATUS[@]}\"",
        "[0]",
    );
    check(
        "true | false\n{ false; }\nprintf \"[%s]\" \"${PIPESTATUS[@]}\"",
        "[1]",
    );
    check(
        "true | false\nx=$(false)\nprintf \"[%s]\" \"${PIPESTATUS[@]}\"",
        "[1]",
    );
    check(
        "true | false\ny=1\nprintf \"[%s]\" \"${PIPESTATUS[@]}\"",
        "[0]",
    );
    check(
        "true | false\nfalse | true\nprintf \"[%s]\" \"${PIPESTATUS[@]}\"",
        "[1][0]",
    );
}

// --- the reads, through task #422's machinery ---

#[test]
fn indexed_reads_answer_element_by_element() {
    check("true | false\nprintf \"[%s]\" \"${PIPESTATUS[0]}\"", "[0]");
    check("true | false\nprintf \"[%s]\" \"${PIPESTATUS[1]}\"", "[1]");
    check("false | false\nprintf \"[%s]\" \"${PIPESTATUS[0]}\"", "[1]");
    check(
        "true | false\nprintf \"[%s]\" \"${#PIPESTATUS[0]}\" \"${#PIPESTATUS[1]}\"",
        "[1][1]",
    );
    // An out-of-range index answers empty without `set -u`, in both shells.
    check("true | false\necho \"[${PIPESTATUS[9]}]\"", "[]\n");
}

/// The two join rules, pinned on the special name so they cannot drift from the
/// regular-array rows of `tests/arrays.rs`.
#[test]
fn the_two_join_rules_hold_for_the_special_name() {
    check(
        "true | false\nprintf \"[%s]\" \"x${PIPESTATUS[@]}y\"",
        "[x0][1y]",
    );
    check(
        "true | false\nprintf \"[%s]\" \"x${PIPESTATUS[*]}y\"",
        "[x0 1y]",
    );
    check(
        "IFS=,\ntrue | false\nprintf \"[%s]\" \"x${PIPESTATUS[*]}y\"",
        "[x0,1y]",
    );
    check(
        "IFS=\ntrue | false\nprintf \"[%s]\" \"x${PIPESTATUS[*]}y\"",
        "[x01y]",
    );
}

#[test]
fn the_unquoted_arm_splits_the_join() {
    check("true | false\nprintf \"[%s]\" ${PIPESTATUS[@]}", "[0][1]");
    check("true | false\nprintf \"[%s]\" ${PIPESTATUS[*]}", "[0][1]");
    check(
        "true | false\nprintf \"[%s]\" \"${PIPESTATUS[@]}\"",
        "[0][1]",
    );
    check("true | false\necho \"${PIPESTATUS[@]}\"", "0 1\n");
    check("true | false\necho \"${PIPESTATUS[*]}\"", "0 1\n");
}

#[test]
fn the_length_arm_counts_the_stages() {
    check("true | false\necho \"${#PIPESTATUS[@]}\"", "2\n");
    check("true | false | true\necho \"${#PIPESTATUS[@]}\"", "3\n");
    check("true\necho \"${#PIPESTATUS[@]}\"", "1\n");
}

// --- read-only, `unset`, `export`, `set -u` ---

/// Every write form lands nowhere, **silently at rc 0** — the name is not
/// bash-readonly (`readonly -p` does not list it); the array is simply regenerated
/// after the write command, and that is what makes the write unobservable. The
/// expected value is the write command's own status, single element.
#[test]
fn writes_land_nowhere_silently_at_rc_0() {
    check(
        "true | false\nPIPESTATUS=x\nprintf \"[%s]\" \"${PIPESTATUS[@]}\"",
        "[0]",
    );
    check(
        "true | false\nPIPESTATUS=(a b)\nprintf \"[%s]\" \"${PIPESTATUS[@]}\"",
        "[0]",
    );
    check(
        "true | false\nPIPESTATUS[0]=9\nprintf \"[%s]\" \"${PIPESTATUS[@]}\"",
        "[0]",
    );
    check(
        "true | false\nPIPESTATUS+=(7)\nprintf \"[%s]\" \"${PIPESTATUS[@]}\"",
        "[0]",
    );
    check(
        "true | false\nPIPESTATUS=x\necho \"${PIPESTATUS[0]}\"",
        "0\n",
    );
}

#[test]
fn unset_takes_nothing_away() {
    // bash: rc 0, the name keeps answering — nothing is ever stored.
    check(
        "true | false\nunset PIPESTATUS\nprintf \"[%s]\" \"${PIPESTATUS[@]}\"",
        "[0]",
    );
    check(
        "true | false\nunset PIPESTATUS\necho \"${PIPESTATUS}\"",
        "0\n",
    );
    check(
        "true | false\nunset PIPESTATUS\necho \"${#PIPESTATUS[@]}\"",
        "1\n",
    );
}

#[test]
fn the_name_is_not_exported() {
    // The `env` count is the pin: bash puts no `PIPESTATUS=` row in a child
    // environment, for the bare `export` and the assignment form alike.
    check(
        "true | false\nexport PIPESTATUS\nprintf \"[%s]\" \"${PIPESTATUS[@]}\"\nenv | grep -c '^PIPESTATUS' | tr -d '\\n'\necho",
        "[0]0\n",
    );
    check(
        "true | false\nexport PIPESTATUS=zzz\nenv | grep -c '^PIPESTATUS' | tr -d '\\n'\necho",
        "0\n",
    );
    check(
        "true | false\nexport -p | grep -c PIPESTATUS | tr -d '\\n'\necho",
        "0\n",
    );
    // The table itself keeps working: an ordinary export reaches the child, and the
    // listing prints its ordinary row. Only the name never shows up.
    check(
        "true | false\nexport PIPESTATUS\nexport FOO=bar\nenv | grep -c '^FOO=' | tr -d '\\n'\necho",
        "1\n",
    );
    check(
        "true | false\nexport PIPESTATUS\nexport FOO=bar\nexport | grep -c FOO | tr -d '\\n'\necho",
        "1\n",
    );
    // A bare `export NAME` is the arm that records the name (a plain variable stays
    // out of the child environment, a marked one gets in) — the name never does.
    check(
        "true | false\nFOO=bar\nenv | grep -c '^FOO=' | tr -d '\\n'\necho",
        "0\n",
    );
    check(
        "true | false\nFOO=bar\nexport FOO\nenv | grep -c '^FOO=' | tr -d '\\n'\necho",
        "1\n",
    );
}

/// The name is always set, so `set -u` never bails on it. Every row shows a single
/// element because `set` is itself a command, and bash rebuilds the array after
/// every command — the same rule the `every_command_rebuilds_the_array` test pins.
#[test]
fn set_u_treats_the_name_as_always_set() {
    check("true | false\nset -u\necho \"${PIPESTATUS[*]}\"", "0\n");
    check("true | false\nset -u\necho \"${PIPESTATUS[@]}\"", "0\n");
    check("true | false\nset -u\necho \"${PIPESTATUS[0]}\"", "0\n");
    check("true | false\nset -u\necho \"${#PIPESTATUS[@]}\"", "1\n");
    check("true | false\nset -u\necho \"$PIPESTATUS\"", "0\n");
    // An out-of-range index still bails, naming the whole `name[idx]` as bash does
    // (fdshell's rc is its own — the `tests/positional.rs` family).
    for index in ["1", "9"] {
        check_report(
            &format!("true | false\nset -u\necho \"${{PIPESTATUS[{index}]}}\""),
            "",
            1,
            &format!("PIPESTATUS[{index}]: unbound variable"),
        );
    }
}

/// The word-carrying family consults the shared lookup, so it sees the name as
/// set and answers element 0 — bash's answers, at parity, for both spellings of
/// each arm.
#[test]
fn the_word_carrying_family_answers_the_name() {
    check("true | false\necho \"${PIPESTATUS:-z}\"", "0\n");
    check("false | false\necho \"${PIPESTATUS:-z}\"", "1\n");
    check("true | false\necho \"${PIPESTATUS:+z}\"", "z\n");
    check("true | false\necho \"${PIPESTATUS:?z}\"", "0\n");
    // `:=` has no slot to write into and bash does not write either; the array
    // keeps answering, and the printed value is element 0 of the assignment
    // command's own statuses.
    check(
        "true | false\necho \"${PIPESTATUS:=z}\"\nprintf \"[%s]\" \"${PIPESTATUS[@]}\"",
        "0\n[0]",
    );
    // The bare spellings answer the same, because the name is set for the lookup
    // either way (the row lived in `pinned_as_measured` while the arms did not).
    check(
        "false | false\nprintf \"[%s]\" \"${PIPESTATUS+x}\" \"${PIPESTATUS-x}\"",
        "[x][1]",
    );
    check(
        "false | false\nprintf \"[%s]\" \"${PIPESTATUS=z}\" \"${PIPESTATUS?z}\"",
        "[1][1]",
    );
}

/// The indirect arm resolves its **name** through the shared lookup, so a name
/// the store answers is a target source: `${!PIPESTATUS}` takes the first stage
/// status (`1`) as a positional index and expands the unset positional — empty at
/// rc 0, where bash measures `[]` too (task #260). `${!name[@]}` answers the
/// indices, one per stage (task #532).
#[test]
fn the_indirect_arm_reads_through_the_parameter_layer() {
    // The unquoted `echo` drops the empty word, so the line is blank.
    check("false | false\necho \"${!PIPESTATUS}\"", "\n");
    check(
        "false | false\nprintf \"[%s]\\n\" \"${!PIPESTATUS}\"",
        "[]\n",
    );
    // bash `[0]`/`[1]` — the shape's own indices, one field per index.
    check(
        "true | false\nprintf \"[%s]\\n\" \"${!PIPESTATUS[@]}\"",
        "[0]\n[1]\n",
    );
}

/// Pinned **as measured** (fdshell's answer; bash's in the comment, so the
/// divergence is on record). The first block is the LESSONS rule
/// "Every arm of a gate-claimed name answers the parameter layer": the
/// arms that read the **store** answer the store, and nothing is stored for this
/// name. `local` is bash's shadowing rule; the last row is a pre-existing parse
/// gap, not this name's (the subshell row reached parity with task #316).
#[test]
fn pinned_as_measured() {
    // bash `1` — the `#` arm answers the stored value, and the name stores nothing.
    check("false | false\nprintf \"[%s]\" \"${#PIPESTATUS}\"", "[0]");
    // bash `1` — arithmetic's bare name reads the store the same way.
    check("false | false\nprintf \"[%s]\" \"$((PIPESTATUS))\"", "[0]");
    // bash `q` / `[q]` — `local` shadows the special name in bash; here the name is
    // answered by the store, which keeps nothing for it.
    check(
        "true | false\nf(){ local PIPESTATUS=q; echo \"$PIPESTATUS\"; }\nf",
        "0\n",
    );
    check(
        "true | false\nf(){ local PIPESTATUS=q; printf \"[%s]\" \"${PIPESTATUS[@]}\"; }\nf",
        "[0]",
    );
    // bash lists the name (`PIPESTATUS=([0]="0" [1]="1")` and its `declare -ax`
    // row); fdshell's `set` prints the stores, and the name is in none of them.
    check(
        "true | false\nset | grep -c PIPESTATUS | tr -d '\\n'\necho",
        "0\n",
    );
    // bash `1` — its bare `export` lists the name too (its `export -p` does not, and
    // agrees with fdshell there); the same rule as the row above.
    check(
        "true | false\nexport PIPESTATUS\nexport | grep -c PIPESTATUS | tr -d '\\n'\necho",
        "0\n",
    );
    // bash `[0]` — a subshell body; since task #316 `( … )` is a subshell, so
    // its status is the body's last command's and the array regenerates `(0)`.
    check(
        "true | false\n( : )\nprintf \"[%s]\" \"${PIPESTATUS[@]}\"",
        "[0]",
    );
    // bash `[0]` — `wait` without `done` is a pre-existing parse gap.
    check_report(
        "true | false\nsleep 0.1 &\nwait\nprintf \"[%s]\" \"${PIPESTATUS[@]}\"",
        "",
        1,
        "'wait' is missing its closing 'done'",
    );
}
