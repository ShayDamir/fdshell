// mutants: -C --lib -C --test -C procsub -- -E 'test(/^parse::token_subst::/) | binary(procsub)'

use super::token::State;
use crate::error::parse::{ParseError, report_unexpected_eof};
use crate::paren_scan::scan_dollar_paren_body;
use error_stack::Report;

impl State {
    /// Read a `$(…)` command substitution into the current word.
    ///
    /// `quoted` is the mask bit of the region's bytes: `false` on the unquoted
    /// path, `true` when the region sits inside double quotes (task #130), so
    /// the substitution's output is protected from IFS splitting. The body is
    /// kept verbatim, quote bytes included — `cmd_subst` re-parses it.
    pub(super) fn read_dollar_paren(
        &mut self,
        bytes: &mut core::iter::Peekable<impl Iterator<Item = u8>>,
        line: &[u8],
        quoted: bool,
    ) -> Result<(), Report<ParseError>> {
        let start = self.pos - 1;
        self.push_masked(b'$', quoted)?;
        self.push_masked(b'(', quoted)?;
        bytes.next(); // consume '('
        self.pos += 1;
        let Some(body) = scan_dollar_paren_body(bytes) else {
            return Err(report_unexpected_eof(line, start));
        };
        // The stream consumed the body plus the closing `)`.
        self.pos += body.len() + 1;
        self.push_masked_run(&body, quoted)?;
        self.push_masked(b')', quoted)?;
        Ok(())
    }

    /// Read a `<(…)` / `>(…)` process substitution into the current word: the
    /// trigger byte `dir` and the whole region are one word, and every byte of
    /// it is unquoted — the region sits on the unquoted path only, since a
    /// quoted `"`/`'` breaks the pair (bash prints `"<(x)"` literally). The
    /// body is kept verbatim like `read_dollar_paren`'s and performed by the
    /// substitution pass (`substitute/proc_subst.rs`, task #19).
    pub(super) fn read_proc_subst(
        &mut self,
        bytes: &mut core::iter::Peekable<impl Iterator<Item = u8>>,
        line: &[u8],
        dir: u8,
    ) -> Result<(), Report<ParseError>> {
        let start = self.pos - 1;
        self.push_masked(dir, false)?;
        self.push_masked(b'(', false)?;
        bytes.next(); // consume '('
        self.pos += 1;
        let Some(body) = scan_dollar_paren_body(bytes) else {
            return Err(report_unexpected_eof(line, start));
        };
        // The stream consumed the body plus the closing `)`.
        self.pos += body.len() + 1;
        self.push_masked_run(&body, false)?;
        self.push_masked(b')', false)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests;
