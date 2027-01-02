// mutants: --include-test fdshell --include-test strict
use alloc::vec::Vec;
use error_stack::Report;

use sys::LocalFd;
use sys::ShortCStr;
use sys::Trace;

use super::{FdArrayEntry, FdVar, ShellState};
use crate::error::cmd::CmdError;

impl ShellState {
    /// Replace any value (scalar or array) of `name` with an empty array.
    pub fn set_empty_array(&mut self, name: ShortCStr) -> Result<(), Report<CmdError>> {
        self.record_fd_touch(&name)?;
        self.fds.remove(&name);
        self.arrays.insert(name, Vec::new());
        Ok(())
    }

    /// Append an owned descriptor to the array `name`, creating it if needed.
    pub fn append_array_entry(
        &mut self,
        name: &ShortCStr,
        fd: LocalFd,
        source: &ShortCStr,
        trace: Trace,
    ) -> Result<(), Report<CmdError>> {
        self.record_fd_touch(name)?;
        let entry = FdArrayEntry {
            fd,
            source: source.clone(),
            trace,
        };
        match self.arrays.get_mut(name) {
            Some(arr) => arr.push(entry),
            None => {
                self.arrays.insert(name.clone(), alloc::vec![entry]);
            }
        }
        Ok(())
    }

    /// Remove the first entry of array `name` whose provenance matches `source`.
    pub fn remove_array_entry(
        &mut self,
        name: &ShortCStr,
        source: &ShortCStr,
    ) -> Result<(), Report<CmdError>> {
        self.record_fd_touch(name)?;
        let Some(arr) = self.arrays.get_mut(name) else {
            return Ok(());
        };
        let Some(i) = arr.iter().position(|e| e.source == *source) else {
            return Ok(());
        };
        arr.remove(i);
        Ok(())
    }

    /// Store a scalar fd variable, closing any array of the same name first.
    pub fn set_fd_var(&mut self, name: ShortCStr, var: FdVar) -> Result<(), Report<CmdError>> {
        self.record_fd_touch(&name)?;
        self.arrays.remove(&name);
        self.fds.insert(name, var);
        Ok(())
    }

    /// Clear any value (scalar or array) of `name`, closing it: the
    /// `local %name` declare form, which restores the outer binding at
    /// the call's end through the scope's first-touch save.
    pub fn clear_fd_var(&mut self, name: &ShortCStr) -> Result<(), Report<CmdError>> {
        self.record_fd_touch(name)?;
        self.fds.remove(name);
        self.arrays.remove(name);
        Ok(())
    }

    /// Append captured entries to the array `name`, replacing any scalar.
    pub fn commit_captured_array(
        &mut self,
        name: ShortCStr,
        entries: Vec<FdArrayEntry>,
    ) -> Result<(), Report<CmdError>> {
        self.record_fd_touch(&name)?;
        self.fds.remove(&name);
        match self.arrays.get_mut(&name) {
            Some(arr) => arr.extend(entries),
            None => {
                self.arrays.insert(name, entries);
            }
        }
        Ok(())
    }
}
