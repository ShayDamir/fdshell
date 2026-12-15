#![allow(clippy::unwrap_used)]

use alloc::vec::Vec;
use sys::ShortCStr;

use super::{
    CHECKWINSIZE, DEFAULTS, DOTGLOB, ERREXIT, EXPAND_ALIASES, FAILGLOB, HISTAPPEND, HISTEXPAND,
    IGNOREEOF, MONITOR, NOCLOBBER, NOGLOB, NOUNSET, NULLGLOB, OPTIONS, POSIX, PROMPTVARS, STRICT,
    VERBOSITY, XTRACE, flag_lookup, flags, list, lookup, name_of, set,
};

#[test]
fn lookup_known_names() {
    assert_eq!(lookup(&ShortCStr::from(c"noclobber")), Some(NOCLOBBER));
    assert_eq!(
        lookup(&ShortCStr::from(c"expand_aliases")),
        Some(EXPAND_ALIASES)
    );
    assert_eq!(lookup(&ShortCStr::from(c"nullglob")), Some(NULLGLOB));
    assert_eq!(lookup(&ShortCStr::from(c"strict")), Some(STRICT));
    assert_eq!(lookup(&ShortCStr::from(c"dotglob")), Some(DOTGLOB));
    assert_eq!(lookup(&ShortCStr::from(c"failglob")), Some(FAILGLOB));
    assert_eq!(lookup(&ShortCStr::from(c"errexit")), Some(ERREXIT));
    assert_eq!(lookup(&ShortCStr::from(c"nounset")), Some(NOUNSET));
    assert_eq!(lookup(&ShortCStr::from(c"noglob")), Some(NOGLOB));
    assert_eq!(lookup(&ShortCStr::from(c"verbose")), Some(VERBOSITY));
    assert_eq!(lookup(&ShortCStr::from(c"promptvars")), Some(PROMPTVARS));
    assert_eq!(lookup(&ShortCStr::from(c"histappend")), Some(HISTAPPEND));
    assert_eq!(lookup(&ShortCStr::from(c"histexpand")), Some(HISTEXPAND));
    assert_eq!(
        lookup(&ShortCStr::from(c"checkwinsize")),
        Some(CHECKWINSIZE)
    );
    assert_eq!(lookup(&ShortCStr::from(c"monitor")), Some(MONITOR));
    assert_eq!(lookup(&ShortCStr::from(c"posix")), Some(POSIX));
}

#[test]
fn lookup_unknown_name_is_none() {
    assert_eq!(lookup(&ShortCStr::from(c"bogus_option")), None);
    assert_eq!(lookup(&ShortCStr::from(c"")), None);
}

#[test]
fn name_of_round_trips() {
    assert_eq!(name_of(NOCLOBBER), Some(b"noclobber".as_slice()));
    assert_eq!(name_of(EXPAND_ALIASES), Some(b"expand_aliases".as_slice()));
    assert_eq!(name_of(NULLGLOB), Some(b"nullglob".as_slice()));
    assert_eq!(name_of(STRICT), Some(b"strict".as_slice()));
    assert_eq!(name_of(DOTGLOB), Some(b"dotglob".as_slice()));
    assert_eq!(name_of(FAILGLOB), Some(b"failglob".as_slice()));
    assert_eq!(name_of(ERREXIT), Some(b"errexit".as_slice()));
    assert_eq!(name_of(NOUNSET), Some(b"nounset".as_slice()));
    assert_eq!(name_of(NOGLOB), Some(b"noglob".as_slice()));
    assert_eq!(name_of(VERBOSITY), Some(b"verbose".as_slice()));
    assert_eq!(name_of(PROMPTVARS), Some(b"promptvars".as_slice()));
    assert_eq!(name_of(CHECKWINSIZE), Some(b"checkwinsize".as_slice()));
    assert_eq!(name_of(HISTAPPEND), Some(b"histappend".as_slice()));
    assert_eq!(name_of(HISTEXPAND), Some(b"histexpand".as_slice()));
    assert_eq!(name_of(MONITOR), Some(b"monitor".as_slice()));
    assert_eq!(name_of(POSIX), Some(b"posix".as_slice()));
    assert_eq!(name_of(0), None);
    // One bit past the highest row in the table (`posix`, task #631).
    assert_eq!(name_of(1 << 19), None);
}

