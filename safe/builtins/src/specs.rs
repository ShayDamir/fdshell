//! The builtin argument-spec registry: one entry per dispatched
//! builtin, keyed by the same names dispatch answers. A builtin with
//! no stable flag surface gets an explicit `NoSpec` marker rather
//! than an empty spec, so absence is a recorded decision, not an
//! omission — and a `NoSpec` registration blocks a decorator spec
//! from silently supplying one.

mod delegated;
mod flagged;
mod linkat;
mod nospec;
mod seeded;

use crate::spec::Spec;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Entry {
    /// A real argument spec, next to the parser it describes.
    Spec(Spec<'static>),
    /// Explicitly no stable flag surface to describe.
    NoSpec(&'static [u8]),
}

impl Entry {
    /// The builtin name this entry registers.
    pub fn name(&self) -> &'static [u8] {
        match self {
            Self::Spec(spec) => spec.name,
            Self::NoSpec(name) => name,
        }
    }

    /// The spec, or `None` for a `NoSpec` marker.
    pub fn spec(&self) -> Option<Spec<'static>> {
        match self {
            Self::Spec(spec) => Some(*spec),
            Self::NoSpec(_) => None,
        }
    }
}

/// Every dispatched builtin exactly once: a real spec or `NoSpec`.
/// The `86` total is a compile-time check: adding or dropping an
/// entry without updating it fails the build, and the agreement
/// test pins the set against dispatch.
pub const REGISTRY: &[Entry] = &assemble::<86>(&[
    &delegated::DELEGATED,
    &flagged::FLAGGED,
    &linkat::LINKAT,
    &seeded::SEEDED,
    &nospec::NOSPEC,
]);

/// The entry for `name`, or `None` when no builtin registers it.
pub fn lookup(name: &[u8]) -> Option<Entry> {
    REGISTRY.iter().find(|entry| entry.name() == name).copied()
}

/// Bounds are const-evaluated: `N` is the groups' total length, so
/// every index below is in range by construction.
#[allow(clippy::indexing_slicing)]
const fn assemble<const N: usize>(groups: &[&[Entry]]) -> [Entry; N] {
    let mut out = [Entry::NoSpec(b""); N];
    let mut offset = 0;
    let mut group_index = 0;
    while group_index < groups.len() {
        let group = groups[group_index];
        let mut i = 0;
        while i < group.len() {
            out[offset + i] = group[i];
            i += 1;
        }
        offset += group.len();
        group_index += 1;
    }
    out
}

#[cfg(test)]
mod tests;
