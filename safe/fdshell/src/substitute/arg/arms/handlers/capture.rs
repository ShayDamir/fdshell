// mutants: --include-test fdshell --include-test colon --include-test unset_expand --include-test positional --include-test arith --include-test quotes --include-test procsub --include-test pattern

use error_stack::Report;

use crate::error::resolve::ResolveError;
use crate::substitute::backtick;
use crate::substitute::proc_subst;
use crate::substitute::subst_paren;

use crate::substitute::arg::Ex;

impl Ex<'_> {
    /// The capture arms' bookkeeping: record `[before, out.len())` as expansion
    /// bytes and re-sync `idx` to the stream. The mask is not padded — the
    /// handler appended a bit for every byte of its own output.
    pub(in crate::substitute::arg::arms) fn record(&mut self, before: usize) {
        self.origin.record(before, self.out.len());
        self.idx = self.peek.consumed();
    }

    /// The `$( … )` arm, its `(` eaten by the loop's guard: the capture
    /// machinery appends its own mask bits, so only `record` is left. The
    /// trigger byte's mask bit protects the output from splitting.
    pub(in crate::substitute::arg::arms) fn paren(
        &mut self,
        quoted: bool,
    ) -> Result<(), Report<ResolveError>> {
        let (peek, _, out, out_mask, _, cell, _, _) = self.parts();
        let before = out.len();
        subst_paren::handle_dollar_paren(peek, cell, out, out_mask, quoted)?;
        self.record(before);
        Ok(())
    }

    /// The `<(` / `>(` arms, their `(` eaten by the loop's guard, `dir` the
    /// trigger byte that chose the direction. The handler appends its own mask
    /// bits for the path it renders, so only `record` is left here, exactly as
    /// in `paren`; `quoted` is the trigger byte's bit, always the unquoted one
    /// because the dispatch's guard reads it (task #19).
    pub(in crate::substitute::arg::arms) fn proc_subst(
        &mut self,
        dir: u8,
        quoted: bool,
    ) -> Result<(), Report<ResolveError>> {
        let (peek, _, out, out_mask, _, cell, _, _) = self.parts();
        let before = out.len();
        proc_subst::handle(peek, dir, cell, out, out_mask, quoted)?;
        self.record(before);
        Ok(())
    }

    /// The `` ` … ` `` arm: the same capture machinery as `$( … )`, and the
    /// same record. The trigger byte's mask bit protects the output from
    /// splitting.
    pub(in crate::substitute::arg::arms) fn tick(
        &mut self,
        quoted: bool,
    ) -> Result<(), Report<ResolveError>> {
        let (peek, _, out, out_mask, _, cell, _, _) = self.parts();
        let before = out.len();
        backtick::handle(peek, cell, out, out_mask, quoted)?;
        self.record(before);
        Ok(())
    }
}
