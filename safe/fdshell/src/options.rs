// mutants: --test-lib

use sys::ShortCStr;

pub const NOCLOBBER: u32 = 1;
pub const EXPAND_ALIASES: u32 = 2;
pub const IGNOREEOF: u32 = 4;
pub const XTRACE: u32 = 8;
pub const BUILTIN_FIRST: u32 = 16;
pub const NULLGLOB: u32 = 32;
pub const STRICT: u32 = 64;
pub const DOTGLOB: u32 = 128;
pub const FAILGLOB: u32 = 256;
pub const ERREXIT: u32 = 512;
pub const NOUNSET: u32 = 1024;
pub const NOGLOB: u32 = 2048;
pub const VERBOSITY: u32 = 4096;
pub const PROMPTVARS: u32 = 8192;
pub const CHECKWINSIZE: u32 = 16384;
/// `shopt histappend`: whether the exit write appends to `HISTFILE` or replaces it.
/// Off by default in both modes — measured, `bash --norc` on a pty and `bash -c` both
/// answer `histappend off` — so it is not in [`DEFAULTS`] (task #644).
pub const HISTAPPEND: u32 = 32768;
/// `set -o histexpand` / `set -H`: readline-style history expansion of a line read at the
/// prompt. On in an **interactive** shell only — measured on bash 5.3.9 on this host
/// (2026-11-30): a pty shell answers `histexpand on` and `$-` `[hiBHs]`, while
/// `bash -c 'echo !!'` prints the two characters and its `$-` is `hBc` — so it joins the
/// interactive seed in `repl/run/seed.rs`, not [`DEFAULTS`], and its short flag `H` is the
/// table's third field.
pub const HISTEXPAND: u32 = 65536;
/// `set -m` / `set -o monitor` — the monitor bit, the one data the job-control
/// mode reads (the decision itself is [`crate::job_control`]'s). Its `$-` byte is
/// `m`, bash's own spelling. Off by default in both modes — measured on bash 5.3.20
/// on this host (2026-12-02): `bash -c 'echo $-'` answers `hBc` with no `m` — so it
/// is not in [`DEFAULTS`]; the interactive seed in `repl/run/seed.rs` turns it on
/// (bash's interactive `$-` is `imBHs`, so `set +m` there is what turns job control
/// back off).
pub const MONITOR: u32 = 131072;
/// `set -o posix`. Off by default in both modes with **no `$-` byte** — measured on
/// bash 5.3.20 on this host (2026-12-14): `set -o posix; echo $-` still answers `hBc`.
/// Its one reader is [`crate::run::failing`]'s special-builtin abort gate (task #631).
pub const POSIX: u32 = 262144;

/// All shell options, bash-compatible names.
///
/// The third field is the option's `set` short flag as shown by `$-`
/// (0 when the option has no short flag). It is **also** the set of bytes the
/// `set` short-flag cluster accepts ([`flag_lookup`]): one table, so `set -C`
/// and `$-` cannot disagree.
pub const OPTIONS: &[(&[u8], u32, u8)] = &[
    (b"noclobber", NOCLOBBER, b'C'),
    (b"expand_aliases", EXPAND_ALIASES, 0),
    (b"ignoreeof", IGNOREEOF, b'i'),
    (b"xtrace", XTRACE, b'x'),
    (b"builtin_first", BUILTIN_FIRST, 0),
    (b"nullglob", NULLGLOB, 0),
    (b"strict", STRICT, 0),
    (b"dotglob", DOTGLOB, 0),
    (b"failglob", FAILGLOB, 0),
    (b"errexit", ERREXIT, b'e'),
    (b"nounset", NOUNSET, b'u'),
    (b"noglob", NOGLOB, b'f'),
    (b"verbose", VERBOSITY, b'v'),
    (b"promptvars", PROMPTVARS, 0),
    (b"checkwinsize", CHECKWINSIZE, 0),
    (b"histappend", HISTAPPEND, 0),
    (b"histexpand", HISTEXPAND, b'H'),
    (b"monitor", MONITOR, b'm'),
    (b"posix", POSIX, 0),
];

/// The options on by default (bash: `expand_aliases` is on in interactive shells,
/// and so is `promptvars` — measured `shopt promptvars` → `promptvars on`).
/// `checkwinsize` is on in **both** modes here — measured 2026-11-24, bash 5.3.9:
/// `bash -c 'shopt checkwinsize'` (no tty at all) and interactive bash on a pty
/// both answer `checkwinsize on` — so it joins the defaults rather than the
/// interactive-only seed in `repl/run.rs`.
/// Summed, not `|`: the operands are disjoint single bits, so a `|` here is
/// an identity mutant (`|` ≡ `^`), while `+`→`*` moves the value and the pins in
/// `options/tests.rs` kill it (`+`→`-` is a const-eval overflow, unviable).
pub const DEFAULTS: u32 = EXPAND_ALIASES + PROMPTVARS + CHECKWINSIZE;

/// The option trio (`lookup` / `name_of` / `flag_lookup`) stays free functions
/// over the [`OPTIONS`] table: options are bare `u32` bits with no host type,
/// and inventing an `Options` type just to hold them would be a new domain
/// type for a table lookup (task #874's audit rejected that on those grounds).
pub fn lookup(name: &ShortCStr) -> Option<u32> {
    OPTIONS
        .iter()
        .find(|(n, _, _)| name.eq_bytes(n))
        .map(|(_, bit, _)| *bit)
}

pub fn name_of(bit: u32) -> Option<&'static [u8]> {
    OPTIONS
        .iter()
        .find(|(_, b, _)| *b == bit)
        .map(|(n, _, _)| *n)
}

/// The option bit of a `set` short flag byte: the table's third field, so the
/// cluster parser and `$-` read the same flags. `F` (the fd list) is not an
/// option, so it has no bit here.
pub fn flag_lookup(flag: u8) -> Option<u32> {
    OPTIONS
        .iter()
        .find(|(_, _, f)| *f == flag)
        .map(|(_, bit, _)| *bit)
}

pub fn set(options: u32, bit: u32, on: bool) -> u32 {
    if on { options | bit } else { options & !bit }
}

/// The option list as `name on\n` / `name off\n` lines.
pub fn list(options: u32) -> alloc::vec::Vec<u8> {
    let mut out = alloc::vec::Vec::new();
    for (name, bit, _) in OPTIONS {
        out.extend_from_slice(name);
        if options & *bit != 0 {
            out.extend_from_slice(b" on\n");
        } else {
            out.extend_from_slice(b" off\n");
        }
    }
    out
}

/// The active options' short flags in table order, for `$-` expansion.
pub fn flags(options: u32) -> alloc::vec::Vec<u8> {
    let mut out = alloc::vec::Vec::new();
    for (_, bit, flag) in OPTIONS {
        if options & *bit != 0 && *flag != 0 {
            out.push(*flag);
        }
    }
    out
}

#[cfg(test)]
mod tests;
