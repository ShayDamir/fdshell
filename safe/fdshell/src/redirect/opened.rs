// mutants: -C --lib -C --test -C strict -- -E 'test(/^redirect::open::/) | binary(strict)'

//! The open pass's per-def outcome for the resolver (task #479): the pass's own
//! pre-open plus the decision of whether the **final expanded name** is the
//! `/dev/fd/N` magic form, made once by the open pass (`redirect/open/target.rs`)
//! after the target pipeline's fold, strict ban, glob and one-name rule. A
//! `&`-operator operand word is classified here too (task #370): `Dup` and
//! `Close` open **nothing**.

use sys::LocalFd;

/// One def's outcome, as the open pass hands it to the resolver
/// (`redirect/resolve.rs`).
pub enum OpenedTarget {
    /// A path def (or a `&`-word classified as a file): `fd` is the pass's own
    /// pre-open — `None` for a magic word, whose open belongs to the resolver
    /// (`redirect/resolve/fd_path.rs`, judged at its own point in the walk —
    /// task #482); `Some` for an ordinary name and for the noclobber gate's
    /// exclusive create (its errno *is* the decision). A `Some` fd stays owned by
    /// the pass and is dropped after resolve. `magic` is `Some((prefix, n))` when
    /// the final expanded name is the magic form; the flag applies uniformly to
    /// literal, quoted, escape-folded, globbed and expanded words.
    File {
        fd: Option<LocalFd>,
        magic: Option<(&'static str, i32)>,
    },
    /// The operand word resolved to an fd number: dup that descriptor, open
    /// nothing (`>&$(echo 1)`).
    Dup(i32),
    /// The operand word resolved to `-`: close the target, open nothing
    /// (`>&$(echo -)`).
    Close,
}

impl OpenedTarget {
    /// The per-def outcome the open pass produces for one path def.
    pub fn file(fd: Option<LocalFd>, magic: Option<(&'static str, i32)>) -> Self {
        Self::File { fd, magic }
    }
    pub fn dup(from: i32) -> Self {
        Self::Dup(from)
    }
    pub fn close() -> Self {
        Self::Close
    }
}
