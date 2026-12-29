// mutants: --include-test fdshell --include-test loops --include-test backslash --include-test cond_blocks --include-test procsub

//! The `"` arm of the unquoted-byte dispatcher: an opening double quote
//! marks the word as quoted content and records where its span opened.

use super::State;

impl State {
    /// Open a `"` span on the current byte: the span is quoted word content,
    /// so a leading quote makes the word fully quoted (`fq`) and marks it as
    /// a word that counts even when it accumulates no bytes.
    pub(super) fn open_double_quote(&mut self) {
        if self.cur.is_empty() {
            self.fq = true;
        }
        self.word_quoted = true;
        self.in_quotes = true;
        self.word_started = true;
        self.span_open = self.cur.len();
        self.quote_start = Some(self.pos - 1);
    }
}
