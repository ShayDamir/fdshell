// mutants: -C --lib -C --test -C type_cmd -- -E 'test(/^child::type_cmd::/) | binary(type_cmd)'

//! What `type`'s letters mean (task #704): bash's flag transitions over the
//! letter list, and the arm set they select. `a` and `f` are additive; `t`, `p`
//! and `P` overwrite one another, so the **last** letter processed wins — bash
//! measures exactly that (`type -tP ls` answers the path, `type -Pt ls` the word
//! `file`, and `type -Pt echo` answers `file` for the `PATH` match, so `t` keeps
//! `P`'s forced lookup). The arm sets are data over the shared chain, so no
//! second scanner exists for the second meaning.

use super::lookup::Arm;

/// `type`'s full arm set, in resolution order.
pub(super) const FULL: &[Arm] = &[
    Arm::Alias,
    Arm::Function,
    Arm::Keyword,
    Arm::Dispatch,
    Arm::FdVariable,
    Arm::Path,
];

/// `-f` drops the function arm alone (bash's `CDESC_NOFUNCS`): keyword, builtin
/// and alias still answer.
const NOFUNCS: &[Arm] = &[
    Arm::Alias,
    Arm::Keyword,
    Arm::Dispatch,
    Arm::FdVariable,
    Arm::Path,
];

/// `-P` forces the `PATH` lookup: every table arm is skipped.
const PATH_ONLY: &[Arm] = &[Arm::Path];

/// What the letters mean for one invocation: the render shape (`word`,
/// `path_only`), the arm set (`nofuncs`, `force_path`), and `-a`'s every arm.
pub(super) struct Mode {
    /// `-t`: bash's one word per class, silent on a miss.
    pub(super) word: bool,
    /// `-a`: every arm of the set, not the first match.
    pub(super) every: bool,
    /// `-f`: the function arm is not answered.
    pub(super) nofuncs: bool,
    /// `-p`: the table arms answer silently.
    pub(super) path_only: bool,
    /// `-P`: the table arms are not answered at all.
    pub(super) force_path: bool,
}

/// The letters' meanings, read one letter at a time: `t`/`p`/`P` overwrite each
/// other and `a`/`f` add, which is why a cluster's last exclusive letter decides.
pub(super) fn mode_of(letters: &[u8]) -> Mode {
    let mut mode = Mode {
        word: false,
        every: false,
        nofuncs: false,
        path_only: false,
        force_path: false,
    };
    for &letter in letters {
        match letter {
            b't' => {
                mode.word = true;
                mode.path_only = false;
            }
            b'p' => {
                mode.path_only = true;
                mode.word = false;
            }
            b'P' => {
                mode.path_only = true;
                mode.force_path = true;
                mode.word = false;
            }
            b'a' => mode.every = true,
            b'f' => mode.nofuncs = true,
            _ => {}
        }
    }
    mode
}

impl Mode {
    /// The arms this invocation answers: `-P` alone, `-f` without the function,
    /// and the full order otherwise.
    pub(super) fn arm_set(&self) -> &'static [Arm] {
        if self.force_path {
            return PATH_ONLY;
        }
        if self.nofuncs {
            return NOFUNCS;
        }
        FULL
    }

    /// The miss is silence for the word and path-only shapes (bash measures both).
    pub(super) fn silent(&self) -> bool {
        self.word || self.path_only
    }
}
