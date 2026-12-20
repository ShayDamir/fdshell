// mutants: -C --lib -- -E 'test(/^regex::/) | test(/^tests::bracket::/)'

//! The atom level: ` (…)`, `[…]`, `.`, the two anchors, an unquoted `\X` escape
//! and a literal byte. A repetition operator with no atom in front of it is the
//! host libc's "Invalid preceding regular expression" (measured: `[[ a =~ * ]]`
//! is rc 2), so it is a malformed pattern here.
//!
//! The two anchors are **not** symmetric, and the asymmetry is the host libc's:
//! `^` anchors wherever it is written (`[[ a^b =~ a^b ]]` is false, measured),
//! while `$` anchors only at the end of the expression or in front of `)` or
//! `|` — everywhere else it is the literal byte it looks like (`[[ a$b =~ a$b ]]`
//! holds, measured).

use alloc::boxed::Box;
use error_stack::{Report, bail};

use crate::error::cmd::CmdError;

use super::Parser;
use super::class::bracket;
use crate::regex::ast::Node;

impl Parser<'_> {
    /// One atom: the cursor moves past it, and the caller decides what repeats.
    pub(super) fn atom(&mut self, depth: u32) -> Result<Node, Report<CmdError>> {
        let Some(b) = self.peek() else {
            bail!(CmdError::BracketRegexSyntax);
        };
        if self.is(self.pos, b'(') {
            return self.group(depth);
        }
        if self.is(self.pos, b'[') {
            return bracket(self);
        }
        // An unquoted `*`, `+`, `?` or `{` opens no atom: each is a repetition
        // operator, and one with nothing in front of it is the host's "Invalid
        // preceding regular expression" (measured: `[[ a =~ * ]]` and
        // `[[ a =~ {1,2} ]]` are both rc 2).
        if matches!(self.peek(), Some(b'*' | b'+' | b'?' | b'{')) && !self.quoted(self.pos) {
            bail!(CmdError::BracketRegexSyntax);
        }
        if self.is(self.pos, b'.') {
            self.pos += 1;
            return Ok(Node::Any);
        }
        if self.is(self.pos, b'^') {
            self.pos += 1;
            return Ok(Node::Start);
        }
        if self.is(self.pos, b'$') && self.end_anchor() {
            self.pos += 1;
            return Ok(Node::End);
        }
        if self.is(self.pos, b'\\') {
            self.pos += 1;
            let escaped = self
                .peek()
                .ok_or(Report::new(CmdError::BracketRegexSyntax))?;
            self.pos += 1;
            return Ok(Node::Lit(escaped));
        }
        self.pos += 1;
        Ok(Node::Lit(b))
    }

    /// Whether the `$` at the cursor is the end anchor: the last byte of the
    /// expression, or the byte in front of a `)` or a `|`.
    fn end_anchor(&self) -> bool {
        match self.pat.get(self.pos + 1) {
            None => true,
            Some(b')') | Some(b'|') => !self.quoted(self.pos + 1),
            Some(_) => false,
        }
    }

    /// ` ( alt ) `: the group is numbered by the order its `(` was written, the
    /// numbering `BASH_REMATCH` indexes, and `parens` carries the open count
    /// [`Parser::seq`] reads to tell this group's `)` from a free one. An
    /// unclosed `(` runs to the end of the pattern — the word the tokenizer
    /// handed over ended there — and the missing `)` is the malformed pattern.
    fn group(&mut self, depth: u32) -> Result<Node, Report<CmdError>> {
        self.pos += 1;
        self.groups = self.groups.saturating_add(1);
        self.parens = self.parens.saturating_add(1);
        let index = self.groups;
        let inner = self.alt(depth.saturating_add(1))?;
        if !self.is(self.pos, b')') {
            bail!(CmdError::BracketRegexSyntax);
        }
        self.pos += 1;
        self.parens = self.parens.saturating_sub(1);
        Ok(Node::Group {
            index,
            node: Box::new(inner),
        })
    }
}
