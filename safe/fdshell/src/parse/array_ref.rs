// mutants: -C --lib -C --test -C arrays -- -E 'test(/^parse::/) | binary(arrays)'

// Rejected as a method: `split_index_ref` and its twin `split_element_ref` are
// the array-reference grammar, kept beside the spellings it parses; it already
// answers through ShortCStr's own API (no STYLE §6.4 trigger), and two doc
// pointers bind to this path.

use sys::ShortCStr;

/// A **shell string array** subscript (task #532): bash answers a negative one
/// by counting elements from the end (`a=(b c); echo "${a[-1]}"` → `c`,
/// measured 5.3.20), and a negative that runs past the start is unresolved.
#[cfg_attr(test, derive(Debug))]
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Subscript {
    /// `[n]` — the element at index `n`.
    Pos(usize),
    /// `[-n]` — the element `n` from the end.
    Neg(usize),
}

impl Subscript {
    /// The index the subscript names among `len` elements, `None` when a
    /// negative one runs past the start.
    pub(crate) fn resolve(self, len: usize) -> Option<usize> {
        match self {
            Self::Pos(index) => Some(index),
            Self::Neg(n) => len.checked_sub(n),
        }
    }
}

/// The `[inner]` tail of `name[inner]`: `None` without a bracket, without a `]`,
/// with bytes behind it, or with an empty name.
fn bracket(name: &ShortCStr) -> Option<(ShortCStr, ShortCStr)> {
    let open = name.find_byte(b'[')?;
    let rest = name.get(open + 1..)?;
    let close = rest.find_byte(b']')?;
    if rest.get(close + 1..).is_some_and(|r| !r.is_empty()) {
        return None;
    }
    let base = name.get(0..open)?;
    let inner = rest.get(0..close)?;
    (!base.is_empty()).then_some((base, inner))
}

/// Split `name[idx]` into `(name, idx)` when the tail is exactly `[digits]`.
/// The **fd** array namespace keeps this positive-only reading (its store is a
/// `Vec`, and `%arr[-1]` has never been a name); the shell string array's
/// reader takes [`split_subscript`].
pub(crate) fn split_index_ref(name: &ShortCStr) -> Option<(ShortCStr, usize)> {
    let (base, digits) = bracket(name)?;
    let idx = digits.parse::<usize>().ok()?;
    Some((base, idx))
}

/// Split `name[idx]` / `name[-idx]` for the shell string array, whose subscript
/// may count from the end (task #532).
pub(crate) fn split_subscript(name: &ShortCStr) -> Option<(ShortCStr, Subscript)> {
    let (base, inner) = bracket(name)?;
    let sign = match inner.strip_prefix(b"-") {
        Some(digits) => Subscript::Neg(digits.parse::<usize>().ok()?),
        None => Subscript::Pos(inner.parse::<usize>().ok()?),
    };
    Some((base, sign))
}

/// Split `arr[%name]` into `(arr, name)` when the tail is exactly `[%name]`.
pub(crate) fn split_element_ref(var: &ShortCStr) -> Option<(ShortCStr, ShortCStr)> {
    let (base, inner) = bracket(var)?;
    let inner = inner.strip_prefix(b"%")?;
    (!inner.is_empty()).then_some((base, inner))
}

#[cfg(test)]
mod tests;
