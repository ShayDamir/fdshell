// mutants: -C --lib -- -E 'test(/^regex::/) | test(/^tests::bracket::/)'

//! The ERE parser: a recursive descent over the pattern bytes **and their quote
//! mask**, the shape `bracket/parse.rs` gives the `[[ … ]]` grammar. A quoted
//! byte is data — no metacharacter fires on it — which is the whole quoted-RHS
//! rule (`[[ ab =~ "a|b" ]]` is the literal `a|b`, measured), and an unquoted
//! `\X` pair is the literal `X`.
//!
//! The descent is guarded like every other data-driven one (`depth::guarded`,
//! the `test`-expression precedent): a pattern nested past `MAX_DATA_DEPTH`
//! reports `NestingTooDeep` instead of overflowing the stack.

mod atom;
mod class;
mod rep;

use alloc::vec;
use alloc::vec::Vec;
use error_stack::Report;

use crate::depth::guarded;
use crate::error::cmd::CmdError;
use crate::mask::{MaskBit, quoted_at};

use super::ast::Node;

/// The parser's cursor: the pattern, its mask, the byte it is at, the number of
/// `(` seen so far (the capture-group numbering), and how many of them are still
/// open (`parens` — the gate that tells a group's `)` from a free one).
pub(crate) struct Parser<'a> {
    pub(crate) pat: &'a [u8],
    pub(crate) mask: &'a [MaskBit],
    pub(crate) pos: usize,
    pub(crate) groups: u32,
    pub(crate) parens: u32,
}

/// Parse one extended regular expression, returning its tree and the number of
/// capture groups (the order their `(` was written — `BASH_REMATCH`'s indexing).
/// Every malformed shape the host libc rejects is [`CmdError::BracketRegexSyntax`];
/// the rc-1-vs-2 family the `[[ ]]` parse errors already live in is
/// `POSIX_COMPATIBILITY.md`'s recorded row.
pub(crate) fn parse(pat: &[u8], mask: &[MaskBit]) -> Result<(Node, u32), Report<CmdError>> {
    let mut parser = Parser {
        pat,
        mask,
        pos: 0,
        groups: 0,
        parens: 0,
    };
    let node = parser.alt(0)?;
    Ok((node, parser.groups))
}

impl<'a> Parser<'a> {
    /// The byte at the cursor, if the pattern has one.
    pub(crate) fn peek(&self) -> Option<u8> {
        self.pat.get(self.pos).copied()
    }

    /// Whether the byte at `at` was written inside quotes.
    pub(crate) fn quoted(&self, at: usize) -> bool {
        quoted_at(self.mask, at)
    }

    /// Whether the **unquoted** byte at `at` is `b`: the gate every
    /// metacharacter arm reads, so a quoted spelling stays data.
    pub(crate) fn is(&self, at: usize, b: u8) -> bool {
        !self.quoted(at) && self.pat.get(at) == Some(&b)
    }

    /// `alt := seq ('|' seq)*`. The nesting guard sits here — a group is the
    /// only thing that deepens the descent — and the carrier is
    /// `saturating_add` for the reason `bracket/parse.rs::parse_not` states.
    pub(crate) fn alt(&mut self, depth: u32) -> Result<Node, Report<CmdError>> {
        guarded(depth, CmdError::NestingTooDeep, || {
            let first = self.seq(depth)?;
            if !self.is(self.pos, b'|') {
                return Ok(first);
            }
            let mut arms = vec![first];
            while self.is(self.pos, b'|') {
                self.pos += 1;
                arms.push(self.seq(depth)?);
            }
            Ok(Node::Alt(arms))
        })
    }

    /// `seq := rep*`, stopped by a `|` or by the `)` that closes an **open**
    /// group. A free `)` — one no `(` opened — is the literal byte the host
    /// libc reads it as (measured: `[[ a)b =~ $v ]]` with `v='a)b'` matches all
    /// three bytes, and the word the tokenizer handed over cannot carry a free
    /// `)` at all, so the byte only ever arrives from an expansion); an escaped
    /// `\)` never reaches this test, `atom::atom` having consumed the pair.
    pub(crate) fn seq(&mut self, depth: u32) -> Result<Node, Report<CmdError>> {
        let mut nodes: Vec<Node> = Vec::new();
        while self.peek().is_some()
            && !self.is(self.pos, b'|')
            && !(self.is(self.pos, b')') && self.parens > 0)
        {
            nodes.push(self.rep(depth)?);
        }
        Ok(Node::Seq(nodes))
    }
}
