#![allow(clippy::unwrap_used)]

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

fn run_with_path(path: &str, script: &str) -> (String, String, i32) {
    let output = Command::new(BIN)
        .env("PATH", path)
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

fn path_with(dir: &str) -> String {
    format!("{dir}:{}", std::env::var("PATH").unwrap_or_default())
}

/// Write an executable `#!/bin/sh` script named `name` in a fresh temp dir.
fn make_external(tag: &str, name: &str, body: &str) -> (std::path::PathBuf, Scratch) {
    let guard = testutil::scratch(&format!("command-{tag}"));
    let exe = guard.join(name);
    std::fs::write(&exe, body).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    (exe, guard)
}

#[test]
fn command_runs_builtin() {
    let (out, err, code) = run("command echo hi");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "hi\n");
}

#[test]
fn command_bypasses_function_lookup() {
    let (out, _err, code) = run("echo() { builtin echo shadowed; }; command echo hi; echo hi");
    assert_eq!(code, 0);
    assert_eq!(out, "hi\nshadowed\n");
}

#[test]
fn command_unknown_name_falls_through_to_path() {
    // A `command`-qualified name that is not a builtin falls through to the
    // PATH search and fails like a bare missing command (resolve error, exit 1).
    let (_out, err, code) = run("command definitely_not_a_cmd_xyz");
    assert_eq!(code, 1, "stderr={err:?}");
    assert!(err.contains("definitely_not_a_cmd_xyz"), "stderr={err:?}");
    assert!(err.contains("not found"), "stderr={err:?}");
}

#[test]
fn command_runs_external() {
    let (exe, _scratch) = make_external("ext", "cmd_ext_xyz", "#!/bin/sh\necho EXTERNAL\n");
    let dir = exe.parent().unwrap().to_str().unwrap();
    let (out, err, code) = run_with_path(&path_with(dir), "command cmd_ext_xyz");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "EXTERNAL\n");
}

#[test]
fn command_runs_external_with_args() {
    let (exe, _scratch) = make_external(
        "extargs",
        "cmd_ext_xyz",
        "#!/bin/sh\necho EXTERNAL \"$@\"\n",
    );
    let dir = exe.parent().unwrap().to_str().unwrap();
    let (out, err, code) = run_with_path(&path_with(dir), "command cmd_ext_xyz a b");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "EXTERNAL a b\n");
}

#[test]
fn command_prefers_builtin_over_path_shadow() {
    // `command` implies builtin-first: a PATH shadow of a builtin name is
    // bypassed (unlike a bare name with `builtin_first` off).
    let (exe, _scratch) = make_external("shadow", "echo", "#!/bin/sh\necho SHADOWED \"$@\"\n");
    let dir = exe.parent().unwrap().to_str().unwrap();
    let (out, err, code) = run_with_path(&path_with(dir), "command echo hi");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "hi\n");
}

#[test]
fn builtin_non_builtin_still_errors() {
    // `builtin NAME` stays builtin-only: a non-builtin is an error.
    let (_out, err, code) = run("builtin definitely_not_a_cmd_xyz");
    assert_eq!(code, 1, "stderr={err:?}");
    assert!(err.contains("is not a shell builtin"), "stderr={err:?}");
}

#[test]
fn command_prefix_rejected_on_intercepts() {
    let (_out, err, code) = run("command cd /tmp");
    assert_ne!(code, 0);
    assert!(err.contains("prefix is not supported"), "stderr={err:?}");
}

