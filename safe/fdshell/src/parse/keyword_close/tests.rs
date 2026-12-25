#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::{Tail, closer_end, suffix_end, tail};

#[test]
fn bracket_closer_is_just_past_the_pair() {
    assert_eq!(closer_end(b"[[ a ]] | cat", 0), Some(7));
    assert_eq!(closer_end(b"[[ a ]]", 0), Some(7));
}

#[test]
fn arith_closer_is_after_the_first_close_paren() {
    // The depth returns after the pair's first `)`: the caller checks the
    // second `)` at the return index (the `for ((…))` region's rule).
    assert_eq!(closer_end(b"((1)) | cat", 0), Some(4));
    assert_eq!(closer_end(b"(( 1 + 2 ))", 0), Some(10));
}

#[test]
fn nested_parens_balance_through_the_closer() {
    // `(( (x) ))`: the inner pair balances, the return is after the outer
    // pair's first `)` (index 7), the second `)` sits at index 8.
    assert_eq!(closer_end(b"(( (x) ))", 0), Some(8));
    assert_eq!(closer_end(b"(( (x) )) | cat", 0), Some(8));
    // `[[ ( a ) == a ]]`: the nested `(` / `)` balance through the `]]`.
    assert_eq!(closer_end(b"[[ ( a ) == a ]]", 0), Some(16));
}

#[test]
fn quoted_and_escaped_closers_are_data() {
    // A quoted `]]` inside the body does not close it.
    assert_eq!(closer_end(b"[[ a == \"]]\" ]]", 0), Some(15));
    // A backticked `))` inside an arith body does not close it.
    assert_eq!(closer_end(b"((x == `))`))", 0), Some(12));
    // An escaped `)` is shielded by the escape pair.
    assert_eq!(closer_end(b"((a\\)b))", 0), Some(7));
}

#[test]
fn opener_offset_skips_leading_whitespace() {
    assert_eq!(closer_end(b"  [[ a ]]", 2), Some(9));
    assert_eq!(closer_end(b"  ((x))", 2), Some(6));
}

#[test]
fn unclosed_region_is_none() {
    assert_eq!(closer_end(b"[[ a", 0), None);
    assert_eq!(closer_end(b"((x", 0), None);
    assert_eq!(closer_end(b"((", 0), None);
}

#[test]
fn suffix_end_reads_a_trailing_pair_only() {
    assert_eq!(suffix_end(b"[[ a ]]", b"]]",), Some(7));
    assert_eq!(suffix_end(b"[[ a ]]  ", b"]]",), Some(7));
    assert_eq!(suffix_end(b"((x))", b"))",), Some(5));
    assert_eq!(suffix_end(b"[[ a ]] | cat", b"]]",), None);
    assert_eq!(suffix_end(b"((x)) foo", b"))",), None);
    assert_eq!(suffix_end(b"[[ a ]", b"]]",), None);
}

#[test]
fn tail_classifies_whitespace_pipe_and_other() {
    assert!(matches!(tail(b"[[ a ]]", 7), Tail::Plain));
    assert!(matches!(tail(b"[[ a ]]  ", 7), Tail::Plain));
    assert!(matches!(tail(b"[[ a ]] | cat", 7), Tail::Pipeline));
    assert!(matches!(tail(b"[[ a ]]|cat", 7), Tail::Pipeline));
    assert!(matches!(tail(b"[[ a ]] > f", 7), Tail::Malformed));
    assert!(matches!(tail(b"[[ a ]] foo", 7), Tail::Malformed));
    assert!(matches!(tail(b"[[ a ]] || cat", 7), Tail::Malformed));
    assert!(matches!(tail(b"[[ a ]] |& cat", 7), Tail::Malformed));
    assert!(matches!(tail(b"[[ a ]] &", 7), Tail::Malformed));
}
