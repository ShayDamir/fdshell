// mutants: -C --lib -- -E 'test(/^regex::/) | test(/^tests::bracket::/)'

//! Membership of an ERE bracket expression. The `[:name:]` arm is the glob
//! matcher's own table ([`crate::glob::match::bracket::class::class_contains`]),
//! so a POSIX class name means the same set of bytes on both surfaces; the
//! scan that produced the members is ERE's own, because the two grammars
//! disagree on `!`: glob negates `[!abc]`, ERE does not (measured —
//! `[[ a1b =~ a[!x]b ]]` is false, `[!x]` is the member set `{!, x}`).

use super::ast::{Class, Member};
use crate::glob::class_contains;

/// Whether `b` is a member of `class`. `pat` resolves the `[:name:]` members.
pub(crate) fn contains(pat: &[u8], class: &Class, b: u8) -> bool {
    let hit = class.members.iter().any(|m| member(pat, m, b));
    hit != class.negated
}

/// One member against `b`: a byte, a range, or a POSIX class name. An
/// unrecognized name is not a member — the host libc answers it as a syntax
/// error, which the parser rejects before the match runs.
fn member(pat: &[u8], m: &Member, b: u8) -> bool {
    match m {
        Member::Byte(x) => *x == b,
        Member::Range(lo, hi) => (*lo..=*hi).contains(&b),
        Member::Posix(from, to) => pat
            .get(*from..*to)
            .is_some_and(|name| class_contains(name, b).unwrap_or(false)),
    }
}
