//! The spec provider: argument position only. The first token is the
//! command word; a spec from the builtin registrations, the external
//! spec source, or the seed table walks the rest, an unknown command
//! or unknown already-typed flag falls back to file completion, and
//! command position itself is not this provider's answer.

mod answer;
mod external;
mod kind;
mod registry;
mod render;
mod table;
mod walk;

use alloc::vec::Vec;

use sys::LocalFd;

use super::Provider;
use super::history::position;
use super::path::Path;
use super::word::is_break;
use kind::Spec;
use walk::walk;

pub(crate) struct SpecProvider<'a> {
    files: Path,
    builtin: &'a [Spec<'a>],
    external: external::Parsed<'a>,
}

impl SpecProvider<'_> {
    pub(crate) fn new(cwd: Option<LocalFd>) -> Self {
        Self::with_layers(cwd, &[], &[])
    }
}

impl<'a> SpecProvider<'a> {
    pub(crate) fn with_layers(
        cwd: Option<LocalFd>,
        builtin: &'a [Spec<'a>],
        input: &'a [u8],
    ) -> Self {
        Self {
            files: Path::new(cwd),
            builtin,
            external: external::parse(input),
        }
    }
}

impl Provider for SpecProvider<'_> {
    fn candidates(&self, buffer: &[u8], cursor: usize, word: &[u8]) -> Vec<Vec<u8>> {
        let preceding = position::preceding(buffer, cursor);
        let words = split_words(preceding);
        let Some((command, rest)) = words.split_first() else {
            return Vec::new();
        };
        let Some(found) = registry::lookup(self.builtin, &self.external, command) else {
            return self.files.candidates(buffer, cursor, word);
        };
        let spec = found.spec();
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
