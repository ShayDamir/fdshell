// mutants: -C --lib -C --test -C quotes -- -E 'test(/^parse::token::ansi_c::/) | binary(quotes)'

//! The escape table of a `$'…'` span, its digit runs, and the byte-level loop
//! that reads them (task #156); the span's own state lives in
//! [`super`][`crate::parse::token::ansi_c`].

use super::{RunState, Shield, run};
use crate::bytes::ESCAPE;
use crate::error::parse::ParseError;
use crate::parse::token::State;
use error_stack::Report;

/// The escapes bash decodes to one byte, measured on this machine (bash 5.3.20):
/// name byte, value.
pub(super) const ESCAPES: &[(u8, u8)] = &[
    (b'a', 0x07),
    (b'b', 0x08),
    (b'f', 0x0C),
    (b'n', 0x0A),
    (b'r', 0x0D),
    (b't', 0x09),
    (b'v', 0x0B),
    (b'\\', 0x5C),
    (b'\'', 0x27),
    (b'"', 0x22),
    (b'e', 0x1B),
    (b'E', 0x1B),
    (b'?', 0x3F),
];

/// A digit of `radix`, case-insensitive: octal stops at `7`, hex at `f`.
pub(super) fn digit(b: u8, radix: u8) -> Option<u32> {
    (b as char).to_ascii_lowercase().to_digit(u32::from(radix))
}

impl State {
    /// The byte at hand with nothing pending: the close test, the escape, or
    /// span data. The escape test runs before the close test because `\'` is an
    /// escape here, not the span's end.
    pub(super) fn ansi_byte(&mut self, b: u8) -> Result<bool, Report<ParseError>> {
        if b == crate::bytes::SQUOTE {
            return Ok(false);
        }
        if b == ESCAPE {
            self.ansi_shield = Shield::Escape;
            return Ok(true);
        }
        self.push_span_byte(b)?;
        Ok(true)
    }

    /// The name byte of an escape, which the method spends: the table, a digit
    /// run, or — for a pair bash does not know — a literal pair, both bytes span
    /// data.
    pub(super) fn ansi_escape(&mut self, name: u8) -> Result<bool, Report<ParseError>> {
        self.ansi_shield = Shield::None;
        if let Some(v) = ESCAPES.iter().find_map(|(n, v)| (*n == name).then_some(*v)) {
            self.push_span_byte(v)?;
            return Ok(true);
        }
        match run::opened_by(name) {
            Some((radix, max, utf8)) => {
                let d = digit(name, radix);
                self.ansi_shield = Shield::Run(RunState {
                    name,
                    radix,
                    max,
                    digits: u8::from(d.is_some()),
                    value: d.unwrap_or(0),
                    utf8,
                });
                Ok(true)
            }
            None => {
                self.push_span_byte(ESCAPE)?;
                self.push_span_byte(name)?;
                Ok(true)
            }
        }
    }
}
