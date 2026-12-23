// mutants: -C --lib -C --test -C declare -C --test -C set_cmd -- -E 'test(/^intercept::declare::/) | binary(declare) | binary(set_cmd)'

use super::super::specs::Surface;

/// How the listing renders: the prefix and the letters that filter it.
pub(in crate::intercept::declare) struct Mode {
    pub(in crate::intercept::declare) prefixed: bool,
    pub(in crate::intercept::declare) arrays: bool,
    pub(in crate::intercept::declare) exports: bool,
    pub(in crate::intercept::declare) readonly: bool,
}

impl Mode {
    /// The display form is the prefixed one whenever an attribute letter is given
    /// (`declare -a`/`-x`/`-r` all list `declare <attrs> NAME=value`, measured) and
    /// for `readonly`, which is prefixed whatever it is given and forces the
    /// readonly filter (`readonly` with no operands lists `declare -r NAME=…`).
    pub(in crate::intercept::declare) fn of(surface: &Surface, letters: &[u8]) -> Mode {
        let attribute = letters.iter().any(|l| matches!(l, b'a' | b'r' | b'x'));
        Mode {
            prefixed: letters.contains(&b'p') || attribute || surface.name == "readonly",
            arrays: letters.contains(&b'a'),
            exports: letters.contains(&b'x'),
            readonly: letters.contains(&b'r') || surface.name == "readonly",
        }
    }
}
