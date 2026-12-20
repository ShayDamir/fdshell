// mutants: -C --lib -- -E 'test(/^regex::/) | test(/^tests::bracket::/)'

//! The ERE tree the parser builds: one node per construct of the pattern, with
//! the capture groups numbered by the order their `(` was written (bash's
//! `BASH_REMATCH` indexing). An alternation with one arm and a sequence with one
//! member stay as they are — the NFA is built from the shape, not from a
//! simplified form.

use alloc::boxed::Box;
use alloc::vec::Vec;

/// One parsed construct of an extended regular expression.
pub(crate) enum Node {
    /// A literal byte: a plain character, or an unquoted `\X` escape pair.
    Lit(u8),
    /// `.`: any byte, the newline included (measured against the host libc).
    Any,
    /// `[…]`: a bracket expression, matched by [`super::class::contains`].
    Class(Class),
    /// `^`: the strict start of the subject.
    Start,
    /// `$`: the strict end of the subject.
    End,
    /// A sequence; an empty one is the empty expression.
    Seq(Vec<Node>),
    /// An alternation `a|b`; an empty alternative is accepted (measured).
    Alt(Vec<Node>),
    /// A repeated atom: `*`, `+`, `?` and the `{n,m}` intervals.
    Rep {
        node: Box<Node>,
        min: u32,
        max: Option<u32>,
    },
    /// A capture group ` (…)`, numbered from 1 by the order its `(` opens.
    Group { index: u32, node: Box<Node> },
}

/// A bracket expression: the negation flag and its members in written order.
#[derive(Clone)]
pub(crate) struct Class {
    pub(crate) negated: bool,
    pub(crate) members: Vec<Member>,
}

/// One member of a bracket expression.
#[derive(Clone)]
pub(crate) enum Member {
    /// A single byte: a plain member, a leading `]`, or an escaped `\X`.
    Byte(u8),
    /// An inclusive `a-z` range.
    Range(u8, u8),
    /// A `[:name:]` POSIX class: the byte range of its **name** in the pattern,
    /// resolved against the shared table by [`super::class::contains`].
    Posix(usize, usize),
}
