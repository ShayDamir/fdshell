//! The outcome's answer: suppression first, then the kind's
//! rendering. Fish `-x`/`-F`: a `File` kind with `no_file` answers
//! nothing; `Values` and `Free` are unaffected.

use alloc::vec::Vec;

use super::super::Provider;
use super::render;
use super::walk::{Outcome, Walk};
use builtins::spec::{ArgKind, Spec};

pub(super) fn answer(
    walk: Walk<'_>,
    spec: &Spec<'_>,
    files: &dyn Provider,
    buffer: &[u8],
    cursor: usize,
    word: &[u8],
) -> Vec<Vec<u8>> {
    match walk.outcome {
        Outcome::Fallback => files.candidates(buffer, cursor, word),
        Outcome::Pending { flag, kind } => {
            kind_answer(kind, flag.no_file, word, files, buffer, cursor)
        }
        Outcome::Positional => {
            kind_answer(spec.positional, spec.no_file, word, files, buffer, cursor)
        }
        Outcome::Inline {
            flag,
            key,
            kind,
            fragment,
        } => render::inline(
            key,
            kind_answer(kind, flag.no_file, fragment, files, buffer, cursor),
        ),
        Outcome::FlagNames => render::flag_names(spec, &walk.seen, word),
    }
}

fn kind_answer(
    kind: ArgKind,
    no_file: bool,
    fragment: &[u8],
    files: &dyn Provider,
    buffer: &[u8],
    cursor: usize,
) -> Vec<Vec<u8>> {
    if no_file && matches!(kind, ArgKind::File) {
        Vec::new()
    } else {
        render::from_kind(kind, fragment, files, buffer, cursor)
    }
}
