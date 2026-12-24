// mutants: -C --lib -C --test -C type_cmd -- -E 'test(/^child::type_cmd::/) | binary(type_cmd)'

//! The wording layer of `type` (task #694, its letter meanings task #704): the
//! three render shapes and the not-found report. The chain that answers the names
//! is the shared one ([`lookup`](super::lookup)), which never prints; the letters
//! and the arm set stay with [`mode`](super::mode) and the status rule with
//! [`super`].

use crate::child::type_cmd::lookup::Answer;
use crate::optparse::{self, Spec};
use builtins::error::BuiltinError;
use core::ffi::CStr;
use error_stack::{Report, ResultExt};
use sys::ShortCStr;

use super::emit;
use super::mode::Mode;

/// The renderer's three shapes, chosen by the letters: bash's one word per class
/// when `-t` asks, the resolved path alone when `-p` asks (a table answer says
/// nothing there), and the line this surface has always printed otherwise.
pub(super) fn line(name: &CStr, answer: &Answer, mode: &Mode) -> Result<(), Report<BuiltinError>> {
    if mode.word
        && let Some(w) = word_of(answer)
    {
        return emit(&[w]);
    }
    if mode.path_only {
        return match answer {
            Answer::Path(path) => emit(&[path_bytes(path)?]),
            _ => Ok(()),
        };
    }
    match answer {
        Answer::Alias(value) => {
            let vb = value.as_bytes().change_context(BuiltinError::Never)?;
            emit(&[name.to_bytes(), b" is aliased to '", vb, b"'"])
        }
        Answer::Function => emit(&[name.to_bytes(), b" is a shell function"]),
        Answer::Keyword => emit(&[name.to_bytes(), b" is a shell keyword"]),
        Answer::Builtin => emit(&[name.to_bytes(), b" is a shell builtin"]),
        Answer::FdVariable => emit(&[name.to_bytes(), b" is an fd variable"]),
        Answer::Path(path) => {
            let pb = path_bytes(path)?;
            emit(&[name.to_bytes(), b" is ", pb])
        }
    }
}

fn path_bytes(path: &ShortCStr) -> Result<&[u8], Report<BuiltinError>> {
    path.as_bytes().change_context(BuiltinError::Never)
}

/// bash's one word per class it measures (`function`, `keyword`, `builtin`,
/// `file`), measured on bash 5.3.20; `alias` is bash's documented word for the
/// class fdshell answers and `bash -c` does not. fdshell's own class — the fd
/// variable — has no bash word, so it stays with the line above.
fn word_of(answer: &Answer) -> Option<&'static [u8]> {
    match answer {
        Answer::Alias(_) => Some(b"alias"),
        Answer::Function => Some(b"function"),
        Answer::Keyword => Some(b"keyword"),
        Answer::Builtin => Some(b"builtin"),
        Answer::Path(_) => Some(b"file"),
        Answer::FdVariable => None,
    }
}

/// The not-found line, printed for every shape but the word renderer's: bash
/// measures silence for a `-t` miss and the report for the others.
pub(super) fn not_found(name: &CStr) -> Result<(), Report<BuiltinError>> {
    let _ = sys::ERR.write_all(b"type: ");
    let _ = sys::ERR.write_all(name.to_bytes());
    let _ = sys::ERR.write_all(b": not found\n");
    Ok(())
}

/// bash's long documentation for `--help`, written best-effort to stdout
/// (a full destination keeps bash's status 2, measured); the script
/// continues.
pub(super) fn help(spec: &Spec) -> Result<i32, Report<BuiltinError>> {
    if let Some(message) = optparse::help_message(spec) {
        sys::OUT.write_all(&message).ok();
    }
    Ok(2)
}

/// bash's pair of lines for a rejected letter, assembled from the spec's own name
/// and usage line, and bash's status 2; the script continues (the house rule for
/// runtime reports, and the message's name and usage are the surface's data).
pub(super) fn reject(spec: &Spec, letter: u8) -> Result<i32, Report<BuiltinError>> {
    sys::ERR
        .write_all(&optparse::rejected_message(spec, letter))
        .change_context(BuiltinError::Io)?;
    Ok(2)
}
