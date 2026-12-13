// mutants: -C --lib -C --test -C procsub -- -E 'test(/^scan::/) | binary(procsub)'

use super::ScanState;
use crate::bytes::SQUOTE;

mod bracket;
mod single;
mod subst;

impl ScanState {
    /// Fold the character at `i` into the state and return the next position
    /// to scan.
    ///
    /// Toggles quotes and backticks and tracks `$( )` / `(( ))` / `[[ ]]`
    /// depth. A `$(` pair and a top-level `((` pair are consumed together,
    /// advancing two positions, and so is the `[[` opener of the conditional
    /// command (task #457), whose `]]` lowers the depth the same way. So is an
    /// escape pair `\X`: the backslash shields the next byte from every
    /// byte-level rule, so it never toggles a quote, ends a word, or closes a
    /// paren.
    ///
    /// Inside double quotes a nested `$( … )`, `${ … }` or `` ` … ` `` region
    /// is consumed whole (task #130): the region is one unit, so its inner
    /// quote, `;`, `|`, `&&`, `<`/`>` and `<<` are data, never separators.
    ///
    /// A `'…'` span is opaque the same way (task #141), byte by byte, through
    /// [`single::advance_single`]: a plain span's backslash is literal and
    /// shields nothing; a `$'…'` span's is not (task #156).
    pub(crate) fn advance(&mut self, line: &[u8], i: usize) -> usize {
        let b = line.get(i).copied().unwrap_or(0);
        if self.in_single {
            return single::advance_single(self, line, i);
        }
        let bare = !self.in_quote && !self.in_backtick;
        if b == SQUOTE && !self.in_quote {
            self.in_single = true;
            self.word_active = true;
            return i + 1;
        }
        if b == b'\\' {
            // The pair is consumed together; a trailing `\` at end of line
            // clamps to `line.len()` so the caller's end-of-line boundary
            // still fires and flushes the word.
            self.word_active = true;
            return (i + 2).min(line.len());
        }
        if self.in_quote
            && let Some(resume) = subst::skip_quoted_region(line, i)
        {
            // The region's bytes are word content; the outer quote stays
            // open across the region, and `paren_depth` is untouched (the region
            // is consumed whole, not nested).
            self.word_active = true;
            return resume;
        }
        if b == b'"' {
            self.in_quote = !self.in_quote;
            self.word_active = true;
            i + 1
        } else if bare && b == b'$' {
            single::advance_dollar(self, line, i)
        } else if bare && matches!(b, b'<' | b'>') && line.get(i + 1) == Some(&b'(') {
            // `<( … )` / `>( … )`: the pair is consumed together, like `$(`, so
            // every byte scanner riding this state treats the region as one
            // unit — its `;`, `|`, `&&`, newline and `)` are data (task #19).
            self.paren_depth = self.paren_depth.saturating_add(1);
            self.word_active = true;
            i + 2
        } else if let Some(next) = bracket::region(self, line, i, bare) {
            // `[[ … ]]`: the region arms of [`bracket`], ahead of the `(` arms —
            // a `[[` is not a `(`, and its `]]` must be seen before the paren
            // arms would read the bytes as one.
            next
        } else if bare && b == b'(' && self.paren_depth == 0 && line.get(i + 1) == Some(&b'(') {
            // `((…))` arithmetic command: consumed together, like `$(`.
            self.paren_depth = 1;
            self.word_active = true;
            i + 2
        } else if bare && b == b'(' {
            let nested = self.paren_depth > 0;
            if nested {
                self.paren_depth = self.paren_depth.saturating_add(1);
            }
            self.word_active = nested;
            i + 1
        } else if bare && b == b')' {
            let closed_sub = self.paren_depth > 0;
            self.paren_depth = self.paren_depth.saturating_sub(1);
            self.word_active = closed_sub;
            i + 1
        } else if bare && b == b'`' {
            self.in_backtick = true;
            self.word_active = true;
            i + 1
        } else if self.in_backtick && b == b'`' {
            self.in_backtick = false;
            self.word_active = true;
            i + 1
        } else {
            self.word_active = !is_word_break(b);
            i + 1
        }
    }
}

/// A byte that ends the current word, so the next byte starts a new one
/// (whitespace or an unquoted shell metacharacter).
pub(super) fn is_word_break(b: u8) -> bool {
    b.is_ascii_whitespace() || matches!(b, b';' | b'|' | b'&' | b'<' | b'>')
}

#[cfg(test)]
mod tests;
