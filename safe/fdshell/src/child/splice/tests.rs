#![allow(clippy::unwrap_used)]

use alloc::ffi::CString;
use alloc::vec::Vec;

use builtins::error::BuiltinError;
use sys::ShortCStr;

use crate::child::Ctx;
use crate::state::{FdVar, ShellState};

use super::handle_splice;

fn with_refs<R, F>(args: &[&str], f: F) -> R
where
    F: FnOnce(&[&core::ffi::CStr], &[ShortCStr]) -> R,
{
    let cs: Vec<CString> = args.iter().map(|a| CString::new(*a).unwrap()).collect();
    let refs: Vec<&core::ffi::CStr> = cs.iter().map(|s| s.as_c_str()).collect();
    let origs: Vec<ShortCStr> = args
        .iter()
        .map(|a| ShortCStr::from_vec(a.as_bytes().to_vec()).unwrap())
        .collect();
    f(&refs, &origs)
}

/// A fresh shell state with no fd vars; used for error-path assertions that
/// need no backing fd.
fn empty_state() -> ShellState {
    ShellState::new()
}

#[test]
fn handle_missing_args_propagates_missing_argument() {
    let mut state = empty_state();
    with_refs(&[], |refs, origs| {
        let e =
            handle_splice(&mut Ctx::new(c"splice".into(), refs, origs, &mut state)).unwrap_err();
        assert!(matches!(
            e.current_context(),
            BuiltinError::MissingArgument("in fd var")
        ));
    });
}

#[test]
fn handle_unset_var_is_fdvar_not_found() {
    let mut state = empty_state();
    with_refs(&["%in", "%out"], |refs, origs| {
        let e =
            handle_splice(&mut Ctx::new(c"splice".into(), refs, origs, &mut state)).unwrap_err();
        assert!(matches!(e.current_context(), BuiltinError::FdVarNotFound));
    });
}

fn bind_var(state: &mut ShellState, name: &str, fd: sys::LocalFd) {
    state
        .set_fd_var(
            ShortCStr::from_vec(name.as_bytes().to_vec()).unwrap(),
            FdVar {
                fd,
                trace: sys::Trace::boundary(sys::Origin::Shell),
            },
        )
        .unwrap();
}

#[test]
fn handle_unset_out_var_is_fdvar_not_found() {
    let mut state = empty_state();
    bind_var(&mut state, "in", sys::memfd::memfd_create().unwrap());
    with_refs(&["%in", "%out"], |refs, origs| {
        let e =
            handle_splice(&mut Ctx::new(c"splice".into(), refs, origs, &mut state)).unwrap_err();
        assert!(matches!(e.current_context(), BuiltinError::FdVarNotFound));
    });
}

#[test]
fn handle_write_failure_is_io_error() {
    let mut state = empty_state();
    let (rd, wr) = sys::pipe::pipe2(0).unwrap();
    wr.write_all(b"hello world").unwrap();
    drop(wr);
    bind_var(&mut state, "in", rd);
    bind_var(&mut state, "out", sys::memfd::memfd_create().unwrap());

    // Close stdout so the handler's print fails; restore it afterwards.
    // nextest runs each test in its own process, so this stays local.
    let saved = sys::dup::dup_cloexec(1).unwrap();
    sys::dup::close(1).unwrap();
    let result = with_refs(&["%in", "%out"], |refs, origs| {
        handle_splice(&mut Ctx::new(c"splice".into(), refs, origs, &mut state))
    });
    saved.export_to(1).unwrap();
    let e = result.unwrap_err();
    assert!(matches!(e.current_context(), BuiltinError::Io));
}