/// The class rule, pinned (task #473). The prefix is a **lookup-layer** rule: the
/// word behind `builtin`/`command` goes to the name lookups, and the five words
/// `umask`, `unset`, `break`, `continue`, `return` are parse-level keywords with
/// no entry in any name table — so `command NAME` falls through to the `PATH`
/// search and `builtin NAME` answers `is not a shell builtin`, rc 1, in every row
/// below. Measured against bash 5.3.9 (2026-11-10), which reaches its builtin in
/// every row: `umask` prints `0022` at rc 0, `unset x` succeeds at rc 0,
/// `break`/`continue` warn at rc 0 and `return` warns at **rc 2**. The
/// reaches-half row at the end matches bash exactly, so the rule is a lookup rule
/// and not an accident. The quoting side of the same absence is pinned by
/// `tests/quotes.rs::the_five_names_have_no_builtins_pinned`; the decision and its
/// cost are in `POSIX_COMPATIBILITY.md`, "Quoted keywords are command words,
/// quoted control keywords are not".
#[test]
fn prefix_reaches_name_lookups_not_parse_keywords() {
    for (script, needle) in [
        ("command umask", "\"umask\" not found"),
        ("builtin umask", "\"umask\" is not a shell builtin"),
        ("command break", "\"break\" not found"),
        ("builtin break", "\"break\" is not a shell builtin"),
        ("command continue", "\"continue\" not found"),
        ("builtin continue", "\"continue\" is not a shell builtin"),
        ("command unset x", "\"unset\" not found"),
        ("builtin unset x", "\"unset\" is not a shell builtin"),
        ("command return", "\"return\" not found"),
        ("builtin return", "\"return\" is not a shell builtin"),
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), ("", 1), "{script}: stderr={err}");
        assert!(err.contains(needle), "{script}: stderr={err}");
    }
    // The lookup half of the rule: a name a table *does* have is reached by the
    // prefix, rc for rc with bash (`false` via the prefix is rc 1).
    let (out, err, code) = run("builtin false; echo rc=$?");
    assert_eq!((out.as_str(), code), ("rc=1\n", 0), "stderr={err}");
}

/// What the rule costs on the state-changing words (task #473): the prefix row is
/// the failed lookup above, so the state change never happens. bash column
/// (bash 5.3.9, measured 2026-11-10) — `[gone]` for all four rows, and `0022` for
/// both umask rows (the mask is pinned first, so the row never reads the
/// environment, the `tests/umask.rs` convention). Every report is on stderr in
/// both shells, so the stdout asserted here is uncontaminated; the shell rc is 0
/// because the last statement succeeds.
#[test]
fn a_prefix_row_loses_the_state_change() {
    // bash column: `0022\n` — bash's builtin applied the mask.
    for script in [
        "umask 077; command umask 022; umask",
        "umask 077; builtin umask 022; umask",
    ] {
        let (out, err, code) = run(script);
        assert_eq!(
            (out.as_str(), code),
            ("0077\n", 0),
            "{script}: stderr={err}"
        );
    }
    // bash column: `[gone]\n` — bash's builtin unset the variable.
    for script in [
        r#"x=1; command unset x; echo "[${x:-gone}]""#,
        r#"x=1; builtin unset x; echo "[${x:-gone}]""#,
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), ("[1]\n", 0), "{script}: stderr={err}");
    }
}

/// What the rule costs on the loop-control words (task #473): a prefix-qualified
/// `break`/`continue`/`return` raises no in-process signal, because it never
/// reaches the keyword. bash column (bash 5.3.9, measured 2026-11-10): the loop
/// prints **nothing** (`break`/`continue` warn at rc 0) and `f` returns 3, so
/// `echo rc=$?` prints `rc=3`. fdshell answers the lookup at rc 1, runs both
/// iterations printing `after` twice, and ends the function at the failed
/// command's rc — `rc=1`. The shell rc is 0 in both columns.
#[test]
fn a_prefix_row_raises_no_loop_control() {
    // bash column: nothing at rc 0.
    for script in [
        "for i in 1 2; do command break; echo after; done",
        "for i in 1 2; do builtin break; echo after; done",
    ] {
        let (out, err, code) = run(script);
        assert_eq!(
            (out.as_str(), code),
            ("after\nafter\n", 0),
            "{script}: stderr={err}"
        );
    }
    // bash column: `rc=3\n` — bash's builtin returned from the function.
    for script in [
        "f() { command return 3; }; f; echo rc=$?",
        "f() { builtin return 3; }; f; echo rc=$?",
    ] {
        let (out, err, code) = run(script);
        assert_eq!(
            (out.as_str(), code),
            ("rc=1\n", 0),
            "{script}: stderr={err}"
        );
    }
}

// ---- `command -v` / `command -V`: the POSIX option word (task #692) ----
//
// The bash column is bash 5.3.20 on this host (measured 2026-12-06); each
// row below is re-verified against it. `command -v` answers through the
// name-lookup chain (function, keyword, dispatch table, `PATH`); the parse
// layer recognizes the option word on the word text, so a quoted spelling
// counts (bash parses options post-quote-removal — parity) while a word
// whose text arrives from an expansion does not (documented divergence).

