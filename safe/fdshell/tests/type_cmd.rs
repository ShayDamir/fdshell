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

#[test]
fn the_letters_beyond_t_and_a_are_recognized() {
    // `-f` is parity here by measurement. `-p` and `-P` are recognized and answered
    // by the same chain, and their bash meanings (the PATH-only report, the
    // no-alias/no-function rule) are task #704's — the divergence each row notes.
    let (out, err, code) = run("type -f echo");
    assert_eq!(
        (out.as_str(), code),
        ("echo is a shell builtin\n", 0),
        "stderr={err}"
    );
    // bash: silence at rc 0 (its `-p` reports only the command-lookup result).
    let (out, err, code) = run("type -p echo");
    assert_eq!(
        (out.as_str(), code),
        ("echo is a shell builtin\n", 0),
        "stderr={err}"
    );
    // bash: the resolved path (its `-P` forces the path lookup).
    let (out, err, code) = run("type -P echo");
    assert_eq!(
        (out.as_str(), code),
        ("echo is a shell builtin\n", 0),
        "stderr={err}"
    );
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
