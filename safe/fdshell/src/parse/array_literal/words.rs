// mutants: --test-lib

//! The word-level predicates of the array arm (task #422, extended by #800):
//! which word opens a region, which word closes it, what its first element is,
//! and when the whole statement is the arm's. The assembly walk itself is
//! [`super::detect`].
//!
//! The two claims — [`opens`] and [`closes`] — have **one** owner and two
//! callers: the token-level arm ([`Token::open_word`], [`super::absorb`]) and
//! the declaration surfaces' operand walk (`crate::array_operand`), which reads
//! the same signals off a borrowed word view. A quoted `")"` is word *data* on
//! both, so the two surfaces cannot drift (task #800 R6).

use alloc::vec::Vec;

mod fold;

use crate::mask::{MaskBit, quoted_at};
use crate::parse::Token;
use crate::parse::envassign;
use sys::ShortCStr;

use super::{ArrayAssign, ArrayWord};

/// One word as a borrowed view: the text, mask, spans and quoted flag the
/// tokenizer wrote (the parallel plumbing of `parse.rs`), so the predicates read
/// the same signals whether they are handed a token or one of a command's
/// arguments.
pub(crate) struct WordRef<'a> {
    pub(crate) text: &'a ShortCStr,
    pub(crate) mask: &'a [MaskBit],
    pub(crate) spans: &'a [usize],
    pub(crate) quoted: bool,
}

impl<'a> WordRef<'a> {
    /// The view of one token.
    pub(crate) fn of_token(tok: &'a Token) -> Self {
        Self {
            text: &tok.word,
            mask: &tok.mask,
            spans: &tok.spans,
            quoted: tok.fully_quoted,
        }
    }
}

/// Does this word open a `NAME=(` region? An assignment word by `envassign`'s
/// one name predicate, whose value starts with an **unquoted** `(` — read from
/// the word's mask at that byte, never derived. The name may end with `+`.
/// Bare `\<newline>` pairs between `=` and `(` fold away (task #871,
/// [`fold`]), exactly as bash removed them before tokenizing.
pub(crate) fn opens(word: &WordRef) -> Option<ArrayAssign> {
    if !envassign::is_env_assign(word.text) {
        return None;
    }
    let (name, value) = word.text.split_once_byte(b'=')?;
    let skip = fold::open_skip(&value, word.mask, name.len() + 1)?;
    let open = name.len() + 1 + skip;
    let value = value.get(skip..)?;
    // The trailing-`+` rule has a **second** owner: `run_dispatch/assign_str.rs`
    // strips the same suffix for the scalar append, and needs the base's value
    // too — which `ends_with` does not give — so it re-derives the test there
    // instead of sharing this one. Two spellings of one rule; change both.
    let append = name.ends_with(b"+");
    let name = if append {
        name.get(..name.len() - 1)?
    } else {
        name
    };
    let mut assign = ArrayAssign {
        name,
        append,
        elements: Vec::new(),
    };
    first_element(&mut assign, value, word.mask, word.spans, word.quoted, open);
    Some(assign)
}

/// Is this word the region's closing `)`? The token arm's `)` test **plus the
/// mask gate**: a standalone quoted `")"` word is word *data* — bash measures
/// `a=(1 ")")` as two elements — so only an unquoted `)` ends a region (task
/// #800 R6).
pub(crate) fn closes(word: &WordRef) -> bool {
    word.text.eq_bytes(b")") && !quoted_at(word.mask, 0)
}

/// The arm's decision at the statement's end: a completed region means the whole
/// statement was array-assignment words (`a=(1) b=(2)`, which bash answers
/// `1-2`); no completed region is the ordinary walk's.
pub(super) fn all_array(assigns: &[ArrayAssign]) -> Option<Vec<ArrayAssign>> {
    (!assigns.is_empty()).then(|| assigns.to_vec())
}

/// The `name=(` word that opens a region — [`opens`] on this token's own view,
/// the one owner of the predicate (task #800 R6).
impl Token {
    pub(in crate::parse) fn open_word(&self) -> Option<ArrayAssign> {
        opens(&WordRef::of_token(self))
    }
}

/// A later word of the region, kept whole: its own text, mask, spans and quoted
/// flag (the parallel plumbing again — the runtime expands it as its own word).
pub(crate) fn push(assign: &mut ArrayAssign, word: &WordRef) {
    assign.elements.push(ArrayWord {
        text: word.text.clone(),
        mask: word.mask.to_vec(),
        spans: word.spans.to_vec(),
        quoted: word.quoted,
    });
}

/// The region's first element word: the value with its `(` stripped, the mask
/// and spans sliced at the existing `value_mask` / `value_spans` offset — the
/// `=`'s, plus the `(`. A word that carried no bytes and no quote material is no
/// element (`a=()` is bash's empty array); a `""` pair is one.
fn first_element(
    assign: &mut ArrayAssign,
    value: ShortCStr,
    mask: &[MaskBit],
    spans: &[usize],
    fq: bool,
    open: usize,
) {
    let Some(text) = value.get(1..) else {
        return;
    };
    if text.is_empty() && spans.is_empty() && !fq {
        return;
    }
    assign.elements.push(ArrayWord {
        text,
        mask: envassign::value_mask(mask, open),
        spans: envassign::value_spans(spans, open),
        quoted: fq,
    });
}

#[cfg(test)]
mod tests;
