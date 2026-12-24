// mutants: -C --lib -- -E 'test(/^regex::/) | test(/^tests::bracket::/)'

//! The priority rank: a preorder DFS from instruction 0 that follows the
//! preferred edge of every `Split` first, so an instruction on the pattern's
//! first alternative is ranked before one on its second.
//!
//! The DFS is an explicit `Vec` stack, not a recursion — the pattern is user
//! data and LESSONS.md records what a recursive descent over input costs
//! ("Recursive glob_match caused stack overflow"). An instruction the start
//! cannot reach keeps the top rank, so it loses every visit-once contest rather
//! than being dropped.

use alloc::vec;
use alloc::vec::Vec;

use super::Inst;

/// The rank of every instruction, indexed by its position in the list.
pub(super) fn rank(insts: &[Inst]) -> Vec<usize> {
    let mut rank = vec![usize::MAX; insts.len()];
    let mut stack = vec![0usize];
    let mut next = 0;
    while let Some(at) = stack.pop() {
        if rank.get(at).is_some_and(|&r| r != usize::MAX) {
            continue;
        }
        if let Some(slot) = rank.get_mut(at) {
            *slot = next;
        }
        next += 1;
        let mut steps = steps(insts, at);
        steps.reverse();
        stack.extend(steps);
    }
    rank
}

/// The instructions reachable from `at` without consuming input, in the order
/// the pattern prefers them: a `Split`'s first target before its second, and
/// the fall-through `at + 1` for every instruction that has one (the `Match`
/// is the list's last, so it has none).
fn steps(insts: &[Inst], at: usize) -> Vec<usize> {
    match insts.get(at) {
        Some(Inst::Split(a, b)) => vec![*a, *b],
        Some(Inst::Jump(x)) => vec![*x],
        Some(Inst::Match) => Vec::new(),
        _ => vec![at + 1],
    }
}

#[cfg(test)]
mod tests;
