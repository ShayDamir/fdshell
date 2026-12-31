//! The fold-created `(` guard of the unquoted-byte dispatcher (task #871):
//! bash removes every `\<newline>` pair **before** tokenizing, so a `(` that
//! reaches the word only because the pair in front of it folds away sits at a
//! metacharacter position there and is a syntax error — `echo $+` + pair +
//! `(1+2)` is rc 2 in bash, not the word `$+(1+2)` the pair kept in the word
//! text. The direct spelling (`echo $+(1+2)`, `echo a(1)`) stays word data:
//! this guard fires only when the word's tail **is** the folded pair.
//!
//! Two folded shapes stay word data, the direct spellings' shapes: a definer
//! (`f\<newline>()`) and an array literal (`m=\<newline>(…)`) — both read
//! through the fold already, so the guard's job is to stop the fold from
//! *creating* a group, not to re-litigate the word model (task #750).

use alloc::borrow::Cow;

use super::State;
use crate::bytes::continuation::continuations_folded;
use crate::error::parse::ParseError;
use crate::ident::is_valid_identifier;
use crate::mask::MaskBit;
use error_stack::{Report, bail};

impl State {
    /// A `(` after a word is a word byte, except when the word ends in an
    /// unquoted `\<newline>` pair: the pair joins the `(` to the preceding
    /// word only in the folded text, where the `(` is a metacharacter. The
    /// `${ … }` region and the `[[ … ]]` conditional keep their own `(` rules,
    /// so the guard never fires inside them: `cond` covers the body's own
    /// conditional-mode re-tokenization, and `bracket_depth` (set by
    /// [`crate::parse::emit`] on a bare `[[` word) covers the statement-mode
    /// tokenization of the whole statement that precedes it.
    pub(super) fn folded_paren(
        &mut self,
        bytes: &mut core::iter::Peekable<impl Iterator<Item = u8>>,
    ) -> Result<(), Report<ParseError>> {
        if self.brace_depth > 0 || self.cond || self.bracket_depth > 0 || !self.ends_in_pair() {
            return self.word_byte_paren();
        }
        let folded = self.folded_prefix();
        if is_definer_fold(&folded, bytes) || is_array_fold(&folded) {
            return self.word_byte_paren();
        }
        bail!(ParseError::LineContinuationParen)
    }

    /// Push the `(` as the ordinary word byte the `_` fallthrough would.
    fn word_byte_paren(&mut self) -> Result<(), Report<ParseError>> {
        self.word_start();
        self.push_masked(b'(', false)
    }

    /// The word's tail is an unquoted `\<newline>` pair: both bytes are the
    /// last two of `cur`, both mask bits `Unquoted` — the `read_escape` shape.
    /// A pair inside a `'…'` span never reaches this dispatch as unquoted
    /// bytes, and a double-quoted pair goes through `quoted_char`.
    fn ends_in_pair(&self) -> bool {
        // `len` is the pair's `\` index; the newline is `len + 1`.
        let Some(len) = self.cur.len().checked_sub(2) else {
            return false;
        };
        self.cur.get_byte(len) == Some(b'\\')
            && self.cur.get_byte(len + 1) == Some(b'\n')
            && self.mask.get(len) == Some(&MaskBit::Unquoted)
            && self.mask.get(len + 1) == Some(&MaskBit::Unquoted)
    }

    /// The word as bash folds it, minus the trailing pair: every bare pair in
    /// the prefix dropped, so the definer/array shapes read off one fold.
    fn folded_prefix(&self) -> Cow<'_, [u8]> {
        // Only called after `ends_in_pair`, so the word has at least the
        // pair's two bytes and `as_bytes` answers: the fallbacks are for the
        // type, not a reachable state.
        let bytes = self.cur.as_bytes().unwrap_or(&[]);
        let prefix = bytes.get(..bytes.len().saturating_sub(2)).unwrap_or(&[]);
        continuations_folded(prefix, None)
    }
}

/// The definer shape behind a fold: the folded prefix is a valid identifier
/// and the byte after the `(` is `)` — `f\<newline>()` defines, while
/// `f\<newline>(1)` does not. Shape-only, as the direct `echo f()` leniency
/// is; the guard does not check command position.
fn is_definer_fold(
    folded: &[u8],
    bytes: &mut core::iter::Peekable<impl Iterator<Item = u8>>,
) -> bool {
    is_valid_identifier(folded) && bytes.peek() == Some(&b')')
}

/// The array-literal shape behind a fold: the folded prefix is
/// `<identifier>=` (the append sign allowed, as `opens` reads it).
fn is_array_fold(folded: &[u8]) -> bool {
    let Some(name) = folded.strip_suffix(b"=") else {
        return false;
    };
    let name = name.strip_suffix(b"+").unwrap_or(name);
    is_valid_identifier(name)
}
