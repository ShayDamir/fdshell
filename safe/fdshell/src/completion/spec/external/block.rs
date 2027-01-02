//! One spec block: the lines between blank lines, accumulated into
//! scratch state. A bad line marks the block bad; parsing continues
//! to the blank line and the block is dropped whole at flush, so a
//! malformed spec never merges partially.

mod flush;

use alloc::vec::Vec;

use super::Parsed;
use super::flag::{RawFlag, parse_flag};
use super::kind::{KindRef, parse_kind, valid_name};
use crate::completion::budget::MAX_SPEC_FLAGS;

pub(super) use flush::flush;

#[derive(Default)]
pub(super) struct Block<'a> {
    name: Option<&'a [u8]>,
    positional: Option<KindRef>,
    no_file: Option<bool>,
    flags: Vec<RawFlag<'a>>,
    bad: bool,
}

/// Fold one non-blank, non-comment line into the block.
pub(super) fn apply<'a>(parsed: &mut Parsed<'a>, block: &mut Block<'a>, line: &'a [u8]) {
    let Some(at) = line.iter().position(|&byte| byte == b'=') else {
        block.bad = true;
        return;
    };
    // `at` came from `position`, so both slices exist; the
    // `unwrap_or(&[])` form keeps the panic-free style without a
    // dead match arm (as in `walk::split_eq`).
    let (key, value) = (
        line.get(..at).unwrap_or(&[]),
        line.get(at + 1..).unwrap_or(&[]),
    );
    match key {
        b"command" => apply_command(block, value),
        b"positional" => apply_positional(parsed, block, value),
        b"no_file" => apply_no_file(block, value),
        b"flag" => apply_flag(parsed, block, value),
        _ => block.bad = true,
    }
}

fn apply_command<'a>(block: &mut Block<'a>, value: &'a [u8]) {
    if block.name.is_some() || !valid_name(value) {
        block.bad = true;
        return;
    }
    block.name = Some(value);
}

fn apply_positional<'a>(parsed: &mut Parsed<'a>, block: &mut Block<'a>, value: &'a [u8]) {
    if block.positional.is_some() {
        block.bad = true;
        return;
    }
    block.positional = parse_kind(value, &mut parsed.values);
    if block.positional.is_none() {
        block.bad = true;
    }
}

fn apply_no_file(block: &mut Block<'_>, value: &[u8]) {
    let parsed = match value {
        b"true" => Some(true),
        b"false" => Some(false),
        _ => None,
    };
    if block.no_file.is_some() || parsed.is_none() {
        block.bad = true;
        return;
    }
    block.no_file = parsed;
}

fn apply_flag<'a>(parsed: &mut Parsed<'a>, block: &mut Block<'a>, value: &'a [u8]) {
    let Some(flag) = parse_flag(value, &mut parsed.values) else {
        block.bad = true;
        return;
    };
    if block.flags.len() >= MAX_SPEC_FLAGS || duplicate_flag(block, &flag) {
        block.bad = true;
        return;
    }
    block.flags.push(flag);
}

fn duplicate_flag(block: &Block, flag: &RawFlag) -> bool {
    block.flags.iter().any(|other| {
        other.short.is_some_and(|byte| flag.short == Some(byte))
            || other.long.is_some_and(|name| flag.long == Some(name))
    })
}
