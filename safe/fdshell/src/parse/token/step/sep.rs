// mutants: -C --lib -C --test -C subshell -- -E 'test(/^parse::/) | binary(subshell)'

//! The separator/terminator arm of the unquoted-byte dispatcher: the bytes that
//! end a word, three of which also emit a separator token. The `&`, `<` and `>`
//! bytes stay word bytes here — except when the accumulated word is exactly a
//! reserved word, which [`super::keyword`] ends at the metacharacter (task
//! #396) — and the `(` byte joins the arm only at a **word start** (task #750,
//! [`super::unquoted`]'s guard), so a word-internal `(` stays word data.

use super::State;

impl State {
    /// The `b' ' | b'\t' | b';' | b'\n' | b')' | b'('` arm: the word ends at the
    /// byte **before** the separator, the word state resets, and `;`, a newline,
    /// `)` and `(` emit their separator token — a newline and a `;` byte become
    /// the `;` token, `)` and `(` keep their own text; a space or tab only ends
    /// the word.
    pub(in crate::parse) fn separator(&mut self, b: u8) {
        let needs_sep = b == b';' || b == b'\n' || b == b')' || b == b'(';
        self.emit(self.pos - 1);
        self.word_reset();
        self.start = self.pos;
        if needs_sep {
            let sep = match b {
                b')' => c")",
                b'(' => c"(",
                _ => c";",
            };
            self.push_separator(sep);
        }
    }
}