#[test]
fn command_v_option_answers_dispatch_names() {
    // bash column: each name, rc 0 — parity.
    for name in ["echo", "test", "[", "printf", "pwd", "true", "help"] {
        let (out, err, code) = run(&format!("command -v {name}"));
        assert_eq!(
            (out.as_str(), code),
            (format!("{name}\n").as_str(), 0),
            "{name}: stderr={err}"
        );
    }
    // The in-process names have no arm in any lookup (the rule above this
    // file's name owns): bash answers its builtin, fdshell answers
    // not-found — the documented cost.
    let (out, err, code) = run("command -v cd");
    assert_eq!((out.as_str(), code), ("", 1), "stderr={err}");
}

#[test]
fn command_v_option_answers_keyword_function_and_path() {
    // bash: `if` rc 0 — parity.
    let (out, err, code) = run("command -v if");
    assert_eq!((out.as_str(), code), ("if\n", 0), "stderr={err}");
    // bash: `f` rc 0 — parity.
    let (out, err, code) = run("f(){ :; }; command -v f");
    assert_eq!((out.as_str(), code), ("f\n", 0), "stderr={err}");
    // bash: the resolved path rc 0 — parity, via the file's own harness.
    let (exe, _scratch) = make_external("vpath", "cmd_v_xyz", "#!/bin/sh\necho X\n");
    let dir = exe.parent().unwrap().to_str().unwrap();
    let (out, err, code) = run_with_path(&path_with(dir), "command -v cmd_v_xyz");
    assert_eq!(
        (out.as_str(), code),
        (format!("{}\n", exe.display()).as_str(), 0),
        "stderr={err}"
    );
    // The hash table is the same lookup (README "Command lookup table"): the
    // pin answers rc 0 with the same path.
    let (out, err, code) = run_with_path(
        &path_with(dir),
        "hash cmd_v_xyz > /dev/null; command -v cmd_v_xyz",
    );
    assert_eq!(
        (out.as_str(), code),
        (format!("{}\n", exe.display()).as_str(), 0),
        "stderr={err}"
    );
}

#[test]
fn command_v_option_is_silent_on_not_found() {
    // bash: no output rc 1 — parity, for one name and for many.
    let (out, err, code) = run("command -v definitely_not_a_cmd_xyz");
    assert_eq!((out.as_str(), code), ("", 1), "stderr={err}");
    let (out, err, code) = run("command -v nosuch1 nosuch2");
    assert_eq!((out.as_str(), code), ("", 1), "stderr={err}");
    let (out, err, code) = run("command -v \"\"");
    assert_eq!((out.as_str(), code), ("", 1), "stderr={err}");
}

#[test]
fn command_v_option_status_is_any_found_zero_none_one() {
    // bash prints one line per found name; the status is 0 if at least one
    // name was found, 1 if none — measured parity rows.
    let (out, err, code) = run("command -v echo definitely_not_a_cmd_xyz");
    assert_eq!((out.as_str(), code), ("echo\n", 0), "stderr={err}");
    let (out, err, code) = run("command -v definitely_not_a_cmd_xyz echo");
    assert_eq!((out.as_str(), code), ("echo\n", 0), "stderr={err}");
    // No operand at all: rc 0 in both shells.
    let (out, err, code) = run("command -v");
    assert_eq!((out.as_str(), code), ("", 0), "stderr={err}");
    let (out, err, code) = run("builtin command");
    assert_eq!((out.as_str(), code), ("", 0), "stderr={err}");
}

#[test]
fn command_v_option_prints_verbose_lines() {
    // bash's verbose lines, byte-for-byte — parity for the dispatch, keyword
    // and PATH classes.
    let (out, err, code) = run("command -V echo");
    assert_eq!(
        (out.as_str(), code),
        ("echo is a shell builtin\n", 0),
        "stderr={err}"
    );
    let (out, err, code) = run("command -V if");
    assert_eq!(
        (out.as_str(), code),
        ("if is a shell keyword\n", 0),
        "stderr={err}"
    );
    let (exe, _scratch) = make_external("vpathV", "cmd_v_xyz", "#!/bin/sh\necho X\n");
    let dir = exe.parent().unwrap().to_str().unwrap();
    let (out, err, code) = run_with_path(&path_with(dir), "command -V cmd_v_xyz");
    assert_eq!(
        (out.as_str(), code),
        (format!("cmd_v_xyz is {}\n", exe.display()).as_str(), 0),
        "stderr={err}"
    );
    // The function line is the accepted divergence: bash adds the body, the
    // single line is all fdshell prints (no body printer exists anywhere).
    let (out, err, code) = run("f(){ :; }; command -V f");
    assert_eq!(
        (out.as_str(), code),
        ("f is a shell function\n", 0),
        "stderr={err}"
    );
}

