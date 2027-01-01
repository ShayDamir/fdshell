// mutants: --include-test fdshell --include-test envvars
use alloc::vec::Vec;
use hashbrown::HashMap;

use sys::{ExportedCStr, ExportedFd, ImportedStr, ShortCStr};

use crate::envfilter::EnvFilter;

fn export_entry(k: &ShortCStr, v: &ShortCStr, env_filter: &EnvFilter) -> Option<ExportedCStr> {
    (!k.eq_bytes(b"FDSHELL_PID")).then_some(())?;
    (!k.eq_bytes(b"FDSHELL_SOCKET")).then_some(())?;
    (!k.eq_bytes(b"FDSHELL_PROTOCOL")).then_some(())?;
    (!k.eq_bytes(b"FDSHELL_DIRFD")).then_some(())?;
    env_filter.is_allowed(k).then_some(())?;
    Some(ExportedCStr::from(ShortCStr::concat(&[k, &c"=".into(), v])))
}

pub(crate) fn get_environ<'a>(
    pid: sys::Pid,
    environ: &'a [(ShortCStr, ShortCStr)],
    exports: &'a HashMap<ShortCStr, Option<ImportedStr>>,
    env_filter: &EnvFilter,
    exec_sock: Option<&ExportedFd>,
    exec_dirfd: Option<&ExportedFd>,
) -> Vec<ExportedCStr> {
    // The `seen` set is every export key, attribute-only included: an
    // attribute-only name is never in `environ` (the `state.rs` invariant, task
    // #768), so an environ row can never collide with one, and the set needs no
    // second tier. The set borrows both input slices: no key is cloned to
    // build or probe it, and a duplicate environ key (an `execve` snapshot
    // may carry one) is dropped by the same `insert` gate as an export.
    let mut seen: hashbrown::HashSet<&'a ShortCStr> = exports.keys().collect();

    let env_iter = environ
        .iter()
        .filter_map(|(k, v)| export_entry(k, v, env_filter).filter(|_| seen.insert(k)));

    // An attribute-only row (`None`) ships **no** child row — bash's exported,
    // unset carries no value into the environment (task #768).
    let exports_iter = exports.iter().filter_map(|(k, v)| {
        v.as_ref()
            .and_then(|v| export_entry(k, &v.value, env_filter))
    });

    let pid_entry = sys::format!("FDSHELL_PID={pid}")
        .map(ExportedCStr::from)
        .ok();

    let sock_entry = exec_sock.and_then(|s| {
        sys::format!("FDSHELL_SOCKET={s}")
            .map(ExportedCStr::from)
            .ok()
    });

    // The protocol version co-travels with the socket: present exactly
    // when a socket is injected, unconditional w.r.t. `env_filter`.
    let protocol_entry = exec_sock.and_then(|_| {
        sys::format!("FDSHELL_PROTOCOL={}", sys::shellfd::PROTOCOL_VERSION)
            .map(ExportedCStr::from)
            .ok()
    });

    let dirfd_name: ShortCStr = c"FDSHELL_DIRFD".into();
    let dirfd_entry = exec_dirfd
        .filter(|_| env_filter.is_allowed(&dirfd_name))
        .and_then(|d| {
            sys::format!("FDSHELL_DIRFD={d}")
                .map(ExportedCStr::from)
                .ok()
        });

    env_iter
        .chain(exports_iter)
        .chain(pid_entry)
        .chain(sock_entry)
        .chain(protocol_entry)
        .chain(dirfd_entry)
        .collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
