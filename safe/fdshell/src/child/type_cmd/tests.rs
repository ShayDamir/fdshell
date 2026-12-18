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
use testutil::scratch;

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

fn with_refs<R, F>(args: &[&str], state: &mut ShellState, f: F) -> R
where
    F: FnOnce(&[&core::ffi::CStr], &mut ShellState) -> R,
{
    let cs: Vec<CString> = args.iter().map(|a| CString::new(*a).unwrap()).collect();
    let refs: Vec<&core::ffi::CStr> = cs.iter().map(|s| s.as_c_str()).collect();
    f(&refs, state)
}

fn run(args: &[&str], state: &mut ShellState) -> i32 {
    with_refs(args, state, |refs, st| {
        handle_type(&mut Ctx::new(ShortCStr::from(c"type"), refs, &[], st)).unwrap_or(1)
    })
}

#[test]
fn builtin_name_is_reported() {
    let mut state = ShellState::new();
    assert_eq!(run(&["echo"], &mut state), 0);
}

#[test]
fn function_and_alias_are_reported() {
    let cell = ForkCell::new(ShellState::new());
    {
        let mut st = cell.borrow_mut().unwrap();
        st.functions
            .insert(ShortCStr::from(c"myfunc"), stored(c"true"));
        st.aliases
            .insert(ShortCStr::from(c"ll"), ShortCStr::from(c"ls -l"));
    }
    let mut state = cell.borrow_mut().unwrap();
    assert_eq!(run(&["myfunc"], &mut state), 0);
    assert_eq!(run(&["ll"], &mut state), 0);
}

#[test]
fn keyword_is_reported() {
    let mut state = ShellState::new();
    assert_eq!(run(&["if"], &mut state), 0);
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
    assert_eq!(run(&["myfd"], &mut cell.borrow_mut().unwrap()), 0);
}

#[test]
fn not_found_returns_1_and_others_still_print() {
    let cell = ForkCell::new(ShellState::new());
    let code = run(
        &["definitely_not_a_cmd_xyz", "echo"],
        &mut cell.borrow_mut().unwrap(),
    );
    assert_eq!(code, 1);
}

#[test]
fn no_argument_is_usage_error() {
    let mut state = ShellState::new();
    let res = with_refs(&[], &mut state, |refs, st| {
        handle_type(&mut Ctx::new(ShortCStr::from(c"type"), refs, &[], st))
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
    let mut state = ShellState::new();
    assert_eq!(run(&["-t", "echo"], &mut state), 0);
    assert_eq!(run(&["-a", "echo"], &mut state), 0);
    assert_eq!(run(&["-at", "echo"], &mut state), 0);
    assert_eq!(run(&["-ta", "echo"], &mut state), 0);
    assert_eq!(run(&["-t", "--", "echo"], &mut state), 0);
    assert_eq!(run(&["--", "-t", "echo"], &mut state), 1);
    assert_eq!(run(&["-t", "-", "echo"], &mut state), 1);
    assert_eq!(run(&["echo", "-t"], &mut state), 1);
    assert_eq!(run(&["-t", "definitely_not_xyz"], &mut state), 1);
}

/// The invalid option is bash's status 2 — a letter outside `afptP`, wherever it
/// sits in the cluster; the pair of lines it comes with is pinned through the
/// binary, and the accepted set is the other answer of the same decision.
#[test]
fn an_unknown_letter_is_bashs_status_two() {
    let mut state = ShellState::new();
    assert_eq!(run(&["-x", "echo"], &mut state), 2);
    assert_eq!(run(&["-tx", "echo"], &mut state), 2);
    assert_eq!(run(&["-xt", "echo"], &mut state), 2);
    assert_eq!(run(&["-p", "echo"], &mut state), 0);
}

/// The letters' meanings as this surface's statuses (task #704, bash 5.3.20
/// measured 2026-12-15): `-f` skips the function arm alone — its miss is the
/// house report at rc 1 while the keyword and the builtin still answer — and `-P`
/// skips every table arm, so a function is a miss while a name the `PATH` search
/// holds still answers. The status rule is one rule for every shape.
#[test]
fn the_f_and_p_letters_select_arms_and_keep_the_status_rule() {
    let cell = ForkCell::new(ShellState::new());
    {
        cell.borrow_mut()
            .unwrap()
            .functions
            .insert(ShortCStr::from(c"myfunc"), stored(c"true"));
    }
    let mut state = cell.borrow_mut().unwrap();
    assert_eq!(run(&["-f", "myfunc"], &mut state), 1);
    assert_eq!(run(&["-f", "if"], &mut state), 0);
    assert_eq!(run(&["-f", "echo"], &mut state), 0);
    assert_eq!(run(&["-P", "myfunc"], &mut state), 1);
    assert_eq!(run(&["-P", "echo"], &mut state), 0);
    assert_eq!(run(&["-P", "sh"], &mut state), 0);
    assert_eq!(run(&["-t", "myfunc"], &mut state), 0);
    assert_eq!(run(&["-p", "myfunc"], &mut state), 0);
    assert_eq!(run(&["-t", "nosuch704"], &mut state), 1);
    assert_eq!(run(&["-p", "nosuch704"], &mut state), 1);
}

/// The miss shape (task #704): `-t` and `-p` answer silence and the plain shape
/// answers the house report — the bytes land in the file stderr is redirected to,
/// which is what makes the two shapes' silence observable (bash measures both).
#[test]
fn a_miss_is_silent_for_the_word_and_path_shapes() {
    let cell = ForkCell::new(ShellState::new());
    for (letters, expected) in [
        ("-t", b"".as_slice()),
        ("-p", b"".as_slice()),
        ("", b"type: nosuch704: not found\n".as_slice()),
    ] {
        let dir = scratch("type-cmd-miss");
        let path = dir.0.join("err");
        let line = format!("type {letters} nosuch704 2>{}", path.display());
        let text = ScriptText::new(s(line.as_bytes()), Position::new(1, 1), Origin::Shell);
        crate::run::run_one(&text, &cell, false).unwrap();
        assert_eq!(std::fs::read(path).unwrap(), expected, "{letters}");
    }
}

/// The path-only shape (task #704): `-p` prints the resolved path and nothing for
/// the table arms — the bytes land in the file stdout is redirected to, so the
/// shape is pinned as one line ending in the name's own path.
#[test]
fn the_path_only_shape_prints_the_path_and_nothing_else() {
    let dir = scratch("type-cmd-pathonly");
    let path = dir.0.join("out");
    let cell = ForkCell::new(ShellState::new());
    {
        cell.borrow_mut()
            .unwrap()
            .functions
            .insert(ShortCStr::from(c"myfunc"), stored(c"true"));
    }
    let line = format!("type -p myfunc echo sh >{}", path.display());
    let text = ScriptText::new(s(line.as_bytes()), Position::new(1, 1), Origin::Shell);
    crate::run::run_one(&text, &cell, false).unwrap();
    let bytes = std::fs::read(path).unwrap();
    let lines = bytes.iter().filter(|&&b| b == b'\n').count();
    assert_eq!((lines, bytes.ends_with(b"/sh\n")), (1, true), "{:?}", bytes);
}

/// The word renderer, one word per class, in the arm set's order — the classes
/// bash measures (`function`, `keyword`, `builtin`, `file`) plus `alias`, the word
/// bash documents for the class only fdshell answers. The bytes land in the file
/// stdout is redirected to (the `ident/tests.rs` shape).
#[test]
fn the_word_renderer_prints_one_word_per_class() {
    let dir = scratch("type-cmd-word");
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
    let dir = scratch("type-cmd-fdvar");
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
