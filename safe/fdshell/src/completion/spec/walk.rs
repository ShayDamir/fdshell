//! The argument walk: the preceding tokens against a spec, ending in
//! the outcome the current word completes from. Pure: no I/O, no
//! provider. A pending takes-argument flag owns the next token
//! whatever it starts with, so flag-name completion is gated on this
//! state, not on the current word's first byte.
//!
//! LESSONS: "A spec walk consumes flag values before it reads flag names (task #941)"

mod flag;

use alloc::vec::Vec;

use builtins::spec::{ArgKind, Flag, Spec};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Outcome<'a> {
    /// An already-typed flag the spec does not know: file fallback.
    Fallback,
    /// The last flag awaits a separate-word value.
    Pending {
        flag: &'a Flag<'a>,
        kind: ArgKind<'a>,
    },
    /// The current word is `--long=fragment`.
    Inline {
        flag: &'a Flag<'a>,
        key: &'a [u8],
        kind: ArgKind<'a>,
        fragment: &'a [u8],
    },
    /// The current word starts with `-` and `--` was not seen.
    FlagNames,
    /// The current word is an operand.
    Positional,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Walk<'a> {
    pub(crate) outcome: Outcome<'a>,
    /// Every flag actually encountered, for `single_use` filtering.
    pub(crate) seen: Vec<&'a Flag<'a>>,
}

pub(super) struct State<'a> {
    pending: Option<Pending<'a>>,
    terminated: bool,
    seen: Vec<&'a Flag<'a>>,
}

pub(super) struct Pending<'a> {
    flag: &'a Flag<'a>,
    kind: ArgKind<'a>,
}

/// Walk `words` (the tokens after the command word) and decide the
/// outcome for the current `word`.
pub(crate) fn walk<'a>(words: &[&'a [u8]], word: &'a [u8], spec: &'a Spec<'a>) -> Walk<'a> {
    let mut state = State {
        pending: None,
        terminated: false,
        seen: Vec::new(),
    };
    for &token in words {
        if let Some(outcome) = step(&mut state, token, spec) {
            return Walk {
                outcome,
                seen: state.seen,
            };
        }
    }
    Walk {
        outcome: flag::finish(&state, word, spec),
        seen: state.seen,
    }
}

fn step<'a>(state: &mut State<'a>, token: &'a [u8], spec: &'a Spec<'a>) -> Option<Outcome<'a>> {
    if state.pending.take().is_some() {
        return None;
    }
    if state.terminated || token == b"--" {
        state.terminated = true;
        return None;
    }
    if token.starts_with(b"--") && token.len() > 2 {
        return flag::long(state, token, spec);
    }
    if token.len() > 1 && token.first() == Some(&b'-') {
        return flag::short(state, token, spec);
    }
    None
}

pub(super) fn split_eq(token: &[u8]) -> (&[u8], Option<&[u8]>) {
    match token.iter().position(|&byte| byte == b'=') {
        Some(at) => (token.get(..at).unwrap_or(token), token.get(at + 1..)),
        None => (token, None),
    }
}

#[cfg(test)]
mod tests;
