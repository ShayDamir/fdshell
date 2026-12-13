// mutants: -C --lib -C --test -C strict -- -E 'test(/^redirect::open::/) | binary(strict)'

//! The classification of a `&`-operator's **operand word** (task #370): the
//! open pass resolves the word on the target surface and asks here what it
//! means. bash's rule is one rule for every spelling — all digits dup, `-`
//! closes, anything else is a file **only** when the operator carries no
//! io-number and the direction is `>`; every `<&word` and every io-numbered
//! `>&word` is `ambiguous redirect` naming the word as written.

use crate::error::redirect::OpenRedirectError;
use crate::redirect::RedirectDef;
use crate::redirect::RedirectSource;
use crate::redirect::fdnum;
use error_stack::{Report, bail};
use sys::ShortCStr;

/// What one operand word means once its name is resolved.
pub(super) enum Class {
    /// Open the name as a file (the def's own direction supplies the flags).
    File,
    /// Dup the descriptor `n` the preceding defs left.
    Dup(i32),
    /// Close the def's target descriptor.
    Close,
}

/// Classify the resolved `name` of one def's operand word. The digit reading is
/// [`fdnum::number`], the ONE predicate the parse fast path shares, so `2>&1`
/// and `2>&$(echo 1)` cannot drift; the `Close`/`Dup` answers name the **def**,
/// so the file arm keeps the def's direction for its flags.
pub(super) fn classify(
    def: &RedirectDef,
    name: &ShortCStr,
    word: &ShortCStr,
) -> Result<Class, Report<OpenRedirectError>> {
    if let Some(from) = fdnum::number(name) {
        return Ok(Class::Dup(from));
    }
    if name.eq_bytes(b"-") {
        return Ok(Class::Close);
    }
    if ambiguous(def) {
        bail!(OpenRedirectError::AmbiguousRedirect { name: word.clone() });
    }
    Ok(Class::File)
}

/// bash's file-word rule: a non-numeric, non-`-` operand is a file only when the
/// operator has **no** io-number and the operator's direction is `>`. A `Path`
/// def is never ambiguous here — its word reached this point already resolved.
fn ambiguous(def: &RedirectDef) -> bool {
    match &def.source {
        RedirectSource::DupWord { io_number, .. } => *io_number || !def.write_flag(),
        _ => false,
    }
}
