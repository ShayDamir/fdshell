// mutants: -C --lib -C --test -C loops -C --test -C backslash -C --test -C cond_blocks -C --test -C procsub -- -E 'test(/^parse::/) | binary(loops) | binary(backslash) | binary(cond_blocks) | binary(procsub)'

//! The word-start `#` comment arm of the unquoted dispatch.

use super::super::{HeredocMask, State};
use crate::parse::comment::skip_comment;

impl State {
    /// Skip a word-start comment to its newline. The comment swallows
    /// the newline that ends its line, so the word behind it would
    /// never see the separator the line earned (task #189): emit it,
    /// and only where the text already holds a token. A cond
    /// continuation is split by the *segment* layer, so the tokenizer
    /// is handed the tail `#c\necho b` with none, and a separator
    /// there is a **leading** `;` — the cond layer reports
    /// `expected command` for it. The newline is read through the
    /// heredoc mask, so a body byte masked to a space never counts.
    pub(super) fn read_comment(
        &mut self,
        line: &[u8],
        bytes: &mut core::iter::Peekable<impl Iterator<Item = u8>>,
        mask: Option<&HeredocMask>,
    ) {
        // No token has accumulated yet, so there is nothing to emit.
        let consumed = skip_comment(bytes);
        self.pos += consumed - 1;
        self.fq = false;
        self.word_started = false;
        let last = mask
            .and_then(|m| m.byte(line, self.pos.saturating_sub(1)))
            .or_else(|| line.get(self.pos.saturating_sub(1)).copied());
        if last == Some(b'\n') && !self.tokens.is_empty() {
            self.push_separator(c";");
        }
        self.start = self.pos;
    }
}
