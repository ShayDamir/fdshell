#![allow(clippy::unwrap_used)]

use alloc::ffi::CString;
use alloc::format;
use alloc::vec::Vec;

use sys::ShortCStr;
use sys::fork_cell::ForkCell;
use sys::{Origin, Position, ScriptText};

use crate::child::Ctx;
use crate::state::ShellState;

use super::handle_command;

fn s(b: &[u8]) -> ShortCStr {
    ShortCStr::from_vec(b.to_vec()).unwrap()
}

/// Call the handler the way `dispatch_builtin` does: `refs` and `args` are
/// parallel, both holding the whole arg list.
fn handle(
    args: &[&str],
    state: &ShellState,
) -> Result<i32, error_stack::Report<builtins::error::BuiltinError>> {
    let cs: Vec<CString> = args.iter().map(|a| CString::new(*a).unwrap()).collect();
    let refs: Vec<&core::ffi::CStr> = cs.iter().map(|cstr| cstr.as_c_str()).collect();
    let words: Vec<ShortCStr> = args.iter().map(|a| s(a.as_bytes())).collect();
    handle_command(&Ctx::new(ShortCStr::from(c"command"), &refs, &words, state))
}

fn run(args: &[&str], state: &ShellState) -> i32 {
    handle(args, state).unwrap_or(1)
}

#[test]
fn the_option_words_answer_the_name_lookups() {
    let state = ShellState::new();
    assert_eq!(run(&["-v", "echo"], &state), 0);
    assert_eq!(run(&["-V", "echo"], &state), 0);
}

#[test]
fn the_status_rule_is_any_found_zero_none_one() {
    let state = ShellState::new();
    assert_eq!(run(&["-v", "echo", "definitely_not_xyz"], &state), 0);
    assert_eq!(run(&["-V", "echo", "definitely_not_xyz"], &state), 0);
    assert_eq!(run(&["-v", "definitely_not_xyz"], &state), 1);
    assert_eq!(run(&["-V", "definitely_not_xyz"], &state), 1);
    assert_eq!(run(&["-v"], &state), 0);
    assert_eq!(run(&[], &state), 0);
}

#[test]
fn the_no_option_form_runs_the_name_through_the_table() {
    let state = ShellState::new();
    assert_eq!(run(&["echo", "hi"], &state), 0);
    let err = match handle(&["definitely_not_xyz"], &state) {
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
    let dir = scratch("laterpos");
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
    let state = ShellState::new();
    assert_eq!(run(&["-pv", "echo"], &state), 0);
    assert_eq!(run(&["-vp", "echo"], &state), 0);
    assert_eq!(run(&["-p", "echo", "hi"], &state), 0);
    assert_eq!(run(&["--", "echo"], &state), 0);
    assert_eq!(run(&["-p"], &state), 0);
    assert_eq!(run(&["-x", "echo"], &state), 2);
    assert_eq!(run(&["-px", "echo"], &state), 2);
    assert_eq!(run(&["echo", "-v"], &state), 0);
}

/// The pair of lines byte-exact in the file stderr is redirected to (the
/// `ident/tests.rs` shape), naming the letter bash names — `-x`, not the whole
/// `-px` cluster — with no `line N:` field, and the script's status is bash's 2.
#[test]
fn the_invalid_option_pair_reaches_the_redirected_stderr() {
    let dir = scratch("reject");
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

/// A scratch dir, removed on drop (the `ident/tests.rs` shape, so a
/// concurrent suite run cannot collide).
struct Scratch(std::path::PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

fn scratch(tag: &str) -> Scratch {
    static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let c = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "fdshell-command_cmd-{}-{}-{}",
        tag,
        std::process::id(),
        c
    ));
    std::fs::create_dir_all(&dir).unwrap();
    Scratch(dir)
}
