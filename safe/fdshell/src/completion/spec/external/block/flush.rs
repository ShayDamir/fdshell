//! Commit a finished block into the batch, or drop it whole:
//! incomplete, bad, over the spec cap, or a duplicate command name
//! (the first valid spec per command wins).

use super::super::{Entry, Parsed};
use super::Block;
use crate::completion::budget::MAX_SPECS;

pub(crate) fn flush<'a>(parsed: &mut Parsed<'a>, block: &mut Block<'a>) {
    let (Some(name), Some(positional)) = (block.name, block.positional) else {
        *block = Block::default();
        return;
    };
    let duplicate = parsed.entries.iter().any(|entry| entry.name == name);
    if block.bad || parsed.entries.len() >= MAX_SPECS || duplicate {
        *block = Block::default();
        return;
    }
    let first_flag = parsed.flags.len();
    parsed.flags.extend(block.flags.iter().copied());
    parsed.entries.push(Entry {
        name,
        first_flag,
        flag_count: block.flags.len(),
        positional,
        no_file: block.no_file.unwrap_or(false),
    });
    *block = Block::default();
}
