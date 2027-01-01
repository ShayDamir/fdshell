//! One flag token: a long `--key[=value]`, a short cluster, or the
//! current word's decision once the preceding tokens are consumed.

use super::super::kind::Spec;
use super::{Outcome, Pending, State, split_eq};

pub(super) fn long<'a>(
    state: &mut State<'a>,
    token: &'a [u8],
    spec: &'a Spec<'a>,
) -> Option<Outcome<'a>> {
    let (key, inline) = split_eq(token);
    let Some(flag) = spec.find_long(key) else {
        return Some(Outcome::Fallback);
    };
    state.seen.push(flag);
    let Some(arg) = flag.arg else {
        return inline.is_some().then_some(Outcome::Fallback);
    };
    if inline.is_none() && arg.required {
        state.pending = Some(Pending {
            flag,
            kind: arg.kind,
        });
    }
    None
}

pub(super) fn short<'a>(
    state: &mut State<'a>,
    token: &'a [u8],
    spec: &'a Spec<'a>,
) -> Option<Outcome<'a>> {
    let bytes = token.get(1..).unwrap_or(&[]);
    let mut index = 0;
    while let Some(&byte) = bytes.get(index) {
        index += 1;
        let Some(flag) = spec.find_short(byte) else {
            return Some(Outcome::Fallback);
        };
        state.seen.push(flag);
        let Some(arg) = flag.arg else {
            continue;
        };
        if index < bytes.len() {
            return None;
        }
        if arg.required {
            state.pending = Some(Pending {
                flag,
                kind: arg.kind,
            });
        }
        return None;
    }
    None
}

pub(super) fn finish<'a>(state: &State<'a>, word: &'a [u8], spec: &'a Spec<'a>) -> Outcome<'a> {
    if let Some(pending) = &state.pending {
        return Outcome::Pending {
            flag: pending.flag,
            kind: pending.kind,
        };
    }
    if let Some(inline) = inline_of(word, spec) {
        return inline;
    }
    if !state.terminated && word.first() == Some(&b'-') {
        return Outcome::FlagNames;
    }
    Outcome::Positional
}

fn inline_of<'a>(word: &'a [u8], spec: &'a Spec<'a>) -> Option<Outcome<'a>> {
    let (key, Some(fragment)) = split_eq(word) else {
        return None;
    };
    if !key.starts_with(b"--") {
        return None;
    }
    let flag = spec.find_long(key)?;
    let arg = flag.arg?;
    Some(Outcome::Inline {
        flag,
        key,
        kind: arg.kind,
        fragment,
    })
}
