#![allow(clippy::unwrap_used)]

//! `SHELLOPTS`, `BASHOPTS`, `BASH_VERSINFO` and `BASH_VERSION` (tasks #772 and
//! #810): the four shell-state names bash carries in every shell, as
//! **shell-maintained** rows — written at the startup seed, kept current at the
//! one door that writes an option bit (`ShellState::set_option`) where a toggle
//! moves them, readonly for the first three, and **not exported**.
//!
//! Every bash column was measured with `bash -c` and `bash --norc -i` on a pty
//! (5.3.20, 2026-12-14; `BASH_VERSION` rows 2026-12-18, re-verified 2026-12-24)
//! and every fdshell column with `target/debug/fdshell -c` on this branch before
//! the row was pinned. `$0` is `sh` in `-c` mode, which is what every report line
//! carries.
//!
//! ```text
//!                                            bash                                    fdshell
//! $SHELLOPTS at startup    "braceexpand:…" (its table)  expand_aliases:promptvars:checkwinsize (divergence: the table)
//! $SHELLOPTS, set -o posix       "…:posix" appended              same rule ✓
//! $BASHOPTS                   the shopt family's list            the same list (divergence: one table)
//! ${BASH_VERSINFO[@]}    "5 3 20 1 release x86_64-…"             "0 1 0" (divergence: 3 fields)
//! $BASH_VERSION              "5.3.20(1)-release"                 "0.1.0" (divergence: bare version)
//! SHELLOPTS=x / unset         `readonly variable` rc 1           same ✓
//! BASH_VERSION=x / unset       rc 0, value sticks / then `[]`     same ✓
//! child env (`env | grep`)      nothing, rc 1                    nothing, rc 1 ✓
//! `export SHELLOPTS`            the current value, a toggle updates it   same ✓
//! a subshell's toggle          local to it                       local to it ✓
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

