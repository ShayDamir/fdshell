#![allow(clippy::unwrap_used)]

//! `PWD`, `OLDPWD` and `SHLVL`: the names the shell maintains and exports for a
//! decorator's init script, at the sites that write them — the startup seed
//! (`state/setters.rs::insert_cwd`), the post-`cd` refresh (`cd.rs`) — plus the
//! per-name `envfilter` that ships them. Every row **sets or removes** `PWD`,
//! `OLDPWD`, `SHLVL`, `TERM`, `HOME` and the `STARSHIP_*` names (and, in the rows
//! that pin the third injected name, that name too), so nothing is inherited from
//! the harness, and the child rows come from the `env_print` helper.
//!
//! `FDSHELL_DIRFD` — the env form of the fd hand-off contract (README): the value
//! is the **number the child sees**, i.e. the fork-window export number, so every
//! row asserts a decimal plus filesystem facts and never a number. The rows pin
//! the name's shape (its own dup's number, and `cd`'s and a captured fd's number
//! too), the no-fork rule, the per-name exclusion and filter, what a nested shell
//! reports, and that a denied name loses its row and the hand-off with it.
//!
//! `SHLVL` — the startup rule is `parsed + 1`, the parse strict base-10 decimal;
//! every row measured on bash 5.3.9 on this box (2026-11-27), the two nested rows
//! under the pty shape the test at the bottom of this file uses:
//!
//! ```text
//!                                             bash own | bash child row | fdshell
//! absent                                            1  |  1             | 1 ✓
//! 1 / 5 / 99 / 0                                2/6/100/1|  same         | 2/6/100/1 ✓
//! 010                                                11 |  11            | 11 ✓ (decimal)
//! abc / 3abc / 0x10 / empty                        1 |  1               | 1 ✓
//! 2147483647                                       0 |  0               | 2147483648 (divergence)
//! -2 (and -1, -5)                                  0 |  0               | 1 (divergence)
//! " 3" / "3 " / +3                                 4 |  4               | 1 (divergence)
//! a $( … ) child of a SHLVL=5 shell                6 |  —               | 6 ✓
//! a nested shell from a SHLVL=5 shell              6 |  7               | 7 ✓
//! an interactive shell with no row, then a nested  1 → 2               | 1 → 2 ✓
//! unset SHLVL, then a child         name unset, no row | name unset, no row | ✓
//! ```
//!
//! `PWD` — the value is the **printed** path (`getcwd`), never the provenance
//! `Origin`; the prompt's `\w` keeps its own source (task #619's pins):
//!
//! ```text
//!                                                                     bash   fdshell
//! $PWD, no inherited row (the seed)                                   getcwd | getcwd ✓
//! $PWD, inherited row naming the cwd                                  kept   | getcwd ✓ (same bytes)
//! $PWD, inherited row = a logical path through a symlink hop          kept   | getcwd (divergence)
//! $PWD, inherited row bogus (/nonexistent)                            getcwd | getcwd ✓
//! $PWD after cd sub                                                   physical+/sub | same ✓
//! the child's PWD= row after that cd                                  present | present ✓
//! unset PWD → $PWD / child row                                        empty, none | empty, none ✓
//! unset PWD + cd sub → $PWD / child row                          recomputed, none | recomputed, present (divergence)
//! export PWD of a name with no inherited row → child row              <cwd>  | <cwd> ✓
//! child PWD: `cd sub` then `cd -`                       start dir   | start dir ✓
//! child PWD: `cd %dir` from a captured fd            no fd variables | the printed path ✓
//! set -u after unset PWD / unset SHLVL                        reported, rc 127 | reported, rc 1
//! ```
//!
//! `OLDPWD` — the previous cwd's printed path, written to both rows on every
//! **successful** `cd` and captured **before** the move (task #666); the name has
//! no startup seed, and `cd -` keeps reading the `%OLDCWD` fd variable:
//!
//! ```text
//!                                                              bash   fdshell
//! clean startup, ${OLDPWD+set}                                  unset | unset ✓
//! $OLDPWD / child row after cd sub                                old  | old ✓
//! cd . (a same-directory move)                                   old  | old ✓
//! child PWD/OLDPWD after `cd sub; cd -`              dir / sub | dir / sub ✓
//! unset OLDPWD + cd sub → child row                     gone     | present (divergence)
//! inherited OLDPWD row at startup                          blanked | kept (divergence)
//! a failed move                                               unset | unset ✓ (rc 1)
//! ```

mod common;

use common::{Event, SETTLE, run_script_env};
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::str;

use testutil::scratch;

const BIN: &str = env!("CARGO_BIN_EXE_fdshell");
const HELPER: &str = env!("ENV_PRINT_PATH");

/// The names every row states for itself, so no expectation depends on the
/// harness's environment (the `tests/ifs_startup.rs` shape). A `"\0"` value
/// **removes** the name.
const CONTROL: [(&str, &str); 7] = [
    ("PWD", "\0"),
    ("OLDPWD", "\0"),
    ("SHLVL", "\0"),
    ("TERM", "\0"),
    ("HOME", "\0"),
    ("STARSHIP_SHELL", "\0"),
    ("STARSHIP_SESSION_KEY", "\0"),
];

/// The decorator's own namespace, spelled by the rows that pin it.
const SHELL_NAME: &str = "ship";
const SESSION_KEY: &str = "key";

/// The test's helper dir first, then the ambient `PATH` (NixOS has no `/usr/bin`),
/// so the child-side `env_print` resolves (the `tests/cd_expand.rs` shape).
fn test_path() -> String {
    let path_dir = HELPER
        .rsplit_once('/')
        .map(|(d, _)| d)
        .unwrap_or("/usr/bin");
    let ambient = std::env::var("PATH").unwrap_or_default();
    format!("{path_dir}:{ambient}")
}

/// The seed's answer for a directory: `getcwd` is the printed, physical path, so a
/// scratch dir reached through a symlink is pinned by its canonical name.
fn printed(dir: &Path) -> String {
    std::fs::canonicalize(dir)
        .unwrap()
        .to_string_lossy()
        .into_owned()
}

/// `fdshell -c` in `dir`, with the control set applied first and `rows` on top of
/// it, so every row states every name it pins.
fn run(dir: &Path, rows: &[(&str, &str)], script: &str) -> (String, String, i32) {
    let mut cmd = Command::new(BIN);
    cmd.args(["-c", script])
        .env("PATH", test_path())
        .current_dir(dir)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (key, value) in CONTROL.iter().chain(rows.iter()) {
        if *value == "\0" {
            cmd.env_remove(key);
        } else {
            cmd.env(key, value);
        }
    }
    let output = cmd.output().unwrap();
    (
        str::from_utf8(&output.stdout).unwrap().to_string(),
        str::from_utf8(&output.stderr).unwrap().to_string(),
        output.status.code().unwrap_or(-1),
    )
}

/// One row of a child environment, as the `env_print` helper printed it.
fn child_row(out: &str, name: &str) -> Option<String> {
    out.lines()
        .find(|line| line.split_once('=').is_some_and(|(key, _)| key == name))
        .map(str::to_string)
}

/// The **value** of one row of a child environment.
fn row_value(out: &str, name: &str) -> Option<String> {
    out.lines().find_map(|line| {
        line.split_once('=')
            .filter(|(key, _)| *key == name)
            .map(|(_, value)| value.to_string())
    })
}

/// A dup's number: decimal, and never a hardcoded one — the fd table at fork
/// time decides it (a redirect `dup2`s before `exec`, so the numbers shift),
/// which is why every `FDSHELL_DIRFD` row here asserts shape and filesystem
/// facts, never a number.
fn is_decimal(value: &str) -> bool {
    !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit())
}

/// The value the row itself printed as `[<number>]`.
fn printed_in_brackets(out: &str, prefix: &str) -> String {
    out.lines()
        .find_map(|line| line.strip_prefix(prefix))
        .unwrap_or_default()
        .trim_matches(|c| c == '[' || c == ']')
        .to_string()
}

/// The child of a fork that execs gets **its own** number for the pinned `%CWD`
/// descriptor — the fork-window `dup` (`LocalFd::export()`, STYLE §5.6/§5.12),
/// never the shell's — and the number is a live dirfd for the pinned directory,
/// reached without a path lookup. `symlinkat` is the delegated builtin that takes
/// a *number* as `--dirfd` and needs no socket; the read-side `ls`/`statx`
/// builtins only take fd variables, so the write side is the honest pin here.
#[test]
fn the_child_gets_its_own_number_and_can_work_relative_to_it() {
    let dir = scratch("envvars-dirfd-child");
    std::fs::write(dir.join("target"), b"").unwrap();

    let script = format!(
        r#""{BIN}" -c 'builtin echo "[${{FDSHELL_DIRFD}}]"; builtin symlinkat target --dirfd "$FDSHELL_DIRFD" made-by-child'"#
    );
    let (out, err, code) = run(&dir, &[("FDSHELL_DIRFD", "\0")], &script);
    assert_eq!(code, 0, "stderr={err:?} stdout={out:?}");
    assert!(
        is_decimal(&printed_in_brackets(&out, "")),
        "the number the child prints is its own dup's: {out:?}"
    );
    assert!(
        std::fs::symlink_metadata(dir.join("made-by-child")).is_ok(),
        "the row names the pinned directory, and the child worked relative to it"
    );
}

