//! Redirection file opening errors (redirect/open.rs, redirect/resolve.rs).

/// [OpenRedirectError] Redirection file opening errors
#[derive(displaydoc::Display, Debug)]
pub(crate) enum OpenRedirectError {
    /// failed to open redirection path
    Open,
    /// failed to open redirection path '{name}'
    OpenTarget { name: sys::ShortCStr },
    /// fd variable '{var}' is not set
    VarNotFound { var: sys::ShortCStr },
    /// file descriptor number is out of range
    FdNumberOutOfRange,
    /// here-string: failed to expand the word
    HereStringExpand,
    /// here-string: failed to create the stdin file
    HereStringCreate,
    /// here-doc: failed to expand the body
    HereDocExpand,
    /// here-doc: failed to create the stdin file
    HereDocCreate,
    /// fd {n} is not open; `>&{n}` has nothing to duplicate
    FdNotOpen { n: i32 },
    /// cannot overwrite existing file '{name}': noclobber is set
    Noclobber { name: sys::ShortCStr },
    /// ambiguous redirect: {name}
    AmbiguousRedirect { name: sys::ShortCStr },
    /// strict mode forbids absolute redirect targets (use a path relative to
    /// the shell's working directory)
    StrictAbsoluteTarget { name: sys::ShortCStr },
    /// strict mode: redirect target '{name}' resolves through a symlink
    StrictSymlinkTarget { name: sys::ShortCStr },
    /// failed to expand the redirect target
    TargetExpand,
    /// failed to glob the redirect target
    Glob,
    /// no match: {name}
    GlobNoMatch { name: sys::ShortCStr },
    /// failed to duplicate fd {n}; the descriptor table may be full
    DupFdFailed { n: i32 },
    /// failed to close redirection target fd {n}
    CloseFd { n: i32 },
    /// internal invariant violated
    // Truly never: every site sits in a proven class. ForkCell borrows (`open.rs`'s
    // strict/noclobber option reads, `open/strict.rs`, `open/target/glob.rs`,
    // `resolve/arms.rs`) — a clash needs a borrow held across a nested borrow of the
    // same cell. `as_bytes()`/`fold_word` bookkeeping (`heredoc.rs`, `herestring.rs`,
    // `open/target.rs`) fails only with `BadState`. `one_name`'s `first()` is guarded by
    // its own `len() == 1` arm. `open/file.rs`'s `_` arm is caller-proven: the open pass
    // routes only an `is_word()` source (`Path`, `DupWord`) into it. `resolve/arms.rs`'s
    // `OpenedTarget::File` destructure is completeness padding — only a `DupWord` is
    // classified `Dup`/`Close`, and this arm takes a `Path` source — and its
    // `(None, None)` is the invariant the comment beside it names: the open pass leaves
    // an fd for every ordinary def; only a magic entry has none.
    // LESSONS: "Never hold a ForkCell borrow across a recursive call that re-borrows"
    // Chore #565, re-verified #579: excluded from later respawns.
    Never,
}

impl core::error::Error for OpenRedirectError {}
