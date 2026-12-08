#![allow(clippy::unwrap_used)]

use alloc::ffi::CString;
use alloc::format;
use alloc::vec::Vec;

use sys::ShortCStr;
use sys::fork_cell::ForkCell;
use sys::{Origin, Position, ScriptText};

use crate::child::Ctx;
use crate::state::ShellState;
use crate::state::functions::StoredFunction;

use super::handle_type;

/// The store's record for a body, with no definition redirections.
fn stored(body: &'static core::ffi::CStr) -> StoredFunction {
    StoredFunction {
        body: ShortCStr::from(body),
        redirects: Vec::new(),
    }
}

fn s(b: &[u8]) -> ShortCStr {
    ShortCStr::from_vec(b.to_vec()).unwrap()
}

fn with_refs<R, F>(args: &[&str], state: &ShellState, f: F) -> R
where
    F: FnOnce(&[&core::ffi::CStr], &ShellState) -> R,
{
    let cs: Vec<CString> = args.iter().map(|a| CString::new(*a).unwrap()).collect();
    let refs: Vec<&core::ffi::CStr> = cs.iter().map(|s| s.as_c_str()).collect();
    f(&refs, state)
}

fn run(args: &[&str], state: &ShellState) -> i32 {
    with_refs(args, state, |refs, st| {
        handle_type(&Ctx::new(ShortCStr::from(c"type"), refs, &[], st)).unwrap_or(1)
    })
}

#[test]
fn builtin_name_is_reported() {
    let state = ShellState::new();
    assert_eq!(run(&["echo"], &state), 0);
}

#[test]
fn function_and_alias_are_reported() {
    let state = ShellState::new();
    let cell = ForkCell::new(state);
    {
        let mut st = cell.borrow_mut().unwrap();
        st.functions
            .insert(ShortCStr::from(c"myfunc"), stored(c"true"));
        st.aliases
            .insert(ShortCStr::from(c"ll"), ShortCStr::from(c"ls -l"));
    }
    let state = cell.borrow().unwrap();
    assert_eq!(run(&["myfunc"], &state), 0);
    assert_eq!(run(&["ll"], &state), 0);
}

#[test]
fn keyword_is_reported() {
    let state = ShellState::new();
    assert_eq!(run(&["if"], &state), 0);
}

#[test]
fn fd_variable_is_reported() {
    let cell = ForkCell::new(ShellState::new());
    {
        let (fd, _wr) = sys::pipe::pipe2(0).unwrap();
        cell.borrow_mut().unwrap().fds.insert(
            ShortCStr::from(c"myfd"),
            crate::state::FdVar {
                fd,
                trace: sys::Trace::boundary(sys::Origin::Shell),
            },
        );
    }
    assert_eq!(run(&["myfd"], &cell.borrow().unwrap()), 0);
}

#[test]
fn not_found_returns_1_and_others_still_print() {
    let state = ShellState::new();
    let cell = ForkCell::new(state);
    let code = run(
        &["definitely_not_a_cmd_xyz", "echo"],
        &cell.borrow().unwrap(),
    );
    assert_eq!(code, 1);
}

#[test]
fn no_argument_is_usage_error() {
    let state = ShellState::new();
    let res = with_refs(&[], &state, |refs, st| {
        handle_type(&Ctx::new(ShortCStr::from(c"type"), refs, &[], st))
    });
    let err = match res {
        Ok(_) => panic!("expected usage error"),
        Err(e) => e,
    };
    assert!(matches!(
        err.current_context(),
        builtins::error::BuiltinError::MissingArgument("name")
    ));
}

/// The grammar's answers, as this surface's statuses (task #694): the letters
/// decide the renderer, the terminator ends the options so the word behind it is
/// the name, a lone `-` is a name too, and an option-shaped word behind an operand
/// stays a name. bash measures the same statuses on every row here.
#[test]
fn the_grammar_decides_the_status_on_both_answers() {
    let state = ShellState::new();
    assert_eq!(run(&["-t", "echo"], &state), 0);
    assert_eq!(run(&["-a", "echo"], &state), 0);
    assert_eq!(run(&["-at", "echo"], &state), 0);
    assert_eq!(run(&["-ta", "echo"], &state), 0);
    assert_eq!(run(&["-t", "--", "echo"], &state), 0);
    assert_eq!(run(&["--", "-t", "echo"], &state), 1);
    assert_eq!(run(&["-t", "-", "echo"], &state), 1);
    assert_eq!(run(&["echo", "-t"], &state), 1);
    assert_eq!(run(&["-t", "definitely_not_xyz"], &state), 1);
}

/// The invalid option is bash's status 2 — a letter outside `afptP`, wherever it
/// sits in the cluster; the pair of lines it comes with is pinned through the
/// binary, and the accepted set is the other answer of the same decision.
#[test]
fn an_unknown_letter_is_bashs_status_two() {
    let state = ShellState::new();
    assert_eq!(run(&["-x", "echo"], &state), 2);
    assert_eq!(run(&["-tx", "echo"], &state), 2);
    assert_eq!(run(&["-xt", "echo"], &state), 2);
    assert_eq!(run(&["-p", "echo"], &state), 0);
}

/// The word renderer, one word per class, in the arm set's order — the classes
/// bash measures (`function`, `keyword`, `builtin`, `file`) plus `alias`, the word
/// bash documents for the class only fdshell answers. The bytes land in the file
/// stdout is redirected to (the `ident/tests.rs` shape).
#[test]
fn the_word_renderer_prints_one_word_per_class() {
    let dir = scratch("word");
    let path = dir.0.join("out");
    let cell = ForkCell::new(ShellState::new());
    {
        let mut st = cell.borrow_mut().unwrap();
        st.functions
            .insert(ShortCStr::from(c"myfunc"), stored(c"true"));
        st.aliases
            .insert(ShortCStr::from(c"ll"), ShortCStr::from(c"ls -l"));
    }
    let line = format!("type -t myfunc ll if echo sh >{}", path.display());
    let text = ScriptText::new(s(line.as_bytes()), Position::new(1, 1), Origin::Shell);
    crate::run::run_one(&text, &cell, false).unwrap();
    assert_eq!(
        std::fs::read(path).unwrap(),
        b"function\nalias\nkeyword\nbuiltin\nfile\n"
    );
}

/// fdshell's own class has no bash word, so `-t` keeps the house line for it — the
/// one class the word renderer hands back to the line renderer.
#[test]
fn the_fd_variable_class_keeps_the_house_line() {
    let dir = scratch("fdvar");
    let path = dir.0.join("out");
    let cell = ForkCell::new(ShellState::new());
    {
        let (fd, _wr) = sys::pipe::pipe2(0).unwrap();
        cell.borrow_mut().unwrap().fds.insert(
            ShortCStr::from(c"myfd"),
            crate::state::FdVar {
                fd,
                trace: sys::Trace::boundary(Origin::Shell),
            },
        );
    }
    let line = format!("type -t myfd >{}", path.display());
    let text = ScriptText::new(s(line.as_bytes()), Position::new(1, 1), Origin::Shell);
    crate::run::run_one(&text, &cell, false).unwrap();
    assert_eq!(std::fs::read(path).unwrap(), b"myfd is an fd variable\n");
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
        "fdshell-type_cmd-{}-{}-{}",
        tag,
        std::process::id(),
        c
    ));
    std::fs::create_dir_all(&dir).unwrap();
    Scratch(dir)
}
