// mutants: -C --lib -C --test -C verity -- -E 'test(/^child::verity::/) | binary(verity)'

//! The parsed `verity` arguments: the target fd variable and the
//! enable/algo/digest/dump options.

use sys::ShortCStr;

use super::dump::DumpSpec;
use super::hex::Digest;

#[cfg_attr(test, derive(Debug))]
pub(super) struct VerityConfig {
    pub(super) var: ShortCStr,
    pub(super) enable: bool,
    pub(super) algo: u32,
    pub(super) expected: Option<Digest>,
    pub(super) dump: Option<DumpSpec>,
}