#[test]
fn command_v_option_reports_not_found_in_the_house_family() {
    // bash prints `command: NAME: not found` (its `line N:` field is the
    // script-runner prefix, kept out of house reports); the rc matches.
    let (out, err, code) = run("command -V definitely_not_a_cmd_xyz");
    assert_eq!(
        (out.as_str(), err.as_str(), code),
        ("", "command: definitely_not_a_cmd_xyz: not found\n", 1)
    );
    // One line per name, status by the any-found rule.
    let (out, err, code) = run("command -V nosuch1 nosuch2");
    assert_eq!(
        (out.as_str(), err.as_str(), code),
        (
            "",
            "command: nosuch1: not found\ncommand: nosuch2: not found\n",
            1
        ),
        "stderr={err}"
    );
    let (out, err, code) = run("command -V echo nosuch");
    assert_eq!(
        (out.as_str(), err.as_str(), code),
        (
            "echo is a shell builtin\n",
            "command: nosuch: not found\n",
            0
        )
    );
}

#[test]
fn the_option_word_is_judged_on_the_word_text() {
    // Quoted spellings: the word text is the option, and bash parses options
    // post-quote-removal — parity.
    let (out, err, code) = run("command \"-v\" echo");
    assert_eq!((out.as_str(), code), ("echo\n", 0), "stderr={err}");
    let (out, err, code) = run("command '-V' echo");
    assert_eq!(
        (out.as_str(), code),
        ("echo is a shell builtin\n", 0),
        "stderr={err}"
    );
    // An expansion never reaches the parse layer, so the word is the command
    // name here (the divergence documented in README; bash answers `echo`
    // rc 0).
    let (_out, err, code) = run("v=-v; command $v echo");
    assert_eq!(code, 1);
    assert!(err.contains("\"-v\" not found"), "stderr={err}");
    // An option word in any later position is a name: `echo -v` runs, and
    // echo prints the word (bash parity).
    let (out, err, code) = run("command echo -v");
    assert_eq!((out.as_str(), code), ("-v\n", 0), "stderr={err}");
}

#[test]
fn command_v_option_keeps_the_prefix_surfaces() {
    // `NAME=value` scopes to the command (POSIX 2.9.1) — parity.
    let (out, err, code) = run("VAR=x command -v echo");
    assert_eq!((out.as_str(), code), ("echo\n", 0), "stderr={err}");
    // `builtin command -v` answers the same way — parity — and `builtin
    // command NAME` now runs the name through the builtins table (`hi` is
    // bash's answer, measured; the flip is this task's).
    let (out, err, code) = run("builtin command -v echo");
    assert_eq!((out.as_str(), code), ("echo\n", 0), "stderr={err}");
    let (out, err, code) = run("builtin command echo hi");
    assert_eq!((out.as_str(), code), ("hi\n", 0), "stderr={err}");
    // Joining the dispatch table flips `type command` to bash's answer.
    let (out, err, code) = run("type command");
    assert_eq!(
        (out.as_str(), code),
        ("command is a shell builtin\n", 0),
        "stderr={err}"
    );
}

#[test]
fn command_v_option_through_the_launch_path() {
    // Redirections keep working (bash writes the file — parity).
    let (exe, scratch) = make_external("vredir", "x", "#!/bin/sh\necho X\n");
    let _ = exe;
    let path = scratch.join("f");
    let (out, err, code) = run(&format!("command -v echo >{}", path.display()));
    assert_eq!((out.as_str(), code), ("", 0), "stderr={err}");
    assert_eq!(std::fs::read(&path).unwrap(), b"echo\n");
    // Pipelines too: the answer is one line, rc 0.
    let (out, err, code) = run("command -v echo | cat");
    assert_eq!((out.as_str(), code), ("echo\n", 0), "stderr={err}");
}

