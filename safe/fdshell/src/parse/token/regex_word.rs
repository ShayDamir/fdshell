// mutants: -C --lib -C --test -C block_redirect -C --test -C loops -- -E 'test(/^parse::/) | binary(block_redirect) | binary(loops)'

//! The conditional-mode byte router and the `=~` right-hand side's word rules
//! (task #756). A `[[ … ]]` body is tokenized by the statement tokenizer with
//! one mode flag on, and `=~` switches the **next** word into this sub-mode —
//! the shape `parse/token/step/region.rs` set for `${ … }`: this is a boundary
//! rule, not a third scanner, so every byte keeps the mask bit and the raw
//! offset it gets on the unquoted path and only the boundary decision moves.
//!
//! The rules are bash's, measured on 5.3.20: `|`, `{`, `}`, `,`, `!`, `.`, `*`,
//! `+`, `?`, `[`, `]`, `#` mid-word and every quote/escape/`$`-region are word
//! bytes; an unquoted `(` opens a matched pair whose bytes are word bytes
//! wholesale (`[[ "a;b" =~ (a;b) ]]` and `[[ "a&&b" =~ (a&&b) ]]` hold); a `)`
//! at pair depth 0, a bare `&`, `<` or `>`, a `;`, a newline and whitespace end
//! the word — the last three handing the grammar a token it refuses, which is
//! bash's syntax error in the rc-1 family `POSIX_COMPATIBILITY.md` records.

use super::{HeredocMask, State};
use crate::error::parse::ParseError;
use error_stack::Report;

impl State {
    /// The `[[ … ]]` body seed: the statement accumulator with the conditional
    /// mode on.
    pub(in crate::parse) fn conditional() -> Self {
        let mut state = Self::new();
        state.cond = true;
        state
    }

    /// The tokenizer loop's unquoted-byte entry: this sub-mode once a `=~`
    /// armed it, [`super::step::unquoted`] otherwise.
    pub(in crate::parse) fn dispatch(
        &mut self,
        b: u8,
        line: &[u8],
        bytes: &mut core::iter::Peekable<impl Iterator<Item = u8>>,
        mask: Option<&HeredocMask>,
    ) -> Result<(), Report<ParseError>> {
        if self.rhs_word {
            self.regex_word(b, line, bytes, mask)
        } else {
            self.unquoted(b, line, bytes, mask)
        }
    }

    /// One byte of the right-hand side at pair depth 0. A `${ … }` region owns
    /// its bytes ahead of every rule here (the `region.rs` rule).
    fn regex_word(
        &mut self,
        b: u8,
        line: &[u8],
        bytes: &mut core::iter::Peekable<impl Iterator<Item = u8>>,
        mask: Option<&HeredocMask>,
    ) -> Result<(), Report<ParseError>> {
        if self.brace_depth > 0 {
            return self.unquoted(b, line, bytes, mask);
        }
        if self.pair_depth > 0 {
            return self.pair_byte(b, line, bytes, mask);
        }
        match b {
            b'(' => {
                self.pair_depth = 1;
                self.region_byte(b)
            }
            b'|' => self.region_byte(b),
            // A `)` at pair depth 0 falls through to `unquoted`, whose `)`
            // arm calls the same `separator` (CATCHING_MUTANTS rule 15).
            b'&' | b'<' | b'>' => {
                self.stray(b);
                Ok(())
            }
            _ => self.unquoted(b, line, bytes, mask),
        }
    }

    /// One byte **inside** an open pair: `(` and `)` balance it, and every other
    /// byte — the statement's separators included — is a word byte, which is
    /// what makes `[[ "a&&b" =~ (a&&b) ]]` one word.
    fn pair_byte(
        &mut self,
        b: u8,
        line: &[u8],
        bytes: &mut core::iter::Peekable<impl Iterator<Item = u8>>,
        mask: Option<&HeredocMask>,
    ) -> Result<(), Report<ParseError>> {
        match b {
            b'(' => {
                self.pair_depth = self.pair_depth.saturating_add(1);
                self.region_byte(b)
            }
            b')' => {
                self.pair_depth = self.pair_depth.saturating_sub(1);
                self.region_byte(b)
            }
            b'|' | b';' | b'\n' | b' ' | b'\t' | b'&' | b'<' | b'>' => self.region_byte(b),
            _ => self.unquoted(b, line, bytes, mask),
        }
    }

    /// A byte that ends the word and hands the grammar a token it refuses:
    /// bash's syntax error, fdshell's `BracketUsage` family.
    fn stray(&mut self, b: u8) {
        // `pos - 1` as a `saturating_sub` method call: no operator to mutate
        // (CATCHING_MUTANTS rule 24).
        self.emit(self.pos.saturating_sub(1));
        self.word_reset();
        self.start = self.pos;
        let sep = match b {
            b'&' => c"&",
            b'<' => c"<",
            _ => c">",
        };
        self.push_separator(sep);
    }
}
