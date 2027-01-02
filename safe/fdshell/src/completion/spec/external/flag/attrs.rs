//! The `;`-separated attributes after the spellings: `single_use`,
//! `no_file`, and `arg=<kind>`. Each at most once; an empty or
//! unknown token rejects the block.

use alloc::vec::Vec;

use super::super::kind::parse_kind;
use super::{FlagArgRef, RawFlag};

pub(super) fn apply<'a>(
    flag: &mut RawFlag<'_>,
    attribute: &'a [u8],
    lists: &mut Vec<Vec<&'a [u8]>>,
) -> Option<()> {
    match attribute {
        b"single_use" => set(flag, |flag| flag.single_use = true, flag.single_use),
        b"no_file" => set(flag, |flag| flag.no_file = true, flag.no_file),
        _ => apply_arg(flag, attribute, lists),
    }
}

fn set(flag: &mut RawFlag<'_>, set: impl FnOnce(&mut RawFlag), already: bool) -> Option<()> {
    if already {
        return None;
    }
    set(flag);
    Some(())
}

fn apply_arg<'a>(
    flag: &mut RawFlag<'_>,
    attribute: &'a [u8],
    lists: &mut Vec<Vec<&'a [u8]>>,
) -> Option<()> {
    let kind = parse_kind(attribute.strip_prefix(b"arg=")?, lists)?;
    if flag.arg.is_some() {
        return None;
    }
    flag.arg = Some(FlagArgRef {
        kind,
        required: false,
    });
    Some(())
}
