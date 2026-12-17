//! The operator of a `${name<op>word}` braced expansion: the word-carrying family
//! has **two spellings** — the colon form (`:-` `:=` `:+` `:?`) and the bare form
//! (`-` `+` `=` `?`) — and the pattern family a word pattern (`*`, `?`, `[...]`,
//! `\X`, quoted bytes) matched against the parameter's value.
//!
//! The arms are written once and the spelling is data on them: the four arms
//! dispatch on their identity, and the spelling only answers its byte width and
//! whether a null value counts as unset (bash: `v=; ${v+x}` prints `x` and
//! `${v:+x}` prints nothing, because a null value **is** set for the bare form).

// mutants: -C --lib -C --test -C colon -C --test -C unset_expand -C --test -C positional -C --test -C arith -C --test -C quotes -C --test -C substring -C --test -C pattern_subst -C --test -C transform -- -E 'test(/^substitute::/) | binary(colon) | binary(unset_expand) | binary(positional) | binary(arith) | binary(quotes) | binary(substring) | binary(pattern_subst) | binary(transform)'

use core::ffi::CStr;

use super::{Anchor, transform::TransformKind};

/// One arm's two spellings. It carries exactly two facts, measured on bash 5.3.9:
/// the operator's byte width, and whether a null value counts as unset for the
/// arm's rule. Everything else about the arm is spelling-independent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::substitute) enum Spelling {
    /// `:-` `:=` `:+` `:?` — a null value counts as unset.
    Colon,
    /// `-` `+` `=` `?` — a null value counts as **set**.
    Bare,
}

impl Spelling {
    /// The operator's byte count, which locates the word's mask slice: two bytes
    /// for the colon spellings, one for the bare ones.
    pub(in crate::substitute) fn word_offset(self) -> usize {
        match self {
            Self::Colon => 2,
            Self::Bare => 1,
        }
    }

    /// Whether a null value is the arm's "nothing to work with" — true for the
    /// colon spellings, false for the bare ones (`v=; ${v+x}` takes the word,
    /// `${v:+x}` does not; `v=; ${v-x}` prints nothing).
    pub(in crate::substitute) fn null_counts_as_unset(self) -> bool {
        matches!(self, Self::Colon)
    }

    /// The `?` arm's message when the arm has no word. Bash's default message
    /// follows from the same bit: the colon arm says its value is null *or*
    /// unset, the bare arm can only say it is not set.
    pub(in crate::substitute) fn default_message(self) -> &'static CStr {
        if self.null_counts_as_unset() {
            c"parameter null or not set"
        } else {
            c"parameter not set"
        }
    }
}

/// One case arm's two facts, measured on bash 5.3.20: which byte flips which
/// case, and whether the spelling acts on one byte (single) or every byte
/// (doubled). The optional pattern argument is data on the word, not here. The
/// arms are written once and the spelling is data on them — the same shape as
/// [`Spelling`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::substitute) enum CaseKind {
    /// `^` / `^^` — flip to upper case.
    Upper(bool),
    /// `,` / `,,` — flip to lower case.
    Lower(bool),
    /// `~` / `~~` — toggle each byte's case.
    Toggle(bool),
}

impl CaseKind {
    /// The operator's byte count: one for the single spellings, two for the
    /// doubled ones. The arm's [`ParamOp::word_offset`] reads this, never the
    /// `_ => 2` fallback.
    pub(in crate::substitute) fn word_offset(self) -> usize {
        usize::from(self.double()) + 1
    }

    /// Whether the spelling is the doubled form, which acts on every byte.
    pub(in crate::substitute) fn double(self) -> bool {
        match self {
            Self::Upper(d) | Self::Lower(d) | Self::Toggle(d) => d,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::substitute) enum ParamOp {
    /// `:-` / `-` — the word when the parameter has nothing for this arm.
    Default(Spelling),
    /// `:=` / `=` — the word, assigned to the parameter.
    Assign(Spelling),
    /// `:+` / `+` — the word when the parameter has a value for this arm.
    Alternate(Spelling),
    /// `:?` / `?` — bail with the word as the message.
    Error(Spelling),
    /// `#` — strip the shortest matching prefix.
    ShortestPrefix,
    /// `##` — strip the longest matching prefix.
    LongestPrefix,
    /// `%` — strip the shortest matching suffix.
    ShortestSuffix,
    /// `%%` — strip the longest matching suffix.
    LongestSuffix,
    /// `:` + non-arm byte — the substring marker (task #175): everything behind
    /// the single marker byte is `offset[:length]`, each side arithmetic.
    Substring,
    /// `^` `^^` `,` `,,` `~` `~~` — the case-modification family (bash 4.0):
    /// flip the value's bytes' ASCII case, single spelling one byte, doubled
    /// every byte, with the optional bash 5.2 pattern argument on the word.
    Case(CaseKind),
    /// `/` / `//` — the substitution family (XCU 2.6.2): replace the first
    /// (`/`) or every (`//`) match of the pattern in the value with the
    /// replacement. The body behind the operator is `pat/rep`, split by
    /// `subst/scan.rs`; the flag is the doubled spelling's width, and the anchor
    /// is bash's `#`/`%` spelling byte behind a single `/` (task #746) — it joins
    /// the operator's width, so the word starts behind it.
    Subst(bool, Option<Anchor>),
    /// `@Q` `@K` `@k` `@E` `@a` `@A` — the transform family (bash 5.3): the
    /// value is rewritten in place (quoted, escaped, or as an attribute form);
    /// no word follows, the operator's width is `@` + one byte.
    Transform(TransformKind),
}

impl ParamOp {
    /// The operator's byte count, which locates the word's mask slice.
    pub(in crate::substitute) fn word_offset(self) -> usize {
        match self {
            Self::Default(s) | Self::Assign(s) | Self::Alternate(s) | Self::Error(s) => {
                s.word_offset()
            }
            Self::ShortestPrefix | Self::ShortestSuffix => 1,
            // The marker is one byte; everything behind it is the body (task #175).
            Self::Substring => 1,
            // The case arm's width is its spelling's, read from the kind.
            Self::Case(kind) => kind.word_offset(),
            // The substitution arm's width is its own spelling's: `/` or `//`,
            // plus the anchor byte behind it (task #746).
            Self::Subst(double, anchor) => 1 + usize::from(double) + usize::from(anchor.is_some()),
            _ => 2,
        }
    }

    /// Whether a null value is "nothing to work with" for this arm. Every
    /// word-carrying arm asks; the pattern family has no word and its unset rule
    /// is the shared lookup's, so its answer is the colon spelling's.
    pub(in crate::substitute) fn null_counts_as_unset(self) -> bool {
        match self {
            Self::Default(s) | Self::Assign(s) | Self::Alternate(s) | Self::Error(s) => {
                s.null_counts_as_unset()
            }
            _ => true,
        }
    }

    /// The `?` arm's message when it has no word, spelled twice (`:?` and `?`).
    pub(in crate::substitute) fn default_message(self) -> &'static CStr {
        match self {
            Self::Error(s) => s.default_message(),
            _ => Spelling::Colon.default_message(),
        }
    }

    /// True for the prefix family (`#`, `##`), false for the suffix family.
    pub(in crate::substitute) fn prefix(self) -> bool {
        matches!(self, Self::ShortestPrefix | Self::LongestPrefix)
    }

    /// True for the longest-match operators (`##`, `%%`).
    pub(in crate::substitute) fn longest(self) -> bool {
        matches!(self, Self::LongestPrefix | Self::LongestSuffix)
    }
}
