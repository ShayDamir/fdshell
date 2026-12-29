#![allow(clippy::unwrap_used)]

use alloc::ffi::CString;
use alloc::format;
use alloc::vec::Vec;

use sys::ShortCStr;
use sys::fork_cell::ForkCell;
use sys::{Origin, Position, ScriptText};

use crate::child::Ctx;
use crate::state::{HashPin, ShellState};

use super::handle_command;
use testutil::scratch;

fn s(b: &[u8]) -> ShortCStr {
    ShortCStr::from_vec(b.to_vec()).unwrap()
}

/// Call the handler the way `dispatch_builtin` does: `refs` and `args` are
/// parallel, both holding the whole arg list.
fn handle(
    args: &[&str],
    state: &mut ShellState,
) -> Result<i32, error_stack::Report<builtins::error::BuiltinError>> {
    let cs: Vec<CString> = args.iter().map(|a| CString::new(*a).unwrap()).collect();
    let refs: Vec<&core::ffi::CStr> = cs.iter().map(|cstr| cstr.as_c_str()).collect();
    let words: Vec<ShortCStr> = args.iter().map(|a| s(a.as_bytes())).collect();
    handle_command(&mut Ctx::new(
        ShortCStr::from(c"command"),
        &refs,
        &words,
        state,
    ))
}

fn run(args: &[&str], state: &mut ShellState) -> i32 {
    handle(args, state).unwrap_or(1)
}

#[test]
fn the_option_words_answer_the_name_lookups() {
    let mut state = ShellState::new();
    assert_eq!(run(&["-v", "echo"], &mut state), 0);
    assert_eq!(run(&["-V", "echo"], &mut state), 0);
}

#[test]
fn the_status_rule_is_any_found_zero_none_one() {
    let mut state = ShellState::new();
    assert_eq!(run(&["-v", "echo", "definitely_not_xyz"], &mut state), 0);
    assert_eq!(run(&["-V", "echo", "definitely_not_xyz"], &mut state), 0);
    assert_eq!(run(&["-v", "definitely_not_xyz"], &mut state), 1);
    assert_eq!(run(&["-V", "definitely_not_xyz"], &mut state), 1);
    assert_eq!(run(&["-v"], &mut state), 0);
    assert_eq!(run(&[], &mut state), 0);
}

#[test]
fn the_no_option_form_runs_the_name_through_the_table() {
    let mut state = ShellState::new();
    assert_eq!(run(&["echo", "hi"], &mut state), 0);
    let err = match handle(&["definitely_not_xyz"], &mut state) {
        Ok(_) => panic!("expected the not-a-builtin report path"),
        Err(report) => report,
    };
    assert!(matches!(
        err.current_context(),
        builtins::error::BuiltinError::Unknown
    ));
}

/// The run-side pin of the option position: `command echo -v` runs `echo`,
/// which prints the word (bash prints `-v`, measured).
#[test]
fn an_option_in_any_later_position_is_a_name() {
    let dir = scratch("command-cmd-laterpos");
    let path = dir.0.join("out");
    let cell = ForkCell::new(ShellState::new());
    let line = format!("command echo -v >{}", path.display());
    let text = ScriptText::new(s(line.as_bytes()), Position::new(1, 1), Origin::Shell);
    crate::run::run_one(&text, &cell, false).unwrap();
    assert_eq!(std::fs::read(path).unwrap(), b"-v\n");
}

/// The option-word grammar (task #694), seen as this surface's answers: a cluster
/// is the report, `--` ends the options so the name behind it runs, and an unknown
/// letter is the usage error at bash's status 2. An option-shaped word behind an
/// operand stays a name (the row `an_option_in_any_later_position_is_a_name` pins
/// through the binary).
#[test]
fn the_grammar_reads_clusters_the_terminator_and_the_unknown_letter() {
    let mut state = ShellState::new();
    assert_eq!(run(&["-pv", "echo"], &mut state), 0);
    assert_eq!(run(&["-vp", "echo"], &mut state), 0);
    assert_eq!(run(&["-p", "echo", "hi"], &mut state), 0);
    assert_eq!(run(&["--", "echo"], &mut state), 0);
    assert_eq!(run(&["-p"], &mut state), 0);
    assert_eq!(run(&["-x", "echo"], &mut state), 2);
    assert_eq!(run(&["-px", "echo"], &mut state), 2);
    assert_eq!(run(&["echo", "-v"], &mut state), 0);
}

/// The `-p` arm's miss (task #704): a name no table holds is searched in the
/// system default path, and the miss prints bash's runtime line — the bytes land
/// in the file stderr is redirected to (the `ident/tests.rs` shape).
#[test]
fn the_default_path_miss_prints_bashs_runtime_line() {
    let dir = scratch("command-cmd-stdpath");
    let path = dir.0.join("err");
    let cell = ForkCell::new(ShellState::new());
    let line = format!("command -p fdshell_absent_704 2>{}", path.display());
    let text = ScriptText::new(s(line.as_bytes()), Position::new(1, 1), Origin::Shell);
    crate::run::run_one(&text, &cell, false).unwrap();
    assert_eq!(
        std::fs::read(path).unwrap(),
        b"fdshell_absent_704: command not found\n"
    );
}

/// bash's hash bypass under `CMD_STDPATH`: a `hash -p` pin is not consulted by a
/// `-p` run, so the name is searched in the default path and the miss answers —
/// the pin stays in the table and the same name answers through `-v` (measured:
/// bash's `command -p myname` is `command not found` at 127).
#[test]
fn the_hash_table_is_bypassed_by_the_default_path_run() {
    let cell = ForkCell::new(ShellState::new());
    {
        let mut st = cell.borrow_mut().unwrap();
        st.hash_table
            .insert(s(b"fdshell_absent_704"), HashPin::name_only(s(b"/bin/sh")));
    }
    let mut state = cell.borrow_mut().unwrap();
    assert_eq!(run(&["-p", "fdshell_absent_704"], &mut state), 127);
    assert_eq!(run(&["-v", "fdshell_absent_704"], &mut state), 0);
}

/// The pair of lines byte-exact in the file stderr is redirected to (the
/// `ident/tests.rs` shape), naming the letter bash names — `-x`, not the whole
/// `-px` cluster — with no `line N:` field, and the script's status is bash's 2.
#[test]
fn the_invalid_option_pair_reaches_the_redirected_stderr() {
    let dir = scratch("command-cmd-reject");
    let path = dir.0.join("err");
    let cell = ForkCell::new(ShellState::new());
    let line = format!("command -px echo 2>{}", path.display());
    let text = ScriptText::new(s(line.as_bytes()), Position::new(1, 1), Origin::Shell);
    crate::run::run_one(&text, &cell, false).unwrap();
    assert_eq!(
        std::fs::read(path).unwrap(),
        b"command: -x: invalid option\ncommand: usage: command [-pVv] command [arg ...]\n"
    );
}
