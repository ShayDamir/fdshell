// mutants: -C --lib -C --test -C shellnames -- -E 'test(/^state::options::/) | binary(shellnames)'

use crate::options;

use super::ShellState;

impl ShellState {
    /// Whether this option bit is on — the state answers for its own `options`
    /// field (the fourteen copy-pasted `options & FLAG != 0` reads call this).
    pub(crate) fn option_on(&self, bit: u32) -> bool {
        self.options & bit != 0
    }

    /// The **one door** for an option bit write (task #772): the bit through
    /// [`options::set`], then the two derived names through
    /// [`crate::shellnames::refresh`] — bash keeps `SHELLOPTS`/`BASHOPTS` current on
    /// every toggle, so the refresh hangs off the one place the fact is written and
    /// not off each site that happens to change it (the `record_status` shape).
    pub(crate) fn set_option(&mut self, bit: u32, on: bool) {
        self.options = options::set(self.options, bit, on);
        crate::shellnames::refresh(self);
    }

    /// The `strict` capability mode (README "Strict mode"): bans for the
    /// `*at` builtins, redirect targets, and external program paths.
    pub(crate) fn strict(&self) -> bool {
        self.option_on(options::STRICT)
    }

    /// The `monitor` bit (`set -m` / `set -o monitor`, the `$-` byte `m`) — the one
    /// data the job-control mode reads (task #684); the decision itself is
    /// `job_control`'s.
    pub(crate) fn monitor(&self) -> bool {
        self.option_on(options::MONITOR)
    }

    /// The `posix` bit (`set -o posix`) — the special-builtin abort scope's gate
    /// (task #631); the decision itself is `run/failing.rs`'s.
    pub(crate) fn posix(&self) -> bool {
        self.option_on(options::POSIX)
    }
}

#[cfg(test)]
mod tests;
