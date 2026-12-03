// mutants: -C --lib -C --test -C quotes -- -E 'test(/^parse::/) | binary(quotes)'

//! bash's ANSI-C quoting: the `$'…'` span (task #156).
//!
//! `$'…'` is a span whose escape pairs are **decoded** — `\n` is a newline,
//! `\101` and `\x41` are `A`, `\u0041` is `A` — while nothing inside it expands
//! (`$'a$b'` is the literal `a$b`, a backtick is data). Bash's escape set is
//! `\a \b \f \n \r \t \v \\ \' \" \e \E \?`; octal takes 1–3 digits, hex `\x`
//! 1–2, `\u` 4 and `\U` 8; a pair bash does not know stays literal (`\q` is
//! backslash-plus-`q`). Every row of that table is measured on this machine
//! (bash 5.3.20) and pinned in `tests.rs`.
//!
//! The span is decoded **here**, in the tokenizer, and a decoded byte goes
//! through the same encode-when-needed path as a plain span's (`\` → `\\`, `$` →
//! `\$`, `` ` `` → `` \` ``, any other byte verbatim), so both readers of word
//! text return the exact byte (LESSONS: a single-quoted literal is stored in the
//! double-quote escape form). The byte scanners that track the span stay blind to
//! its *contents* and lockstep only on its *boundary*: an escaped `'` never
//! closes the span — the shared rule is [`crate::bytes::escape_applies`].
//!
//! The loop runs byte at a time, and a pending escape or digit run takes the
//! byte first: only when a byte cannot continue the run is the run's value
//! emitted and the byte handled on its own. That is why the escape test runs
//! **before** the close test here — the exact inversion of a plain span, which
//! has no escape pair at all (POSIX §2.2.3). A decoded NUL is fdshell's
//! `ShortCStr` error, where bash's C strings drop it silently (documented
//! divergence, pinned in `tests.rs`).

mod decode;
mod emit;
mod run;

use super::State;
use crate::error::parse::ParseError;
use error_stack::Report;

/// The escape state carried between the loop's bytes of an open `$'…'` span.
#[derive(Clone, Copy)]
pub(in crate::parse) enum Shield {
    /// Nothing pending: the byte at hand closes the span, opens an escape, or is
    /// span data.
    None,
    /// A `\` was consumed; the byte at hand is the escape's name.
    Escape,
    /// A digit run is pending, gathering the value of the escape whose name
    /// opened it.
    Run(RunState),
}

/// A digit run in progress: the escape name byte that opened it (so a run that
/// gathered no digit can be written back as the literal pair), its radix and
/// digit cap, and what it has gathered so far.
#[derive(Clone, Copy)]
pub(in crate::parse) struct RunState {
    pub(in crate::parse) name: u8,
    pub(in crate::parse) radix: u8,
    pub(in crate::parse) max: u8,
    pub(in crate::parse) digits: u8,
    pub(in crate::parse) value: u32,
    pub(in crate::parse) utf8: bool,
}

impl State {
    /// The `$'` trigger of the unquoted step arm: the pair is the span's opener,
    /// so it contributes no byte — the `'` opens the span on the next iteration
    /// through [`State::open_single`]. bash reads `$'x'` as `x` (task #156); the
    /// `$"…"` half of the family keeps the POSIX-sh reading (README).
    pub(super) fn arm_ansi_c(&mut self) {
        self.ansi_pending = true;
    }

    /// One byte of an open `$'…'` span: returns `false` for the closing quote.
    /// A pending escape or run takes the byte first; only then come the close
    /// test and the data byte.
    pub(super) fn ansi_char(&mut self, b: u8) -> Result<bool, Report<ParseError>> {
        match self.ansi_shield {
            Shield::Run(run) => self.continue_run(run, b),
            Shield::Escape => self.ansi_escape(b),
            Shield::None => self.ansi_byte(b),
        }
    }
}

#[cfg(test)]
mod tests;
