//! `rank` and `steps` pinned at the helper (task #799, CATCHING_MUTANTS
//! rule 33): the sort's end-to-end effect was measured unobservable
//! (#756), but the helper's own preorder — preferred edge first — is a
//! contract a direct call can observe, and the pin protects it.

use alloc::vec;
use alloc::vec::Vec;

use super::{rank, steps};
use crate::regex::nfa::Inst;

fn split_example() -> Vec<Inst> {
    vec![
        Inst::Split(1, 3),
        Inst::Char(b'a'),
        Inst::Jump(4),
        Inst::Char(b'b'),
        Inst::Match,
    ]
}

#[test]
fn rank_follows_the_preferred_edge_first() {
    assert_eq!(rank(&split_example()), vec![0, 1, 2, 4, 3]);
}

#[test]
fn rank_keeps_an_unreachable_instruction_at_the_top() {
    assert_eq!(
        rank(&[Inst::Char(b'a'), Inst::Match, Inst::Char(b'z')]),
        vec![0, 1, usize::MAX]
    );
}

#[test]
fn steps_answers_the_preferred_targets() {
    let insts = split_example();
    assert_eq!(steps(&insts, 0), vec![1, 3]);
    assert_eq!(steps(&insts, 2), vec![4]);
    assert_eq!(steps(&insts, 4), Vec::<usize>::new());
    assert_eq!(steps(&insts, 1), vec![2]);
}
