#![allow(clippy::unwrap_used)]
use alloc::format;
use alloc::vec;
use std::os::unix::ffi::OsStrExt;

use sys::fork_cell::ForkCell;
use sys::{Origin, Position, ScriptText, ShortCStr};

use crate::error::cmd::CmdError;
use crate::loop_control::LoopControl;
use crate::parse::{BuiltinPrefix, CommandLine};
use crate::state::ShellState;
use error_stack::Report;

use super::{call, look_up};

fn text(b: &[u8]) -> ScriptText {
    ScriptText::new(
        ShortCStr::from_vec(b.to_vec()).unwrap(),
        Position::new(1, 1),
        Origin::Shell,
    )
}

fn cmdline(command: &[u8]) -> CommandLine {
    CommandLine {
        prefix: BuiltinPrefix::None,
        command: ShortCStr::from_vec(command.to_vec()).unwrap(),
        command_mask: vec![],
        command_span: vec![],
        command_quoted: false,
        env_assigns: vec![],
        args: vec![],
        args_mask: vec![],
        args_span: vec![],
        args_quoted: vec![],
        captures: vec![],
        redirects: vec![],
        pidvar: None,
        bg_force: false,
    }
}

fn make_cell() -> ForkCell<ShellState> {
    ForkCell::new(ShellState::new())
}

/// The parent-side path of a function call: `look_up` the body, then `call` it
/// (the caller owns the redirect scope, so the tests drive the two steps the
/// way `run/parent.rs` does).
fn try_call(
    text: &ScriptText,
    cmdline: &CommandLine,
    cell: &ForkCell<ShellState>,
) -> Result<Option<Option<LoopControl>>, Report<CmdError>> {
    match look_up(cmdline, cell).unwrap() {
        Some(body) => call(text, cmdline, &body, cell).map(Some),
        None => Ok(None),
    }
}

#[test]
fn unknown_command_is_not_intercepted() {
    let cell = make_cell();
    let r = try_call(&text(b"ls"), &cmdline(b"ls"), &cell).unwrap();
    assert!(r.is_none());
}

#[test]
fn defined_function_is_intercepted_and_runs_body() {
    let cell = make_cell();
    crate::script::run_script(&text(b"f() { v=hi; }"), &cell).unwrap();
    let r = try_call(&text(b"f"), &cmdline(b"f"), &cell).unwrap();
    assert!(r.is_some());
    let state = cell.borrow().unwrap();
    assert_eq!(
        state
            .strings
            .get::<ShortCStr>(&c"v".into())
            .map(|s| &s.value),
        Some(&c"hi".into())
    );
}

#[test]
fn builtin_prefix_bypasses_function() {
    let cell = make_cell();
    crate::script::run_script(&text(b"f() { v=hi; }"), &cell).unwrap();
    let mut cl = cmdline(b"f");
    cl.prefix = BuiltinPrefix::Builtin;
    let r = try_call(&text(b"builtin f"), &cl, &cell).unwrap();
    assert!(r.is_none());
}

#[test]
fn command_prefix_bypasses_function() {
    let cell = make_cell();
    crate::script::run_script(&text(b"f() { v=hi; }"), &cell).unwrap();
    let mut cl = cmdline(b"f");
    cl.prefix = BuiltinPrefix::Command;
    let r = try_call(&text(b"command f"), &cl, &cell).unwrap();
    assert!(r.is_none());
}

#[test]
fn local_variable_does_not_leak_into_the_caller() {
    let cell = make_cell();
    crate::script::run_script(&text(b"v=pre; f() { local v=1; }"), &cell).unwrap();
    let r = try_call(&text(b"f"), &cmdline(b"f"), &cell).unwrap();
    assert!(r.is_some());
    assert_eq!(strings(&cell, b"v"), Some(c"pre".into()));
}

#[test]
fn failed_body_restores_the_frame() {
    let cell = make_cell();
    crate::script::run_script(&text(b"v=pre; f() { local v=1; local %x=1; }"), &cell).unwrap();
    let report = try_call(&text(b"f"), &cmdline(b"f"), &cell).unwrap_err();
    assert!(matches!(
        report.current_context(),
        CmdError::LocalBadName { .. }
    ));
    assert_eq!(strings(&cell, b"v"), Some(c"pre".into()));
    assert!(!cell.borrow().unwrap().in_frame());
}

#[test]
fn return_in_body_restores_the_frame() {
    let cell = make_cell();
    crate::script::run_script(&text(b"v=pre; f() { local v=1; return 3; }"), &cell).unwrap();
    let r = try_call(&text(b"f"), &cmdline(b"f"), &cell).unwrap();
    assert_eq!(r, Some(None), "the call ran and carries no control");
    assert_eq!(strings(&cell, b"v"), Some(c"pre".into()));
    assert_eq!(cell.borrow().unwrap().last_status.exit_code(), 3);
}

