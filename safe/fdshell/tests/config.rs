#![allow(clippy::unwrap_used)]

//! The startup configuration (task #957): an interactive fdshell reads one
//! script in fdshell syntax before the first prompt, from
//! `$XDG_CONFIG_HOME/fdshell/config.fdshell` when that name is absolute, else
//! `$HOME/.config/fdshell/config.fdshell`. The rows drive the shell on a pty
//! (`script -qec`, the harness in `common`) with a scratch dir as `HOME` and
//! `XDG_CONFIG_HOME`, and assert `contains`/exit-code only — the pty echoes
//! the input, so an exact transcript is not a thing to pin.

mod common;

use common::{Event, SETTLE, run_pty};
use std::io::Write;
use std::process::{Command, Stdio};
use testutil::Scratch;

const BIN: &str = env!("CARGO_BIN_EXE_fdshell");
const ENTER: &str = "\r";

/// A scratch dir as `HOME`, answering its path as a string.
fn home(tag: &str) -> (String, Scratch) {
    let guard = testutil::scratch(&format!("config-{tag}"));
    (guard.to_str().unwrap().to_string(), guard)
}

/// Write `body` to `$home/.config/fdshell/config.fdshell`.
fn home_config(home: &str, body: &str) {
    let dir = std::path::Path::new(home).join(".config/fdshell");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("config.fdshell"), body).unwrap();
}

/// Write `body` to `$xdg/fdshell/config.fdshell`.
fn xdg_config(xdg: &str, body: &str) {
    let dir = std::path::Path::new(xdg).join("fdshell");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("config.fdshell"), body).unwrap();
}

/// The pty run with the row's environment: `HISTFILE` is always removed, so a
/// row's history answer comes only from its config. The child runs with `cwd`
/// (the row's `HOME`) as its working directory: `script -c` goes through
/// `$SHELL`, whose own first-run scaffolding under a relative
/// `XDG_CONFIG_HOME` must land in the scratch dir, not the package dir.
fn run_tty(input: &str, cwd: &str, envs: &[(&str, Option<&str>)]) -> (String, Option<i32>) {
    let mut all: Vec<(&str, Option<&str>)> = vec![("HISTFILE", None)];
    all.extend_from_slice(envs);
    let mut cmd = Command::new("script");
    cmd.args(["-qec", BIN, "/dev/null"]).current_dir(cwd);
    common::apply_env(&mut cmd, &all);
    let (bytes, code, _alive) = run_pty(cmd, input, Event::Exit, SETTLE);
    (String::from_utf8_lossy(&bytes).to_string(), code)
}

#[test]
fn a_config_prompt_and_alias_take_effect_at_the_first_prompt() {
    let (home_dir, _guard) = home("prompt-alias");
    home_config(&home_dir, "PS1='CFG> '\nalias hi='echo aliased'\n");
    let (seen, code) = run_tty(
        &format!("hi{ENTER}exit{ENTER}"),
        &home_dir,
        &[("HOME", Some(&home_dir)), ("XDG_CONFIG_HOME", None)],
    );
    assert_eq!(code, Some(0), "seen={seen:?}");
    assert!(seen.contains("CFG> "), "the config's prompt: {seen:?}");
    assert!(seen.contains("aliased"), "the config's alias ran: {seen:?}");
}

#[test]
fn a_config_histfile_is_honoured_by_the_startup_history_load() {
    let (home_dir, _guard) = home("histfile");
    let hist = format!("{home_dir}/cfghist");
    std::fs::write(&hist, "echo seeded-from-config\n").unwrap();
    home_config(&home_dir, &format!("HISTFILE={hist}\n"));
    let (seen, code) = run_tty(
        &format!("history{ENTER}exit{ENTER}"),
        &home_dir,
        &[("HOME", Some(&home_dir)), ("XDG_CONFIG_HOME", None)],
    );
    assert_eq!(code, Some(0), "seen={seen:?}");
    assert!(
        seen.contains("    1  echo seeded-from-config"),
        "the startup read saw the config's HISTFILE: {seen:?}"
    );
}

