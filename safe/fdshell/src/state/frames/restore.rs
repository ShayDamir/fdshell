// mutants: -C --lib -- -E 'test(/^state::frames::/)'
//! The shadow/restore pair of `frames` (task #792 split, to keep
//! [`super`] under the 90-LoC cap): `shadow` records the restore target and
//! `end_frame` puts every shadowed value back.

use alloc::vec::Vec;
use error_stack::Report;
use hashbrown::HashMap;
use sys::ShortCStr;

use super::ShellState;
use crate::error::cmd::CmdError;

impl ShellState {
    /// Leave the innermost frame, putting every shadowed value back and
    /// writing the saved mirror fields (`IFS`, the `OPTIND` counter) last.
    /// Without a frame this is a no-op.
    pub fn end_frame(&mut self) {
        let Some(frame) = self.frames.pop() else {
            return;
        };
        for (name, (old_strings, old_exports, old_environ)) in frame.entries {
            restore(&mut self.strings, &name, old_strings);
            restore(&mut self.exports, &name, old_exports);
            restore_environ(&mut self.environ, &name, old_environ);
        }
        for (name, saved) in frame.arrays {
            restore(&mut self.str_arrays, &name, saved);
        }
        if let Some(ifs) = frame.old_ifs {
            self.ifs = ifs;
        }
        if let Some(optind) = frame.old_optind {
            self.optind = optind;
        }
    }

    /// Record `name`'s current values as the restore target. First touch only,
    /// so `local x=1; local x=2` restores the caller's value, not `1`. The
    /// mirror fields ride along on the same first touch: `IFS` saves `old_ifs`,
    /// `OPTIND` saves `old_optind`. Answers whether this call was the first
    /// touch, so `local NAME+=…` can tell a fresh local from a shadowed one.
    pub fn shadow(&mut self, name: &ShortCStr) -> Result<bool, Report<CmdError>> {
        let frame = self.frames.last_mut().ok_or(CmdError::Never)?;
        if frame.entries.contains_key(name) {
            return Ok(false);
        }
        let old_strings = self.strings.get(name).cloned();
        let old_exports = self.exports.get(name).cloned();
        let old_environ = self
            .environ
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.clone());
        let old_arrays = self.str_arrays.get(name).cloned();
        if name.eq_bytes(b"IFS") {
            frame.old_ifs = Some(self.ifs.clone());
        }
        if name.eq_bytes(b"OPTIND") {
            frame.old_optind = Some(self.optind);
        }
        frame
            .entries
            .insert(name.clone(), (old_strings, old_exports, old_environ));
        frame.arrays.insert(name.clone(), old_arrays);
        Ok(true)
    }
}

/// Put one `name`'s saved value back in a store: `Some` writes it, `None`
/// removes the key (the declare form `local NAME` leaves the name unset).
fn restore<V>(store: &mut HashMap<ShortCStr, V>, name: &ShortCStr, saved: Option<V>) {
    match saved {
        Some(value) => {
            store.insert(name.clone(), value);
        }
        None => {
            let _ = store.remove(name);
        }
    }
}

/// Put one `name`'s saved inherited row back: every current row for the name
/// goes, then the saved first row returns if there was one (task #792).
fn restore_environ(
    environ: &mut Vec<(ShortCStr, ShortCStr)>,
    name: &ShortCStr,
    saved: Option<ShortCStr>,
) {
    environ.retain(|(k, _)| k != name);
    if let Some(value) = saved {
        environ.push((name.clone(), value));
    }
}