#[test]
fn flags_lists_active_short_flags_in_table_order() {
    assert_eq!(flags(0), &b""[..]);
    assert_eq!(flags(NOCLOBBER), &b"C"[..]);
    // `expand_aliases` has no short flag, so it never appears in `$-`.
    assert_eq!(flags(EXPAND_ALIASES), &b""[..]);
    assert_eq!(flags(NOCLOBBER | EXPAND_ALIASES), &b"C"[..]);
    assert_eq!(flags(ERREXIT), &b"e"[..]);
    assert_eq!(flags(NOUNSET), &b"u"[..]);
    assert_eq!(flags(NOGLOB), &b"f"[..]);
    assert_eq!(flags(VERBOSITY), &b"v"[..]);
    // `promptvars` is a `shopt`-only option (bash has no `set -o promptvars`), so
    // it never shows in `$-` and the cluster parser keeps rejecting it.
    assert_eq!(flags(PROMPTVARS), &b""[..]);
    assert_eq!(flags(DEFAULTS), &b""[..]);
    // `histexpand` has a short flag, measured on bash
    // 5.3.9 on this host (2026-11-30): an interactive pty shell answers `$-` `[hiBHs]`.
    assert_eq!(flags(HISTEXPAND), &b"H"[..]);
    assert_eq!(flags(NOCLOBBER | HISTEXPAND), &b"CH"[..]);
    // `monitor` is the table's last row, its short flag `m` measured the same day
    // (a non-interactive `bash -c 'echo $-'` has no `m`; `set -m` puts it there).
    assert_eq!(flags(MONITOR), &b"m"[..]);
    // Table order: existing flags precede the appended POSIX ones.
    assert_eq!(flags(NOCLOBBER | ERREXIT | NOUNSET), &b"Ceu"[..]);
    assert_eq!(
        flags(NOCLOBBER | ERREXIT | NOUNSET | HISTEXPAND),
        &b"CeuH"[..]
    );
}

#[test]
fn set_toggles_bits() {
    let opts = 0u32;
    assert_eq!(set(opts, NOCLOBBER, true), NOCLOBBER);
    assert_eq!(set(opts, NOCLOBBER, false), 0);
    let both = set(opts, NOCLOBBER, true);
    let both = set(both, EXPAND_ALIASES, true);
    assert_eq!(both, NOCLOBBER | EXPAND_ALIASES);
    assert_eq!(set(both, NOCLOBBER, false), EXPAND_ALIASES);
    assert_eq!(set(both, NOCLOBBER, true), both);
}

#[test]
fn promptvars_is_on_by_default_and_shopt_turns_it_off() {
    // bash's default (`shopt promptvars` → `promptvars on`, measured 2026-11-18);
    // `shopt -u` goes through `set`, and the rest of the defaults stay put.
    assert_ne!(DEFAULTS & PROMPTVARS, 0);
    assert_eq!(
        set(DEFAULTS, PROMPTVARS, false),
        EXPAND_ALIASES + CHECKWINSIZE
    );
    assert_eq!(
        set(set(DEFAULTS, PROMPTVARS, false), PROMPTVARS, true),
        DEFAULTS
    );
    assert_eq!(flag_lookup(b'p'), None);
}

