// mutants: --include-test fdshell --include-test repl

//! The word scan's primitives: the unit at an index across the two stacks,
//! the word class of a unit, and the run walks [`word`] 's regions use.

use super::super::Buffer;
use super::super::unit::Unit;

/// A unit's word class: whitespace, a word unit, or a punctuation unit.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Class {
    Space,
    Word,
    Punct,
}

impl Buffer {
    /// The unit at `index`, across the two stacks.
    pub(crate) fn unit_at(&self, index: usize) -> Option<&Unit> {
        if index < self.left.len() {
            self.left.get(index)
        } else {
            let offset = index - self.left.len();
            let pos = self.right.len().checked_sub(offset + 1)?;
            self.right.get(pos)
        }
    }

    /// The start of the word or punctuation unit containing `index`.
    pub(crate) fn run_start(&self, index: usize) -> usize {
        let Some(class) = self.unit_at(index).map(Class::of) else {
            return index;
        };
        if class != Class::Word {
            return index;
        }
        let mut start = index;
        while start > 0 {
            match self.unit_at(start - 1) {
                Some(unit) if unit.class_of() == Class::Word => start -= 1,
                _ => break,
            }
        }
        start
    }

    /// Past the word or punctuation unit starting at `index`.
    pub(crate) fn skip_run(&self, index: usize) -> usize {
        let Some(class) = self.unit_at(index).map(Class::of) else {
            return index;
        };
        if class != Class::Word {
            return index + 1;
        }
        let mut end = index;
        while end < self.len() {
            match self.unit_at(end) {
                Some(unit) if unit.class_of() == Class::Word => end += 1,
                _ => break,
            }
        }
        end
    }
}

impl Class {
    /// The word class of one unit.
    fn of(unit: &Unit) -> Class {
        if is_space(unit) {
            return Class::Space;
        }
        if unit.bytes().iter().all(|byte| byte.is_ascii_alphanumeric()) {
            return Class::Word;
        }
        if unit.bytes().first().is_some_and(|byte| *byte >= 0x80) {
            return Class::Word;
        }
        Class::Punct
    }
}

impl Unit {
    /// The word class of this unit.
    fn class_of(&self) -> Class {
        Class::of(self)
    }
}

/// A unit the word scan stops on: one of the three whitespace bytes (space,
/// tab, newline).
pub(crate) fn is_space(unit: &Unit) -> bool {
    matches!(unit.bytes(), b" " | b"\t" | b"\n")
}
