// mutants: --include-test fdshell --include-test block_redirect --include-test loops

use super::Token;
use super::token::State;

impl State {
    /// Emit the current token buffer as a token, then reset it.
    ///
    /// The word may be empty: a word started by double quotes (`""`) is one
    /// empty word, reported via `word_quoted`.
    ///
    /// `end` is the exclusive byte position after the token's raw (quoted) text.
    ///
    /// In a `[[ … ]]` body the emitted word is also the `=~` trigger: a word
    /// whose **raw span** is exactly `=~` arms the ERE-word sub-mode for the
    /// next emitted word, and that word consumes and clears the arm — so
    /// `[[ x =~  a ]]` (two spaces) still delivers `a`, and `=~a`, `= ~` and
    /// `"=~"` never arm it (LESSONS: "A separator-shaped word needs the span
    /// gate").
    pub(super) fn emit(&mut self, end: usize) {
        if !self.cur.is_empty() || self.word_quoted {
            let token = Token {
                word: core::mem::take(&mut self.cur),
                start: self.start,
                end,
                fully_quoted: self.fq,
                mask: core::mem::take(&mut self.mask),
                spans: core::mem::take(&mut self.spans),
            };
            self.arm(token.span_word(b"=~"));
            self.track_bracket(&token);
            self.tokens.push(token);
        }
    }

    /// A bare `[[` word opens a conditional region and a bare `]]` word
    /// closes one on the statement surface (task #871): the raw-span gate
    /// keeps a quoted `"[["`, a glued `[[a` and an escaped spelling word
    /// data, and the depth saturates so a stray `]]` underflows nothing.
    /// The fold-created-`(` guard reads the depth, which is what exempts
    /// `[[ … ]]` bodies tokenized in statement mode (before
    /// `bracket/lex.rs` re-tokenizes the body in conditional mode).
    fn track_bracket(&mut self, token: &Token) {
        if token.span_word(b"[[") {
            self.bracket_depth = self.bracket_depth.saturating_add(1);
        } else if token.span_word(b"]]") {
            self.bracket_depth = self.bracket_depth.saturating_sub(1);
        }
    }

    /// The `=~` arm: the right-hand side is the next word, or this word **is**
    /// the right-hand side and the arm clears with it.
    fn arm(&mut self, is_operator: bool) {
        if !self.cond {
            return;
        }
        if self.rhs_word {
            self.rhs_word = false;
            self.pair_depth = 0;
        } else if is_operator {
            self.rhs_word = true;
        }
    }
}