#[test]
fn checkwinsize_is_on_by_default_and_has_no_short_flag() {
    // bash 5.3.9 measured 2026-11-24: `bash -c 'shopt checkwinsize'` answers
    // `checkwinsize on` with no tty at all, and interactive bash on a pty agrees,
    // so the default is the same in both modes. `shopt` is the whole interface:
    // bash has no short flag for the option, so `$-` must not grow one.
    assert_ne!(DEFAULTS & CHECKWINSIZE, 0);
    assert_eq!(
        set(DEFAULTS, CHECKWINSIZE, false),
        EXPAND_ALIASES + PROMPTVARS
    );
    assert_eq!(
        set(set(DEFAULTS, CHECKWINSIZE, false), CHECKWINSIZE, true),
        DEFAULTS
    );
    assert_eq!(flags(CHECKWINSIZE), b"");
    assert_eq!(flags(DEFAULTS), b"");
    let on = list(DEFAULTS);
    let text = core::str::from_utf8(&on).unwrap();
    assert!(text.contains("checkwinsize on"), "{text}");
    let off = list(DEFAULTS & !CHECKWINSIZE);
    let text = core::str::from_utf8(&off).unwrap();
    assert!(text.contains("checkwinsize off"), "{text}");
}

#[test]
fn list_shows_the_default_on_lines() {
    // The `shopt` list's two branches, pinned on a state that has one bit of each.
    let out = list(DEFAULTS);
    let text = core::str::from_utf8(&out).unwrap();
    assert!(text.contains("promptvars on"), "{text}");
    assert!(text.contains("expand_aliases on"), "{text}");
    assert!(text.contains("noclobber off"), "{text}");
}

#[test]
fn flag_lookup_resolves_every_table_short_flag() {
    assert_eq!(flag_lookup(b'C'), Some(NOCLOBBER));
    assert_eq!(flag_lookup(b'i'), Some(IGNOREEOF));
    assert_eq!(flag_lookup(b'x'), Some(XTRACE));
    assert_eq!(flag_lookup(b'e'), Some(ERREXIT));
    assert_eq!(flag_lookup(b'u'), Some(NOUNSET));
    assert_eq!(flag_lookup(b'f'), Some(NOGLOB));
    assert_eq!(flag_lookup(b'v'), Some(VERBOSITY));
    assert_eq!(flag_lookup(b'H'), Some(HISTEXPAND));
    assert_eq!(flag_lookup(b'm'), Some(MONITOR));
}

#[test]
fn flag_lookup_rejects_bytes_that_are_not_flags() {
    // `F` is fdshell's fd-list word, not an option; the POSIX short flags
    // fdshell has no option for (`a`, `T`) and the case neighbours (`c` is not
    // `C`, `V` is not `v`) stay unknown.
    for flag in [b'F', b'c', b'V', b'a', b'T', b'-', b'0', b' '] {
        assert_eq!(
            flag_lookup(flag),
            None,
            "{flag:?} is not a table short flag"
        );
    }
}

#[test]
fn every_table_short_flag_is_accepted_and_unique() {
    // The audit pin (the cluster parser reads its accepted bytes from here, so
    // `set -C` and `$-` cannot drift): every entry with a short flag resolves
    // to its own bit, no byte is shared by two options, and the accepted set is
    // exactly these bytes.
    let mut accepted: Vec<u8> = Vec::new();
    for (_, bit, flag) in OPTIONS {
        if *flag == 0 {
            continue;
        }
        assert_eq!(
            flag_lookup(*flag),
            Some(*bit),
            "byte {flag:?} must map to bit {bit}"
        );
        assert!(!accepted.contains(flag), "short flag collision on {flag:?}");
        accepted.push(*flag);
    }
    accepted.sort();
    assert_eq!(accepted, Vec::from(&b"CHefimuvx"[..]));
}

#[test]
fn histappend_is_off_by_default_and_has_no_short_flag() {
    // Measured on bash 5.3.9 on this host, 2026-11-25: `bash --norc` on a pty and `bash -c`
    // both answer `histappend off`, so the name joins the table without joining the
    // defaults — and `shopt -s histappend` is what turns it on (the pty rows in
    // `tests/history.rs` pin what the flag does to the exit write).
    assert_eq!(DEFAULTS & HISTAPPEND, 0);
    assert_eq!(set(DEFAULTS, HISTAPPEND, true), DEFAULTS + HISTAPPEND);
    assert_eq!(
        set(set(DEFAULTS, HISTAPPEND, true), HISTAPPEND, false),
        DEFAULTS
    );
    assert_eq!(flags(HISTAPPEND), b"");
}