/// Like [`run`], but with one inherited environment row — the only way to
/// probe an inherited `BASH_VERSION`: an outer prefix assignment would be
/// refused for the readonly #772 names and contaminate the probe.
fn run_with_env(script: &str, name: &str, value: &str) -> (String, String, i32) {
    let output = Command::new(BIN)
        .args(["-c", script])
        .env(name, value)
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

/// A row whose report is part of the pin: the script runs at rc 0, the status the
/// reporting row carries is its own `echo "rc=$?"` inside `want`, and the stderr has
/// to contain `err_part`.
fn reports(script: &str, want: &str, err_part: &str) {
    let (out, err, code) = run(script);
    assert_eq!(code, 0, "{script:?} stderr={err:?}");
    assert_eq!(out, want, "{script:?}");
    assert!(err.contains(err_part), "{script:?} stderr={err:?}");
}

// The startup seed: both derived names carry the default option set.

#[test]
fn the_startup_rows_carry_the_default_options() {
    check(
        "echo \"$SHELLOPTS\"",
        "expand_aliases:promptvars:checkwinsize\n",
    );
    check(
        "echo \"$BASHOPTS\"",
        "expand_aliases:promptvars:checkwinsize\n",
    );
    check(
        "echo \"[$SHELLOPTS][$BASHOPTS]\"",
        "[expand_aliases:promptvars:checkwinsize][expand_aliases:promptvars:checkwinsize]\n",
    );
}

// The toggle: every write door refreshes both names through the one door.

#[test]
fn set_o_posix_appends_to_shell_opts() {
    // bash 5.3.20 measures `set -o posix` appending `posix`; that is how the #631
    // bit is observable in-shell, and `set +o posix` takes it back off.
    check(
        "set -o posix; echo \"$SHELLOPTS\"",
        "expand_aliases:promptvars:checkwinsize:posix\n",
    );
    check(
        "set -o posix; set +o posix; echo \"$SHELLOPTS\"",
        "expand_aliases:promptvars:checkwinsize\n",
    );
}

#[test]
fn shopt_nullglob_reaches_both_names() {
    // The pinned divergence: fdshell has **one** option table, so the name of the
    // `set` family and the name of the `shopt` family carry the same list.
    check(
        "shopt -s nullglob; echo \"$SHELLOPTS/$BASHOPTS\"",
        "expand_aliases:nullglob:promptvars:checkwinsize/expand_aliases:nullglob:promptvars:checkwinsize\n",
    );
    check(
        "shopt -s nullglob; shopt -u nullglob; echo \"$SHELLOPTS\"",
        "expand_aliases:promptvars:checkwinsize\n",
    );
}

#[test]
fn the_set_short_flag_refreshes_the_names() {
    // `set -C` is the table's short flag, so the derived names answer it too.
    check(
        "set -C; echo \"$SHELLOPTS\"",
        "noclobber:expand_aliases:promptvars:checkwinsize\n",
    );
    check(
        "set -C; echo \"$BASHOPTS\"",
        "noclobber:expand_aliases:promptvars:checkwinsize\n",
    );
}

#[test]
fn a_subshells_toggle_does_not_reach_the_parent() {
    check(
        "( set -o posix; echo \"$SHELLOPTS\" ); echo \"$SHELLOPTS\"",
        "expand_aliases:promptvars:checkwinsize:posix\nexpand_aliases:promptvars:checkwinsize\n",
    );
}

// The readonly attribute, on every spelling bash measures.

#[test]
fn shell_opts_is_readonly() {
    reports(
        "SHELLOPTS=x; echo \"rc=$?\"; echo \"$SHELLOPTS\"",
        "rc=1\nexpand_aliases:promptvars:checkwinsize\n",
        "SHELLOPTS: readonly variable",
    );
    reports(
        "unset SHELLOPTS; echo \"rc=$?\"; echo \"$SHELLOPTS\"",
        "rc=1\nexpand_aliases:promptvars:checkwinsize\n",
        "unset: SHELLOPTS: cannot unset: readonly variable",
    );
    reports(
        "f() { local SHELLOPTS=x; }; f; echo \"$SHELLOPTS\"",
        "expand_aliases:promptvars:checkwinsize\n",
        "local: SHELLOPTS: readonly variable",
    );
    check(
        "declare -p SHELLOPTS",
        "declare -r SHELLOPTS=\"expand_aliases:promptvars:checkwinsize\"\n",
    );
}

// The child environment: none of the four is exported (bash's rule, both modes).

#[test]
fn the_names_are_not_exported() {
    check(
        "env | grep -E '^(SHELLOPTS|BASHOPTS|BASH_VERSINFO|BASH_VERSION)'; echo \"rc=$?\"",
        "rc=1\n",
    );
}

#[test]
fn an_explicit_export_carries_the_value_and_a_toggle_updates_it() {
    // bash keeps one variable with the attribute: `export SHELLOPTS` hands the
    // child the current value, and a later toggle updates that exported row.
    check(
        "export SHELLOPTS; env | grep '^SHELLOPTS='",
        "SHELLOPTS=expand_aliases:promptvars:checkwinsize\n",
    );
    check(
        "export SHELLOPTS; set -o posix; env | grep '^SHELLOPTS='",
        "SHELLOPTS=expand_aliases:promptvars:checkwinsize:posix\n",
    );
}

// `BASH_VERSINFO`: an array of fdshell's own version, three fields.

#[test]
fn bash_versinfo_is_an_array() {
    // The pinned divergence: bash's array carries six fields (version, patchlevel,
    // …, release status, machine triple); fdshell carries its own version split on
    // `.` — three fields, no release status, no machine triple.
    check("echo \"${BASH_VERSINFO[0]}\"", "0\n");
    check("echo \"${BASH_VERSINFO[@]}\"", "0 1 0\n");
    check("echo \"${#BASH_VERSINFO[@]}\"", "3\n");
    check("echo \"[$BASH_VERSINFO]\"", "[0]\n");
}

#[test]
fn set_lists_the_four_names() {
    // Sorted order: `BASH_VERSINFO` before `BASH_VERSION` — at the deciding
    // byte, `N` < `O`.
    check(
        "set | grep -E '^(SHELLOPTS|BASHOPTS|BASH_VERSINFO|BASH_VERSION)=' | sort",
        "BASHOPTS=expand_aliases:promptvars:checkwinsize\nBASH_VERSINFO=([0]=\"0\" [1]=\"1\" [2]=\"0\")\nBASH_VERSION=0.1.0\nSHELLOPTS=expand_aliases:promptvars:checkwinsize\n",
    );
}

// `BASH_VERSION` (task #810): the bare version, writable where the other
// three are readonly, seeded once and never refreshed.

#[test]
fn bash_version_carries_the_bare_version() {
    // bash 5.3.20 answers `5.3.20(1)-release`; fdshell has no patchlevel or
    // release-status concept, so the pin is the bare `CARGO_PKG_VERSION`.
    check("echo \"$BASH_VERSION\"", "0.1.0\n");
    check(
        "declare -p BASH_VERSION",
        "declare -- BASH_VERSION=\"0.1.0\"\n",
    );
}

#[test]
fn bash_version_is_writable_and_unsettable() {
    // The one name in the module bash does *not* mark readonly: an
    // assignment sticks at rc 0 and `unset` takes the name away.
    check(
        "BASH_VERSION=x; echo \"rc=$? val=$BASH_VERSION\"",
        "rc=0 val=x\n",
    );
    check(
        "unset BASH_VERSION; echo \"rc=$? val=[$BASH_VERSION]\"",
        "rc=0 val=[]\n",
    );
    check(
        "BASH_VERSION=outer; f() { local BASH_VERSION=inner; echo \"inner=$BASH_VERSION\"; }; f; echo \"outer=$BASH_VERSION\"",
        "inner=inner\nouter=outer\n",
    );
    check(
        "( BASH_VERSION=sub; echo \"sub=$BASH_VERSION\" ); echo \"parent=$BASH_VERSION\"",
        "sub=sub\nparent=0.1.0\n",
    );
}

#[test]
fn an_explicit_export_of_bash_version_carries_the_current_value() {
    check(
        "export BASH_VERSION; env | grep '^BASH_VERSION='",
        "BASH_VERSION=0.1.0\n",
    );
    check(
        "BASH_VERSION=assigned; export BASH_VERSION; env | grep '^BASH_VERSION='",
        "BASH_VERSION=assigned\n",
    );
}

#[test]
fn an_inherited_bash_version_is_overwritten_by_the_seed() {
    // bash overwrites the inherited value but keeps the inherited
    // export-ness; the `IFS` precedent. Probed with `Command::env`, not a
    // prefix assignment (see `run_with_env`).
    let (out, err, code) = run_with_env("echo \"[$BASH_VERSION]\"", "BASH_VERSION", "zzz");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[0.1.0]\n");
    let (out, err, code) = run_with_env("env | grep '^BASH_VERSION='", "BASH_VERSION", "zzz");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "BASH_VERSION=0.1.0\n");
}
