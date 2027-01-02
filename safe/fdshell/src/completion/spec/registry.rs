//! The spec registry: one lookup across two layers, in precedence
//! order — builtin registrations first (authoritative, next to
//! dispatch; an explicit `NoSpec` blocks a decorator spec, and a
//! decorator must never silently override a real one), then
//! decorator-supplied specs. First match within a layer wins; no
//! match at all falls through to `None`, the generic file
//! fallback.

use builtins::spec::Spec;
use builtins::specs::Entry;

use super::external::{Parsed, ParsedSpec};

pub(super) enum Lookup<'p> {
    Spec(Spec<'p>),
    Parsed(ParsedSpec<'p>),
    /// A `NoSpec` registration: authoritative absence, not a miss.
    NoSpec,
}

impl Lookup<'_> {
    pub(super) fn spec(&self) -> Option<Spec<'_>> {
        match self {
            Self::Spec(spec) => Some(*spec),
            Self::Parsed(parsed) => Some(parsed.spec()),
            Self::NoSpec => None,
        }
    }
}

pub(super) fn lookup<'a, 'b, 'e>(
    builtin: &'b [Entry],
    external: &'e Parsed<'a>,
    name: &[u8],
) -> Option<Lookup<'b>>
where
    'a: 'b,
    'e: 'b,
{
    if let Some(entry) = builtin.iter().find(|entry| entry.name() == name) {
        return Some(match entry {
            Entry::Spec(spec) => Lookup::Spec(*spec),
            Entry::NoSpec(_) => Lookup::NoSpec,
        });
    }
    external.lookup(name).map(Lookup::Parsed)
}

#[cfg(test)]
mod tests;
