#![allow(clippy::unwrap_used)]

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

/// The two rows the startup seed writes into both stores, so a bare `set` lists
/// them (task #656): `PWD` is the child's `getcwd`, `SHLVL` the row it
/// inherited parsed as a strict base-10 decimal plus one. The exact-listing
/// rows run with `env_clear`, so there is no inherited `SHLVL` row and the
/// seed is 1; only `PWD` is computed here.
///
/// bash lists both rows too (`bash -c 'set'` prints `PWD=` and `SHLVL=` lines,
/// measured 2026-11-27); its listing is the whole environment, while fdshell
/// lists only names it owns — which is why these tests name the seed rows
/// explicitly and every other row is unchanged.
///
/// The exact-listing rows run with `env_clear` (task #863): an inherited
/// environment name now lists too, so a harness environment would fill the
/// exact listings with rows the test does not state — membership and
/// ordering only, as `tests/envvars.rs` pins the inherited rows. The
/// `__LLVM_PROFILE_RT_INIT_ONCE` line is a coverage-runtime artifact: the
/// instrumented child re-adds it to its own environ before `main`, so
/// `env_clear` cannot drop it — it is not shell data, and it goes.
fn run_clean(script: &str) -> (String, String, i32) {
    let output = Command::new(BIN)
        .args(["-c", script])
        .env_clear()
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .unwrap();
    let out = str::from_utf8(&output.stdout)
        .unwrap()
        .lines()
        .filter(|line| !line.starts_with("__LLVM_PROFILE_RT_INIT_ONCE="))
        .collect::<Vec<_>>()
        .join("\n");
    let out = if out.is_empty() {
        out
    } else {
        format!("{out}\n")
    };
    (
        out,
        str::from_utf8(&output.stderr).unwrap().to_string(),
        output.status.code().unwrap_or(-1),
    )
}

/// The seed rows under `env_clear`: no inherited `SHLVL`, so the seed is 1.
fn seed_rows() -> (String, String) {
    let cwd = std::env::current_dir().unwrap().display().to_string();
    (format!("PWD={cwd}"), "SHLVL=1".to_string())
}

#[test]
fn bare_set_lists_positionals_and_variables() {
    let (out, err, code) = run("FOO=bar; set -- one two; set");
    assert_eq!(code, 0, "stderr={err:?}");
    for line in ["one", "two", "FOO=bar", "_=two"] {
        assert!(
            out.lines().any(|l| l == line),
            "missing {line:?} in {out:?}"
        );
    }
    // Positionals are listed raw, without `NAME=`.
    assert!(!out.contains("one="));
}

#[test]
fn set_lists_exported_variables() {
    let (out, err, code) = run("export P=1; set");
    assert_eq!(code, 0, "stderr={err:?}");
    assert!(out.lines().any(|l| l == "P=1"), "stdout={out:?}");
}

#[test]
fn set_dash_f_lists_fd_variables() {
    let (out, err, code) = run("set -F");
    assert_eq!(code, 0, "stderr={err:?}");
    assert!(out.lines().any(|l| l == "%CWD"), "stdout={out:?}");
}

#[test]
fn set_dash_f_is_empty_without_fd_vars() {
    let (out, err, code) = run("set -F");
    assert_eq!(code, 0, "stderr={err:?}");
    assert!(out.lines().all(|l| l.starts_with('%')), "stdout={out:?}");
}

#[test]
fn set_lists_variables_in_sorted_order() {
    let (out, err, code) = run_clean("ZED=1; ALPHA=2; export MID=9; set");
    assert_eq!(code, 0, "stderr={err:?}");
    // Bare `set` lists `$1..` only, and `-c` with no extra args has none
    // (bash 5.3.9 lists only variables and functions, no positionals at all —
    // accepted divergence).
    // IFS's default value is " \t\n", so its line is followed by a blank one.
    // The other startup seed, `OPTIND=1`, is listed too (task #589), and so are
    // the two names the shell maintains (task #656) — bash lists both as well,
    // in these same sorted places — and the four shell-state names of tasks
    // #772 and #810, which bash lists too (`set` shows `SHELLOPTS`, `BASHOPTS`,
    // `BASH_VERSINFO` and `BASH_VERSION` in the same sorted places).
    let (pwd, shlvl) = seed_rows();
    assert_eq!(
        out.lines().collect::<Vec<_>>(),
        [
            "ALPHA=2",
            "BASHOPTS=expand_aliases:promptvars:checkwinsize",
            "BASH_VERSINFO=([0]=\"0\" [1]=\"1\" [2]=\"0\")",
            "BASH_VERSION=0.1.0",
            "IFS= \t",
            "",
            "MID=9",
            "OPTIND=1",
            pwd.as_str(),
            "SHELLOPTS=expand_aliases:promptvars:checkwinsize",
            shlvl.as_str(),
            "ZED=1",
            "_=MID=9"
        ]
    );
}

