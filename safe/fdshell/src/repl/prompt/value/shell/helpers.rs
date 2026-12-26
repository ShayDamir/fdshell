// mutants: -C --lib -C --test -C repl -- -E 'test(/^repl::/) | binary(repl)'

//! The byte helpers behind `shell.rs`'s answers: the static and cut-and-paste
//! values, written into the renderer's buffer instead of returned as fresh
//! `Vec`s.

use alloc::vec::Vec;
use sys::IN;
use sys::getpwuid::getpwuid;
use sys::unistd::{geteuid, gethostname};

/// Room for a username, hostname or tty path: above the kernel's
/// `HOST_NAME_MAX` and every `/dev/pts/N` shape, so a stack buffer
/// never takes the `E2BIG` branch.
const NAME_BUF: usize = 256;

/// `\v` and `\V`: fdshell has no patchlevel concept, so both draw the crate's own
/// version (the epic's minimal definition).
pub(crate) fn version(out: &mut Vec<u8>) {
    out.extend_from_slice(env!("CARGO_PKG_VERSION").as_bytes());
}

/// `\u`: the login name for the effective uid, from a stack buffer so a
/// render allocates nothing for the lookup. No entry or a failed lookup
/// is a source failure, like every other answer here.
pub(crate) fn username(out: &mut Vec<u8>) -> bool {
    let mut buf = [0u8; NAME_BUF];
    let Ok(Some(len)) = getpwuid(geteuid(), &mut buf) else {
        return false;
    };
    let Some(name) = buf.get(..len) else {
        return false;
    };
    out.extend_from_slice(name);
    true
}

/// `\h` / `\H`: the hostname from a stack buffer, cut at the first dot
/// for `\h` only.
pub(crate) fn hostname(out: &mut Vec<u8>, full: bool) -> bool {
    let mut buf = [0u8; NAME_BUF];
    let Ok(len) = gethostname(&mut buf) else {
        return false;
    };
    let Some(name) = buf.get(..len) else {
        return false;
    };
    if full {
        out.extend_from_slice(name);
    } else {
        cut_at_first_dot(name, out);
    }
    true
}

/// `\l`: the tty's last path component, from a stack buffer. A
/// non-terminal stdin is a source failure, not a name.
pub(crate) fn tty_name(out: &mut Vec<u8>) -> bool {
    let mut buf = [0u8; NAME_BUF];
    let Ok(len) = IN.ttyname(&mut buf) else {
        return false;
    };
    let Some(path) = buf.get(..len) else {
        return false;
    };
    basename(path, out);
    true
}

/// `\u`'s companion `\$`: `#` for the superuser, `$` for everyone else — the
/// **effective** uid, which bash re-reads per expansion (no cache).
pub(crate) fn dollars(out: &mut Vec<u8>) {
    out.extend_from_slice(if geteuid() == 0 { b"#" } else { b"$" });
}

/// `\h`: the hostname up to the first dot, the whole name when it has none —
/// measured on a dotless hostname, where bash's `\h` and `\H` agree.
pub(crate) fn cut_at_first_dot(name: &[u8], out: &mut Vec<u8>) {
    let first = name.split(|byte| *byte == b'.').next().unwrap_or_default();
    out.extend_from_slice(first);
}

/// `\l`: the tty's last path component — the pts number here, which is what bash
/// draws too (measured `[3]` for `/dev/pts/3`, 2026-11-18), so no divergence.
pub(crate) fn basename(path: &[u8], out: &mut Vec<u8>) {
    let last = path.rsplit(|byte| *byte == b'/').next().unwrap_or_default();
    out.extend_from_slice(last);
}

/// A count as decimal bytes — the shape `\j` and the two counters draw.
/// Written digit by digit into `out`: `Vec<u8>` has no `fmt::Write` in this
/// `no_std` build, and a `String` round-trip would allocate per escape.
pub(crate) fn decimal(value: u64, out: &mut Vec<u8>) {
    let mut digits = [0u8; 20];
    let mut n = digits.len();
    let mut rest = value;
    loop {
        n -= 1;
        let Some(slot) = digits.get_mut(n) else {
            break;
        };
        *slot = b'0' + (rest % 10) as u8;
        rest /= 10;
        if rest == 0 {
            break;
        }
    }
    out.extend_from_slice(digits.get(n..).unwrap_or(&[]));
}
