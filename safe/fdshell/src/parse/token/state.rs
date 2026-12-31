// mutants: --include-test fdshell --include-test block_redirect --include-test loops

//! The tokenizer's [`State`] accumulator: the word under construction, its
//! per-byte quote mask, the quote spans that contributed no bytes, and the
//! quote-state flags. The struct is the shared state of the byte-by-byte loop,
//! so every piece of the loop lives in an `impl State` block of its own module:
//! [`super::step`], [`super::escape`], [`super::single`], [`super::ansi_c`],
//! [`super::mask`] under `parse/token/`, and [`crate::parse::quotes`],
//! [`crate::parse::emit`],
//! [`crate::parse::token_subst`], [`crate::parse::token_pipe`],
//! [`crate::parse::backtick`] beside `parse/token.rs` — which is why the state
//! and its fields are `pub(in crate::parse)`: exactly the reach they had while
//! the struct itself sat in `parse/token.rs`. This file holds the state's
//! shape, its seed, and the end-of-line flush.

use super::Token;
use super::ansi_c::Shield;
use crate::error::parse::{ParseError, report_unbalanced_quote};
use crate::mask::MaskBit;
use alloc::vec::Vec;
use core::ffi::CStr;
use error_stack::Report;
use sys::ShortCStr;

/// Accumulator for the byte-by-byte tokenization loop.
pub(in crate::parse) struct State {
    pub(in crate::parse) tokens: Vec<Token>,
    pub(in crate::parse) cur: ShortCStr,
    /// Per-byte quote mask, parallel to `cur`: the quote state of every word
    /// byte (protected from IFS word splitting), with the byte that **starts**
    /// a quote region spelled out ([`super::mask`], task #285).
    pub(in crate::parse) mask: Vec<MaskBit>,
    /// Word-text indices at which a quote span closed with **no bytes**
    /// (`""`, `''`): invisible to the mask, recorded for the tilde rule
    /// (task #321, `substitute/tilde.rs`).
    pub(in crate::parse) spans: Vec<usize>,
    /// Word-text length when the current open quote pair started; a close at
    /// this length contributed no byte, so the index is recorded.
    pub(in crate::parse) span_open: usize,
    /// A quote region is open: the next quoted byte continues it, so it is not
    /// a region start ([`super::mask`], task #285).
    pub(in crate::parse) region_open: bool,
    pub(in crate::parse) in_quotes: bool,
    pub(in crate::parse) quote_start: Option<usize>,
    /// Inside a `'…'` span: its bytes are literal and masked (see
    /// [`super::single`]).
    pub(in crate::parse) in_single: bool,
    /// Byte index of the open `'`, for the unbalanced-quote report.
    pub(in crate::parse) single_start: Option<usize>,
    /// The `$'` trigger was consumed; the `'` that opens the next span opens it
    /// as an ANSI-C span ([`super::ansi_c`], task #156).
    pub(in crate::parse) ansi_pending: bool,
    /// The open `'…'` span is a `$'…'` one: its escapes are decoded and its
    /// escaped `'` does not close it.
    pub(in crate::parse) ansi_span: bool,
    /// The escape state carried between the bytes of an open `$'…'` span.
    pub(in crate::parse) ansi_shield: Shield,
    pub(in crate::parse) fq: bool,
    /// The current word contained double quotes, so it counts as one word
    /// even when it accumulated no bytes (e.g. `""`).
    pub(in crate::parse) word_quoted: bool,
    pub(in crate::parse) word_started: bool,
    /// Open **unquoted** `${ … }` levels: a braced region is one word, so the
    /// separator arm defers to this depth ([`super::step::region`]) and the
    /// depth is cleared with the word flags at every boundary. The rule is the
    /// body scanner's sibling rule (`substitute/brace/scan.rs`): `${` opens a
    /// level, `}` closes one, and a plain `{`/`(` opens nothing.
    pub(in crate::parse) brace_depth: usize,
    /// A `[[ … ]]` body: a `=~` arms the ERE-word sub-mode
    /// ([`super::regex_word`], task #756). The statement tokenizer never sets
    /// it, so `echo x =~ (a|b)` tokenizes exactly as it does today.
    pub(in crate::parse) cond: bool,
    /// Open `[[ … ]]` regions on the statement surface: a bare `[[` word
    /// raises it and a bare `]]` word lowers it ([`crate::parse::emit`]),
    /// so the fold-created-`(` guard knows it is inside a conditional
    /// command even when the whole statement (`if [[ … ]]`, a cond part)
    /// is tokenized before the body is extracted (task #871).
    pub(in crate::parse) bracket_depth: usize,
    /// The `=~` right-hand side is the next word, so its unquoted bytes take
    /// the ERE-word boundary rules instead of the statement's.
    pub(in crate::parse) rhs_word: bool,
    /// Open `(` levels of that word: inside one, the statement's separator
    /// bytes are word bytes (measured: `[[ "a;b" =~ (a;b) ]]` holds).
    pub(in crate::parse) pair_depth: usize,
    pub(in crate::parse) start: usize,
    pub(in crate::parse) pos: usize,
}

impl State {
    pub(in crate::parse) fn new() -> Self {
        Self {
            tokens: Vec::new(),
            cur: ShortCStr::new(),
            mask: Vec::new(),
            spans: Vec::new(),
            span_open: 0,
            region_open: false,
            in_quotes: false,
            quote_start: None,
            in_single: false,
            single_start: None,
            ansi_pending: false,
            ansi_span: false,
            ansi_shield: Shield::None,
            fq: false,
            word_quoted: false,
            word_started: false,
            brace_depth: 0,
            cond: false,
            bracket_depth: 0,
            rhs_word: false,
            pair_depth: 0,
            start: 0,
            pos: 0,
        }
    }

    /// Push a one-byte separator token: `;` (a `;` byte or a newline), `)` and
    /// `|` all have the same shape — the token text, the byte range it occupies,
    /// no quote region and no zero-byte span.
    pub(in crate::parse) fn push_separator(&mut self, sep: &'static CStr) {
        self.tokens.push(Token {
            word: sep.into(),
            start: self.pos - 1,
            end: self.pos,
            fully_quoted: false,
            mask: Vec::new(),
            spans: Vec::new(),
        });
    }

    /// End of line: an open quote is an error; otherwise flush the tail.
    /// Reachable only inside `parse::token` — the loop's own `tokenize` is its
    /// single caller, as it was while this `impl` sat in `parse/token.rs`.
    pub(in crate::parse::token) fn finish(
        mut self,
        line: &[u8],
    ) -> Result<Vec<Token>, Report<ParseError>> {
        if self.in_quotes {
            return Err(report_unbalanced_quote(line, self.quote_start.unwrap_or(0)));
        }
        if self.in_single {
            return Err(report_unbalanced_quote(
                line,
                self.single_start.unwrap_or(0),
            ));
        }
        self.emit(line.len());
        Ok(self.tokens)
    }
}
