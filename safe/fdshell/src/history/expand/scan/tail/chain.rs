// mutants: -C --lib -- -E 'test(/^history::expand::scan::/)'

//! The modifier chain of a designator: steps read left to right, measured against bash 5.3.20
//! on this host (2026-12-05). A substitution takes any single byte as its delimiter
//! (`!1:s#a#A#` worked), and its last delimiter may be left off when nothing closes it, and
//! then the new part runs to the end of the line (`!1:1:s/a/A` answered, and mid-line
//! `echo !1:1:s/a/A rest` answered `A restlpha/beta.gamma.txt` — the ` A rest` rode inside the
//! new part). A byte the chain does not know stops the designator and its bytes are copied
//! verbatim; bash answers its own `unrecognized history modifier` there, which is the divergence
//! README owns.

use super::Found;
use crate::history::expand::modifiers::Mod;

/// The byte that opens a chain step.
const COLON: u8 = b':';

/// One chain step at `at`: `:` plus a grammar letter, pushed onto `found`, answered with the
/// byte the step ends at. `None` when the bytes spell no step, which ends the designator.
pub(super) fn chain_step<'a>(line: &'a [u8], at: usize, found: &mut Found<'a>) -> Option<usize> {
    if line.get(at) != Some(&COLON) {
        return None;
    }
    let letter = *line.get(at.checked_add(1)?)?;
    let (modifier, end) = match letter {
        b'h' => (Mod::Head, at.checked_add(2)?),
        b't' => (Mod::Tail, at.checked_add(2)?),
        b'r' => (Mod::Root, at.checked_add(2)?),
        b'e' => (Mod::Ext, at.checked_add(2)?),
        b'q' => (Mod::Quote, at.checked_add(2)?),
        b'x' => (Mod::Split, at.checked_add(2)?),
        b's' => substitution(line, at.checked_add(2)?, false)?,
        b'g' if line.get(at.checked_add(2)?) == Some(&b's') => {
            substitution(line, at.checked_add(3)?, true)?
        }
        _ => return None,
    };
    found.mods.push(modifier);
    Some(end)
}

/// The substitution a `:s`/`:gs` spells, read from its first delimiter byte `from`: old up to
/// the same byte, new up to the same byte, the last delimiter optional — with none, the new
/// part runs to the end of the line (both measured). `typed` starts at the first delimiter
/// byte and is what the two failure messages name after the `s`.
fn substitution(line: &[u8], from: usize, global: bool) -> Option<(Mod<'_>, usize)> {
    let delim = *line.get(from)?;
    let rest = line.get(from..)?;
    let second = from
        .checked_add(1)?
        .checked_add(rest.get(1..)?.iter().position(|b| *b == delim)?)?;
    let tail = rest.get(second.checked_sub(from)? + 1..)?;
    let third = tail
        .iter()
        .position(|b| *b == delim)
        .and_then(|n| second.checked_add(1)?.checked_add(n));
    let (new_end, end) = match third {
        Some(third) => (third, third.checked_add(1)?),
        None => (line.len(), line.len()),
    };
    Some((
        Mod::Sub {
            global,
            old: line.get(from.checked_add(1)?..second)?,
            new: line.get(second.checked_add(1)?..new_end)?,
            typed: line.get(from..end)?,
        },
        end,
    ))
}
