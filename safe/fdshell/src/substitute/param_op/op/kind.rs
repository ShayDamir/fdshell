// mutants: --include-test fdshell --include-test colon --include-test unset_expand --include-test positional --include-test arith --include-test quotes --include-test substring --include-test pattern_subst --include-test transform

//! The case-modification arm's two facts (bash 5.3.20), split out of `op.rs` for
//! the line budget: which byte flips which case, and whether the spelling acts on
//! one byte (single) or every byte (doubled). The optional pattern argument is
//! data on the word, not here.

/// One case arm's two facts, measured on bash 5.3.20: which byte flips which
/// case, and whether the spelling acts on one byte (single) or every byte
/// (doubled). The arms are written once and the spelling is data on them — the
/// same shape as `Spelling`.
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
    /// doubled ones. The arm's `ParamOp::word_offset` reads this, never the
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
