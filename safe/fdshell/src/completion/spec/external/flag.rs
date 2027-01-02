//! One `flag=` line: `|`-separated spellings, then `;`-separated
//! attributes. The result is a raw flag whose argument kind names a
//! values-arena slot; `materialize` rebuilds the `Flag` on lookup.

mod attrs;
mod spellings;

use alloc::vec::Vec;

use super::super::kind::{Flag, FlagArg};
use super::kind::KindRef;
use attrs::apply as apply_attribute;
use spellings::parse_spellings;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct FlagArgRef {
    pub(super) kind: KindRef,
    pub(super) required: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct RawFlag<'a> {
    pub(super) short: Option<u8>,
    pub(super) long: Option<&'a [u8]>,
    pub(super) arg: Option<FlagArgRef>,
    pub(super) single_use: bool,
    pub(super) no_file: bool,
}

impl<'f> RawFlag<'f> {
    pub(super) fn materialize<'p, 'a>(&self, lists: &'p [Vec<&'a [u8]>]) -> Flag<'p>
    where
        'f: 'p,
        'a: 'p,
    {
        Flag {
            short: self.short,
            long: self.long,
            arg: self.arg.map(|arg| FlagArg {
                kind: arg.kind.materialize(lists),
                required: arg.required,
            }),
            single_use: self.single_use,
            no_file: self.no_file,
        }
    }
}

/// Parse a `flag=` value. `None` rejects the enclosing block.
pub(super) fn parse_flag<'a>(
    text: &'a [u8],
    lists: &mut Vec<Vec<&'a [u8]>>,
) -> Option<RawFlag<'a>> {
    let mut parts = text.split(|&byte| byte == b';');
    let spellings = parts.next()?;
    let (short, long) = parse_spellings(spellings)?;
    let mut flag = RawFlag {
        short,
        long,
        arg: None,
        single_use: false,
        no_file: false,
    };
    let mut required = false;
    for attribute in parts {
        if attribute == b"required" {
            if required {
                return None;
            }
            required = true;
        } else {
            apply_attribute(&mut flag, attribute, lists)?;
        }
    }
    if flag.arg.is_none() && required {
        return None;
    }
    if let Some(arg) = flag.arg.as_mut() {
        arg.required = required;
    }
    Some(flag)
}

#[cfg(test)]
mod tests;