#[test]
fn command_v_option_does_not_answer_aliases() {
    // bash column: no output rc 1 — parity. Interactive bash answers
    // `alias ll='echo'` (pty-measured); fdshell's chain has no alias arm —
    // the divergence README's option line owns, with the alias-expansion
    // rule ([Aliases](README.md#aliases)) pointing here.
    let (out, err, code) = run("alias ll=echo; command -v ll");
    assert_eq!((out.as_str(), code), ("", 1), "stderr={err}");
}

// ---- `command -p`: the system default path (task #704) ----
//
// The bash column is bash 5.3.20 on this host, measured 2026-12-15. `-p` searches
// `confstr(_CS_PATH)` — the system default path, **not** `$PATH` — and bypasses
// the hash table; builtins still run as builtins, and a name no entry holds is
// bash's runtime line at its status 127.

#[test]
fn command_p_searches_the_default_path_not_path() {
    // bash: `STD` rc 0 — the default path holds `sh` on this host and in the nix
    // sandbox, so the row pins the program's own output, never a host path.
    let (out, err, code) = run("command -p sh -c 'printf STD'");
    assert_eq!((out.as_str(), code), ("STD", 0), "stderr={err}");
    // The arm-set divergence stands: fdshell answers `ls` as a builtin where
    // bash's `-p` runs the file (the same row `command_prefers_builtin_over_path_shadow`
    // owns for the option-less shape).
    let (_out, err, code) = run("command -p ls");
    assert_eq!(code, 1, "stderr={err}");
    // A word carrying `/` is the program itself; a directory opens and its exec
    // fails, which is the shell's own exec-arm failure at rc 1 where bash prints
    // `Is a directory` at 126 (the divergence the arm names).
    let (_exe, scratch) = make_external("stdpathdir", "cmd_p_dir", "#!/bin/sh\nexit 0\n");
    let (_out, err, code) = run(&format!("command -p {}", scratch.0.display()));
    assert_eq!(code, 1, "stderr={err}");
}

#[test]
fn command_p_miss_is_bashs_line_at_127() {
    // bash: `NAME: command not found` rc 127 — parity, minus the `line N:` field
    // the house rule drops. An empty name is the same row (bash measures it).
    let (out, err, code) = run("command -p fdshell_absent_704");
    assert_eq!(
        (out.as_str(), err.as_str(), code),
        ("", "fdshell_absent_704: command not found\n", 127)
    );
    let (out, err, code) = run("command -p ''");
    assert_eq!(
        (out.as_str(), err.as_str(), code),
        ("", ": command not found\n", 127)
    );
}

#[test]
fn command_p_bypasses_the_hash_table() {
    // bash: `myname: command not found` rc 127 — its `CMD_STDPATH` skips the
    // hash search (measured), and fdshell's search consults no table entry.
    let (exe, _scratch) = make_external("stdpath", "cmd_p_xyz", "#!/bin/sh\necho P\n");
    let (out, err, code) = run_with_path(
        &path_with(exe.parent().unwrap().to_str().unwrap()),
        "hash cmd_p_xyz > /dev/null; command -p cmd_p_xyz",
    );
    assert_eq!(
        (out.as_str(), err.as_str(), code),
        ("", "cmd_p_xyz: command not found\n", 127)
    );
    // The same pin *is* consulted by the `-v` report (the table is the lookup
    // there), which is the pair that proves the bypass.
    let (out, err, code) = run_with_path(
        &path_with(exe.parent().unwrap().to_str().unwrap()),
        "hash cmd_p_xyz > /dev/null; command -v cmd_p_xyz",
    );
    assert_eq!(
        (out.as_str(), code),
        (format!("{}\n", exe.display()).as_str(), 0),
        "stderr={err}"
    );
}

#[test]
fn command_p_keeps_the_report_letters_and_the_empty_run() {
    // bash: the report answers, rc 0 — the `-v`/`-V` letters win over `-p`.
    let (out, err, code) = run("command -pv echo");
    assert_eq!((out.as_str(), code), ("echo\n", 0), "stderr={err}");
    let (out, err, code) = run("command -pV echo");
    assert_eq!(
        (out.as_str(), code),
        ("echo is a shell builtin\n", 0),
        "stderr={err}"
    );
    // bash: nothing at rc 0 for a bare `-p`, and `--` ends the options with `-p`
    // still applying to the name behind it (measured).
    let (out, err, code) = run("command -p");
    assert_eq!((out.as_str(), code), ("", 0), "stderr={err}");
    let (out, err, code) = run("command -p -- echo hi");
    assert_eq!((out.as_str(), code), ("hi\n", 0), "stderr={err}");
}

