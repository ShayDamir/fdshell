// mutants: --include-test fdshell --include-test declare

//! The three surfaces' option grammars, spelled once (task #732). `Spec` is
//! [`crate::optparse`]'s shared table — bash's optstring letters, the name it
//! prints in front of both of its lines, and that usage line — and what each
//! surface adds here is the `&'static str` its validation takes, the CStr label
//! its diagnostics carry, and the one measured fact that separates `readonly`
//! from the other two: its violation line carries **no** label.

use core::ffi::CStr;

use super::help;
use crate::optparse::Spec;
use crate::state::ShellState;
use crate::state::readonly;
use sys::ShortCStr;

/// One of the three names with everything its surface needs.
pub(crate) struct Surface {
    pub(crate) spec: &'static Spec,
    pub(crate) name: &'static str,
    pub(crate) label: &'static CStr,
    /// `readonly` marks **every** operand readonly — `-r` is not in its
    /// optstring (measured: `readonly -r` is an invalid option), so the mark is
    /// the name's own meaning and not a letter's.
    pub(crate) marks_readonly: bool,
    /// `readonly x=2` over a readonly name answers `x: readonly variable`, where
    /// `declare -r x=2` answers `declare: x: readonly variable` (both measured,
    /// bash 5.3.20). The asymmetry is bash's; this task pins it, not normalizes it.
    pub(crate) bare_violation: bool,
}

static DECLARE_SPEC: Spec = Spec {
    letters: b"aAfFgiIlnrtuxp",
    name: b"declare",
    usage: b"declare [-aAfFgiIlnrtux] [name[=value] ...] or declare -p [-aAfFilnrtux] [name ...]",
    help: Some(help::DECLARE),
};

static READONLY_SPEC: Spec = Spec {
    letters: b"aAafnp",
    name: b"readonly",
    usage: b"readonly [-aAf] [name[=value] ...] or readonly -p",
    help: Some(help::READONLY),
};

static TYPESET_SPEC: Spec = Spec {
    letters: b"aAfFgiIlnrtuxp",
    name: b"typeset",
    usage: b"typeset [-aAfFgiIlnrtux] name[=value] ... or typeset -p [-aAfFilnrtux] [name ...]",
    help: Some(help::TYPESET),
};

const DECLARE: Surface = Surface {
    spec: &DECLARE_SPEC,
    name: "declare",
    label: c"declare",
    marks_readonly: false,
    bare_violation: false,
};

const READONLY: Surface = Surface {
    spec: &READONLY_SPEC,
    name: "readonly",
    label: c"readonly",
    marks_readonly: true,
    bare_violation: true,
};

const TYPESET: Surface = Surface {
    spec: &TYPESET_SPEC,
    name: "typeset",
    label: c"typeset",
    marks_readonly: false,
    bare_violation: false,
};

/// The surface the command word names; `None` is not one of the three (the
/// dispatch table asks first, so this arm never answers it in practice).
pub(crate) fn of(command: &[u8]) -> Option<&'static Surface> {
    match command {
        b"declare" => Some(&DECLARE),
        b"readonly" => Some(&READONLY),
        b"typeset" => Some(&TYPESET),
        _ => None,
    }
}

impl Surface {
    /// The violation line this surface prints when a write door refuses one of
    /// its operands: the labelled form for `declare`/`typeset`, the bare one for
    /// `readonly` (measured).
    pub(crate) fn violation(&self, state: &ShellState, name: &ShortCStr) {
        if self.bare_violation {
            readonly::report(state, name);
        } else {
            readonly::report_labelled(state, self.label, name);
        }
    }
}
