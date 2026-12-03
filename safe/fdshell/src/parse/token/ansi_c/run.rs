// mutants: -C --lib -- -E 'test(/^parse::token::ansi_c::/)'

//! The digit runs of a `$'…'` span: which escape name opens one, and the byte
//! loop that gathers it (task #156). The table of single-byte escapes and the
//! span's plain bytes are in [`decode`][super::decode]; writing the decoded
//! value is [`emit`][super::emit].

use super::{RunState, Shield};
use crate::bytes::ESCAPE;
use crate::error::parse::ParseError;
use crate::parse::token::State;
use error_stack::Report;

/// The digit run an escape name opens, if it opens one at all: radix, digit cap,
/// and whether the value is a codepoint (bash's `\u`/`\U` emit UTF-8) rather
/// than a single byte.
pub(super) fn opened_by(name: u8) -> Option<(u8, u8, bool)> {
    match name {
        b'0'..=b'7' => Some((8, 3, false)),
        b'x' => Some((16, 2, false)),
        b'u' => Some((16, 4, true)),
        b'U' => Some((16, 8, true)),
        _ => None,
    }
}

impl State {
    /// The byte at hand while a run is pending: another digit continues it;
    /// anything else ends it — the value is emitted (bash reads octal and hex
    /// mod 256) and the byte is handled as if nothing had been pending.
    pub(super) fn continue_run(
        &mut self,
        run: RunState,
        b: u8,
    ) -> Result<bool, Report<ParseError>> {
        if let Some(d) = super::decode::digit(b, run.radix).filter(|_| run.digits < run.max) {
            self.ansi_shield = Shield::Run(RunState {
                digits: run.digits + 1,
                value: run.value * u32::from(run.radix) + d,
                ..run
            });
            return Ok(true);
        }
        self.ansi_shield = Shield::None;
        if run.digits > 0 {
            self.emit_value(run.value, run.utf8)?;
            return self.ansi_byte(b);
        }
        // A name byte that gathered no digit is written back as the literal pair
        // (bash's `\x`, `\u`), and the byte that ended it is handled on its own.
        self.push_span_byte(ESCAPE)?;
        self.push_span_byte(run.name)?;
        self.ansi_byte(b)
    }
}
