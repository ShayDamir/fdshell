// mutants: -C --lib -C --test -C redirect -- -E 'test(/^redirect::/) | binary(redirect)'

use alloc::vec::Vec;
use sys::ShortCStr;

use super::RedirectSource;
use crate::mask::MaskBit;

impl RedirectSource {
    /// Whether the source carries a target **word** the open pass must resolve
    /// (`Path` and a `&`-operator's `DupWord`): the open pass opens one entry
    /// for each of them, so the resolver reads the two families in lockstep
    /// (`redirect/resolve.rs`, task #370).
    pub fn is_word(&self) -> bool {
        matches!(self, Self::Path { .. } | Self::DupWord { .. })
    }

    pub fn var(name: impl Into<ShortCStr>) -> Self {
        Self::Var(name.into())
    }
    pub fn path(name: impl Into<ShortCStr>, mask: Vec<MaskBit>) -> Self {
        Self::path_word(name.into(), mask, Vec::new(), false)
    }
    /// The target word as the parser derived it (`parse/redirect/path_word.rs`):
    /// the word, its own quote mask, its zero-byte quote spans and its
    /// `quoted` flag — the same quadruple an argument word carries, so the
    /// target expands exactly like an argument (task #278).
    pub fn path_word(
        path: impl Into<ShortCStr>,
        mask: Vec<MaskBit>,
        spans: Vec<usize>,
        quoted: bool,
    ) -> Self {
        Self::Path {
            path: path.into(),
            mask,
            spans,
            quoted,
        }
    }
    pub fn here_string(word: impl Into<ShortCStr>, mask: Vec<MaskBit>, spans: Vec<usize>) -> Self {
        Self::HereString {
            word: word.into(),
            mask,
            spans,
        }
    }
    pub fn here_doc(body: impl Into<ShortCStr>, expand: bool) -> Self {
        Self::HereDoc {
            body: body.into(),
            expand,
        }
    }
    pub fn dup(from: i32) -> Self {
        Self::Dup(from)
    }
    /// The `&`-operator's operand word as the parser derived it: the same
    /// quadruple `path_word` carries, plus `io_number` — did the operator spell
    /// an fd number in front of itself (`redirect/path_word.rs` owns the slice).
    pub fn dup_word(
        word: impl Into<ShortCStr>,
        mask: Vec<MaskBit>,
        spans: Vec<usize>,
        quoted: bool,
        io_number: bool,
    ) -> Self {
        Self::DupWord {
            word: word.into(),
            mask,
            spans,
            quoted,
            io_number,
        }
    }
    pub fn close() -> Self {
        Self::Close
    }
}
