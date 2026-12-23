// mutants: -C --lib -- -E 'test(/^parse::/)'

//! The unquoted `${ … }` region arm of the unquoted-byte dispatcher (task
//! #707): a braced region is **one word**, so the bytes that would end a word
//! inside it are word bytes and the depth the separator arm defers to is raised
//! here and lowered by the `}` that closes the region.
//!
//! The rule is bash's and the body scanner's sibling rule
//! (`substitute/brace/scan.rs`): `${` opens a level and its `}` closes one, a
//! `$(` and a `` `…` `` span are consumed whole by the readers that already own
//! them, and a **plain** `{` or `(` opens nothing — `region_scan/brace.rs`
//! counts a plain `{`/`(` as a level, which is *not* this rule (measured:
//! `v="a{b}c"; ${v#a{b} x}` is two words). Every byte keeps the mask bit and the
//! raw offset it gets on the unquoted path today, so the region is still
//! tokenized byte by byte and only the **boundary** decision moves.
//!
//! The depth is the third half of the word-boundary contract: a boundary moves
//! `start` **and** the word flags, so `word_reset` clears it with the flags and
//! the region's own bytes never reset it (LESSONS: "Token spans are the contract
//! of the pre-parse rewrites: every word boundary must move `start` as well as
//! the word flags"). Both layers now defer to the region: the byte scanner
//! consumes an unquoted `${ … }` whole via `region_scan::scan_brace_at`
//! (task #777), and the tokenizer defers the `|` and `<(`/`>(` arms to
//! `brace_depth` here. The two predicates still differ — a plain `{`/`(`
//! counts as nesting in `region_scan`, not in `brace_depth` — so the byte
//! scanner's fallback asymmetry stays, even though the boundary rule is
//! shared.

use super::State;
use crate::error::parse::ParseError;
use error_stack::Report;

impl State {
    /// `${` opens a level. Both bytes are ordinary word bytes — `$` already is
    /// one on the unquoted path — and the depth is what makes the separator arm
    /// defer to the region until its `}`.
    pub(super) fn open_brace(&mut self) -> Result<(), Report<ParseError>> {
        self.word_start();
        self.push_masked(b'$', false)?;
        self.brace_depth = self.brace_depth.saturating_add(1);
        Ok(())
    }

    /// A separator byte written **inside** a region: the word byte it is outside
    /// one, with the depth untouched — the region is one word, so only its `}`
    /// ends it.
    pub(in crate::parse) fn region_byte(&mut self, b: u8) -> Result<(), Report<ParseError>> {
        self.word_start();
        self.push_masked(b, false)
    }

    /// The `}` of a region: a word byte that lowers the depth by one. The clamp
    /// is `saturating_sub`, so a plain `}` outside any region stays the word byte
    /// it is today — no guard and no comparison for a mutant to move
    /// (rules 3/22/24, task #513).
    pub(super) fn close_brace(&mut self) -> Result<(), Report<ParseError>> {
        self.word_start();
        self.push_masked(b'}', false)?;
        self.brace_depth = self.brace_depth.saturating_sub(1);
        Ok(())
    }
}
