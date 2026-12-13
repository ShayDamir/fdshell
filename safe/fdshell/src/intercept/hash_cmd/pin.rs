//! `hash`'s pin/lookup path: `hash name` prints the entry (PATH-searching and
//! storing on a miss); `hash name path` pins the entry; `-p pathname name…`
//! inserts each name; 3+ bare names run bash's per-name loop.

// mutants: -C --lib -C --test -C hash -- -E 'test(/^intercept::hash_cmd::/) | binary(hash)'

use crate::error::cmd::CmdError;
use crate::state::ShellState;
use error_stack::Report;
use sys::ShortCStr;

/// `hash name`: print the entry, PATH-searching and caching it on a miss.
pub(super) fn lookup(name: &ShortCStr, state: &mut ShellState) -> Result<i32, Report<CmdError>> {
    let Some(path) = state
        .hash_table
        .get(name)
        .cloned()
        .or_else(|| resolve(name, state))
    else {
        report_not_found(name);
        return Ok(1);
    };
    state.hash_table.insert(name.clone(), path.clone());
    let nl: ShortCStr = c"\n".into();
    super::write_line(&ShortCStr::concat(&[&path, &nl]))?;
    Ok(0)
}

/// `hash name path`: pin the entry (fdshell's extension; bash hashes each
/// name). The 2-field shape is the rule — 1 word is `lookup`, 3+ is
/// `rehash_each`.
pub(super) fn insert(name: &ShortCStr, path: &ShortCStr, state: &mut ShellState) -> i32 {
    state.hash_table.insert(name.clone(), path.clone());
    0
}

/// `hash -p pathname name…`: insert each name → pathname. No directory check
/// and no slash skip (bash has both; the pin form has neither — measured and
/// documented).
pub(super) fn insert_all(names: &[ShortCStr], path: &ShortCStr, state: &mut ShellState) -> i32 {
    for name in names {
        state.hash_table.insert(name.clone(), path.clone());
    }
    0
}

/// 3+ bare names: bash's per-name loop — resolve each, store the hit, report
/// `hash: NAME: not found` for a miss, rc 1 if any missed (measured:
/// `hash nosuch1 nosuch2` prints two lines and exits 1).
pub(super) fn rehash_each(
    names: &[ShortCStr],
    state: &mut ShellState,
) -> Result<i32, Report<CmdError>> {
    let mut missing = false;
    for name in names {
        match resolve(name, state) {
            Some(path) => {
                state.hash_table.insert(name.clone(), path);
            }
            None => {
                report_not_found(name);
                missing = true;
            }
        }
    }
    Ok(i32::from(missing))
}

/// The PATH-searched path for `name`, honoring the table — the same lookup
/// the exec path runs.
fn resolve(name: &ShortCStr, state: &ShellState) -> Option<ShortCStr> {
    crate::exec::resolve_path_str(
        name,
        &state.hash_table,
        state.strict(),
        state.strict_base_fd(),
    )
    .ok()
}

/// bash's `hash: NAME: not found` report — the one owner of the message, read
/// by `hash NAME`, `hash -d NAME`, `hash -t NAME` and the name loop alike.
pub(super) fn report_not_found(name: &ShortCStr) {
    let _ = sys::ERR.write_all(b"hash: ");
    let _ = sys::ERR.write_all(name.as_bytes().unwrap_or(&[]));
    let _ = sys::ERR.write_all(b": not found\n");
}
