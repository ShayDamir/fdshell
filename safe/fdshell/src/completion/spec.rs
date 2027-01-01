//! The spec provider: argument position only. The first token is the
//! command word; a seeded spec walks the rest, an unknown command or
//! unknown already-typed flag falls back to file completion, and
//! command position itself is not this provider's answer.

mod answer;
mod kind;
mod render;
mod table;
mod walk;

use alloc::vec::Vec;

use sys::LocalFd;

use super::Provider;
use super::history::position;
use super::path::Path;
use super::word::is_break;
use walk::walk;

pub(crate) struct SpecProvider {
    files: Path,
}

impl SpecProvider {
    pub(crate) fn new(cwd: Option<LocalFd>) -> Self {
        Self {
            files: Path::new(cwd),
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
        let Some(spec) = table::lookup(command) else {
            return self.files.candidates(buffer, cursor, word);
        };
        answer::answer(
            walk(rest, word, spec),
            spec,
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