#[test]
fn nested_calls_restore_the_inner_frame() {
    let cell = make_cell();
    crate::script::run_script(
        &text(b"v=pre; g() { local v=2; }; f() { local v=1; g; }"),
        &cell,
    )
    .unwrap();
    try_call(&text(b"f"), &cmdline(b"f"), &cell).unwrap();
    assert_eq!(strings(&cell, b"v"), Some(c"pre".into()));
    assert!(!cell.borrow().unwrap().in_frame());
}

/// A `break` that escapes the body is a `LoopControl`, not a report: the frame
/// must be popped on that exit path too, so the next `local` writes into the
/// caller's frame.
#[test]
fn break_out_of_the_body_restores_the_frame() {
    let cell = make_cell();
    crate::script::run_script(
        &text(b"v=pre; f() { local v=1; break; }; for i in a b; do f; done"),
        &cell,
    )
    .unwrap();
    assert_eq!(strings(&cell, b"v"), Some(c"pre".into()));
    assert!(!cell.borrow().unwrap().in_frame());
}

/// The function body is the **loop boundary** (bash-measured, task #203): a
/// `break` that escaped the body does not reach the caller's loop. The call
/// reports the outside-loop condition and returns **no** control, and leaves
/// exactly what the `Return` exit path leaves — the frame popped, the caller's
/// positionals back, and `$?` = 0 the raise already set (so `set -e` does not
/// fire on the call).
#[test]
fn break_out_of_the_body_is_dropped_at_the_call_boundary() {
    let cell = make_cell();
    crate::script::run_script(&text(b"v=pre; f() { local v=1; break; }"), &cell).unwrap();
    // One loop level in the caller: the body's `break` is raised inside a loop.
    cell.borrow_mut().unwrap().loop_depth = 1;
    let r = try_call(&text(b"f"), &cmdline(b"f"), &cell).unwrap();
    assert_eq!(
        r,
        Some(None),
        "the escaped break is reported, not propagated"
    );
    assert_eq!(strings(&cell, b"v"), Some(c"pre".into()));
    assert!(!cell.borrow().unwrap().in_frame());
    assert_eq!(cell.borrow().unwrap().last_status.exit_code(), 0);
}

/// The `continue` twin of the boundary rule: an escaped `continue` is reported
/// and dropped too, so the caller's loop advances on its own (bash-measured).
#[test]
fn continue_out_of_the_body_is_dropped_at_the_call_boundary() {
    let cell = make_cell();
    crate::script::run_script(&text(b"v=pre; f() { local v=1; continue; }"), &cell).unwrap();
    cell.borrow_mut().unwrap().loop_depth = 1;
    let r = try_call(&text(b"f"), &cmdline(b"f"), &cell).unwrap();
    assert_eq!(
        r,
        Some(None),
        "the escaped continue is reported, not propagated"
    );
    assert_eq!(strings(&cell, b"v"), Some(c"pre".into()));
    assert!(!cell.borrow().unwrap().in_frame());
    assert_eq!(cell.borrow().unwrap().last_status.exit_code(), 0);
}

/// The call rebinds `$1..` only: the function name is never a positional, so
/// `$0`, `$#`, `$@` and `$*` are bash-identical inside the body.
#[test]
fn function_args_rebind_positionals_without_the_name() {
    let cell = make_cell();
    crate::script::run_script(
        &text(b"foo() { first=$1; second=$2; count=$#; star=$*; at=$@; name=$0; } foo alpha beta"),
        &cell,
    )
    .unwrap();
    assert_eq!(strings(&cell, b"first"), Some(c"alpha".into()));
    assert_eq!(strings(&cell, b"second"), Some(c"beta".into()));
    assert_eq!(strings(&cell, b"count"), Some(c"2".into()));
    assert_eq!(strings(&cell, b"star"), Some(c"alpha beta".into()));
    assert_eq!(strings(&cell, b"at"), Some(c"alpha beta".into()));
    assert_eq!(strings(&cell, b"name"), Some(c"fdshell".into()));
}

/// `f` with no arguments empties `$1..` (bash: `$#` 0, `$1` empty) — the
/// caller's positionals must not leak into the body.
#[test]
fn function_without_args_has_empty_positionals() {
    let cell = make_cell();
    crate::script::run_script(&text(b"set -- A B; f() { count=$#; first=$1; } f"), &cell).unwrap();
    assert_eq!(strings(&cell, b"count"), Some(c"0".into()));
    assert_eq!(strings(&cell, b"first"), Some(c"".into()));
}

