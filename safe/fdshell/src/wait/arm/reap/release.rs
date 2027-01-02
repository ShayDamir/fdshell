// mutants: --include-test fdshell --include-test wait
//! The release half of the arm's keep/release protocol: what an arm gives up
//! when it does not keep the fd it matched.

use crate::error::cmd::CmdError;
use crate::state::ShellState;
use crate::wait::round::ReleaseKey;
use error_stack::Report;

impl ShellState {
    /// Close the descriptor an arm chose to release, per the keep/release protocol.
    pub(super) fn apply_release(&mut self, key: &ReleaseKey) -> Result<(), Report<CmdError>> {
        match key {
            ReleaseKey::None => Ok(()),
            ReleaseKey::Var(name) => {
                self.record_fd_touch(name)?;
                self.fds.remove(name);
                self.arrays.remove(name);
                Ok(())
            }
            ReleaseKey::Array { arr, source } => self.remove_array_entry(arr, source),
            ReleaseKey::Task(_) => Ok(()),
            // A nameless job is reaped at fire time (arm.rs::reap_anon); the
            // deque entry is already gone — nothing to release (task #351).
            ReleaseKey::Anon(_) => Ok(()),
        }
    }
}
