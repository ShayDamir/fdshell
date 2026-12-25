// mutants: -C --lib -C --test -C shellnames -- -E 'test(/^shellnames::/) | binary(shellnames)'

//! `SHELLOPTS`, `BASHOPTS`, `BASH_VERSINFO` and `BASH_VERSION` (tasks #772 and
//! #810): the four names bash carries in every shell, carried here as
//! **shell-maintained names** — a value in the stores that already own visible
//! names (`strings`, `str_arrays`), kept current on every toggle where a toggle
//! moves it, and **not exported**: [`crate::exec::environ`] ships
//! `environ` + `exports`, so a child environment carries nothing, and an explicit
//! `export SHELLOPTS` is the one exporter — the `OPTIND` rule.
//!
//! Measured on bash 5.3.20 on this host (2026-12-14): `$SHELLOPTS` is the
//! `:`-joined list of the enabled options and `set -o posix` appends `posix` to it;
//! the first three are **readonly** (`SHELLOPTS=x` → `readonly variable` rc 1,
//! `unset SHELLOPTS` → `cannot unset: readonly variable` rc 1); none is exported
//! in a `bash -c` **or** in an interactive pty shell (`env | grep -E
//! '^(SHELLOPTS|BASHOPTS|BASH_VERSINFO)'` answers nothing, rc 1). The `#631` bit
//! is observable through the name, so the row is pinned beside the option's own
//! pin.
//!
//! `BASH_VERSION` (task #810, measured 2026-12-18, re-verified 2026-12-24) is
//! the exception on two axes: bash reports its own version string there
//! (`5.3.20(1)-release` — patchlevel and release status included) and it is
//! **writable** (`BASH_VERSION=x` rc 0, `unset BASH_VERSION` rc 0 then `[]`).
//! fdshell carries the bare `CARGO_PKG_VERSION` (`0.1.0`), seeded once and
//! never refreshed — a toggle must never clobber a user assignment — and a
//! row inherited in `environ` keeps its export-ness but has its value
//! overwritten by the seed (the `IFS` precedent in
//! `crate::state::ctor::seeds::seeded_environ`).
//!
//! Three divergences, all pinned in `POSIX_COMPATIBILITY.md`:
//!
//! * **both derived names carry the same list.** bash splits its option table into a
//!   `set` family and a `shopt` family; fdshell has **one** table
//!   ([`crate::options::OPTIONS`]) that `set -o` and `shopt` both read, so
//!   `SHELLOPTS` and `BASHOPTS` render the same enabled names in the table's own
//!   order. Splitting the rendered lists would need a per-row family fact for two
//!   names whose only difference is a filter, and would leave `builtin_first` and
//!   `strict` (fdshell's own, owned by neither family) in neither list.
//! * **the array has three fields, not six.** `BASH_VERSINFO` is fdshell's own
//!   version split on `.`, with no release-status field and no machine triple;
//!   bash's fifth field is a *build* triple (`x86_64-pc-linux-gnu`), not `uname`'s
//!   `machine` (`x86_64`), so a wrapper in `unsafe/sys` would not buy parity either.
//! * **`BASH_VERSION` is bare, not a release string.** fdshell has no patchlevel
//!   or release-status concept, so the name carries `CARGO_PKG_VERSION` alone,
//!   where bash appends `(1)-release`.
//!
//! The refresh runs at **one door** — [`crate::state::ShellState::set_option`], the
//! one place an option bit is written — so no site can leave a stale copy behind.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use sys::ImportedStr;
use sys::ShortCStr;

use crate::options;
use crate::state::ShellState;

/// The join between two enabled option names in a derived name's value.
const SEPARATOR: u8 = b':';

