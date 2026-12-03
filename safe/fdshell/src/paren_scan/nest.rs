// mutants: -C --lib -- -E 'test(/^paren_scan::/)'

//! The quote/paren state of a parenthesized body scan (task #141).
//!
//! Shared by the iterator variant (`scan_paren_body`) and the slice variant
//! (`scan_at`) so the two cannot diverge (LESSONS: byte-level and token-level
//! rules must agree). A `'…'` span is opaque: its `(`/`)`/`"` are data and a
//! backslash written in it is literal (POSIX §2.2.3), so only a `"` outside
//! both spans counts as a quote toggle. A `$'…'` span is the escape-decoding
//! kind: the pair rule applies inside it, so an escaped `'` never closes it and
//! the `)` behind `\'` is still body (task #156).

use alloc::vec::Vec;

use crate::bytes::{QUOTE, SQUOTE, escape_applies};

/// Running depth/quote state of one body scan. `base` is the depth the caller
/// already consumed; the body ends at the first `)` bringing the count back to
/// `base`.
pub(super) struct Nest {
    depth: u32,
    base: u32,
    double: bool,
    single: bool,
    /// The open `'…'` span is a `$'…'` one, so the shared rule applies in it.
    ansi: bool,
    /// The byte just consumed was an unquoted `$`, so a `'` here opens a `$'…'`
    /// span rather than a plain one (task #156).
    dollar: bool,
}

impl Nest {
    pub(super) fn new(base: u32) -> Self {
        Self {
            depth: base,
            base,
            double: false,
            single: false,
            ansi: false,
            dollar: false,
        }
    }

    /// `true` when `c` closes the body.
    pub(super) fn closes(&self, c: u8) -> bool {
        c == b')' && !self.double && !self.single && self.depth == self.base
    }

    /// `true` when `c` opens an escape pair the caller consumes whole: anywhere
    /// but inside a plain span, which has no escape pair at all — the shared rule
    /// is [`escape_applies`] (task #156).
    pub(super) fn escape_applies(&self, c: u8) -> bool {
        escape_applies(self.single, self.ansi, c)
    }

    /// Push `c` into `out` and fold it into the state. A `shielded` byte is the
    /// escaped half of a pair the caller consumed: it toggles no quote, opens no
    /// span and closes nothing — only the pending `$` of the `$'` trigger is
    /// spent on it.
    pub(super) fn consume(&mut self, out: &mut Vec<u8>, c: u8, shielded: bool) {
        out.push(c);
        if shielded {
            self.dollar = false;
            return;
        }
        if self.single {
            self.single = c != SQUOTE;
            if !self.single {
                self.ansi = false;
            }
            return;
        }
        if c == SQUOTE && !self.double {
            self.single = true;
            self.ansi = self.dollar;
            self.dollar = false;
            return;
        }
        self.dollar = c == b'$' && !self.double;
        match c {
            QUOTE => self.double = !self.double,
            b'(' if !self.double => self.depth = self.depth.saturating_add(1),
            b')' if !self.double => self.depth = self.depth.saturating_sub(1),
            _ => {}
        }
    }
}
