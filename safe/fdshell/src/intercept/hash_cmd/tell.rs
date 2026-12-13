// mutants: -C --lib -C --test -C hash -- -E 'test(/^intercept::hash_cmd::/) | binary(hash)'

//! `hash -t name…`: print each name's remembered path — the path alone for
//! one name, `name<TAB>path` per line for several, the `-l` re-input line
//! with `-l` — and `hash: NAME: not found` on a miss (measured). `-t` never
//! searches PATH.

use crate::error::cmd::CmdError;
use crate::state::ShellState;
use error_stack::Report;
use sys::ShortCStr;

/// `hash -t name…`: the translate loop — table lookups only, rc 1 when any
/// name misses.
pub(super) fn translate(
    names: &[ShortCStr],
    portable: bool,
    state: &ShellState,
) -> Result<i32, Report<CmdError>> {
    let multiple = names.get(1).is_some();
    let mut missing = false;
    for name in names {
        match state.hash_table.get(name) {
            Some(path) => super::write_line(&line(name, path, portable, multiple))?,
            None => {
                super::pin::report_not_found(name);
                missing = true;
            }
        }
    }
    Ok(i32::from(missing))
}

/// One translate line: `-l`'s unquoted re-input line, `name<TAB>path` for
/// several names, the path alone for one.
fn line(name: &ShortCStr, path: &ShortCStr, portable: bool, multiple: bool) -> ShortCStr {
    let nl: ShortCStr = c"\n".into();
    if portable {
        let head: ShortCStr = c"builtin hash -p ".into();
        let space: ShortCStr = c" ".into();
        return ShortCStr::concat(&[&head, path, &space, name, &nl]);
    }
    if multiple {
        let tab: ShortCStr = c"\t".into();
        return ShortCStr::concat(&[name, &tab, path, &nl]);
    }
    ShortCStr::concat(&[path, &nl])
}
