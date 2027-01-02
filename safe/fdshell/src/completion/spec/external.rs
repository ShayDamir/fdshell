//! The external spec source: declarative bytes in, #941's spec shape
//! out. Line-oriented `key=value` blocks, one spec per blank-line
//! separated block, parsed purely and infallibly — a bad, duplicate,
//! or over-cap block is dropped whole and behaves as "no spec", never
//! as an error surfaced to the user. The flags array and the `values:`
//! lists are parser-owned arenas, so `Spec<'a>` values are
//! materialized on lookup, not stored.
//!
//! LESSONS: "An external spec either lands whole or not at all (task #947)"

mod block;
mod flag;
mod kind;

use alloc::vec::Vec;

use crate::completion::budget::MAX_SPEC_BYTES;
use block::Block;
use builtins::spec::{ArgKind, Flag, Spec};
use flag::RawFlag;
use kind::KindRef;

pub(super) struct Parsed<'a> {
    flags: Vec<RawFlag<'a>>,
    values: Vec<Vec<&'a [u8]>>,
    pub(super) entries: Vec<Entry<'a>>,
}

pub(super) struct Entry<'a> {
    name: &'a [u8],
    first_flag: usize,
    flag_count: usize,
    positional: KindRef,
    no_file: bool,
}

/// A spec materialized for one lookup: the flags array lives here,
/// beside the `Spec` that borrows it, for the caller's duration.
pub(super) struct ParsedSpec<'p> {
    pub(super) flags: Vec<Flag<'p>>,
    name: &'p [u8],
    positional: ArgKind<'p>,
    pub(super) no_file: bool,
}

impl ParsedSpec<'_> {
    pub(super) fn spec(&self) -> Spec<'_> {
        Spec {
            name: self.name,
            flags: &self.flags,
            positional: self.positional,
            no_file: self.no_file,
        }
    }
}

impl<'a> Parsed<'a> {
    /// The first valid spec for `name`, materialized over `self`.
    pub(super) fn lookup(&self, name: &[u8]) -> Option<ParsedSpec<'_>> {
        let entry = self.entries.iter().find(|entry| entry.name == name)?;
        let start = entry.first_flag;
        let end = start + entry.flag_count;
        let flags: Vec<Flag<'_>> = self
            .flags
            .get(start..end)
            .unwrap_or(&[])
            .iter()
            .map(|raw| raw.materialize(&self.values))
            .collect();
        Some(ParsedSpec {
            flags,
            name: entry.name,
            positional: entry.positional.materialize(&self.values),
            no_file: entry.no_file,
        })
    }
}

/// Parse `input` into a spec batch. Over `MAX_SPEC_BYTES` the batch is
/// empty; every other failure drops only its own block.
pub(super) fn parse(input: &[u8]) -> Parsed<'_> {
    let mut parsed = Parsed {
        flags: Vec::new(),
        values: Vec::new(),
        entries: Vec::new(),
    };
    if input.len() > MAX_SPEC_BYTES {
        return parsed;
    }
    let mut block = Block::default();
    for raw in input.split(|&byte| byte == b'\n') {
        let line = raw.strip_suffix(b"\r").unwrap_or(raw);
        if line.is_empty() {
            block::flush(&mut parsed, &mut block);
        } else if line.first() != Some(&b'#') {
            block::apply(&mut parsed, &mut block, line);
        }
    }
    block::flush(&mut parsed, &mut block);
    parsed
}

#[cfg(test)]
mod tests;
