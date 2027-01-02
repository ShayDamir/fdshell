//! The spec registry: one lookup across three layers, in precedence
//! order — builtin registrations first (authoritative, next to
//! dispatch; a decorator must never silently override one), then
//! decorator-supplied specs, then the #941 seed table (provisional
//! data a decorator may override). First match within a layer wins;
//! no match at all falls through to `None`, the generic file
//! fallback.

use super::external::{Parsed, ParsedSpec};
use super::kind::Spec;
use super::table;

pub(super) enum Lookup<'p> {
    Spec(Spec<'p>),
    Parsed(ParsedSpec<'p>),
}

impl Lookup<'_> {
    pub(super) fn spec(&self) -> Spec<'_> {
        match self {
            Self::Spec(spec) => *spec,
            Self::Parsed(parsed) => parsed.spec(),
        }
    }
}

pub(super) fn lookup<'a, 'b, 'e>(
    builtin: &'b [Spec<'a>],
    external: &'e Parsed<'a>,
    name: &[u8],
) -> Option<Lookup<'b>>
where
    'a: 'b,
    'e: 'b,
{
    if let Some(spec) = builtin.iter().find(|spec| spec.name == name) {
        return Some(Lookup::Spec(*spec));
    }
    if let Some(parsed) = external.lookup(name) {
        return Some(Lookup::Parsed(parsed));
    }
    table::lookup(name).map(|spec| Lookup::Spec(*spec))
}

#[cfg(test)]
mod tests;
