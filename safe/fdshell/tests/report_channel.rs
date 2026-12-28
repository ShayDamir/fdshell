#![allow(clippy::unwrap_used)]

use std::process::Command;
use std::str;

const BIN: &str = env!("CARGO_BIN_EXE_fdshell");
const INJECTOR: &str = env!("REPORT_INJECTOR_PATH");

fn run(script: &str) -> (String, String, i32) {
    let output = Command::new(BIN)
        .args(["-c", script])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .output()
        .unwrap();
    (
        str::from_utf8(&output.stdout).unwrap().to_string(),
        str::from_utf8(&output.stderr).unwrap().to_string(),
        output.status.code().unwrap_or(-1),
    )
}

fn inject(tag: &str, name: &str, value: &str) -> String {
    format!("\"{INJECTOR}\" \"{tag}\" {name} {value}")
}

/// A `:=` injection from a plain-launch binary no longer writes a shell
/// variable (task #842): the report travels on a dedicated socketpair
/// the exec'd program never sees.
#[test]
fn an_injected_assign_does_not_land() {
    let script = format!(
        "{}; builtin echo \"INJECTED=[$INJECTED]\"",
        inject(":=", "INJECTED", "pwned")
    );
    let (out, err, code) = run(&script);
    assert_eq!(code, 0, "stderr={err:?}");
    assert!(
        out.contains("inject-attempted"),
        "the injector ran and attempted: {out:?}"
    );
    assert_eq!(out, "inject-attempted := INJECTED\nINJECTED=[]\n");
}

/// A `PATH` injection from a plain-launch binary no longer hijacks the
/// next command's resolution.
#[test]
fn an_injected_path_does_not_hijack() {
    let script = format!("{}; builtin echo ok", inject(":=", "PATH", "/tmp/evil"));
    let (out, err, code) = run(&script);
    assert_eq!(code, 0, "stderr={err:?}");
    assert!(
        out.contains("inject-attempted"),
        "the injector ran and attempted: {out:?}"
    );
    assert_eq!(out, "inject-attempted := PATH\nok\n");
}

/// A `$_` injection from a plain-launch binary no longer overwrites the
/// last argument: the injector's own last word (`dummy`) still answers,
/// not the word it injected (`injected-word`).
#[test]
fn an_injected_last_arg_does_not_land() {
    let script = format!("\"{INJECTOR}\" '$_' _ injected-word dummy; builtin echo \"[$_]\"");
    let (out, err, code) = run(&script);
    assert_eq!(code, 0, "stderr={err:?}");
    assert!(
        out.contains("inject-attempted"),
        "the injector ran and attempted: {out:?}"
    );
    assert_eq!(out, "inject-attempted $_ _\n[dummy]\n");
}

/// The shell's own `:=` report still lands: a plain-launch child's
/// expansion write survives into the next command.
#[test]
fn a_legitimate_assign_still_lands() {
    let (out, err, code) = run("unset x; builtin echo \"${x:=hello}\"; builtin echo \"x=[$x]\"");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "hello\nx=[hello]\n");
}

/// The shell's own `$_` report still lands.
#[test]
fn a_legitimate_last_arg_still_lands() {
    let (out, err, code) = run("true a b; builtin echo \"[$_]\"");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[b]\n");
}

/// A `:=` write on a command carrying captures still lands: the report
/// socket is dedicated, so the capture stream cannot steal the reports.
#[test]
fn a_legitimate_assign_lands_alongside_a_capture() {
    let script = "unset x; builtin pipe %rd>%r %wr>%w \"${x:=d}\"; builtin echo \"x=[$x]\"";
    let (out, err, code) = run(script);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "x=[d]\n");
}

/// The capture hand-off itself still works: the `builtin pipe` row the
/// capture tests pin, unchanged.
#[test]
fn a_capture_still_lands() {
    let (out, err, code) = run("builtin pipe %rd>%r %wr>%w; builtin echo \"r=[$?]\"");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "r=[0]\n");
}

/// A pidvar job's `:=` write lands when `waitpid` reaps it: the report
/// channel rides in the job table until the reap drains it.
#[test]
fn a_pidvar_assign_lands_on_wait() {
    let (out, err, code) =
        run("unset x; builtin true \"${x:=d}\" &>&j; waitpid &j; builtin echo \"x=[$x]\"");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "x=[d]\n");
}