/// The saved `$1..` come back when the call returns.
#[test]
fn function_call_restores_caller_positionals() {
    let cell = make_cell();
    crate::script::run_script(
        &text(b"set -- A B; foo() { inner=$1; } foo X; first=$1"),
        &cell,
    )
    .unwrap();
    assert_eq!(strings(&cell, b"inner"), Some(c"X".into()));
    assert_eq!(strings(&cell, b"first"), Some(c"A".into()));
}

fn strings(cell: &ForkCell<ShellState>, name: &[u8]) -> Option<ShortCStr> {
    let state = cell.borrow().unwrap();
    state
        .strings
        .get::<ShortCStr>(&ShortCStr::from_vec(name.to_vec()).unwrap())
        .map(|v| v.value.clone())
}

// ── task #180: the redirections stored with the definition ─────────────────
//
// The definer's tail is stored (`StoredFunction`), so the call applies it and puts
// it back. Every row is bash-measured (bash 5.3.20) and runs the in-process path:
// `run_script` defines, `try_call` calls.

/// A scratch dir removed on drop (the pid-suffix rule of LESSONS/task #255: the
/// scratch dies with its process).
fn scratch(tag: &str) -> std::path::PathBuf {
    static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!(
        "fdshell_fcall_{tag}_{}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// What fd `n` points at: `/proc/self/fd/N` is a symlink to the open file.
fn link(n: i32) -> std::path::PathBuf {
    std::fs::read_link(format!("/proc/self/fd/{n}")).unwrap()
}

#[test]
fn definition_redirect_applies_inside_the_call_and_is_put_back() {
    let dir = scratch("applies");
    let target = dir.join("a");
    let before = link(1);
    let cell = make_cell();
    let script = format!("f() {{ echo hi; }} > {}", target.display());
    crate::script::run_script(&text(script.as_bytes()), &cell).unwrap();
    assert!(
        !target.exists(),
        "the definition itself answers as if it had none"
    );
    try_call(&text(b"f"), &cmdline(b"f"), &cell).unwrap();
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "hi\n");
    assert_eq!(link(1), before, "the call puts stdout back");
    std::fs::remove_dir_all(&dir).ok();
}

/// An empty stored list opens no scope at all: nothing is allocated, the body runs,
/// and the caller's stdout never moves (the per-command boundary of a plain call
/// stays exactly as every existing pin measures it).
#[test]
fn an_empty_definition_list_opens_no_scope() {
    let dir = scratch("empty");
    let target = dir.join("a");
    let before = link(1);
    let cell = make_cell();
    crate::script::run_script(&text(b"f() { ran=1; }"), &cell).unwrap();
    try_call(&text(b"f"), &cmdline(b"f"), &cell).unwrap();
    assert_eq!(strings(&cell, b"ran"), Some(c"1".into()));
    assert_eq!(link(1), before, "no scope, no move");
    assert!(!target.exists());
    std::fs::remove_dir_all(&dir).ok();
}

/// The positional swap happens **before** the def scope opens, so a definition
/// target naming `"$1"` is the call's argument (bash-measured).
#[test]
fn a_definition_target_names_the_call_argument() {
    let dir = scratch("positional");
    let target = dir.join("x");
    let cell = make_cell();
    crate::script::run_script(&text(b"f() { echo hi; } > \"$1\""), &cell).unwrap();
    let mut cl = cmdline(b"f");
    let arg = target.as_os_str().as_bytes().to_vec();
    cl.args = vec![ShortCStr::from_vec(arg.clone()).unwrap()];
    // The per-word side tables the argument carries: all-unquoted mask, one empty
    // quote span, not quoted — what a bare absolute path parses to.
    cl.args_mask = vec![vec![crate::mask::MaskBit::Unquoted; arg.len()]];
    cl.args_span = vec![vec![]];
    cl.args_quoted = vec![false];
    try_call(&text(b"f \"$1\""), &cl, &cell).unwrap();
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "hi\n");
    std::fs::remove_dir_all(&dir).ok();
}

/// A target that cannot be opened fails the call with its body unrun, and the
/// caller's frame is popped on the way out (the LESSONS rule for every `try_call`
/// exit path). The open converts **inside** the call (task #631): a definition's
/// redirect belongs to the call, and a function is never special, so the call
/// ends at status 1 in both modes and the caller continues.
#[test]
fn a_failed_definition_open_fails_the_call_with_the_body_unrun() {
    let cell = make_cell();
    crate::script::run_script(&text(b"f() { ran=1; } > /nope/x"), &cell).unwrap();
    try_call(&text(b"f"), &cmdline(b"f"), &cell).unwrap();
    assert_eq!(strings(&cell, b"ran"), None, "bash: the body never runs");
    assert!(!cell.borrow().unwrap().in_frame(), "the frame is popped");
    assert_eq!(cell.borrow().unwrap().last_status.exit_code(), 1);
}
