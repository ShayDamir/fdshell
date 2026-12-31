// mutants: --include-test fdshell --include-test loops --include-test backslash --include-test cond_blocks --include-test procsub

mod comment;
mod folded_paren;
mod keyword;
mod quote;
mod region;
mod sep;

use alloc::vec::Vec;

use super::{HeredocMask, State};
use crate::bytes::{QUOTE, SQUOTE};
use crate::error::parse::ParseError;
use error_stack::Report;

impl State {
    /// Handle one unquoted byte of the line, updating the token state.
    pub(super) fn unquoted(
        &mut self,
        b: u8,
        line: &[u8],
        bytes: &mut core::iter::Peekable<impl Iterator<Item = u8>>,
        mask: Option<&HeredocMask>,
    ) -> Result<(), Report<ParseError>> {
        match b {
            // An unquoted `${ … }` region is one word: the separator bytes it
            // would split at are word bytes until its `}` closes the level
            // (`region.rs`, task #707). The `|` arm defers to the depth too
            // (task #777), and the `<(`/`>(` procsub pair only opens outside
            // a region; the `&`, bare `<`/`>` and `(` arms answer as word
            // bytes inside a region because the word is already started
            // (and never a reserved word).
            b' ' | b'\t' | b';' | b'\n' | b')' if self.brace_depth > 0 => self.region_byte(b)?,
            b' ' | b'\t' | b';' | b'\n' | b')' => self.separator(b),
            b'}' => self.close_brace()?,
            b'|' if self.brace_depth > 0 => self.region_byte(b)?,
            b'|' => {
                if self.pipe_token()? {
                    self.word_reset();
                    self.start = self.pos;
                }
            }
            // A `"` span is quoted word content, like the `'…'` span below.
            QUOTE => self.open_double_quote(),
            // A `'…'` span is literal word content: both quote bytes are
            // stripped and its bytes are masked, like a double-quoted span.
            SQUOTE => self.open_single(),
            // `$'…'` is bash's ANSI-C quoting (task #156): the pair arms the
            // span and contributes no byte, the `'` opens it on the next
            // iteration. `$"…"` keeps the POSIX-sh reading (the README family).
            b'$' if bytes.peek() == Some(&SQUOTE) => self.arm_ansi_c(),
            // `${` opens a braced region level: the two bytes are word bytes and
            // the depth makes the separator arm defer to the region.
            b'$' if bytes.peek() == Some(&b'{') => self.open_brace()?,
            b'$' if bytes.peek() == Some(&b'(') => {
                self.word_start();
                self.read_dollar_paren(bytes, line, false)?;
            }
            b'`' => {
                self.word_start();
                self.read_backtick(bytes, line)?;
            }
            // `#` starts a comment only at the beginning of a word; inside a
            // word it is a literal byte (colors, URLs, `${#var}`, …).
            b'#' if !self.word_started => self.read_comment(line, bytes, mask),
            // An unquoted escape pair: the pair is a word byte pair, so an
            // escaped `#` never starts a comment and a leading `\if` is never
            // a keyword token — except at the start of a word, where
            // `\<newline>` is bash's line-continuation join
            // ([`super::escape`]).
            b'\\' => {
                if !self.read_line_continuation(bytes) {
                    self.word_start();
                    self.read_escape(bytes)?;
                }
            }
            // `<(` / `>(`: the pair is one unit — the region it opens is the
            // word, and the substitution pass performs it (task #19). Both
            // bytes are unquoted and adjacent here; `\<(` is the escape pair's
            // and `"<(` the quote's, so neither reaches this arm.
            b'<' | b'>' if bytes.peek() == Some(&b'(') && self.brace_depth == 0 => {
                self.word_start();
                self.read_proc_subst(bytes, line, b)?;
            }
            // A `(` that **starts** a word and is not the `((` pair is the
            // control operator (task #750): it ends the word and emits `(` as a
            // separator token, the `)` twin. A `(` inside a word (`f(`, `m=(1`,
            // `a(1`) stays a word byte — the word model's shapes.
            b'(' if !self.word_started && bytes.peek() != Some(&b'(') => self.separator(b),
            // A metacharacter ends a **keyword word** (task #396): the one
            // word-break set, applied only to the reserved list so every other
            // word keeps the current segmentation. No separator token: the
            // stream is the one the spaced spelling already produced.
            b'&' | b'<' | b'>' | b'(' if self.keyword_run(b) => self.split_keyword_run(b)?,
            // A `(` joined to the word by a folded `\<newline>` pair is a
            // metacharacter position in bash's pre-tokenization fold
            // (task #871): `folded_paren` rejects it unless the folded shape
            // is a definer or an array literal.
            b'(' => self.folded_paren(bytes)?,
            _ => {
                self.word_start();
                self.push_masked(b, false)?;
            }
        }
        Ok(())
    }

    /// Word state after a separator: the next byte starts a fresh word, and the
    /// first quoted byte of the new word opens a quote region.
    pub(in crate::parse) fn word_reset(&mut self) {
        self.region_open = false;
        self.fq = false;
        self.word_quoted = false;
        self.word_started = false;
        self.brace_depth = 0;
        self.spans = Vec::new();
    }

    /// The current word starts unquoted.
    pub(super) fn word_start(&mut self) {
        self.fq = false;
        self.word_started = true;
    }
}
