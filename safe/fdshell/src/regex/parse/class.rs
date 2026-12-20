// mutants: -C --lib -- -E 'test(/^regex::/) | test(/^tests::bracket::/)'

//! The ERE bracket expression `[…]`, scanned by the parser. It shares the glob
//! matcher's POSIX-class **table** and its quoted-byte rule, but not its
//! grammar: ERE negates on `^` only — `[!abc]` is the member set `{!, a, b, c}`,
//! measured (`[[ a1b =~ a[!x]b ]]` is false) — a backslash is a literal member,
//! and a `-` is a range only between two plain bytes, so `[a-c-x]` and
//! `[[:alpha:]-z]` are the host's "Invalid range end".
//!
//! A `]` written first is a literal member, so `[]]` is the one-byte class and
//! `[]` is the unclosed expression the host reports.

use alloc::vec::Vec;
use error_stack::Report;

use crate::error::cmd::CmdError;
use crate::glob::{class_end, class_known, is_class_start};
use crate::mask::{MaskBit, quoted_at};

use super::Parser;
use crate::regex::ast::{Class, Member, Node};

/// Scan the `[...]` at the cursor and return the [`Node::Class`] it is.
pub(super) fn bracket(parser: &mut Parser<'_>) -> Result<Node, Report<CmdError>> {
    let (end, class) = scan(parser.pat, parser.mask, parser.pos)
        .ok_or(Report::new(CmdError::BracketRegexSyntax))?;
    parser.pos = end;
    Ok(Node::Class(class))
}

/// The expression opened by the unquoted `[` at `at`: `(end, class)`, or `None`
/// when it is unclosed — the host's "Unmatched [" row, which the caller reports.
fn scan(pat: &[u8], mask: &[MaskBit], at: usize) -> Option<(usize, Class)> {
    let mut i = at + 1;
    let mut negated = false;
    if pat.get(i) == Some(&b'^') && !quoted(mask, i) {
        negated = true;
        i += 1;
    }
    let mut members: Vec<Member> = Vec::new();
    // A `]` written first is a literal member: `[]]` is the one-byte class.
    if pat.get(i) == Some(&b']') && !quoted(mask, i) {
        members.push(Member::Byte(b']'));
        i += 1;
    }
    loop {
        let b = pat.get(i).copied()?;
        if b == b']' && !quoted(mask, i) {
            return Some((i + 1, Class { negated, members }));
        }
        if is_class_start(pat, mask, i) {
            let (end, name) = posix(pat, i)?;
            members.push(Member::Posix(name.0, name.1));
            i = end;
            continue;
        }
        let (end, member) = plain(pat, mask, i, &members)?;
        members.push(member);
        i = end;
    }
}

/// The `[:name:]` member at `i` (already known to be a candidate): `(end, name
/// range)`, or `None` when the class is unclosed or its name is not one the
/// host recognizes — `[[:alpha]` is "Unmatched [" and `[[:bogus:]]` is
/// "Invalid character class name", both rc 2 (measured), so neither is a
/// member set the way the glob scanner's literal fallback would make it.
fn posix(pat: &[u8], i: usize) -> Option<(usize, (usize, usize))> {
    let end = class_end(pat, i)?;
    let name = (i + 2, end - 2);
    class_known(pat.get(name.0..name.1)?).then_some((end, name))
}

/// One plain member and the cursor after it. A `-` is a range operator only
/// when a plain byte precedes it and a byte that is not the closer follows; a
/// `-` at the first member position or in front of the closer is the literal
/// byte it is (`[-a]`, `[a-]`), and anywhere else in range position with no
/// plain byte in front the host answers "Invalid range end".
fn plain(pat: &[u8], mask: &[MaskBit], i: usize, members: &[Member]) -> Option<(usize, Member)> {
    let b = pat.get(i).copied()?;
    if b != b'-' || quoted(mask, i) {
        return Some((i + 1, Member::Byte(b)));
    }
    let &hi = pat.get(i + 1)?;
    if hi == b']' || quoted(mask, i + 1) || members.is_empty() {
        return Some((i + 1, Member::Byte(b)));
    }
    let Some(&Member::Byte(lo)) = members.last() else {
        return None;
    };
    // An inverted range is the host's "Invalid range end" (`[z-a]`, measured).
    (lo <= hi).then_some((i + 2, Member::Range(lo, hi)))
}

fn quoted(mask: &[MaskBit], i: usize) -> bool {
    quoted_at(mask, i)
}