#[test]
fn a_failing_config_reports_and_the_shell_still_prompts() {
    let (home_dir, _guard) = home("failing");
    home_config(&home_dir, "nosuch-thing-957\n");
    let (seen, code) = run_tty(
        &format!("echo still-here{ENTER}exit{ENTER}"),
        &home_dir,
        &[("HOME", Some(&home_dir)), ("XDG_CONFIG_HOME", None)],
    );
    assert_eq!(code, Some(0), "seen={seen:?}");
    assert!(
        seen.contains("nosuch-thing-957"),
        "the failure is reported: {seen:?}"
    );
    assert!(
        seen.contains("still-here"),
        "the shell prompts on: {seen:?}"
    );
}

#[test]
fn a_config_with_bad_syntax_reports_and_the_shell_still_prompts() {
    let (home_dir, _guard) = home("syntax");
    home_config(&home_dir, "echo 'unclosed\n");
    let (seen, code) = run_tty(
        &format!("echo still-here{ENTER}exit{ENTER}"),
        &home_dir,
        &[("HOME", Some(&home_dir)), ("XDG_CONFIG_HOME", None)],
    );
    assert_eq!(code, Some(0), "seen={seen:?}");
    assert!(
        seen.contains("still-here"),
        "the shell prompts on: {seen:?}"
    );
}

#[test]
fn a_missing_config_is_silent_and_the_default_prompt_draws() {
    let (home_dir, _guard) = home("missing");
    let (seen, code) = run_tty(
        &format!("exit{ENTER}"),
        &home_dir,
        &[("HOME", Some(&home_dir)), ("XDG_CONFIG_HOME", None)],
    );
    assert_eq!(code, Some(0), "seen={seen:?}");
    assert!(
        seen.contains(&format!("fdshell-{}$ ", env!("CARGO_PKG_VERSION"))),
        "the default prompt: {seen:?}"
    );
}

#[test]
fn an_absolute_xdg_config_home_wins_over_home() {
    let (home_dir, _home_guard) = home("xdg-wins-home");
    let (xdg_dir, _xdg_guard) = home("xdg-wins-xdg");
    home_config(&home_dir, "PS1='HOME> '\n");
    xdg_config(&xdg_dir, "PS1='XDG> '\n");
    let (seen, code) = run_tty(
        &format!("exit{ENTER}"),
        &home_dir,
        &[
            ("HOME", Some(&home_dir)),
            ("XDG_CONFIG_HOME", Some(&xdg_dir)),
        ],
    );
    assert_eq!(code, Some(0), "seen={seen:?}");
    assert!(seen.contains("XDG> "), "the XDG prompt: {seen:?}");
    assert!(
        !seen.contains("HOME> "),
        "HOME's config was not read: {seen:?}"
    );
}

#[test]
fn a_relative_xdg_config_home_is_ignored_and_home_answers() {
    let (home_dir, _guard) = home("xdg-relative");
    home_config(&home_dir, "PS1='HOME> '\n");
    let (seen, code) = run_tty(
        &format!("exit{ENTER}"),
        &home_dir,
        &[
            ("HOME", Some(&home_dir)),
            ("XDG_CONFIG_HOME", Some("relative/xdg")),
        ],
    );
    assert_eq!(code, Some(0), "seen={seen:?}");
    assert!(
        seen.contains("HOME> "),
        "the relative XDG value fell back to HOME: {seen:?}"
    );
}

#[test]
fn a_piped_stdin_does_not_apply_the_config() {
    let (home_dir, _guard) = home("piped");
    home_config(&home_dir, "echo CONFIG-RAN\n");
    let mut child = Command::new(BIN)
        .env("HOME", &home_dir)
        .env_remove("XDG_CONFIG_HOME")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(b"echo marker\n")
        .unwrap();
    drop(child.stdin.take().unwrap());
    let output = child.wait_with_output().unwrap();
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        "marker\n",
        "no config run on a pipe"
    );
}

#[test]
fn a_c_run_does_not_apply_the_config() {
    let (home_dir, _guard) = home("c-mode");
    home_config(&home_dir, "echo CONFIG-RAN\n");
    let output = Command::new(BIN)
        .args(["-c", "echo marker"])
        .env("HOME", &home_dir)
        .env_remove("XDG_CONFIG_HOME")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        "marker\n",
        "no config run in -c mode"
    );
}