/// Measured on bash 5.3.9 on this host, 2026-11-30: an interactive pty shell answers
/// `histexpand on` and `$-` `[hiBHs]`, while `bash -c 'echo !!'` prints the two characters and
/// answers `hBc` — so the bit joins the **interactive seed** (`repl/run/seed.rs`) and not
/// [`DEFAULTS`], and its short flag `H` is the table's. `set -o nohistexpand` is not a name
/// bash accepts, so `lookup` still answers `None` for it; the pty rows in `tests/history.rs`
/// pin what the option does.
#[test]
fn histexpand_is_off_in_the_defaults_and_has_the_short_flag() {
    assert_eq!(DEFAULTS & HISTEXPAND, 0);
    assert_eq!(set(DEFAULTS, HISTEXPAND, true), DEFAULTS + HISTEXPAND);
    assert_eq!(
        set(set(DEFAULTS, HISTEXPAND, true), HISTEXPAND, false),
        DEFAULTS
    );
    assert_eq!(flags(HISTEXPAND), b"H");
    assert_eq!(lookup(&ShortCStr::from(c"nohistexpand")), None);
    let off = list(DEFAULTS);
    let text = core::str::from_utf8(&off).unwrap();
    assert!(text.contains("histexpand off"), "{text}");
    let on = list(DEFAULTS + HISTEXPAND);
    let text = core::str::from_utf8(&on).unwrap();
    assert!(text.contains("histexpand on"), "{text}");
}

/// Measured on bash 5.3.20 on this host, 2026-12-02 (task #684): `bash -c 'echo $-'`
/// answers `hBc` — no `m` — so the monitor bit is **off** by default and not in
/// [`DEFAULTS`]; `set -m`, `set -o monitor` and the `set -m` cluster byte all put the `m`
/// byte into `$-` (`tests/set_opts.rs`), and the interactive seed (`repl/run/seed.rs`) is
/// what turns the bit on, because bash's interactive `$-` is `imBHs` (the pty row in
/// `tests/ignoreeof.rs`).
#[test]
fn monitor_is_off_by_default_and_has_a_short_flag() {
    assert_eq!(DEFAULTS & MONITOR, 0);
    assert_eq!(set(DEFAULTS, MONITOR, true), DEFAULTS + MONITOR);
    assert_eq!(set(set(DEFAULTS, MONITOR, true), MONITOR, false), DEFAULTS);
    assert_eq!(flags(MONITOR), b"m");
    let off = list(DEFAULTS);
    let text = core::str::from_utf8(&off).unwrap();
    assert!(text.contains("monitor off"), "{text}");
    let on = list(DEFAULTS + MONITOR);
    let text = core::str::from_utf8(&on).unwrap();
    assert!(text.contains("monitor on"), "{text}");
}

/// Measured on bash 5.3.20 on this host, 2026-12-14 (task #631): `set -o posix`
/// answers `posix on`, `set +o posix` turns it back off, and `set -o posix; echo $-`
/// still answers `hBc` — the option has **no short flag**, so the bit is off in
/// [`DEFAULTS`] and never reaches `$-`. Its only reader is `run/failing.rs`'s
/// special-builtin abort gate.
#[test]
fn posix_is_off_by_default_and_has_no_short_flag() {
    assert_eq!(DEFAULTS & POSIX, 0);
    assert_eq!(set(DEFAULTS, POSIX, true), DEFAULTS + POSIX);
    assert_eq!(set(set(DEFAULTS, POSIX, true), POSIX, false), DEFAULTS);
    assert_eq!(flags(POSIX), b"");
    assert_eq!(flags(DEFAULTS + POSIX), b"");
    assert_eq!(flag_lookup(b'p'), None);
    let off = list(DEFAULTS);
    let text = core::str::from_utf8(&off).unwrap();
    assert!(text.contains("posix off"), "{text}");
    let on = list(DEFAULTS + POSIX);
    let text = core::str::from_utf8(&on).unwrap();
    assert!(text.contains("posix on"), "{text}");
}
