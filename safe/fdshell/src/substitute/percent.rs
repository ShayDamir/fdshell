// mutants: -C --lib -- -E 'test(/^substitute::/)'

use core::fmt::Write;
use error_stack::{Report, ResultExt};
use hashbrown::HashMap;
use sys::ExportedFd;
use sys::ShortCStr;

use crate::error::resolve::ResolveError;
use crate::state::ShellState;

/// The name of a `$name` / `%name` arm: a run of at most `limit` name bytes,
/// greedy as bash's (`$vbc` is the parameter `vbc`). `limit` is the trigger
/// byte's quote region, so a name never crosses out of its own region.
pub(crate) fn collect_name(
    peek: &mut super::mask::Counting<'_>,
    limit: usize,
) -> Result<ShortCStr, Report<ResolveError>> {
    let mut name = ShortCStr::new();
    for _ in 0..limit {
        let Some(&c) = peek.peek() else { break };
        if !(c.is_ascii_alphanumeric() || c == b'_') {
            break;
        }
        peek.next();
        name.push_byte(c).change_context(ResolveError::NulByte)?;
    }
    Ok(name)
}

/// Substitute the `%` arm's text at `out`: a bound fd name (`%name`, `%?`)
/// writes its fd number, anything else writes a literal `%` and consumes
/// exactly the trigger byte. The return is whether a substitution ran: the
/// arm's output records as expansion bytes **only** then (task #252) — the
/// literal fallback copies literal input bytes, and literal text never
/// delimits a field (LESSONS: "Field splitting is an expansion-only rule").
/// There is deliberately **no** shell-level `%%`
/// escape — `%%` belongs to the `printf` builtin, which interprets it, so the
/// shell must pass both bytes through (bash parity, task #155, LESSONS). The
/// literal-`%` escape is the POSIX #4.1 pair outside quotes (`\%name`).
/// `limit` caps the name at the trigger byte's quote region, the same cap the
/// `$` arm applies (`"%a"b` is the fd `a` plus the literal `b`).
pub(crate) fn percent_subst(
    peek: &mut super::mask::Counting<'_>,
    cache: &mut HashMap<ShortCStr, ExportedFd>,
    state: &ShellState,
    out: &mut ShortCStr,
    limit: usize,
) -> Result<bool, Report<ResolveError>> {
    match peek.peek().copied() {
        // `%?` is the `wait` arm's matched fd.
        Some(b'?') => wait_fd_subst(peek, cache, state, out),
        // Every other byte: `collect_name` **is** the name-byte rule (its loop
        // stops at the first non-name byte), so this one arm is both the name
        // arm and the fallback. A byte that opens no name yields the empty
        // name, and `write_fd` cannot find it because **no path binds an fd to
        // the empty name** (the binding callers are `cd`, `state/setters`,
        // `wait/arm/reap`, `run_dispatch{,/array_ops}`, `capture/commit`,
        // `intercept/recvmsg` — whose slot names start with `%` —
        // `intercept/signalfd_cmd`, `for_run`); the arm then pushes a literal
        // `%` plus the empty name having consumed nothing — byte-for-byte the
        // old `_` arm, and this is also the `limit == 0` path (the region ends
        // at the `%`). A guard here restating `collect_name`'s own test is a
        // duplicate rule, so it is deleted (task #223 probed 12 shapes and found
        // no difference; task #455 removed the site, so the family it had —
        // `with true`/`with false`/`||`→`&&`/`==`→`!=` — is gone from the file).
        _ => {
            let name_scs = collect_name(peek, limit)?;
            let substituted = write_fd(&name_scs, cache, state, out)?;
            if !substituted {
                out.push(c"%");
                out.push(&name_scs);
            }
            Ok(substituted)
        }
    }
}

/// Write `name`'s fd value to `out` (export cache first, then the shell's fd
/// variables — the cache memoises **forked-child** dups, see the branch below);
/// `false` when `name` is not set.
fn write_fd(
    name: &ShortCStr,
    cache: &mut HashMap<ShortCStr, ExportedFd>,
    state: &ShellState,
    out: &mut ShortCStr,
) -> Result<bool, Report<ResolveError>> {
    if let Some(d) = cache.get(name) {
        core::write!(out, "{}", d).change_context(ResolveError::Never)?;
        return Ok(true);
    }
    let Some(src) = state.fds.get(name) else {
        return Ok(false);
    };
    // The export `dup` belongs to the after-`fork`, pre-`exec` window (STYLE
    // §5.6), so only a process that `fork()` produced creates one. In the process
    // that owns the fd variables no `exec` follows the expansion, so a `dup` there
    // would only leak — one descriptor per evaluation, toward `EMFILE`, CLOEXEC-
    // clear so every later `exec` inherits it — and two evaluations of one word
    // would render different text: render the fd variable's own number.
    // `shell_pid` is the startup `getpid()` (`$$`, `state/ctor.rs`), so it differs
    // from `getpid()` exactly in a forked child.
    if state.shell_pid == sys::env::getpid() {
        core::write!(out, "{}", src.fd).change_context(ResolveError::Never)?;
        return Ok(true);
    }
    let owned = src.fd.export().change_context(ResolveError::RefNotFound)?;
    core::write!(out, "{}", owned).change_context(ResolveError::Never)?;
    cache.insert(name.clone(), owned);
    Ok(true)
}

/// Substitute the `wait` arm's matched fd bound under the reserved name `?`.
/// The return is whether a substitution ran, as `percent_subst`'s is.
fn wait_fd_subst(
    peek: &mut super::mask::Counting<'_>,
    cache: &mut HashMap<ShortCStr, ExportedFd>,
    state: &ShellState,
    out: &mut ShortCStr,
) -> Result<bool, Report<ResolveError>> {
    peek.next();
    let name = ShortCStr::from(c"?");
    let substituted = write_fd(&name, cache, state, out)?;
    if !substituted {
        out.push(c"%");
        out.push_byte(b'?').change_context(ResolveError::NulByte)?;
    }
    Ok(substituted)
}
