// mutants: --include-test fdshell --include-test alias
use crate::bytes::{QUOTE, SQUOTE};
use crate::error::cmd::CmdError;
use crate::state::ShellState;
use error_stack::{Report, ResultExt};
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

const MAX_ALIAS_DEPTH: u32 = 16;
const RESERVED: &[&[u8]] = &[
    b"case",
    b"esac",
    b"if",
    b"fi",
    b"for",
    b"while",
    b"until",
    b"done",
    b"function",
    b"time",
];

/// Expand one command position, skipping fully quoted, quoted-word and
/// reserved words.
pub(super) fn expand_position(
    line: &[u8],
    position: (&ShortCStr, &usize, &usize, &bool),
    current: &mut ShortCStr,
    delta: &mut isize,
    cell: &ForkCell<ShellState>,
) -> Result<(), Report<CmdError>> {
    let (word0, s0, e0, fq) = position;
    // A word that contains quote bytes is not an alias target: the quotes make
    // it data (bash), and `fq` only covers a word that *starts* quoted.
    let quoted = line
        .get(*s0..*e0)
        .is_some_and(|r| r.contains(&QUOTE) || r.contains(&SQUOTE));
    if *fq || quoted || RESERVED.iter().any(|r| word0.eq_bytes(r)) {
        return Ok(());
    }
    expand_at(current, delta, word0.clone(), *s0, *e0, cell)
}

/// Replace the word at `s0 + delta..e0 + delta` with its alias value,
/// chaining while the replacement is itself an alias. `delta` is the signed
/// length drift against the original token offsets; it goes negative when a
/// replacement is shorter than the word it replaces.
pub(super) fn expand_at(
    current: &mut ShortCStr,
    delta: &mut isize,
    mut word: ShortCStr,
    s0: usize,
    e0: usize,
    cell: &ForkCell<ShellState>,
) -> Result<(), Report<CmdError>> {
    // Resolve the chain on word values first: each hop overwrote the
    // previous replacement, so only the last found value matters.
    let mut found: Option<ShortCStr> = None;
    for _ in 0..MAX_ALIAS_DEPTH {
        if RESERVED.iter().any(|r| word.eq_bytes(r)) {
            // gamma-equivalent: loop.break_to_continue on `break` -> `continue`; invariant: continue re-enters the loop head, where the same reserved word breaks; re-derive when: the reason's invariant stops holding
            // #[gamma::skip(loop.break_to_continue, reason = "continue re-enters the loop head, where the same reserved word breaks", tag = "equivalent")]
            break;
        }
        let state = cell.borrow().change_context(CmdError::Never)?;
        let value = state.aliases.get(&word).cloned();
        drop(state);
        let Some(value) = value else {
            // gamma-equivalent: loop.break_to_continue on `break` -> `continue`; invariant: continue re-enters the loop head, where the same word misses again and breaks; re-derive when: the reason's invariant stops holding
            // #[gamma::skip(loop.break_to_continue, reason = "continue re-enters the loop head, where the same word misses again and breaks", tag = "equivalent")]
            break;
        };
        found = Some(value.clone());
        word = value;
    }
    let Some(value) = found else {
        return Ok(());
    };
    let s = s0 as isize + *delta;
    let e = e0 as isize + *delta;
    let pre = current.get(..(s as usize)).ok_or(CmdError::Never)?;
    let post = current.get(e as usize..).ok_or(CmdError::Never)?;
    *delta += value.len() as isize - (e - s);
    *current = ShortCStr::concat(&[&pre, &value, &post]);
    Ok(())
}
