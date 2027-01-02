//! The spec provider: argument position only. The first token is the
//! command word; a spec from the builtin registrations, then the
//! external spec source, walks the rest, an unknown command or
//! unknown already-typed flag falls back to file completion, and
//! command position itself is not this provider's answer. The
//! external batch is owned, not borrowed, so the provider is
//! `'static` and composes into the engine from owned bytes; it is
//! re-parsed on each argument-position ask, bounded by
//! `MAX_SPEC_BYTES`, and the parse is pure, so repeated asks agree.

mod answer;
mod builtin;
mod external;
mod registry;
mod render;
mod walk;

use alloc::vec::Vec;

use builtins::specs::Entry;
use sys::LocalFd;

use super::Provider;
use super::history::position;
use super::path::Path;
use super::word::is_break;
use walk::walk;

pub(crate) struct SpecProvider {
    files: Path,
    builtin: &'static [Entry],
    input: Vec<u8>,
}

impl SpecProvider {
    pub(crate) fn new(cwd: Option<LocalFd>) -> Self {
        Self::with_external(cwd, &[])
    }

    pub(crate) fn with_external(cwd: Option<LocalFd>, input: &[u8]) -> Self {
        Self::with_layers(cwd, builtin::entries(), input)
    }

    pub(crate) fn with_layers(
        cwd: Option<LocalFd>,
        builtin: &'static [Entry],
        input: &[u8],
    ) -> Self {
        Self {
            files: Path::new(cwd),
            builtin,
            input: input.to_vec(),
        }
    }
}

impl Provider for SpecProvider {
    fn candidates(&self, buffer: &[u8], cursor: usize, word: &[u8]) -> Vec<Vec<u8>> {
        let preceding = position::preceding(buffer, cursor);
        let words = split_words(preceding);
        let Some((command, rest)) = words.split_first() else {
            return Vec::new();
        };
        let external = external::parse(&self.input);
        let Some(found) = registry::lookup(self.builtin, &external, command) else {
            return self.files.candidates(buffer, cursor, word);
        };
        let Some(spec) = found.spec() else {
            // An explicit `NoSpec` registration is authoritative:
            // the external layer is not consulted for this builtin.
            return self.files.candidates(buffer, cursor, word);
        };
        answer::answer(
            walk(rest, word, &spec),
            &spec,
            &self.files,
            buffer,
            cursor,
            word,
        )
    }
}

fn split_words(preceding: &[u8]) -> Vec<&[u8]> {
    let mut words: Vec<&[u8]> = Vec::new();
    let mut start: Option<usize> = None;
    for (index, &byte) in preceding.iter().enumerate() {
        if is_break(&[byte]) {
            if let Some(from) = start.take()
                && let Some(word) = preceding.get(from..index)
            {
                words.push(word);
            }
        } else if start.is_none() {
            start = Some(index);
        }
    }
    if let Some(from) = start
        && let Some(word) = preceding.get(from..)
    {
        words.push(word);
    }
    words
}

#[cfg(test)]
mod tests;