/// The startup seed, at the one site that already pins `%CWD`
/// ([`crate::state::setters::insert_cwd`]): both derived names from
/// [`options::DEFAULTS`], the version array, the bare version string, and
/// **then** the readonly attribute on the first three — the value first and the
/// mark second ([`ShellState::mark_readonly`]), which is what buys the three
/// violation rows. `BASH_VERSION` is deliberately absent from the mark: bash
/// does not mark it readonly, and [`refresh`] never rewrites it.
pub(crate) fn seed(state: &mut ShellState) {
    refresh(state);
    seed_versinfo(state);
    seed_version(state);
    for name in [c"SHELLOPTS", c"BASHOPTS", c"BASH_VERSINFO"] {
        state.mark_readonly(&ShortCStr::from(name));
    }
}

/// Rewrite both derived names from the current bitfield. They are **readonly**, so
/// the write goes into the store **directly** — the internal-writer rule
/// ([`crate::state::setters::vars`]): `set_var` refuses a marked name and would
/// report a violation no user asked for.
pub(crate) fn refresh(state: &mut ShellState) {
    let value = names(state.options);
    store(state, c"SHELLOPTS".into(), value.clone());
    store(state, c"BASHOPTS".into(), value);
}

/// The value both derived names carry: the enabled option names, `:`-joined, in the
/// table's own order — the order [`options::list`] and `$-` read, so the two names
/// and the two listings cannot disagree.
pub(crate) fn names(options: u32) -> ShortCStr {
    let mut out = ShortCStr::new();
    for (name, bit, _) in options::OPTIONS {
        if options & *bit == 0 {
            continue;
        }
        if !out.is_empty() {
            out.push_byte(SEPARATOR).ok();
        }
        out.push_checked(name).ok();
    }
    out
}

/// The version array's seed: fdshell's own version split on `.`, one element per
/// field, indices sequential from 0.
fn seed_versinfo(state: &mut ShellState) {
    let mut store = BTreeMap::new();
    for (index, field) in version_fields(env!("CARGO_PKG_VERSION"))
        .into_iter()
        .enumerate()
    {
        store.insert(index, ImportedStr::shell(field));
    }
    state.str_arrays.insert(c"BASH_VERSINFO".into(), store);
}

/// The bare version string's seed: `CARGO_PKG_VERSION` alone, written to
/// `strings` unconditionally (the `exports` half is impossible at startup —
/// `exports` starts empty) and, when a row was inherited, into that row too,
/// keeping the row's export-ness and replacing only its value, the `IFS`
/// precedent. Writable by construction: no readonly mark, no refresh.
fn seed_version(state: &mut ShellState) {
    let mut version = ShortCStr::new();
    // `CARGO_PKG_VERSION` is NUL-free, so the failure arm is unreachable.
    version
        .push_checked(env!("CARGO_PKG_VERSION").as_bytes())
        .ok();
    store(state, c"BASH_VERSION".into(), version.clone());
    if let Some(row) = state
        .environ
        .iter_mut()
        .find(|(k, _)| k.eq_bytes(b"BASH_VERSION"))
    {
        row.1 = version;
    }
}

/// The split's **data** half, so every measured row is pinnable in-process: the
/// dotted version in, one element per dotted field out. A value with no dot is one
/// field, and an empty one is one empty field — the split's own answer, not a rule.
fn version_fields(version: &str) -> Vec<ShortCStr> {
    version
        .split('.')
        .map(|field| {
            let mut value = ShortCStr::new();
            // Built **inline**: a version field is a few bytes. `push_checked`
            // tests the whole field before appending, so a NUL answers the empty
            // `ShortCStr` exactly as `from_vec(...).unwrap_or_default()` did.
            value.push_checked(field.as_bytes()).ok();
            value
        })
        .collect()
}

/// One name, written the way the shell's own writers write one: the store row, and
/// the export row **only** when the name already carries the attribute — bash keeps
/// one variable with the attribute, so a later toggle updates the exported row too.
fn store(state: &mut ShellState, name: ShortCStr, value: ShortCStr) {
    let row = ImportedStr::shell(value);
    state.strings.insert(name.clone(), row.clone());
    if state.exports.contains_key(&name) {
        state.exports.insert(name, Some(row));
    }
}

#[cfg(test)]
mod tests;