/// `cd` re-points the fd and the row follows it — that is the whole point of the
/// contract, so the number the child gets is the *new* directory's number. Nothing
/// re-resolves: the link lands in `sub`.
#[test]
fn a_cd_rewrites_the_number_the_child_gets() {
    let dir = scratch("envvars-dirfd-cd");
    std::fs::create_dir(dir.join("sub")).unwrap();
    std::fs::write(dir.join("sub/t"), b"").unwrap();

    let script =
        format!(r#"cd sub; "{BIN}" -c 'builtin symlinkat t --dirfd "$FDSHELL_DIRFD" made'"#);
    let (out, err, code) = run(&dir, &[("FDSHELL_DIRFD", "\0")], &script);
    assert_eq!(code, 0, "stderr={err:?} stdout={out:?}");
    assert!(
        std::fs::symlink_metadata(dir.join("sub/made")).is_ok(),
        "the row named `sub`, not the startup directory"
    );
}

/// The row is the number whatever the fd's origin is: a directory captured by
/// `mkdirat` (`Origin::Captured`, which names no path at all) answers a number
/// too, and the link lands in the captured directory.
#[test]
fn a_number_from_a_captured_fd_dir_is_the_number_too() {
    let dir = scratch("envvars-dirfd-captured");

    let script = format!(
        "builtin mkdirat --dirfd %CWD captured %>%d; cd %d; \"{BIN}\" -c 'builtin symlinkat t --dirfd \"$FDSHELL_DIRFD\" made'"
    );
    let (out, err, code) = run(&dir, &[("FDSHELL_DIRFD", "\0")], &script);
    assert_eq!(code, 0, "stderr={err:?} stdout={out:?}");
    assert!(
        std::fs::symlink_metadata(dir.join("captured/made")).is_ok(),
        "the captured fd's number is the number the child gets"
    );
}

/// Both halves of the no-fork rule (README "Passing file descriptors to a
/// subprocess"): the shell never injects the name into itself, and a `$( … )`
/// child that only *runs shell code* is never `exec`ed, so no `envp` is built for
/// it and no row is injected. A child that execs a program — the helper in the
/// same row — does get the row.
#[test]
fn a_shell_code_child_gets_no_row_and_the_shell_gets_no_row() {
    let dir = scratch("envvars-dirfd-no-fork");

    let script = concat!(
        r#"builtin echo "self=[${FDSHELL_DIRFD:-none}]"; "#,
        r#"x=$(builtin echo "sub=[${FDSHELL_DIRFD:-none}]"); builtin echo "$x"; "#,
        "env_print",
    );
    let (out, err, code) = run(&dir, &[("FDSHELL_DIRFD", "\0")], script);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(
        printed_in_brackets(&out, "self=").as_str(),
        "none",
        "the shell does not inject into itself: {out:?}"
    );
    assert_eq!(
        printed_in_brackets(&out, "sub=").as_str(),
        "none",
        "a `$( … )` child that runs shell code has no dup to name: {out:?}"
    );
    assert!(
        row_value(&out, "FDSHELL_DIRFD").is_some_and(|value| is_decimal(&value)),
        "the child that execs a program gets the row: {out:?}"
    );
}

/// An inherited copy of the name is stripped and the shell's own value ships, and
/// an ordinary `export` of the name cannot shadow it — the name is on the
/// exclusion list, exactly like the other two.
#[test]
fn an_inherited_row_is_stripped_and_the_shells_own_ships() {
    let dir = scratch("envvars-dirfd-inherited");

    let (out, err, code) = run(&dir, &[("FDSHELL_DIRFD", "inherited")], "env_print");
    assert_eq!(code, 0, "stderr={err:?}");
    assert!(
        is_decimal(&row_value(&out, "FDSHELL_DIRFD").unwrap_or_default()),
        "the inherited row is stripped, the shell's own ships: {out:?}"
    );

    let (out, err, code) = run(
        &dir,
        &[("FDSHELL_DIRFD", "\0")],
        "export FDSHELL_DIRFD=exported; env_print",
    );
    assert_eq!(code, 0, "stderr={err:?}");
    assert!(
        is_decimal(&row_value(&out, "FDSHELL_DIRFD").unwrap_or_default()),
        "a user `export` of the name cannot shadow the injection: {out:?}"
    );
}

/// A nested shell is an *exec'd program*, so the row it is exec'd with names its
/// own fd table, and it reads that number as its own (STYLE §5.5/§5.13). The row
/// it ships to *its* child is its own dup's number, never the inherited one, and
/// the two cannot be equal: the inherited number is a live entry in the nested
/// shell's fd table, so its dup must answer a different number. Plain `-c`:
/// nothing here is tty-gated.
#[test]
fn a_nested_shell_reports_its_own_number() {
    let dir = scratch("envvars-dirfd-nested");

    let script = format!(r#""{BIN}" -c 'builtin echo "self=[${{FDSHELL_DIRFD}}]"; env_print'"#);
    let (out, err, code) = run(&dir, &[("FDSHELL_DIRFD", "\0")], &script);
    assert_eq!(code, 0, "stderr={err:?}");
    let seen = printed_in_brackets(&out, "self=");
    let shipped = row_value(&out, "FDSHELL_DIRFD").unwrap_or_default();
    assert!(
        is_decimal(&seen),
        "what the nested shell itself sees: {out:?}"
    );
    assert!(is_decimal(&shipped), "what the nested shell ships: {out:?}");
    assert_ne!(
        seen, shipped,
        "the inherited number is a live fd, so the nested shell's own dup answers a different number: {out:?}"
    );
}

/// A denied name means the row is gone, and with it the hand-off — the dup is not
/// created either (`exec.rs` owns the fd side of the rule, `environ.rs` the name
/// side). The shell keeps working: every other name still ships, and its own
/// `%CWD` is intact — the dup would have been a separate fd-table entry (STYLE
/// §5.13), so the pinned directory answers with its own inode.
#[test]
fn a_denied_name_is_not_handed_over_and_the_shell_keeps_working() {
    let dir = scratch("envvars-dirfd-denied");

    let (out, err, code) = run(
        &dir,
        &[("FDSHELL_DIRFD", "\0")],
        "envfilter --deny FDSHELL_DIRFD; env_print; builtin statx .",
    );
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(
        row_value(&out, "FDSHELL_DIRFD"),
        None,
        "the denied name loses its row, and no fd is handed over"
    );
    assert_eq!(
        row_value(&out, "PWD").as_deref(),
        Some(printed(&dir).as_str()),
        "the filter is per name, never per value"
    );
    assert_eq!(
        row_value(&out, "SHLVL").as_deref(),
        Some("1"),
        "as is every other name"
    );
    let ino = std::fs::metadata(&*dir).unwrap().ino();
    assert!(
        out.contains(&format!("ino={ino}")),
        "the shell's own %CWD is untouched: {out:?}"
    );
}

/// `unset` removes the name from the stores, so it decides **the user's row**;
/// there is no tombstone machinery for these names, so the shell's own injected
/// row still ships — the same behaviour `unset FDSHELL_PID` has today.
#[test]
fn unset_loses_the_users_row_but_keeps_the_shells_own() {
    let dir = scratch("envvars-dirfd-unset");

    let (out, err, code) = run(
        &dir,
        &[("FDSHELL_DIRFD", "inherited")],
        "unset FDSHELL_DIRFD; env_print",
    );
    assert_eq!(code, 0, "stderr={err:?}");
    assert!(
        is_decimal(&row_value(&out, "FDSHELL_DIRFD").unwrap_or_default()),
        "the user's row is gone, the shell's own still ships: {out:?}"
    );
}

/// The `exec_fd`/`exec_at` builtins ride the same plumbing as the forked child:
/// whatever a call site passes for `shell_sock` it passes for the pinned `%CWD`
/// fd, so the program the builtin execs gets the row (the helper itself is the
/// executable here, and it prints its own environment).
#[test]
fn the_exec_builtin_hands_the_same_number_to_the_program() {
    let dir = scratch("envvars-dirfd-exec-builtin");

    let script =
        format!("builtin openat2 --flags O_RDONLY {HELPER} %>%exe; builtin exec_fd %exe env_print");
    let (out, err, code) = run(&dir, &[("FDSHELL_DIRFD", "\0")], &script);
    assert_eq!(code, 0, "stderr={err:?}");
    assert!(
        is_decimal(&row_value(&out, "FDSHELL_DIRFD").unwrap_or_default()),
        "the exec builtins name a number too: {out:?}"
    );
}

/// The `exec_at` builtin rides the same plumbing as the forked child:
/// `shell_sock` and the pinned `%CWD` fd are passed, so the program the
/// builtin execs gets the `FDSHELL_DIRFD` row (task #849's exec.rs gate).
#[test]
fn the_exec_at_builtin_hands_the_same_number_to_the_program() {
    let dir = scratch("envvars-dirfd-exec-at");
    let script = format!(
        "builtin symlinkat {HELPER} --dirfd %CWD env_print; builtin openat2 --dirfd %CWD . --flags O_DIRECTORY %>%foo; builtin exec_at %foo env_print"
    );
    let (out, err, code) = run(&dir, &[("FDSHELL_DIRFD", "\0")], &script);
    assert_eq!(code, 0, "stderr={err:?}");
    assert!(
        is_decimal(&row_value(&out, "FDSHELL_DIRFD").unwrap_or_default()),
        "the exec_at builtin names a number too: {out:?}"
    );
    assert!(
        is_decimal(&row_value(&out, "FDSHELL_SOCKET").unwrap_or_default()),
        "the exec_at builtin names the socket too: {out:?}"
    );
    assert_eq!(
        row_value(&out, "FDSHELL_PROTOCOL"),
        Some("2".to_string()),
        "the protocol version co-travels with the socket: {out:?}"
    );
}

/// `exec`/`become` replace the shell **without** a fork, so they hand over
/// nothing: neither the dirfd nor the socket row is there, while the `FDSHELL_PID`
/// row is — the row names the exec'd image's own pid, which is also the proof the
/// printed rows are its own (README "Passing file descriptors to a subprocess").
#[test]
fn exec_without_a_fork_hands_over_nothing() {
    let dir = scratch("envvars-dirfd-exec-nothing");

    let (out, err, code) = run(&dir, &[("FDSHELL_DIRFD", "\0")], "exec env_print");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(
        row_value(&out, "FDSHELL_DIRFD"),
        None,
        "no fork, so no dup, so no row"
    );
    assert_eq!(
        row_value(&out, "FDSHELL_SOCKET"),
        None,
        "the same no-fork rule"
    );
    assert_eq!(
        row_value(&out, "FDSHELL_PROTOCOL"),
        None,
        "no socket, so no protocol version either"
    );
    assert!(
        is_decimal(&row_value(&out, "FDSHELL_PID").unwrap_or_default()),
        "the pid row is the exec'd image's own: {out:?}"
    );
}

/// The startup seed, both names, with and without an inherited row — the rows bash
/// measures identically, and the parse divergence in `SHLVL`'s table.
#[test]
fn the_startup_seed_answers_getcwd_and_one() {
    let dir = scratch("envvars-seed");

    let (out, err, code) = run(&dir, &[], r#"builtin echo "[${PWD}][${SHLVL}]""#);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(
        out,
        format!("[{}][1]\n", printed(&dir)),
        "bash measures the same"
    );

    // An inherited `SHLVL` row is the seed's only data: `parsed + 1`, and nothing
    // else ever moves it.
    let (out, err, code) = run(
        &dir,
        &[("SHLVL", "5")],
        r#"builtin echo "[${PWD}][${SHLVL}]""#,
    );
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(
        out,
        format!("[{}][6]\n", printed(&dir)),
        "bash measures the same"
    );

    // A bogus inherited row is overwritten; bash validates the row it inherited and
    // falls back to `getcwd`, so the two land on the same bytes here.
    let (out, err, code) = run(
        &dir,
        &[("PWD", "/nonexistent")],
        r#"builtin echo "[${PWD}][${SHLVL}]""#,
    );
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(
        out,
        format!("[{}][1]\n", printed(&dir)),
        "bash measures the same"
    );
}

/// An inherited `PWD` that names the cwd through a **symlink** hop: bash keeps the
/// logical value it was given, and fdshell answers `getcwd` — the shell's documented
/// single source for the cwd's path (LESSONS: "The cwd's printable path is `getcwd`,
/// not its `Origin`"). The pinned divergence of the plan's `PWD` table; `cd`'s
/// `O_NOFOLLOW` open means fdshell never takes such a hop itself.
#[test]
fn an_inherited_logical_path_is_a_pinned_divergence() {
    let dir = scratch("envvars-logical");
    std::fs::create_dir(dir.join("d")).unwrap();
    std::os::unix::fs::symlink("d", dir.join("link")).unwrap();
    let logical = dir.join("link");

    let (out, err, code) = run(
        &dir.join("d"),
        &[("PWD", logical.to_str().unwrap())],
        r#"builtin echo "[${PWD}]""#,
    );
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(
        out,
        format!("[{}]\n", printed(&dir.join("d"))),
        "bash keeps the logical `{logical:?}` here (measured)"
    );
}

/// `cd` recomputes the printed path, and the child's row follows it (bash's rows
/// measured identically). `OLDPWD` is this task's name, so the move pins both names
/// (task #666).
#[test]
fn a_cd_rewrites_the_printed_path_and_the_child_row() {
    let dir = scratch("envvars-cd");
    std::fs::create_dir(dir.join("sub")).unwrap();
    let sub = format!("{}/sub", printed(&dir));

    let (out, err, code) = run(&dir, &[], r#"cd sub; builtin echo "[${PWD}]""#);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, format!("[{sub}]\n"), "bash measures the same");

    let (out, err, code) = run(&dir, &[], r#"cd sub; builtin echo "[${OLDPWD}]""#);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(
        out,
        format!("[{}]\n", printed(&dir)),
        "the previous cwd, in the shell too: bash measures the same"
    );

    let (out, err, code) = run(&dir, &[("SHLVL", "5")], "cd sub; env_print");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(
        child_row(&out, "PWD").as_deref(),
        Some(format!("PWD={sub}").as_str()),
        "the child row after the `cd`; bash has it too"
    );
    assert_eq!(
        child_row(&out, "OLDPWD").as_deref(),
        Some(format!("OLDPWD={}", printed(&dir)).as_str()),
        "the previous cwd ships to the child: bash has that row too"
    );
    assert_eq!(
        child_row(&out, "SHLVL").as_deref(),
        Some("SHLVL=6"),
        "the seed's number is what a child gets, in bash too"
    );
}

/// The two moves the task names as **provenance-only**: `cd -` (fdshell reads its
/// `%OLDCWD` slot) and `cd %dir` from a captured fd, where the fd carries no path of its
/// own. Both land on the same rule as a path `cd` — the printed path — and the child's
/// row follows it. bash measures the `cd -` row identically (its `PWD`↔`OLDPWD` swap
/// ships the directory it came back to and the one it left, measured); the `%dir` row
/// has no bash counterpart, since bash has no fd variables, so it pins fdshell's own
/// rule. Task #666: the swap pins `OLDPWD`'s row too.
#[test]
fn a_provenance_only_move_writes_the_printed_path_too() {
    let dir = scratch("envvars-prov");
    std::fs::create_dir(dir.join("sub")).unwrap();

    let (out, err, code) = run(&dir, &[], "cd sub; cd -; env_print");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(
        child_row(&out, "PWD").as_deref(),
        Some(format!("PWD={}", printed(&dir)).as_str()),
        "the directory the swap came back to; bash ships the same row"
    );
    assert_eq!(
        child_row(&out, "OLDPWD").as_deref(),
        Some(format!("OLDPWD={}/sub", printed(&dir)).as_str()),
        "the directory the swap left, in bash's row too"
    );

    // `mkdirat` is the sanctioned way to capture a directory fd (`tests/cd_expand.rs`),
    // and it names the directory it creates.
    let (out, err, code) = run(
        &dir,
        &[],
        "builtin mkdirat --dirfd %CWD new %>%d; cd %d; env_print",
    );
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(
        child_row(&out, "PWD").as_deref(),
        Some(format!("PWD={}/new", printed(&dir)).as_str()),
        "the fd has no path origin, so `getcwd` is all `PWD` has"
    );
}

/// Task #666: `OLDPWD` is the previous cwd's printed path, in the shell and in the
/// child's environment. Every row is measured on bash 5.3.20 on this box
/// (2026-12-16): a clean startup leaves the name unset, a same-directory move sets
/// it to the old path, and a failed move leaves it alone. The two divergences are
/// the `unset` row (bash revalues the name and stops exporting it) and an inherited
/// row (bash blanks the name at startup); the failed move converts (task #771),
/// as the last row below pins.
#[test]
fn oldpwd_is_the_previous_cwd_of_every_successful_move() {
    let dir = scratch("envvars-oldpwd");
    std::fs::create_dir(dir.join("sub")).unwrap();
    let here = printed(&dir);

    let (out, err, code) = run(&dir, &[], r#"builtin echo "[${OLDPWD+set}]""#);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(
        out, "[]\n",
        "the name has no startup seed; bash measures unset"
    );

    let (out, err, code) = run(&dir, &[], r#"cd .; builtin echo "[${OLDPWD}]""#);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(
        out,
        format!("[{here}]\n"),
        "a same-directory move sets it too, as bash does"
    );

    let (out, err, code) = run(&dir, &[], "cd sub; env_print");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(
        child_row(&out, "OLDPWD").as_deref(),
        Some(format!("OLDPWD={here}").as_str()),
        "the row a child gets"
    );

    let (out, err, code) = run(&dir, &[], "unset OLDPWD; cd sub; env_print");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(
        child_row(&out, "OLDPWD").as_deref(),
        Some(format!("OLDPWD={here}").as_str()),
        "fdshell writes both rows; bash's child row stays gone (measured)"
    );

    let (out, err, code) = run(
        &dir,
        &[("OLDPWD", "/inherited")],
        r#"builtin echo "[${OLDPWD}]""#,
    );
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(
        out, "[/inherited]\n",
        "fdshell keeps the inherited row; bash blanks it at startup"
    );

    let (out, err, code) = run(&dir, &[], "cd /nonexistent; builtin echo after");
    assert_eq!(code, 0, "the report converts: {err:?}");
    assert_eq!(out, "after\n", "the converted report lets the run continue");
}

/// `unset` takes both rows at once, so the name reads empty and the child row is
/// gone — bash's answer too. After a `cd` both shells revalue the name; bash stops
/// exporting it and fdshell writes both rows again (the `winsize.rs` shape), and that
/// is the pinned divergence of the plan's table.
#[test]
fn unset_pwd_leaves_nothing_and_a_cd_brings_it_back() {
    let dir = scratch("envvars-unset");
    std::fs::create_dir(dir.join("sub")).unwrap();
    let sub = format!("{}/sub", printed(&dir));

    let (out, err, code) = run(&dir, &[], r#"unset PWD; builtin echo "[${PWD}]""#);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[]\n", "bash measures the same");

    let (out, err, code) = run(&dir, &[], "unset PWD; env_print");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(child_row(&out, "PWD"), None, "no row in either shell");

    let (out, err, code) = run(&dir, &[], r#"unset PWD; cd sub; builtin echo "[${PWD}]""#);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, format!("[{sub}]\n"), "bash revalues the name too");

    let (out, err, code) = run(&dir, &[], "unset PWD; cd sub; env_print");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(
        child_row(&out, "PWD").as_deref(),
        Some(format!("PWD={sub}").as_str()),
        "fdshell writes both rows; bash's child row stays gone (measured)"
    );
}

/// `export PWD` of a name the row never set: bash's own startup seed has already
/// bound it to `getcwd`, and so has fdshell's — so the child row is the seed's answer
/// in both shells, and the existing `mark_exported` rule is what ships it.
#[test]
fn export_pwd_of_a_name_with_no_row_ships_the_seeds_answer() {
    let dir = scratch("envvars-export");
    let (out, err, code) = run(&dir, &[], "export PWD; env_print");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(
        child_row(&out, "PWD").as_deref(),
        Some(format!("PWD={}", printed(&dir)).as_str()),
        "bash measures the same bytes"
    );
}

/// `set -u` reports both names once they are unset — the existing nounset rule, and
/// fdshell's own rc 1 where bash's `-c` mode exits 127 (the rc-1-vs-2 family). One
/// row so the divergence table is complete.
#[test]
fn nounset_reports_both_names_after_an_unset() {
    for name in ["PWD", "SHLVL"] {
        let dir = scratch("envvars-nounset");
        let script = format!("set -u; unset {name}; builtin echo \"[${{{name}}}]\"");
        let (out, err, code) = run(&dir, &[], &script);
        assert_eq!(code, 1, "fdshell's rc; bash answers 127: {err:?}");
        assert!(
            err.contains(name) && err.contains("unbound"),
            "stderr={err:?}"
        );
        assert_eq!(out, "", "nothing is printed: {out:?}");
    }
}

/// No rules, so every name a decorator reads reaches the child: the two the shell
/// maintains, plus `TERM`, `HOME` and the decorator's own namespace. The values are
/// the row's own, so the rows pin the export path, not the harness.
#[test]
fn every_decorator_name_reaches_the_child() {
    let dir = scratch("envvars-filter");
    let rows = [
        ("SHLVL", "5"),
        ("TERM", "xterm"),
        ("HOME", "/somewhere/home"),
        ("STARSHIP_SHELL", SHELL_NAME),
        ("STARSHIP_SESSION_KEY", SESSION_KEY),
    ];
    let (out, err, code) = run(&dir, &rows, "env_print");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(
        child_row(&out, "PWD").as_deref(),
        Some(format!("PWD={}", printed(&dir)).as_str())
    );
    assert_eq!(child_row(&out, "SHLVL").as_deref(), Some("SHLVL=6"));
    assert_eq!(child_row(&out, "TERM").as_deref(), Some("TERM=xterm"));
    assert_eq!(
        child_row(&out, "HOME").as_deref(),
        Some("HOME=/somewhere/home")
    );
    assert_eq!(
        child_row(&out, "STARSHIP_SHELL").as_deref(),
        Some(format!("STARSHIP_SHELL={SHELL_NAME}").as_str())
    );
    assert_eq!(
        child_row(&out, "STARSHIP_SESSION_KEY").as_deref(),
        Some(format!("STARSHIP_SESSION_KEY={SESSION_KEY}").as_str())
    );
}

/// The filter is per name: denying `PWD` drops that row alone, and the names the
/// decorator needs stay — the `tests/winsize.rs::a_denied_name_stays_out_of_the_child_env`
/// precedent.
#[test]
fn a_denied_name_is_the_only_one_that_goes() {
    let dir = scratch("envvars-deny");
    let rows = [
        ("SHLVL", "5"),
        ("TERM", "xterm"),
        ("HOME", "/somewhere/home"),
        ("STARSHIP_SHELL", SHELL_NAME),
        ("STARSHIP_SESSION_KEY", SESSION_KEY),
    ];
    let (out, err, code) = run(&dir, &rows, "envfilter --deny PWD; env_print");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(child_row(&out, "PWD"), None, "the denied name alone");
    assert_eq!(child_row(&out, "SHLVL").as_deref(), Some("SHLVL=6"));
    assert_eq!(child_row(&out, "TERM").as_deref(), Some("TERM=xterm"));
    assert_eq!(
        child_row(&out, "HOME").as_deref(),
        Some("HOME=/somewhere/home")
    );
    assert_eq!(
        child_row(&out, "STARSHIP_SHELL").as_deref(),
        Some(format!("STARSHIP_SHELL={SHELL_NAME}").as_str())
    );
}

/// Task #632 (measured 2026-12-15: the `STARSHIP_*` rule is the one the variable
/// names): the pattern word expands before the grammar reads it, so
/// `envfilter --allow $pat` installs the pattern `pat` holds.
#[test]
fn the_pattern_word_expands_before_the_grammar_reads_it() {
    let dir = scratch("envvars-pattern");
    let rows = [("TERM", "xterm"), ("HOME", "/home")];
    let (out, err, code) = run(&dir, &rows, "pat='TERM'; envfilter --allow $pat; env_print");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(
        child_row(&out, "TERM").as_deref(),
        Some("TERM=xterm"),
        "the named rule ships"
    );
    assert_eq!(child_row(&out, "HOME"), None, "every other name goes");
}

/// An allowlist of the decorator's namespace leaves every other name out — including
/// the two the shell maintains — because the filter decides per name
/// (`safe/fdshell/src/envfilter.rs`).
#[test]
fn an_allowlist_keeps_only_the_namespace_it_names() {
    let dir = scratch("envvars-allow");
    let rows = [
        ("SHLVL", "5"),
        ("TERM", "xterm"),
        ("HOME", "/somewhere/home"),
        ("STARSHIP_SHELL", SHELL_NAME),
        ("STARSHIP_SESSION_KEY", SESSION_KEY),
    ];
    let (out, err, code) = run(&dir, &rows, "envfilter --allow 'STARSHIP_*'; env_print");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(
        child_row(&out, "STARSHIP_SHELL").as_deref(),
        Some(format!("STARSHIP_SHELL={SHELL_NAME}").as_str())
    );
    assert_eq!(
        child_row(&out, "STARSHIP_SESSION_KEY").as_deref(),
        Some(format!("STARSHIP_SESSION_KEY={SESSION_KEY}").as_str())
    );
    for name in ["PWD", "SHLVL", "TERM", "HOME"] {
        assert_eq!(
            child_row(&out, name),
            None,
            "{name} is not in the namespace"
        );
    }
}

/// The `TERM=dumb` rule is the **decorator's** rule, not the shell's (starship's
/// `get_prompt` checks it and prints `Starship disabled due to TERM=dumb`), and the
/// shell's part in it is only this: the filter is per **name**, never per value, so
/// the value arrives untouched.
#[test]
fn the_filter_is_per_name_so_term_dumb_arrives_untouched() {
    let dir = scratch("envvars-dumb");
    let rows = [
        ("SHLVL", "5"),
        ("TERM", "dumb"),
        ("HOME", "/somewhere/home"),
    ];
    let (out, err, code) = run(&dir, &rows, "envfilter --deny PWD; env_print");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(
        child_row(&out, "TERM").as_deref(),
        Some("TERM=dumb"),
        "the value is nobody's business but the decorator's"
    );
}

/// An assignment to an **exported** name updates the row the child sees (task #594):
/// bash keeps one variable with the attribute, so `export FOO; FOO=bar; env_print`
/// answers `FOO=bar`, and `export FOO=one; FOO=bar; env_print` answers `FOO=bar` —
/// not an empty row and not the export-time value. Both rows measured on bash
/// 5.3.20 on this machine, 2026-12-14.
#[test]
fn an_assignment_to_an_exported_name_reaches_the_child() {
    let dir = scratch("envvars-exported-assign");
    let rows = [("FOO", "\0")];

    let (out, err, code) = run(&dir, &rows, "export FOO; FOO=bar; env_print");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(child_row(&out, "FOO").as_deref(), Some("FOO=bar"));

    let (out, err, code) = run(&dir, &rows, "export FOO=one; FOO=bar; env_print");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(child_row(&out, "FOO").as_deref(), Some("FOO=bar"));
}

/// The inherited `environ` row is the other carrier of the attribute (the
/// `state/ctor/seeds.rs` row), so an assignment to an inherited name reaches the
/// child with its **new** value (task #594, bash measured the same row).
#[test]
fn an_assignment_to_an_inherited_name_reaches_the_child() {
    let dir = scratch("envvars-inherited-assign");
    let (out, err, code) = run(&dir, &[("FOO", "inherited")], "FOO=bar; env_print");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(child_row(&out, "FOO").as_deref(), Some("FOO=bar"));
}

/// The negative control of the same rule: a name the environment carries **nothing**
/// for stays out of the child environment — the assignment writes the shell's store
/// only (the #589 mechanism, task #594).
#[test]
fn an_assignment_to_a_plain_name_exports_no_row() {
    let dir = scratch("envvars-plain-assign");
    let (out, err, code) = run(&dir, &[("FOO", "\0")], "FOO=bar; env_print");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(child_row(&out, "FOO"), None, "no row in either shell");
}

/// The `export` listing shows the assigned value: the name carries the attribute, so
/// the listing carries its current value (task #594). The row format stays
/// `export NAME=value` (task #769's decision: XCU 2.14's `-p` format).
#[test]
fn the_export_listing_shows_the_assigned_value() {
    let dir = scratch("envvars-export-list");
    let (out, err, code) = run(&dir, &[("FOO", "\0")], "export FOO; FOO=bar; export");
    assert_eq!(code, 0, "stderr={err:?}");
    assert!(
        out.lines().any(|line| line == "export FOO=bar"),
        "the listing carries the assigned value: {out:?}"
    );
}

/// The listing reads the inherited carriers too (task #769, XCU 2.5.3): an
/// environment-initialized name carries the export attribute, so `export`
/// shows it with its inherited value.
#[test]
fn the_export_listing_shows_an_inherited_name() {
    let dir = scratch("envvars-export-list-inherited");
    let (out, err, code) = run(&dir, &[("FOO", "inherited")], "export");
    assert_eq!(code, 0, "stderr={err:?}");
    assert!(
        out.lines().any(|line| line == "export FOO=inherited"),
        "the inherited row is listed: {out:?}"
    );
}

/// An assignment to an inherited name updates the listed row (task #594's
/// sync, task #769's listing): the current value, not the inherited one.
#[test]
fn the_export_listing_shows_the_assigned_inherited_value() {
    let dir = scratch("envvars-export-list-inherited-assign");
    let (out, err, code) = run(&dir, &[("FOO", "inherited")], "FOO=NEW; export");
    assert_eq!(code, 0, "stderr={err:?}");
    assert!(
        out.lines().any(|line| line == "export FOO=NEW"),
        "the assigned value is listed: {out:?}"
    );
    assert!(
        !out.lines().any(|line| line == "export FOO=inherited"),
        "the stale inherited value is gone: {out:?}"
    );
}

/// `unset` of an inherited name removes the listed row: `unset_var` reaches
/// both carriers, so neither can resurrect it (task #769).
#[test]
fn the_export_listing_drops_an_unset_inherited_name() {
    let dir = scratch("envvars-export-list-inherited-unset");
    let (out, err, code) = run(&dir, &[("FOO", "inherited")], "unset FOO; export");
    assert_eq!(code, 0, "stderr={err:?}");
    assert!(
        !out.lines().any(|line| line.starts_with("export FOO")),
        "no row for the unset name: {out:?}"
    );
}

/// The listing is sorted by name (task #769): the controlled names come out
/// in byte order, whatever the harness's other rows do around them.
#[test]
fn the_export_listing_is_sorted() {
    let dir = scratch("envvars-export-list-sorted");
    let rows = [("ZZZ", "z"), ("AAA", "a")];
    let (out, err, code) = run(&dir, &rows, "export");
    assert_eq!(code, 0, "stderr={err:?}");
    let a = out
        .lines()
        .position(|line| line == "export AAA=a")
        .unwrap_or_else(|| panic!("export AAA=a missing in {out:?}"));
    let z = out
        .lines()
        .position(|line| line == "export ZZZ=z")
        .unwrap_or_else(|| panic!("export ZZZ=z missing in {out:?}"));
    assert!(a < z, "rows sorted by name: {out:?}");
}

/// bash distinguishes **exported, unset** from **exported, empty** (task #768):
/// `export FOO` on an unset name marks the attribute and nothing else, so the
/// child sees **no** `FOO` row (bash 5.3.20 measured on this box, 2026-12-18:
/// `export FOO; env | grep "^FOO="` answers no row, grep rc 1), while
/// `export EMPTY=""` ships the `EMPTY=` row — the two states never collide.
#[test]
fn a_bare_export_of_an_unset_name_ships_no_child_row() {
    let dir = scratch("envvars-export-attribute");
    let rows = [("FOO", "\0"), ("EMPTY", "\0")];

    let (out, err, code) = run(&dir, &rows, "export FOO; env_print");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(
        child_row(&out, "FOO"),
        None,
        "bash's exported-unset carries no row: {out:?}"
    );

    let (out, err, code) = run(&dir, &rows, "export EMPTY=\"\"; env_print");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(
        child_row(&out, "EMPTY").as_deref(),
        Some("EMPTY="),
        "the exported-empty control keeps its row: {out:?}"
    );
}

/// The `export` listing separates the two states (task #768): the attribute-only
/// name prints `export FOO` — no `=` — and the valued control keeps the `=`
/// form. Membership, not exact bytes: the harness's `_` carry is #793's.
#[test]
fn the_export_listing_separates_the_attribute_from_the_value() {
    let dir = scratch("envvars-export-attribute-form");
    let rows = [("FOO", "\0"), ("EMPTY", "\0")];

    let (out, err, code) = run(&dir, &rows, "export FOO; export");
    assert_eq!(code, 0, "stderr={err:?}");
    assert!(
        out.lines().any(|line| line == "export FOO"),
        "the attribute form: {out:?}"
    );
    assert!(
        !out.lines().any(|line| line == "export FOO="),
        "the empty-value row is gone: {out:?}"
    );

    let (out, err, code) = run(&dir, &rows, "export EMPTY=\"\"; export");
    assert_eq!(code, 0, "stderr={err:?}");
    assert!(
        out.lines().any(|line| line == "export EMPTY="),
        "the valued control keeps the `=` form: {out:?}"
    );
}

/// `unset` takes the attribute-only state away with the name (task #768): after
/// `export FOO; unset FOO` the child sees no row — the store's `remove` reaches
/// the optional row like every other value.
#[test]
fn unset_takes_the_attribute_only_name_away() {
    let dir = scratch("envvars-export-attribute-unset");
    let (out, err, code) = run(&dir, &[("FOO", "\0")], "export FOO; unset FOO; env_print");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(
        child_row(&out, "FOO"),
        None,
        "the attribute is gone: {out:?}"
    );
}

/// The declare surface shares the store (task #768): a bare `declare -x FOO`
/// marks the same attribute-only state, so the child sees no row either.
#[test]
fn a_declare_x_of_an_unset_name_ships_no_child_row() {
    let dir = scratch("envvars-export-attribute-declare");
    let (out, err, code) = run(&dir, &[("FOO", "\0")], "declare -x FOO; env_print");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(
        child_row(&out, "FOO"),
        None,
        "the declare surface rides the same state: {out:?}"
    );
}

/// Task #578: `envfilter --list` writes the rules to the user's stdout, and a
/// full destination is a fact about their environment they can act on (§4.7), so
/// the write failure propagates at rc 1 through `CmdError::ListingWriteFailed` —
/// the `hash`/`jobs` precedent. bash has no `envfilter` row to mirror, so this is
/// fdshell's own class rule. `--allow A` makes the listing non-empty
/// (`write_all(&[])` makes no syscall), the failing statement is **last** (the
/// task #179 family), and the row pins text and rc, never an `at …` frame.
#[test]
fn envfilter_listing_write_failure_is_reported() {
    let dir = scratch("envvars-list-full");
    let (out, err, code) = run(&dir, &[], "envfilter --allow A --list > /dev/full");
    assert_eq!(
        code, 1,
        "the write failure is reported, not dropped: stderr={err:?}"
    );
    assert!(out.is_empty(), "nothing reaches stdout: {out:?}");
    assert!(
        err.contains("envfilter: failed to write to standard output"),
        "the variant's own text: {err:?}"
    );
}

/// Task #767: `envfilter --help` prints its usage text to the user's stdout, and
/// a full destination is a fact about their environment they can act on (§4.7), so
/// the write failure propagates at rc 1 through the same `ListingWriteFailed`
/// coordinate `--list` rides — the field names the command, not the form (#578's
/// own precedent: `ulimit` carries one coordinate across its `-a` list and its
/// single-value form). bash has no `envfilter`, so there is no bash row to
/// measure; the pin asserts fdshell's own text. The help text is a fixed
/// non-empty block, so the probe really issues a syscall. Text and rc, never an
/// `at …` frame (debug builds add them).
#[test]
fn envfilter_help_write_failure_is_reported() {
    let dir = scratch("envvars-help-full");
    let (out, err, code) = run(&dir, &[], "envfilter --help > /dev/full");
    assert_eq!(
        code, 1,
        "the write failure is reported, not dropped: stderr={err:?}"
    );
    assert!(out.is_empty(), "nothing reaches stdout: {out:?}");
    assert!(
        err.contains("envfilter: failed to write to standard output"),
        "the variant's own text: {err:?}"
    );
}

// The nested-shell row, under the pty — the repo's own shape, and its pacing,
// event loop and end-of-input delivery are [`common`]'s.

/// The REPL under a pty with `SHLVL` set by the row itself: the harness paces the
/// first prompt, writes the input, and waits for the child to exit under [`SETTLE`].
fn run_tty(shlvl: &str, input: &str) -> (String, Option<i32>, bool) {
    let (bytes, code, alive) =
        run_script_env(BIN, &[("SHLVL", Some(shlvl))], input, Event::Exit, SETTLE);
    (String::from_utf8_lossy(&bytes).to_string(), code, alive)
}

/// The nested-shell row, and the pty is what makes it a nested **shell**: the session's
/// own answer is the seed's (`SHLVL=5` is the row's own cause), a `$( … )` child answers
/// the **same** number — the seed ran once and the fork only copies the state — and a
/// nested `fdshell -c` adds one, because the increment is that process's startup rule.
/// bash 5.3.9 measured on this box under this shape (an interactive shell under a pty, a
/// single-quoted child script) answers the **same three numbers** — `6`, `6`, `7` — and
/// `1 → 2` from a shell with no inherited row, so every row here is parity and the
/// assertions are fdshell's own. Every row ends by the child exiting; the pty echoes the
/// input, so the assertions are `contains` only.
#[test]
fn a_nested_shell_adds_one_and_a_command_substitution_does_not() {
    let input = format!(
        "echo \"self=[${{SHLVL}}]\"\necho \"sub=$(echo \"[${{SHLVL}}]\")\"\n{BIN} -c 'echo \"nested=[${{SHLVL}}]\"'\nexit\n"
    );
    let (out, code, alive) = run_tty("5", &input);
    assert!(!alive, "the row's own `exit` decided it: {out:?}");
    assert_eq!(code, Some(0), "stdout: {out:?}");
    assert!(
        out.contains("self=[6]"),
        "the session's own answer: {out:?}"
    );
    assert!(out.contains("sub=[6]"), "unchanged for the fork: {out:?}");
    assert!(out.contains("nested=[7]"), "the child's own seed: {out:?}");
}

/// The name rule of `export`, measured on bash 5.3.20. A rejected operand prints
/// bash's line and moves the call's status, the operand is not written, and the
/// script **keeps running**; every valid operand still gets its write, in order
/// (`zz=1; export zz x-y` and `export x-y zz` both ship `zz`). A `NAME=value`
/// operand is judged on its **name** part and named **whole**. The message carries
/// `$0` as given (`sh` under `-c`) and no `line N:` field — the shape
/// `intercept/getopts/diagnostic.rs` states — and a non-ASCII name is echoed
/// **verbatim**. The two exemptions are this builtin's own facts, untouched: the
/// option words (task #578) and the `%` fd namespace (README, "File descriptor
/// variables"). Since task #632 R3 the name word runs the assignment
/// substitution pass, so the rule judges the name the operand expands to — the
/// row `export "$n"` prints `x-y` here, as bash does.
#[test]
fn a_rejected_export_name_prints_bashs_line_and_moves_the_status() {
    let dir = scratch("envvars-ident");
    let (out, err, code) = run(&dir, &[], "export x-y; echo rc=$? after");
    assert_eq!(err, "sh: export: `x-y': not a valid identifier\n");
    assert_eq!((out.as_str(), code), ("rc=1 after\n", 0), "bash: same");

    let (out, err, code) = run(&dir, &[], "export x-y a-b; echo rc=$?");
    assert_eq!(
        err,
        "sh: export: `x-y': not a valid identifier\n\
         sh: export: `a-b': not a valid identifier\n"
    );
    assert_eq!((out.as_str(), code), ("rc=1\n", 0), "bash: same");

    // The valid operand keeps its write in both orders; the status is the call's.
    for script in [
        "zz=1; export zz x-y; echo rc=$?; env_print",
        "zz=1; export x-y zz; echo rc=$?; env_print",
    ] {
        let (out, err, code) = run(&dir, &[], script);
        assert_eq!(err, "sh: export: `x-y': not a valid identifier\n");
        assert_eq!(child_row(&out, "zz").as_deref(), Some("zz=1"), "{script}");
        assert_eq!(
            code, 0,
            "bash: same (the status of the last command): {script}"
        );
        assert!(out.lines().any(|line| line == "rc=1"), "{out:?}");
    }

    // Judged on the name part, named whole.
    let (out, err, code) = run(&dir, &[], "export x-y=1; echo rc=$?");
    assert_eq!(err, "sh: export: `x-y=1': not a valid identifier\n");
    assert_eq!((out.as_str(), code), ("rc=1\n", 0), "bash: same");

    // Accepted: the operand expands to a plain identifier.
    let (out, err, code) = run(&dir, &[], "export \"v\"; echo rc=$?");
    assert_eq!((out.as_str(), code), ("rc=0\n", 0), "{err}");

    // Task #632 R3 (bash 5.3.20 measured 2026-12-15, naming `x-y`): the name
    // word runs the assignment substitution pass, so the name rule judges the
    // name it expands to.
    let (out, err, code) = run(&dir, &[], "n=x-y; export \"$n\"; echo rc=$?");
    assert_eq!(err, "sh: export: `x-y': not a valid identifier\n");
    assert_eq!(
        (out.as_str(), code),
        ("rc=1\n", 0),
        "bash: same, naming x-y"
    );

    // The name is echoed from its bytes.
    let (out, err, code) = run(&dir, &[], "export éx; echo rc=$?");
    assert_eq!(err, "sh: export: `éx': not a valid identifier\n");
    assert_eq!((out.as_str(), code), ("rc=1\n", 0), "bash: same");

    // The exemptions, and the name the store answers alone (task #652).
    let (out, err, code) = run(&dir, &[], "export -p x-y; echo rc=$?");
    assert_eq!(err, "sh: export: `x-y': not a valid identifier\n");
    assert_eq!((out.as_str(), code), ("rc=1\n", 0), "bash: same");
    let (out, err, code) = run(&dir, &[], "x=1; export %fd; echo rc=$?");
    assert_eq!((out.as_str(), code), ("rc=0\n", 0), "{err}");
    let (out, err, code) = run(&dir, &[], "export PIPESTATUS; echo rc=$?");
    assert_eq!((out.as_str(), code), ("rc=0\n", 0), "{err}");
}

/// Task #632 R3 (bash 5.3.20 measured 2026-12-15: `x=1` reaches the child, and
/// `export "$n"` names `x`): the name word runs the assignment substitution pass
/// on its own mask prefix — the `local` rule extended to `export`'s name — so a
/// word the operand expands to is the name judged and the name written.
#[test]
fn the_name_word_expands_like_the_value() {
    let dir = scratch("envvars-name");
    let (out, err, code) = run(&dir, &[], "n=x; v=1; export \"$n=$v\"; env_print");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(
        row_value(&out, "x").as_deref(),
        Some("1"),
        "the expanded name is the one exported: stderr={err:?}"
    );
    // The bare form on an unset name marks the attribute only (task #768):
    // bash 5.3.20 measured on this box — `n=x; export "$n"; env | grep "^x="`
    // answers no row (grep rc 1), the exported-unset state this pin now shares.
    let (out, err, code) = run(&dir, &[], "n=x; export \"$n\"; env_print");
    assert_eq!(code, 0, "the bare form is accepted: stderr={err:?}");
    assert_eq!(child_row(&out, "x"), None, "bash: no row, grep rc 1");
}

/// The **declaration** form of `export` expands the value the way a plain
/// assignment does (task #667): `export x="$(echo OUT)"` stores `OUT`, quoted and
/// unquoted alike, and so does every other substitution arm — parameter
/// expansion, an unset name, the tilde (per the value's own mask), arithmetic
/// `$(( … ))` in bare and quoted form, command substitution in both spellings
/// (`$( … )` and backticks), a quoted value kept whole, and a quoted escape pair
/// keeping its backslash (task #217). The value is stored whole — no field
/// splitting, no pathname expansion: files in the cwd leave `export E=*` a
/// literal `*`, as bash does (task #214). The **name** runs the same pass on its
/// own mask prefix (task #632 R3): `export x-y=$(echo OUT)` prints bash's line
/// naming the *expanded* word and answers 1, and `export "$n"` names `x-y`. The expanded value reaches a child, the
/// expansion runs inside a function, and `explain` reports the value's own source
/// — "from command output", exactly the trace a plain assignment gives it. The rc
/// rows are the pin `tests/cmd_subst.rs` keeps: `export x=$(false); echo rc=$?`
/// stays 0 because the builtin's status wins.
#[test]
fn an_export_declaration_expands_its_value_like_an_assignment() {
    let dir = scratch("envvars-decl");

    for (script, wanted) in [
        ("export x=\"$(echo OUT)\"; echo \"[$x]\"", "[OUT]\n"),
        ("export x=$(echo OUT); echo \"[$x]\"", "[OUT]\n"),
        ("v=hi; export x=$v; echo \"[$x]\"", "[hi]\n"),
        ("export x=\"a b\"; echo \"[$x]\"", "[a b]\n"),
        ("export x=$(echo a b); echo \"[$x]\"", "[a b]\n"),
        ("export E=$((1+2)); echo \"[$E]\"", "[3]\n"),
        ("export \"E=$((1+2))\"; echo \"[$E]\"", "[3]\n"),
        ("export E=`echo 7`; echo \"[$E]\"", "[7]\n"),
        ("export x=\"a\\bc\"; echo \"[$x]\"", "[a\\bc]\n"),
        ("export x=$UNSETV; echo \"[$x]\"", "[]\n"),
        (
            "f(){ export x=\"$(echo IN)\"; }; f; echo \"[$x]\"",
            "[IN]\n",
        ),
    ] {
        let (out, err, code) = run(&dir, &[], script);
        assert_eq!(
            (out.as_str(), code),
            (wanted, 0),
            "{script:?}: stderr={err:?}"
        );
        assert_eq!(err, "", "{script:?}: bash is silent");
    }

    // No globbing: files in the cwd make an expanded `*` observable, and bash
    // does not glob an `export` operand either (measured, bash 5.3.20).
    std::fs::write(dir.join("a"), b"").unwrap();
    std::fs::write(dir.join("b"), b"").unwrap();
    let (out, err, code) = run(&dir, &[], "export E=*; echo \"[$E]\"");
    assert_eq!(
        (out.as_str(), code),
        ("[*]\n", 0),
        "a globbing surface would expand: stderr={err:?}"
    );
    assert_eq!(err, "", "bash is silent");

    // The value the child receives is the substitution's output, not the call.
    let (out, err, code) = run(&dir, &[], "export x=$(echo OUT); env_print");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(
        child_row(&out, "x").as_deref(),
        Some("x=OUT"),
        "the expanded value reaches a child"
    );

    // The trace travels with the value: `explain` names its source, exactly as a
    // plain assignment's does.
    let (out, err, code) = run(&dir, &[], "export x=$(echo OUT); explain x");
    assert_eq!(code, 0, "stderr={err:?}");
    let (plain, _, _) = run(&dir, &[], "x=$(echo OUT); explain x");
    assert_eq!(
        out, plain,
        "the declaration's trace is a plain assignment's"
    );
    assert!(
        out.contains("from command output"),
        "the value's own source, not the statement's: {out:?} ({err:?})"
    );

    // The tilde arm fires per the value's own mask; a quoted `~` is data.
    let home = printed(&dir);
    let rows = [("HOME", home.as_str())];
    let (out, err, code) = run(&dir, &rows, "export x=~; echo \"[$x]\"");
    let wanted = format!("[{home}]\n");
    assert_eq!(
        (out.as_str(), code),
        (wanted.as_str(), 0),
        "bash: same: stderr={err:?}"
    );
    let (out, err, code) = run(&dir, &rows, "export x=\"~\"; echo \"[$x]\"");
    assert_eq!(
        (out.as_str(), code),
        ("[~]\n", 0),
        "bash: same: stderr={err:?}"
    );

    // A rejected name is judged on its raw name and named with the expanded value.
    let (out, err, code) = run(&dir, &[], "export x-y=$(echo OUT); echo rc=$? after");
    assert_eq!(
        err, "sh: export: `x-y=OUT': not a valid identifier\n",
        "bash names the expanded word"
    );
    assert_eq!((out.as_str(), code), ("rc=1 after\n", 0), "bash: same");
}

/// `$_` after `export` is bash's: the **consumed word, expanded** (task #712) —
/// `v=hi; export x=$v; echo "$_"` answers `x=hi` and `export x=$(echo OUT)`
/// answers `x=OUT`, exactly the word the name rule's diagnostic names. A rejected
/// operand counts as consumed and is named with its expanded value; a bare name
/// carries no value to expand; the last operand is the last argument; and a call
/// with no operand consumes no word, so `$_` falls back to the command word.
/// Measured on bash 5.3.20, row by row.
#[test]
fn the_export_last_arg_is_the_expanded_word() {
    let dir = scratch("envvars-last-arg");
    for (script, wanted) in [
        ("v=hi; export x=$v; echo \"$_\"", "x=hi\n"),
        ("export x=$(echo OUT); echo \"$_\"", "x=OUT\n"),
        ("v=\"a b\"; export x=$v; echo \"$_\"", "x=a b\n"),
        ("export x-y=$(echo OUT); echo \"$_\"", "x-y=OUT\n"),
        ("export FOO; echo \"$_\"", "FOO\n"),
        ("export x=; echo \"$_\"", "x=\n"),
        ("export a=1 b=2; echo \"$_\"", "b=2\n"),
    ] {
        let (out, err, code) = run(&dir, &[], script);
        assert_eq!(code, 0, "stderr={err:?}");
        assert_eq!(out, wanted, "{script:?}: bash: same");
        if script.contains("x-y") {
            assert!(err.contains("not a valid identifier"), "{err:?}");
        }
    }
    // No operand: the listing goes out first, and `$_` falls back to the command
    // word after it.
    let (out, err, code) = run(&dir, &[], "export; echo \"$_\"");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(
        out.lines().last(),
        Some("export"),
        "the command word is the fallback: {out:?}"
    );
}

/// Task #800: `export` claims a glued `NAME=(…)` operand like the other four
/// declaration surfaces, so its words stop leaking to the builtin as identifiers.
/// The store door is the **array** store and the attribute is the attribute-only
/// row of task #768 — an exported array ships **no** child environment row
/// (measured: bash `export m=(1 2); env | grep -c "^m="` answers `0`) — and `$_`
/// is the region's **name**.
#[test]
fn an_export_region_is_one_operand_and_ships_no_child_row() {
    let dir = scratch("envvars-export-region");
    for (script, wanted) in [
        ("export m=(1 2); echo \"${m[0]}\"", "1\n"),
        ("export m=(1 2); echo \"${#m[@]}\"", "2\n"),
        ("export m=(); echo \"${#m[@]}\"", "0\n"),
        ("export m=(1 2); echo \"$_\"", "m\n"),
        ("export m=(1 2); bash -c 'echo \"[$m]\"'", "[]\n"),
    ] {
        let (out, err, code) = run(&dir, &[], script);
        assert_eq!(code, 0, "{script:?}: stderr={err:?}");
        assert_eq!(out, wanted, "{script:?}: bash: same");
        assert_eq!(err, "", "{script:?}: bash is silent");
    }
    // The child sees no row at all, which is the #768 attribute-only shape.
    let (out, err, code) = run(&dir, &[], "export m=(1 2); env_print");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(child_row(&out, "m"), None, "stdout={out:?}");
}

/// Task #776, measured on bash 5.3.20: `export NAME+=value` appends to the
/// name's current value — the value alone when unset, the inherited
/// environment row included — and the appended value is what a child sees.
/// An array-held name appends to element 0 and ships no child row, as the
/// region form does.
#[test]
fn an_export_append_appends_to_the_current_value() {
    let dir = scratch("envvars-export-append");
    for (script, wanted) in [
        ("unset a; export a+=x; echo \"[$a]\"", "[x]\n"),
        ("a=pre; export a+=x; echo \"[$a]\"", "[prex]\n"),
        (
            "a=pre; export a+=1; export a+=2; echo \"[$a]\"",
            "[pre12]\n",
        ),
        ("unset a; export a+=; echo \"[$a]\"", "[]\n"),
        ("a=pre; export a+=; echo \"[$a]\"", "[pre]\n"),
        ("export a+=x; echo \"[$_] [$a]\"", "[a+=x] [x]\n"),
        // An expanded name ending in `+` is the append form too.
        (
            "n=a+; export \"$n=x\"; echo \"rc=$? a=[$a]\"",
            "rc=0 a=[x]\n",
        ),
    ] {
        let (out, err, code) = run(&dir, &[], script);
        assert_eq!(
            (out.as_str(), code),
            (wanted, 0),
            "{script:?} stderr={err:?}"
        );
        assert_eq!(err, "", "{script:?}: bash is silent");
    }
    // The child receives the appended value.
    let (out, err, code) = run(&dir, &[], "export a+=x; env_print");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(child_row(&out, "a").as_deref(), Some("a=x"));
    // And an inherited row is the base.
    let (out, err, code) = run(&dir, &[("FOO", "envval")], "export FOO+=x; env_print");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(child_row(&out, "FOO").as_deref(), Some("FOO=envvalx"));
    // An array-held append: element 0, no child row.
    let (out, err, code) = run(
        &dir,
        &[],
        "a=(1 2); export a+=x; echo \"${a[0]} ${a[1]}\"; env_print",
    );
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out.lines().next(), Some("1x 2"));
    assert_eq!(child_row(&out, "a"), None, "stdout={out:?}");
}

/// The inherited `environ` row is a variable marked for export immediately
/// (POSIX XCU 2.5.3, task #769's second carrier), so the `set`, `declare` and
/// `declare -p` listings read it too (task #863): membership only, never a
/// line count (the harness's `_` carry is #793's). Measured on bash 5.3.20
/// (`env -i FOO=bar bash -c 'declare -p FOO'` → `declare -x FOO="bar"`, rc 0).
#[test]
fn the_inherited_name_lists_in_set_declare_and_declare_p() {
    let dir = scratch("envvars-inherited-listing");
    let (out, err, code) = run(&dir, &[("FOO", "bar")], "set");
    assert_eq!(code, 0, "stderr={err:?}");
    assert!(
        out.lines().any(|line| line == "FOO=bar"),
        "bare `set` lists the inherited name: {out:?}"
    );
    let (out, err, code) = run(&dir, &[("FOO", "bar")], "declare");
    assert_eq!(code, 0, "stderr={err:?}");
    assert!(
        out.lines().any(|line| line == "FOO=bar"),
        "bare `declare` lists the inherited name: {out:?}"
    );
    for script in ["declare -p", "declare -xp", "declare -x"] {
        let (out, err, code) = run(&dir, &[("FOO", "bar")], script);
        assert_eq!(code, 0, "{script}: stderr={err:?}");
        assert!(
            out.lines().any(|line| line == r#"declare -x FOO="bar""#),
            "{script} lists the inherited name with the export attribute: {out:?}"
        );
    }
    // Named: the name is a variable, not `not found`.
    let (out, err, code) = run(&dir, &[("FOO", "bar")], "declare -p FOO");
    assert_eq!(code, 0, "stderr={err:?} stdout={out:?}");
    assert_eq!(out, "declare -x FOO=\"bar\"\n");
    assert_eq!(err, "");
}

#[test]
fn an_export_append_rejects_an_invalid_base_and_readonly() {
    let dir = scratch("envvars-export-append-reject");
    let (out, err, code) = run(&dir, &[], "export 1abc+=x; echo \"after rc=$?\"");
    assert_eq!(err, "sh: export: `1abc+=x': not a valid identifier\n");
    assert_eq!((out.as_str(), code), ("after rc=1\n", 0));
    let (out, err, code) = run(&dir, &[], "export x-y+=1; echo \"rc=$? _=[$_]\"");
    assert_eq!(err, "sh: export: `x-y+=1': not a valid identifier\n");
    assert_eq!((out.as_str(), code), ("rc=1 _=[x-y+=1]\n", 0));
    let (out, err, code) = run(&dir, &[], "readonly x=1; export x+=y; echo \"rc=$? x=$x\"");
    assert_eq!(err, "sh: x: readonly variable\n");
    assert_eq!((out.as_str(), code), ("rc=1 x=1\n", 0));
    let (out, err, code) = run(
        &dir,
        &[],
        "readonly a=(1 2); export a+=x; echo \"rc=$? ${a[0]}\"",
    );
    assert_eq!(err, "sh: a: readonly variable\n");
    assert_eq!((out.as_str(), code), ("rc=1 1\n", 0));
}

/// Inherited names sort with the rest of the listing (task #863): the
/// controlled rows come out in byte order, whatever the harness's other rows
/// do around them.
#[test]
fn the_inherited_names_are_sorted_in_the_listings() {
    let dir = scratch("envvars-inherited-listing-sorted");
    let rows = [("ZZZ", "z"), ("AAA", "a")];
    for script in ["set", "declare", "declare -p"] {
        let (out, err, code) = run(&dir, &rows, script);
        assert_eq!(code, 0, "{script}: stderr={err:?}");
        let (first, second) = match script {
            "declare -p" => (r#"declare -x AAA="a""#, r#"declare -x ZZZ="z""#),
            _ => ("AAA=a", "ZZZ=z"),
        };
        let a = out
            .lines()
            .position(|line| line == first)
            .unwrap_or_else(|| panic!("{first} missing in {out:?}"));
        let z = out
            .lines()
            .position(|line| line == second)
            .unwrap_or_else(|| panic!("{second} missing in {out:?}"));
        assert!(a < z, "{script} rows sorted by name: {out:?}");
    }
}

/// An assignment to an inherited name wins in the listings (task #594's sync,
/// task #863's read): the current value, not the inherited one.
#[test]
fn an_assignment_to_an_inherited_name_wins_in_the_listings() {
    let dir = scratch("envvars-inherited-listing-assign");
    let (out, err, code) = run(&dir, &[("FOO", "bar")], "FOO=new; declare -p FOO");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "declare -x FOO=\"new\"\n");
    let (out, err, code) = run(&dir, &[("FOO", "bar")], "FOO=new; set");
    assert_eq!(code, 0, "stderr={err:?}");
    assert!(
        out.lines().any(|line| line == "FOO=new"),
        "the assigned value is listed: {out:?}"
    );
    assert!(
        !out.lines().any(|line| line == "FOO=bar"),
        "the stale inherited value is gone: {out:?}"
    );
}

/// `unset` of an inherited name removes it from the listings too (task #863):
/// `unset_var` reaches the `environ` row, so neither carrier resurrects it.
#[test]
fn an_unset_inherited_name_leaves_the_listings() {
    let dir = scratch("envvars-inherited-listing-unset");
    let (out, err, code) = run(&dir, &[("FOO", "bar")], "unset FOO; declare -p FOO");
    assert_eq!(code, 1, "stderr={err:?} stdout={out:?}");
    assert_eq!(out, "");
    assert!(
        err.contains("declare: FOO: not found"),
        "bash's line, at rc 1: {err:?}"
    );
    let (out, err, code) = run(&dir, &[("FOO", "bar")], "unset FOO; set");
    assert_eq!(code, 0, "stderr={err:?}");
    assert!(
        !out.lines().any(|line| line == "FOO=bar"),
        "no row for the unset name: {out:?}"
    );
}

/// Task #61: env-var provenance. An inherited name lives only in
/// `state.environ`, so `explain` synthesises its boundary trace and a lone
/// `$FOO` assignment inherits `EnvVar(FOO)` instead of the line's origin.
#[test]
fn explain_and_assignment_trace_inherited_environ() {
    let dir = scratch("envvars-explain-environ");
    let rows = [("FOO", "inherited")];

    let (out, err, code) = run(&dir, &rows, "explain FOO");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(
        out, "FOO=\"inherited\" (from environment variable FOO)\n",
        "the env-only name reports its environment provenance"
    );

    let (out, err, code) = run(&dir, &rows, "BAZ=$FOO; explain BAZ");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(
        out, "BAZ=\"inherited\" (set on line 1, column 1, from environment variable FOO)\n",
        "the assignment keeps FOO's provenance, not the line's"
    );

    let (out, err, code) = run(&dir, &rows, "export x=$FOO; explain x");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(
        out, "x=\"inherited\" (set on line 1, column 1, from environment variable FOO)\n",
        "the export assignment routes through the same origin"
    );

    // A shell assignment shadows the inherited row: the value is the local
    // one and the provenance is the line's, not the environment's.
    let (out, err, code) = run(&dir, &rows, "FOO=local; explain FOO");
    assert_eq!(code, 0, "stderr={err:?}");
    assert!(
        out.contains("FOO=\"local\""),
        "the shell value wins: {out:?}"
    );
    assert!(
        !out.contains("from environment variable FOO"),
        "the shadowed name keeps its own provenance: {out:?}"
    );

    let (out, err, code) = run(&dir, &rows, "unset FOO; explain FOO");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "FOO is unset\n", "unset removes the environ row too");

    let (out, err, code) = run(&dir, &rows, "explain NOPE");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "NOPE is unset\n", "absent from both stores");
}
