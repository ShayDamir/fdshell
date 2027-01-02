//! The spec data model: pure data, lifetime-generic so the registry
//! borrows `&'static` bytes while a decorator parser can build a
//! `Spec<'a>` over its input. Fish `complete` semantics: `-x` is
//! `Spec::no_file`, `-F` is `Flag::no_file`, `-r` is
//! `FlagArg::required` — a separate word is the flag's value.

pub mod build;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArgKind<'a> {
    /// Free text: no candidates.
    Free,
    /// Enumerated values, ranked through the matching/ranking core.
    Values(&'a [&'a [u8]]),
    /// File completion, delegated to the file provider.
    File,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FlagArg<'a> {
    pub kind: ArgKind<'a>,
    /// Fish `-r`: the next separate word is this flag's value.
    pub required: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Flag<'a> {
    pub short: Option<u8>,
    pub long: Option<&'a [u8]>,
    /// `None` is a boolean flag.
    pub arg: Option<FlagArg<'a>>,
    /// Not re-suggested once already typed.
    pub single_use: bool,
    /// Fish `-F`: a `File` argument of this flag yields no candidates.
    pub no_file: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Spec<'a> {
    pub name: &'a [u8],
    pub flags: &'a [Flag<'a>],
    pub positional: ArgKind<'a>,
    /// Fish `-x`: a `File` positional yields no candidates.
    pub no_file: bool,
}

impl<'a> Flag<'a> {
    pub const fn boolean(short: Option<u8>, long: Option<&'a [u8]>) -> Self {
        Self {
            short,
            long,
            arg: None,
            single_use: false,
            no_file: false,
        }
    }

    pub const fn takes(
        short: Option<u8>,
        long: Option<&'a [u8]>,
        kind: ArgKind<'a>,
        required: bool,
        single_use: bool,
    ) -> Self {
        Self {
            short,
            long,
            arg: Some(FlagArg { kind, required }),
            single_use,
            no_file: false,
        }
    }
}

impl<'a> Spec<'a> {
    pub fn find_long(&self, key: &[u8]) -> Option<&'a Flag<'a>> {
        self.flags.iter().find(|flag| flag.long == Some(key))
    }

    pub fn find_short(&self, byte: u8) -> Option<&'a Flag<'a>> {
        self.flags.iter().find(|flag| flag.short == Some(byte))
    }
}

#[cfg(test)]
mod tests;