#[test]
fn command_p_under_strict_bans_the_absolute_entries() {
    // Strict bans the default path's absolute entries the moment the loop
    // reaches them: the strict violation's report at rc 1 (bash has no `strict`
    // option, so this row is fdshell's own rule).
    let (out, err, code) = run("shopt -s strict; command -p sh");
    assert_eq!((out.as_str(), code), ("", 1), "stderr={err}");
    assert!(
        err.contains("strict mode forbids absolute paths"),
        "stderr={err}"
    );
}

// ---- the option-word grammar (task #694): clusters, `--`, the invalid option ----
//
// The rows below are bash 5.3.20 on this host, measured 2026-12-07. The grammar
// is said once (`src/optparse.rs`) and the accepted letters, the message's name
// and the usage line are this surface's data, so the pair of lines bash prints
// for a rejected letter is byte-for-byte bash's, minus the `line N:` field the
// house rule drops — and the script keeps running.

#[test]
fn an_option_cluster_is_read_letter_by_letter() {
    // bash answers the `-v` report for `-pv` and `-vp` alike, rc 0 — parity.
    for script in ["command -pv echo", "command -vp echo", "command -pVv echo"] {
        let (out, err, code) = run(script);
        assert_eq!(
            (out.as_str(), code),
            ("echo\n", 0),
            "{script}: stderr={err}"
        );
    }
    // `-p` runs the operand through the builtins table first, exactly as the
    // option-less shape does (its default-path search is the row below).
    let (out, err, code) = run("command -p echo hi");
    assert_eq!((out.as_str(), code), ("hi\n", 0), "stderr={err}");
    // A cluster carrying a letter the set does not have is the usage error; the
    // message names the letter, not the word (bash's shape, measured).
    let (out, err, code) = run("command -px echo");
    assert_eq!(
        (out.as_str(), err.as_str(), code),
        (
            "",
            "command: -x: invalid option\ncommand: usage: command [-pVv] command [arg ...]\n",
            2
        )
    );
}

#[test]
fn the_terminator_ends_the_options() {
    // bash runs the name behind `--`, rc 0 — parity (`echo` with no operand
    // prints nothing, so the row uses an operand).
    let (out, err, code) = run("command -- echo hi");
    assert_eq!((out.as_str(), code), ("hi\n", 0), "stderr={err}");
    // With the options ended, an option-shaped word is an operand: bash runs
    // `-v`, finds no such command, rc 127. fdshell's answer is the house report
    // of the prefix layer's own divergence (rc 1, `command_unknown_name_falls_through_to_path`).
    let (out, err, code) = run("command -- -v echo");
    assert_eq!((out.as_str(), code), ("", 1), "stderr={err}");
    assert!(err.contains("is not a shell builtin"), "stderr={err}");
}

#[test]
fn an_invalid_option_is_bashs_pair_and_the_script_continues() {
    // bash: its pair of lines at rc 2 for the failing command, and the next
    // command runs — parity, with the house no-`line N:`-field rule on the first
    // line, part of the entry
    //
    // LESSONS: "A name rule has two layers: the parse keywords judge the word as written, the runtime builtins judge the operand"
    let (out, err, code) = run("command -x echo; echo after");
    assert_eq!(
        (out.as_str(), err.as_str(), code),
        (
            "after\n",
            "command: -x: invalid option\ncommand: usage: command [-pVv] command [arg ...]\n",
            0
        )
    );
    // On its own the row is the pair and rc 2, exactly as bash measures it.
    let (out, err, code) = run("command -x echo");
    assert_eq!(
        (out.as_str(), err.as_str(), code),
        (
            "",
            "command: -x: invalid option\ncommand: usage: command [-pVv] command [arg ...]\n",
            2
        )
    );
}

