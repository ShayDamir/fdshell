#![allow(clippy::unwrap_used)]

use std::process::{Command, Stdio};
use std::str;

const BIN: &str = env!("CARGO_BIN_EXE_fdshell");

fn run(script: &str) -> (String, String, i32) {
    run_with_path(&std::env::var("PATH").unwrap_or_default(), script)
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

/// The ambient `PATH` with `dir` in front, so a file row names a program only that
/// directory holds.
fn path_with(dir: &str) -> String {
    format!("{dir}:{}", std::env::var("PATH").unwrap_or_default())
}

/// Write an executable `#!/bin/sh` script named `name` in a fresh temp dir, so a
/// file row names something no builtin table holds.
fn make_external(tag: &str, name: &str, body: &str) -> (std::path::PathBuf, testutil::Scratch) {
    let guard = testutil::scratch(&format!("type-cmd-{tag}"));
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
fn type_reports_builtins_and_keywords() {
    let (out, _err, code) = run("builtin type echo");
    assert_eq!(code, 0, "stdout={out:?}");
    assert!(out.contains("echo is a shell builtin"), "stdout={out:?}");
    let (out, _err, code) = run("builtin type if");
    assert_eq!(code, 0);
    assert!(out.contains("if is a shell keyword"), "stdout={out:?}");
}

#[test]
fn type_is_a_builtin_itself() {
    let (out, err, code) = run("type type");
    assert_eq!(code, 0, "stderr={err:?}");
    assert!(out.contains("type is a shell builtin"), "stdout={out:?}");
}

#[test]
fn type_reports_external_with_path() {
    let (out, _err, code) = run("builtin type sh");
    assert_eq!(code, 0);
    assert!(out.contains("sh is /"), "stdout={out:?}");
}

#[test]
fn type_reports_function_and_alias() {
    let (out, _err, code) = run(r#"f() { true; }; alias ab="echo hi"; type f ab"#);
    assert_eq!(code, 0, "stdout={out:?}");
    assert!(out.contains("f is a shell function"), "stdout={out:?}");
    assert!(out.contains("ab is aliased to 'echo hi'"), "stdout={out:?}");
}

#[test]
fn type_reports_fd_variable() {
    let (out, _err, code) = run("builtin type CWD");
    assert_eq!(code, 0, "stdout={out:?}");
    assert!(out.contains("CWD is an fd variable"), "stdout={out:?}");
}

#[test]
fn type_missing_name_fails() {
    let (out, err, code) = run("builtin type definitely_not_a_cmd_xyz");
    assert_eq!(code, 1, "stdout={out:?} stderr={err:?}");
    assert!(
        err.contains("definitely_not_a_cmd_xyz: not found"),
        "stderr={err:?}"
    );
}

#[test]
fn type_missing_name_mixed_with_found() {
    let (out, _err, code) = run("builtin type echo definitely_not_a_cmd_xyz");
    assert_eq!(code, 1);
    assert!(out.contains("echo is a shell builtin"), "stdout={out:?}");
}

// ---- the option words (task #694): `-t`, `-a`, clusters, `--`, the invalid option ----
//
// The bash column is bash 5.3.20 on this host, measured 2026-12-07, and the rows
// below are parity unless the comment says otherwise. The grammar is said once
// (`src/optparse.rs`); the letters, the message's name and the usage line are this
// surface's data, and the renderers are the two the option words choose.

#[test]
fn t_option_prints_bashs_one_word_per_class() {
    // bash: `builtin`, `keyword`, `file`, `function` — parity, one word per name.
    let (out, err, code) = run("type -t echo");
    assert_eq!((out.as_str(), code), ("builtin\n", 0), "stderr={err}");
    let (out, err, code) = run("type -t if");
    assert_eq!((out.as_str(), code), ("keyword\n", 0), "stderr={err}");
    let (out, err, code) = run("type -t sh");
    assert_eq!((out.as_str(), code), ("file\n", 0), "stderr={err}");
    let (out, err, code) = run("f(){ :; }; type -t f");
    assert_eq!((out.as_str(), code), ("function\n", 0), "stderr={err}");
    // A miss is silence and the status says it (bash measures both).
    let (out, err, code) = run("type -t definitely_not_a_cmd_xyz");
    assert_eq!((out.as_str(), code), ("", 1), "stderr={err}");
    let (out, err, code) = run("type -t echo definitely_not_a_cmd_xyz");
    assert_eq!((out.as_str(), code), ("builtin\n", 1), "stderr={err}");
}

#[test]
fn a_option_answers_every_arm_of_the_set() {
    // bash answers each arm of the chain separately, so `echo` is answered twice —
    // parity, one line per arm.
    let (out, err, code) = run("type -a echo");
    assert!(out.contains("echo is a shell builtin"), "stdout={out:?}");
    assert!(out.contains("echo is /"), "stdout={out:?}");
    assert_eq!((out.lines().count(), code), (2, 0), "stderr={err}");
    // The `-t` words, one per arm that answers: parity on both lines.
    let (out, err, code) = run("type -at echo");
    assert_eq!((out.as_str(), code), ("builtin\nfile\n", 0), "stderr={err}");
    // A `PATH` arm answers once per name here, where bash lists every match it
    // finds (one line vs its two) — the accepted divergence of the chain.
    let (out, err, code) = run("type -a sh");
    assert!(out.starts_with("sh is /"), "stdout={out:?}");
    assert_eq!((out.lines().count(), code), (1, 0), "stderr={err}");
    // A function keeps the single line: no body printer exists anywhere, the
    // divergence named by the entry
    //
    // LESSONS: "The shared lookup chain takes its arm set as data; each surface keeps its own wording, status rule and divergences"
    //
    let (out, err, code) = run("f(){ :; }; type -a f");
    assert_eq!(
        (out.as_str(), code),
        ("f is a shell function\n", 0),
        "stderr={err}"
    );
}

#[test]
fn clusters_the_terminator_and_the_spelling_layer() {
    // A cluster is read letter by letter in any order, and separate option words
    // work the same way — parity on all three spellings.
    for script in ["type -at echo", "type -ta echo", "type -a -t echo"] {
        let (out, err, code) = run(script);
        assert_eq!(
            (out.as_str(), code),
            ("builtin\nfile\n", 0),
            "{script}: stderr={err}"
        );
    }
    // `--` ends the options and is consumed: the name behind it is the name.
    let (out, err, code) = run("type -t -- echo");
    assert_eq!((out.as_str(), code), ("builtin\n", 0), "stderr={err}");
    // After `--` an option-shaped word is a name, so bash reports it and answers
    // the rest (parity, house report shape: no `line N:` field).
    let (out, err, code) = run("type -- -t echo");
    assert_eq!(
        (out.as_str(), err.as_str(), code),
        ("echo is a shell builtin\n", "type: -t: not found\n", 1)
    );
    // Options stop at the first operand (the `unset a -f` precedent).
    let (out, err, code) = run("type echo -t");
    assert_eq!(
        (out.as_str(), err.as_str(), code),
        ("echo is a shell builtin\n", "type: -t: not found\n", 1)
    );
    // The spelling layer of the entry
    //
    // LESSONS: "A name rule has two layers: the parse keywords judge the word as written, the runtime builtins judge the operand"
    //
    // : this surface judges the expanded word, so the expansion IS the option (bash
    // agrees) — and a quoted spelling is the same word after quote removal.
    let (out, err, code) = run("n=-t; type $n echo");
    assert_eq!((out.as_str(), code), ("builtin\n", 0), "stderr={err}");
    let (out, err, code) = run("type '-t' echo");
    assert_eq!((out.as_str(), code), ("builtin\n", 0), "stderr={err}");
}

#[test]
fn an_invalid_option_is_bashs_pair_and_the_script_continues() {
    // bash: its pair of lines at rc 2, and the next command runs — parity, with
    // the house no-`line N:`-field rule on the first line.
    let (out, err, code) = run("type -x echo; echo after");
    assert_eq!(
        (out.as_str(), err.as_str(), code),
        (
            "after\n",
            "type: -x: invalid option\ntype: usage: type [-afptP] name [name ...]\n",
            0
        )
    );
    let (out, err, code) = run("type -x echo");
    assert_eq!(
        (out.as_str(), err.as_str(), code),
        (
            "",
            "type: -x: invalid option\ntype: usage: type [-afptP] name [name ...]\n",
            2
        )
    );
}

// ---- the letters beyond `-t` and `-a`: their meanings (task #704) ----
//
// The bash column is bash 5.3.20 on this host, measured 2026-12-15. `-f` skips
// the function arm alone (bash's `CDESC_NOFUNCS`), `-p` answers the path arm only
// and stays silent for a miss, `-P` forces the `$PATH` + hash lookup, and `t`/`p`/`P`
// overwrite one another so the **last** exclusive letter of a cluster decides.
// The file rows use an external name: fdshell answers `ls` as a builtin, so a
// builtin name cannot tell `-f`'s arm set from the chain's order.

#[test]
fn the_f_letter_skips_the_function_arm_alone() {
    // bash: the function's miss is its report at rc 1 — parity, with the house
    // no-`line N:`-field rule on the report.
    let (out, err, code) = run("f(){ :; }; type -f f");
    assert_eq!(
        (out.as_str(), err.as_str(), code),
        ("", "type: f: not found\n", 1)
    );
    // bash: the keyword and the builtin still answer — parity, `-f` drops the
    // function arm and nothing else.
    let (out, err, code) = run("type -f if");
    assert_eq!(
        (out.as_str(), code),
        ("if is a shell keyword\n", 0),
        "stderr={err}"
    );
    let (out, err, code) = run("type -f echo");
    assert_eq!(
        (out.as_str(), code),
        ("echo is a shell builtin\n", 0),
        "stderr={err}"
    );
    // bash: the alias answers too when `expand_aliases` is on — parity.
    let (out, err, code) = run("shopt -s expand_aliases; alias al=ls; type -f al");
    assert!(
        out.contains("al is aliased to"),
        "stdout={out:?} stderr={err}"
    );
    assert_eq!(code, 0, "stderr={err}");
}

#[test]
fn the_p_and_p_letters_answer_the_path_only() {
    let (exe, _scratch) = make_external("pP", "type_ext_704", "#!/bin/sh\nexit 0\n");
    let dir = exe.parent().unwrap().to_str().unwrap();
    let path = format!("{}\n", exe.display());
    // bash: the resolved path answers for both letters — parity.
    let (out, err, code) = run_with_path(&path_with(dir), "type -p type_ext_704");
    assert_eq!((out.as_str(), code), (path.as_str(), 0), "stderr={err}");
    let (out, err, code) = run_with_path(&path_with(dir), "type -P type_ext_704");
    assert_eq!((out.as_str(), code), (path.as_str(), 0), "stderr={err}");
    // bash: silence for a function under `-p` (the table arms answer nothing) and
    // for the same function under `-P` at rc 1 (the table arms are not answered).
    let (out, err, code) = run("f(){ :; }; type -p f");
    assert_eq!((out.as_str(), code), ("", 0), "stderr={err}");
    let (out, err, code) = run("f(){ :; }; type -P f");
    assert_eq!((out.as_str(), code), ("", 1), "stderr={err}");
    let (out, err, code) = run("type -p nosuch704");
    assert_eq!((out.as_str(), code), ("", 1), "stderr={err}");
    let (out, err, code) = run("type -P nosuch704");
    assert_eq!((out.as_str(), code), ("", 1), "stderr={err}");
    // bash: the same miss is reported for the plain shape and silent for both
    // path shapes — the three shapes answer differently by design.
    let (out, err, code) = run("type -f nosuch704");
    assert_eq!(
        (out.as_str(), err.as_str(), code),
        ("", "type: nosuch704: not found\n", 1)
    );
    // bash: `-a` lists every `PATH` match; fdshell's `PATH` arm answers once, the
    // standing divergence of the chain (the entry names it).
    let (out, err, code) = run_with_path(&path_with(dir), "type -aP type_ext_704");
    assert_eq!((out.lines().count(), code), (1, 0), "stderr={err}");
}

#[test]
fn the_exclusive_letters_are_overwritten_by_the_last_one() {
    let (exe, _scratch) = make_external("cluster", "type_ext_704", "#!/bin/sh\nexit 0\n");
    let dir = exe.parent().unwrap().to_str().unwrap();
    let resolved = format!("{}/type_ext_704\n", dir);
    // bash: `P` last answers the path and `t` last answers the word — the
    // cluster's last exclusive letter decides, on both spellings.
    let (out, err, code) = run_with_path(&path_with(dir), "type -Pt type_ext_704");
    assert_eq!((out.as_str(), code), ("file\n", 0), "stderr={err}");
    let (out, err, code) = run_with_path(&path_with(dir), "type -tP type_ext_704");
    assert_eq!((out.as_str(), code), (resolved.as_str(), 0), "stderr={err}");
    // `f` is additive over the pair: `-fP` and `-Pf` both force the path lookup.
    let (out, err, code) = run_with_path(&path_with(dir), "type -fP type_ext_704");
    assert_eq!((out.as_str(), code), (resolved.as_str(), 0), "stderr={err}");
    let (out, err, code) = run_with_path(&path_with(dir), "type -Pf type_ext_704");
    assert_eq!((out.as_str(), code), (resolved.as_str(), 0), "stderr={err}");
    // A lone letter with no name answers nothing at rc 0 (bash measures all three).
    for letter in ["-f", "-p", "-P"] {
        let (out, err, code) = run(&format!("type {letter}"));
        assert_eq!((out.as_str(), code), ("", 0), "{letter}: stderr={err}");
    }
}

#[test]
fn a_lone_dash_is_data_and_the_options_need_a_name() {
    // A lone `-` is data, and a name with no answer is the house report at rc 1 —
    // parity with bash (the house line has no `line N:` field).
    let (out, err, code) = run("type -");
    assert_eq!(
        (out.as_str(), err.as_str(), code),
        ("", "type: -: not found\n", 1)
    );
    // Options with no name at all: bash answers silence at rc 0 — parity. The
    // house usage error stays where there are no options either (the row the unit
    // pin `no_argument_is_usage_error` owns), so `type --` is the divergence.
    let (out, err, code) = run("type -t");
    assert_eq!((out.as_str(), code), ("", 0), "stderr={err}");
    let (out, err, code) = run("type --");
    assert_eq!((out.as_str(), code), ("", 1), "stderr={err}");
    assert!(err.contains("missing argument"), "stderr={err}");
}

// ---- `--help` long documentation (task #779): stdout, rc 2, script runs on ----

const TYPE_HELP: &str = "type: type [-afptP] name [name ...]\n    Display information about command type.\n    \n    For each NAME, indicate how it would be interpreted if used as a\n    command name.\n    \n    Options:\n      -a\tdisplay all locations containing an executable named NAME;\n    \t\tincludes aliases, builtins, and functions, if and only if\n    \t\tthe `-p' option is not also used\n      -f\tsuppress shell function lookup\n      -P\tforce a PATH search for each NAME, even if it is an alias,\n    \t\tbuiltin, or function, and returns the name of the disk file\n    \t\tthat would be executed\n      -p\treturns either the name of the disk file that would be executed,\n    \t\tor nothing if `type -t NAME' would not return `file'\n      -t\toutput a single word which is one of `alias', `keyword',\n    \t\t`function', `builtin', `file' or `', if NAME is an alias,\n    \t\tshell reserved word, shell function, shell builtin, disk file,\n    \t\tor not found, respectively\n    \n    Arguments:\n      NAME\tCommand name to be interpreted.\n    \n    Exit Status:\n    Returns success if all of the NAMEs are found; fails if any are not found.\n";

#[test]
fn help_prints_bashs_long_documentation() {
    let (out, err, code) = run("type --help");
    assert_eq!((out.as_str(), err.as_str(), code), (TYPE_HELP, "", 2));
    let (out, err, code) = run("type --help; echo rc=$?");
    assert_eq!(
        (out.as_str(), err.as_str(), code),
        (format!("{TYPE_HELP}rc=2\n").as_str(), "", 0)
    );
    // After an accepted flag, and on the expanded spelling.
    for script in ["type -a --help", r#"type --he"lp""#] {
        let (out, err, code) = run(script);
        assert_eq!(
            (out.as_str(), err.as_str(), code),
            (TYPE_HELP, "", 2),
            "{script}"
        );
    }
    // A rejected letter before it wins, and `-h` is not a help word.
    let (out, err, code) = run("type -x --help");
    assert_eq!(
        (out.as_str(), err.as_str(), code),
        (
            "",
            "type: -x: invalid option\ntype: usage: type [-afptP] name [name ...]\n",
            2
        )
    );
    let (_out, err, code) = run("type -h");
    assert_eq!(code, 2, "stderr={err:?}");
    assert!(err.contains("type: -h: invalid option"), "stderr={err:?}");
    // After `--`, `--help` is a name.
    let (out, err, code) = run("type -- --help");
    assert_eq!(
        (out.as_str(), err.as_str(), code),
        ("", "type: --help: not found\n", 1)
    );
    // A full destination keeps rc 2 and prints nothing on stderr.
    let (out, err, code) = run("type --help >/dev/full; echo rc=$?");
    assert_eq!((out.as_str(), err.as_str(), code), ("rc=2\n", "", 0));
}
