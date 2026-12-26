// mutants: -C --lib -C --test -C repl -- -E 'test(/^repl::/) | binary(repl)'

//! The byte helpers behind `shell.rs`'s answers: the static and cut-and-paste
//! values, written into the renderer's buffer instead of returned as fresh
//! `Vec`s.

use alloc::vec::Vec;
use sys::unistd::geteuid;

/// `\v` and `\V`: fdshell has no patchlevel concept, so both draw the crate's own
/// version (the epic's minimal definition).
pub(crate) fn version(out: &mut Vec<u8>) {
    out.extend_from_slice(env!("CARGO_PKG_VERSION").as_bytes());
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