#[test]
fn the_name_and_its_operands_reach_the_table_as_two_lists() {
    // The option-less shape hands the table the name and the operands *behind* it,
    // in both spellings — a table builtin that reads the words as written (`test`,
    // the raw-word layer) feels the slice start after the name. Both rows are bash
    // parity, measured 2026-12-07.
    let (out, err, code) = run("builtin command test -n hi; echo rc=$?");
    assert_eq!((out.as_str(), code), ("rc=0\n", 0), "stderr={err}");
    let (out, err, code) = run("builtin command test -z hi; echo rc=$?");
    assert_eq!((out.as_str(), code), ("rc=1\n", 0), "stderr={err}");
    // With one option word in front, the same slices start after *it*: bash runs
    // `echo` through the search (its `-p` is the default-path rule, README's).
    let (out, err, code) = run("builtin command -p test -n hi; echo rc=$?");
    assert_eq!((out.as_str(), code), ("rc=0\n", 0), "stderr={err}");
    let (out, err, code) = run("builtin command -p test -z hi; echo rc=$?");
    assert_eq!((out.as_str(), code), ("rc=1\n", 0), "stderr={err}");
    // And the as-written list is the one `explain` reads (fdshell's own builtin, so
    // the row has no bash column): one operand, so the name answers with its
    // provenance — a slice starting at the name itself would be a second operand
    // and the one-argument rule.
    let (out, err, code) = run("builtin command explain x; echo rc=$?");
    assert_eq!(
        (out.as_str(), code),
        ("x is unset\nrc=0\n", 0),
        "stderr={err}"
    );
    let (out, err, code) = run("builtin command -p explain x; echo rc=$?");
    assert_eq!(
        (out.as_str(), code),
        ("x is unset\nrc=0\n", 0),
        "stderr={err}"
    );
}

// ---- `--help` long documentation (task #779): stdout, rc 2, script runs on ----

const COMMAND_HELP: &str = "command: command [-pVv] command [arg ...]\n    Execute a simple command or display information about commands.\n    \n    Runs COMMAND with ARGS suppressing  shell function lookup, or display\n    information about the specified COMMANDs.  Can be used to invoke commands\n    on disk when a function with the same name exists.\n    \n    Options:\n      -p    use a default value for PATH that is guaranteed to find all of\n            the standard utilities\n      -v    print a single word indicating the command or filename that\n            invokes COMMAND\n      -V    print a more verbose description of each COMMAND\n    \n    Exit Status:\n    Returns exit status of COMMAND, or failure if COMMAND is not found.\n";

#[test]
fn help_prints_bashs_long_documentation() {
    let (out, err, code) = run("command --help");
    assert_eq!((out.as_str(), err.as_str(), code), (COMMAND_HELP, "", 2));
    let (out, err, code) = run("command --help; echo rc=$?");
    assert_eq!(
        (out.as_str(), err.as_str(), code),
        (format!("{COMMAND_HELP}rc=2\n").as_str(), "", 0)
    );
    // After an accepted option word, and on the as-written spelling.
    for script in [
        "command -p --help",
        "command '--help'",
        r#"command --he"lp""#,
    ] {
        let (out, err, code) = run(script);
        assert_eq!(
            (out.as_str(), err.as_str(), code),
            (COMMAND_HELP, "", 2),
            "{script}"
        );
    }
    // A rejected letter before it wins, and `-h` is not a help word.
    let (out, err, code) = run("command -x --help");
    assert_eq!(
        (out.as_str(), err.as_str(), code),
        (
            "",
            "command: -x: invalid option\ncommand: usage: command [-pVv] command [arg ...]\n",
            2
        )
    );
    let (_out, err, code) = run("command -h");
    assert_eq!(code, 2, "stderr={err:?}");
    assert!(
        err.contains("command: -h: invalid option"),
        "stderr={err:?}"
    );
    // After `--` and after a data word, `--help` is an operand, not help.
    let (out, err, code) = run("command echo --help");
    assert_eq!((out.as_str(), code), ("--help\n", 0), "stderr={err}");
    let (out, _err, code) = run("command -- --help; echo rc=$?");
    assert_eq!((out.as_str(), code), ("rc=1\n", 0));
    // A full destination keeps rc 2 and prints nothing on stderr.
    let (out, err, code) = run("command --help >/dev/full; echo rc=$?");
    assert_eq!((out.as_str(), err.as_str(), code), ("rc=2\n", "", 0));
}
