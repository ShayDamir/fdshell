//! The adapter over `builtins::specs`: the builtin layer of the
//! spec registry, fed straight from the registry the builtins
//! crate owns. No spec data and no conversion live here — the
//! registration next to its parser is the only truth.

use builtins::specs::Entry;

/// Every builtin registration, spec or explicit `NoSpec` marker.
pub(super) fn entries() -> &'static [Entry] {
    builtins::specs::REGISTRY
}

#[cfg(test)]
mod tests;