#[test]
fn set_lists_ifs_exactly_once() {
    let (pwd, shlvl) = seed_rows();
    let (out, err, code) = run_clean("set");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(
        out.lines().collect::<Vec<_>>(),
        [
            "BASHOPTS=expand_aliases:promptvars:checkwinsize",
            "BASH_VERSINFO=([0]=\"0\" [1]=\"1\" [2]=\"0\")",
            "BASH_VERSION=0.1.0",
            "IFS= \t",
            "",
            "OPTIND=1",
            pwd.as_str(),
            "SHELLOPTS=expand_aliases:promptvars:checkwinsize",
            shlvl.as_str()
        ]
    );
    // IFS already assigned: still listed exactly once.
    let (out, err, code) = run_clean("IFS=z; set");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(
        out.lines().collect::<Vec<_>>(),
        [
            "BASHOPTS=expand_aliases:promptvars:checkwinsize",
            "BASH_VERSINFO=([0]=\"0\" [1]=\"1\" [2]=\"0\")",
            "BASH_VERSION=0.1.0",
            "IFS=z",
            "OPTIND=1",
            pwd.as_str(),
            "SHELLOPTS=expand_aliases:promptvars:checkwinsize",
            shlvl.as_str(),
            "_="
        ]
    );
    // Unbound: listed **zero** times. The startup seed made the general store
    // path the whole listing, so the unbound state lists nothing (task #511) —
    // bash 5.3.9 measures the same (measured 2026-11-12 on this branch:
    // `env -u IFS bash -c 'unset IFS; set'` prints no `IFS=` row and the `_`
    // row `_=IFS`, the tracker left by the `unset` command). What is left to
    // list is the `OPTIND` seed, the four shell-state names (tasks #772 and
    // #810), the two maintained names, then the tracker row.
    let (out, err, code) = run_clean("unset IFS; set");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(
        out,
        format!(
            "BASHOPTS=expand_aliases:promptvars:checkwinsize\nBASH_VERSINFO=([0]=\"0\" [1]=\"1\" [2]=\"0\")\nBASH_VERSION=0.1.0\nOPTIND=1\n{pwd}\nSHELLOPTS=expand_aliases:promptvars:checkwinsize\n{shlvl}\n_=IFS\n"
        ),
        "bash measures the same"
    );
    assert!(
        !out.lines().any(|l| l.starts_with("IFS=")),
        "stdout={out:?}"
    );
}

/// A bare `export NAME` on an unset name lists **nothing** in `set` (task
/// #768): bash's exported-unset carries no value for the listing to show —
/// measured on bash 5.3.20, `export FOO; set | grep "^FOO="` answers no row
/// (grep rc 1). The valued control (`export P=1`) keeps its row, one above.
#[test]
fn set_does_not_list_an_attribute_only_name() {
    let (out, err, code) = run("export FOO; set");
    assert_eq!(code, 0, "stderr={err:?}");
    assert!(
        !out.lines().any(|l| l.starts_with("FOO=")),
        "the attribute-only name has no row: {out:?}"
    );
}

#[test]
fn set_lists_exported_variable_not_twice() {
    let (out, err, code) = run("Q=3; export Q; set");
    assert_eq!(code, 0, "stderr={err:?}");
    let qs: Vec<&str> = out.lines().filter(|l| *l == "Q=3").collect();
    assert_eq!(qs, ["Q=3"], "stdout={out:?}");
}

/// Task #281: `set --` substitutes its operand words with their own quote mask,
/// so a quoted character in a tilde-prefix suppresses tilde expansion (POSIX
/// #2.6.1) — bash's `set -- ~"/*"` makes `$1` the text `~/*`.
#[test]
fn positional_with_quoted_tilde_prefix_stays_literal() {
    let (out, err, code) = run(r#"set -- ~"/*"; printf "[%s]\n" "$1""#);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[~/*]\n", "bash gets [~/*]");
    let (out, err, code) = run(r#"set -- ~"/x"; printf "[%s]\n" "$1""#);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[~/x]\n", "bash gets [~/x]");
    // Contrast: the quote after the `/` leaves the prefix unquoted, so bash
    // makes `$1` `<HOME>/x` — read in-shell, never a hardcoded home path.
    let (home, _err, code) = run(r#"printf "%s" "$HOME""#);
    assert_eq!(code, 0);
    let (out, err, code) = run(r#"set -- ~/"x"; printf "[%s]\n" "$1""#);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, format!("[{home}/x]\n"), "bash gets [{home}/x]");
}

/// Task #578: bare `set`'s variable listing propagates a failing write at rc 1
/// through `CmdError::ListingWriteFailed` — bash's `set: write error: No space
/// left on device` at rc 1, and the `hash`/`jobs` precedent for a destination the
/// user can act on (§4.7). `X=1` makes the listing non-empty (`write_all(&[])`
/// makes no syscall), the failing statement is **last** (the task #179 family),
/// and the row pins text and rc, never an `at …` frame (debug builds add them).
#[test]
fn set_listing_write_failure_is_reported() {
    let (out, err, code) = run("X=1; set > /dev/full");
    assert_eq!(
        code, 1,
        "the write failure is reported, not dropped: stderr={err:?}"
    );
    assert!(out.is_empty(), "nothing reaches stdout: {out:?}");
    assert!(
        err.contains("set: failed to write to standard output"),
        "the variant's own text: {err:?}"
    );
}

/// `set -F` is the fd-variable listing of the same class. bash rejects `-F`
/// (an fdshell extension), so there is no bash row to mirror: the class rule is
/// fdshell's. `%CWD` is always listed, so the probe really issues a syscall.
#[test]
fn set_fd_listing_write_failure_is_reported() {
    let (out, err, code) = run("set -F > /dev/full");
    assert_eq!(
        code, 1,
        "the write failure is reported, not dropped: stderr={err:?}"
    );
    assert!(out.is_empty(), "nothing reaches stdout: {out:?}");
    assert!(
        err.contains("set: failed to write to standard output"),
        "the variant's own text: {err:?}"
    );
}

/// A successful bare `set` resets `$?` to 0 even after a failing command:
/// `set_last_exit(0)` in the listing, not the caller's leftover status.
#[test]
fn bare_set_resets_last_exit_to_zero() {
    let (out, err, code) = run("builtin false; set >/dev/null; echo rc=$?");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "rc=0\n", "stderr={err:?}");
}
