// mutants: -C --lib -C --test -C function_keyword -- -E 'test(/^parse::function_block::/) | binary(function_keyword)'

//! The definer-name rule (task #166), applied to the word sitting in the name
//! slot of a definition the production matches. bash's definer check is **wider**
//! than the plain identifier rule — `x-y()`, `1abc()`, `x*y()`, `f[g]()`, `f/g()`,
//! `f~g()`, `.fg()` and `..()` all define fine — and what it refuses is an
//! expansion in the name: `a$b()`, `$F()`, `function a$b`, `function $F`, and the
//! empty name. The byte-level scan keeps *claiming* such a word (task #277,
//! LESSONS: "A byte-level word rule must be stated over the unit the tokenizer
//! emits"); the refusal is this file's, and it is reported by
//! [`crate::parse::dispatch`]. Quote bytes stay the word gate's (task #247) and a
//! `$( … )` region stays [`super::definer_region`]'s, so both messages keep their
//! own owners.

use crate::ident;
use crate::keywords::name_len;
use crate::parse::Token;
use sys::ShortCStr;

/// The name of a name slot the definer rule refuses, as the script wrote it: the
/// raw span up to the name the scan claims — for the POSIX `name( )` form that is
/// the span **without** its `(`, which is what bash prints (`a\$b() { …; }` is
/// reported as `` `a\$b' ``). `None` = the production does not match, or the name
/// passes.
pub(crate) fn invalid_name(tokens: &[Token], line: &[u8]) -> Option<ShortCStr> {
    let slot = super::definer_region::name_slot(tokens, line)?;
    let len = name_len(slot.word.as_bytes().ok()?)?;
    let written = line.get(slot.start..slot.start + len)?;
    if ident::is_valid_definer_name(written) {
        return None;
    }
    ShortCStr::from_vec(written.to_vec()).ok()
}
