// mutants: -C --lib -- -E 'test(/^regex::/) | test(/^tests::bracket::/)'

//! The repetition level: `atom ('*' | '+' | '?' | interval)*`. The intervals are
//! the host libc's, quirks included — every row below was measured against bash
//! 5.3.20 on this host, and the engine reproduces them rather than POSIX's
//! stricter reading: `{,m}` and `{,}` mean `{0,m}`, an empty alternative is
//! accepted, and `{n,m}` with `n > m`, `{x}`, an unclosed `{` and a leading
//! interval are all malformed patterns.

use alloc::boxed::Box;
use error_stack::{Report, bail};

use super::Parser;
use crate::error::cmd::CmdError;
use crate::regex::ast::Node;

impl Parser<'_> {
    /// `rep := atom rep_tail*`: every operator applies to the atom in front of
    /// it, and several in a row nest (`a**` is `(a*)*`, which the host accepts).
    pub(super) fn rep(&mut self, depth: u32) -> Result<Node, Report<CmdError>> {
        let mut node = self.atom(depth)?;
        while self.peek().is_some() {
            if self.is(self.pos, b'*') {
                self.pos += 1;
                node = Node::Rep {
                    node: Box::new(node),
                    min: 0,
                    max: None,
                };
            } else if self.is(self.pos, b'+') {
                self.pos += 1;
                node = Node::Rep {
                    node: Box::new(node),
                    min: 1,
                    max: None,
                };
            } else if self.is(self.pos, b'?') {
                self.pos += 1;
                node = Node::Rep {
                    node: Box::new(node),
                    min: 0,
                    max: Some(1),
                };
            } else if self.is(self.pos, b'{') {
                let (min, max) = self.interval()?;
                node = Node::Rep {
                    node: Box::new(node),
                    min,
                    max,
                };
            } else {
                break;
            }
        }
        Ok(node)
    }

    /// `{n}`, `{n,m}`, `{n,}`, `{,m}` and `{,}`, as `(min, max)` with `None` the
    /// unbounded max. The count is `u32` and [`super::super::nfa`] caps the
    /// program size, so a pathological interval reports the malformed pattern
    /// instead of exhausting the address space.
    fn interval(&mut self) -> Result<(u32, Option<u32>), Report<CmdError>> {
        self.pos += 1;
        let min = self.digits()?.unwrap_or(0);
        let max = if self.is(self.pos, b',') {
            self.pos += 1;
            self.digits()?
        } else {
            Some(min)
        };
        if !self.is(self.pos, b'}') {
            bail!(CmdError::BracketRegexSyntax);
        }
        self.pos += 1;
        if max.is_some_and(|m| m < min) {
            bail!(CmdError::BracketRegexSyntax);
        }
        Ok((min, max))
    }

    /// The decimal run at the cursor, or `None` when there is none (`{,m}`). A
    /// non-digit that is not the interval's own `}`/`,` is the host's "Invalid
    /// content of \{\}", and the caller's `}` test reports it.
    fn digits(&mut self) -> Result<Option<u32>, Report<CmdError>> {
        let mut value: Option<u32> = None;
        while let Some(&b) = self.pat.get(self.pos) {
            if !b.is_ascii_digit() {
                return Ok(value);
            }
            let digit = u32::from(b - b'0');
            let next = value
                .unwrap_or(0)
                .saturating_mul(10)
                .checked_add(digit)
                .ok_or(Report::new(CmdError::BracketRegexSyntax))?;
            value = Some(next);
            self.pos += 1;
        }
        Ok(value)
    }
}
