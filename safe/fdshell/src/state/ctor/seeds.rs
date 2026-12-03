// mutants: -C --lib -- -E 'test(/^state::/)'

//! The three seeds of [`super`]'s construction that are not literals: the string
//! store's two rows, the `environ` rewrite, and the `sigaction` census behind
//! [`ShellState::ignored_on_entry`]. They sit next to their caller, which spells
//! every field out once; the docs below own the rules each seed implements.

use alloc::vec::Vec;
use hashbrown::HashMap;

use sys::ImportedStr;
use sys::ShortCStr;

use crate::state::ShellState;

/// The seed of the string store: `IFS`, set to the default split set, and
/// `OPTIND`, set to the counter's default (task #589). POSIX XCU
/// 2.5.1 (bash 5.3.9, measured) has the shell set `IFS` to its default value at
/// startup **whether or not the parent exported it**, so the store — not the
/// `environ` snapshot — owns the value `$IFS` reports, and the store's absence
/// keeps `unset IFS`'s meaning: the name is unbound afterwards. bash 5.3.9 measures
/// the same visible seed for `OPTIND` (`set` answers `OPTIND=1`), and the store is
/// again the only owner: the seed is not exported, so no child sees the row.
pub(in crate::state) fn seeded_strings() -> HashMap<ShortCStr, ImportedStr> {
    let mut strings = HashMap::new();
    let ifs: ShortCStr = c"IFS".into();
    strings.insert(ifs, ImportedStr::shell(ShellState::default_ifs()));
    let optind: ShortCStr = c"OPTIND".into();
    strings.insert(optind, ImportedStr::shell(ShortCStr::from(c"1")));
    strings
}

/// The `environ` snapshot with only one value rewritten: an inherited `IFS` row
/// carries the **default** split set, not the parent's bytes. The row itself
/// stays — for the child environment it is fdshell's carrier of "the parent
/// exported this name", and bash inherits exactly that attribute while resetting
/// the value. Every other row is the parent's, untouched.
pub(in crate::state) fn seeded_environ(
    inherited: Vec<(ShortCStr, ShortCStr)>,
) -> Vec<(ShortCStr, ShortCStr)> {
    inherited
        .into_iter()
        .map(|(name, value)| {
            if name.eq_bytes(b"IFS") {
                (name, ShellState::default_ifs())
            } else {
                (name, value)
            }
        })
        .collect()
}

/// The seed of [`ShellState::ignored_on_entry`]: one `sigaction` query per signal
/// in `1..=64`, bit `sig - 1` set for the ones the process already ignores (the
/// same bit shape `sys`'s pending mask uses). A query that fails answers
/// not-ignored, so the seed of a fresh shell never fails; in practice exactly one
/// bit is set here — Rust's own `SIG_IGN` for `SIGPIPE`.
pub(in crate::state) fn seeded_ignored_on_entry() -> u64 {
    (1..=64).fold(0u64, |mask, sig| {
        let ignored = sys::signal::disposition(sig).unwrap_or(0) == sys::signal::SIG_IGN;
        if ignored {
            mask + (1u64 << (sig - 1))
        } else {
            mask
        }
    })
}
