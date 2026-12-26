// mutants: -C --lib -C --test -C verity -- -E 'test(/^child::verity::/) | binary(verity)'

//! Hex parsing for the `verity` builtin's `--digest` value.

use builtins::error::BuiltinError;
use error_stack::{Report, bail};

/// A `--digest` value, decoded into stack storage at the sha512 maximum:
/// a longer value cannot match any measured digest, so it is a usage
/// error, not a mismatch.
#[derive(Debug)]
pub(crate) struct Digest {
    bytes: [u8; 64],
    len: usize,
}

impl Digest {
    pub(crate) fn bytes(&self) -> &[u8] {
        self.bytes.get(..self.len).unwrap_or(&[])
    }
}

/// Parse a lowercase-or-uppercase hex string into a [`Digest`]
/// (case-insensitive). Empty, odd-length, non-hex, or over-64-byte
/// values are `InvalidArgument("digest")`.
pub(crate) fn parse_hex(b: &[u8]) -> Result<Digest, Report<BuiltinError>> {
    if b.is_empty() || !b.len().is_multiple_of(2) || b.len() > 128 {
        bail!(BuiltinError::InvalidArgument("digest"));
    }
    let mut out = Digest {
        bytes: [0u8; 64],
        len: b.len() / 2,
    };
    let mut i = 0;
    while i < b.len() {
        // The first char of each pair is the high nibble.
        let hi = hex_val(*b.get(i).ok_or(BuiltinError::Never)?)?;
        let lo = hex_val(*b.get(i + 1).ok_or(BuiltinError::Never)?)?;
        if let Some(slot) = out.bytes.get_mut(i / 2) {
            *slot = hi * 16 + lo;
        }
        i += 2;
    }
    Ok(out)
}

fn hex_val(c: u8) -> Result<u8, Report<BuiltinError>> {
    match c {
        b'0'..=b'9' => Ok(c - b'0'),
        b'a'..=b'f' => Ok(c - b'a' + 10),
        b'A'..=b'F' => Ok(c - b'A' + 10),
        _ => bail!(BuiltinError::InvalidArgument("digest")),
    }
}
