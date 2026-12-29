//! Unit tests for the ERE engine (task #756): one row per measured bash row of
//! the plan's §2 (bash 5.3.20, this host), plus the malformed-pattern rows.
//! The end-to-end rows — `BASH_REMATCH` through the store, the RHS word
//! boundaries, the operator spellings — live in `src/tests/bracket.rs`.

#![allow(clippy::unwrap_used)]

use alloc::vec;
use alloc::vec::Vec;

use crate::error::cmd::CmdError;

use super::MaskBit;
use super::match_ere;

/// The whole match's span, or `None` when the pattern does not match.
fn whole(pat: &[u8], text: &[u8]) -> Option<(usize, usize)> {
    hit(pat, text)?.into_iter().next().flatten()
}

/// The captured groups of the first hit, as text slices.
fn groups(pat: &[u8], text: &[u8]) -> Vec<Option<Vec<u8>>> {
    hit(pat, text)
        .map(|hit| {
            hit.into_iter()
                .skip(1)
                .map(|span| {
                    span.map(|(from, to)| text.get(from..to).map_or_else(Vec::new, |s| s.to_vec()))
                })
                .collect()
        })
        .unwrap_or_default()
}

fn hit(pat: &[u8], text: &[u8]) -> Option<Vec<Option<(usize, usize)>>> {
    match_ere(pat, &Vec::new(), text).unwrap()
}

/// A free `)` — one no `(` opened — is the literal byte the host libc reads it
/// as, so a pattern that arrives from an expansion keeps all three bytes
/// (measured: `v='a)b'; [[ "a)b" =~ $v ]]` matches `a)b` on bash 5.3.20). A
/// source-level `)` never reaches the engine: the right-hand side's word rules
/// end the word at it, which is why `[[ a =~ a)b ]]` is a usage error.
#[test]
fn a_free_paren_is_a_literal_byte() {
    assert_eq!(whole(b"a)b", b"a)b"), Some((0, 3)));
    assert_eq!(whole(b"a)b", b"ab"), None);
    assert_eq!(whole(b"(a)b", b"ab"), Some((0, 2)));
    assert_eq!(groups(b"(a)b", b"ab"), vec![Some(b"a".to_vec())]);
    assert_eq!(whole(b"(a)b", b"a)b"), None);
}

/// The leftmost-longest span: leftmost start, then the longest end at it.
#[test]
fn leftmost_longest_rows() {
    assert_eq!(whole(b"(a|ab)", b"ab"), Some((0, 2)));
    assert_eq!(whole(b"a|ab", b"ab"), Some((0, 2)));
    assert_eq!(whole(b"a*", b"abc"), Some((0, 1)));
    assert_eq!(whole(b"a*", b"b"), Some((0, 0)));
    assert_eq!(whole(b"^$", b""), Some((0, 0)));
    assert_eq!(whole(b"a{0}", b"a"), Some((0, 0)));
    assert_eq!(whole(b"(ab|a)", b"ab"), Some((0, 2)));
    assert_eq!(whole(b"cat", b"cabotage"), None);
    assert_eq!(whole(b".*", b"abc"), Some((0, 3)));
    // A later start reaching a longer end does not beat an earlier start:
    // the empty match at 0 wins over the longer match at 1.
    assert_eq!(whole(b"a*", b"baaa"), Some((0, 0)));
    // The longest end at the winning start, even when a later start
    // matches longer: `a|ab` at 0 takes `a` (length 1), not the `ab`
    // starting at 1.
    assert_eq!(whole(b"a|ab", b"aab"), Some((0, 1)));
    assert_eq!(whole(b"a|ab", b"cab"), Some((1, 3)));
    // Later starts win when every earlier start fails.
    assert_eq!(whole(b"ab", b"xab"), Some((1, 3)));
    assert_eq!(whole(b"b+", b"aabbb"), Some((2, 5)));
    // Empty matches seeded at later positions never displace start 0.
    assert_eq!(whole(b"a*", b"ba"), Some((0, 0)));
    assert_eq!(whole(b"x*", b"abx"), Some((0, 0)));
}

/// The loop groups keep one span — the last iteration's — and a group that did
/// not participate is empty.
#[test]
fn loop_group_spans() {
    assert_eq!(groups(b"(a)*", b"aaa"), vec![Some(b"a".to_vec())]);
    assert_eq!(groups(b"(a|ab)+", b"abab"), vec![Some(b"ab".to_vec())]);
    assert_eq!(groups(b"(a|b)*", b"ab"), vec![Some(b"b".to_vec())]);
    assert_eq!(groups(b"(a|b)*", b"ba"), vec![Some(b"a".to_vec())]);
    assert_eq!(
        groups(b"(a)(b)+", b"abab"),
        vec![Some(b"a".to_vec()), Some(b"b".to_vec())]
    );
    assert_eq!(groups(b"(a)|(c)", b"abc"), vec![Some(b"a".to_vec()), None]);
    assert_eq!(groups(b"(a|)b", b"b"), vec![Some(Vec::new())]);
    assert_eq!(groups(b"(a|)*", b"aaa"), vec![Some(b"a".to_vec())]);
    assert_eq!(groups(b"(a*)*", b"aaa"), vec![Some(b"aaa".to_vec())]);
    assert_eq!(groups(b"(a|aa)*", b"aaa"), vec![Some(b"a".to_vec())]);
    assert_eq!(
        groups(b"(x)?(y)?z", b"xyz"),
        vec![Some(b"x".to_vec()), Some(b"y".to_vec())]
    );
}

/// `.` matches any byte including the newline, and the anchors are strict.
#[test]
fn dot_and_anchor_rows() {
    assert_eq!(whole(b"a.b", b"a\nb"), Some((0, 3)));
    assert_eq!(whole(b"ab$", b"ab\n"), None);
    assert_eq!(whole(b"^ab", b"xab"), None);
    assert_eq!(whole(b"^ab", b"ab\n"), Some((0, 2)));
    // A bare anchor: seeding past position 0 is killed by `^`, and a `$`
    // match is only seeded at the end of the subject.
    assert_eq!(whole(b"^", b"ab"), Some((0, 0)));
    assert_eq!(whole(b"$", b"ab"), Some((2, 2)));
    assert_eq!(whole(b"a^b", b"a^b"), None);
    assert_eq!(whole(b"a$b", b"a$b"), Some((0, 3)));
}

/// Escapes: an unquoted `\X` is the literal `X`, and `\N` is a literal digit —
/// the engine has no backreferences, as bash's host libc does not either.
#[test]
fn escape_rows() {
    assert_eq!(whole(b"a\\)b", b"a)b"), Some((0, 3)));
    assert_eq!(whole(b"a\\<b", b"a<b"), Some((0, 3)));
    assert_eq!(whole(b"(a)(b)\\2\\1", b"abba"), None);
    assert_eq!(whole(b"\\w", b"a"), None);
    assert_eq!(whole(b"a\\.b", b"a.b"), Some((0, 3)));
    assert_eq!(whole(b"a\\.b", b"axb"), None);
}

/// The intervals, with the host libc's quirks: `{,m}` means `{0,m}` and a
/// reversed or non-numeric interval is malformed.
#[test]
fn interval_rows() {
    assert_eq!(whole(b"a{2,3}", b"aaaa"), Some((0, 3)));
    assert_eq!(whole(b"a{,2}", b"ab"), Some((0, 1)));
    assert_eq!(whole(b"a{,}", b"ab"), Some((0, 1)));
    assert_eq!(whole(b"a{1}", b"a"), Some((0, 1)));
    assert_eq!(whole(b"a{1,1}", b"aaa"), Some((0, 1)));
    assert!(match_ere(b"a{2,1}", &Vec::new(), b"a").is_err());
    assert!(match_ere(b"a{x}", &Vec::new(), b"a").is_err());
    assert!(match_ere(b"a{2,3", &Vec::new(), b"a").is_err());
    assert!(match_ere(b"{1,2}", &Vec::new(), b"a").is_err());
    assert!(match_ere(b"a{", &Vec::new(), b"a").is_err());
    // An interval count past `u32` overflows the digit accumulator, which is the
    // malformed pattern rather than a wrap or a hang.
    assert!(match_ere(b"a{99999999999}", &Vec::new(), b"a").is_err());
}

/// The malformed patterns the host libc rejects: an unclosed bracket or group,
/// a bad range, an unrecognized class name, a leading repetition operator, a
/// trailing backslash, and a malformed arm or group interior — the last three
/// drive the parser's error paths for a second alternation arm, a group's
/// interior and a dangling escape, which the well-formed rows never reach.
#[test]
fn malformed_pattern_rows() {
    for pat in [
        &b"a[b"[..],
        &b"(a"[..],
        &b"(a[b"[..],
        &b"a|["[..],
        &b"a\\"[..],
        &b"[z-a]"[..],
        &b"[a-c-x]"[..],
        &b"[[:bogus:]]"[..],
        &b"[[:alpha:]-z]"[..],
        &b"*"[..],
        &b"+"[..],
        &b"?"[..],
        &b"[]"[..],
        &b"[^]"[..],
    ] {
        assert!(
            match_ere(pat, &Vec::new(), b"a").is_err(),
            "expected {pat:?} to fail"
        );
    }
}

/// The bracket expression: `^` negates and `!` does not, a leading `]` is a
/// member, a backslash is a literal member, and `[:class:]` is the glob table's.
#[test]
fn class_rows() {
    assert_eq!(whole(b"a[ab]b", b"a1b"), None);
    assert_eq!(whole(b"a[a-z1]b", b"a1b"), Some((0, 3)));
    assert_eq!(whole(b"a[^x]b", b"a1b"), Some((0, 3)));
    assert_eq!(whole(b"a[!x]b", b"a1b"), None);
    assert_eq!(whole(b"a[!x]b", b"axb"), Some((0, 3)));
    assert_eq!(whole(b"a[]]b", b"a]b"), Some((0, 3)));
    assert_eq!(whole(b"a[\\]b", b"a\\b"), Some((0, 3)));
    assert_eq!(whole(b"a[[:digit:]]b", b"a1b"), Some((0, 3)));
    assert_eq!(whole(b"a[[:digit:]]b", b"ab"), None);
    assert_eq!(whole(b"[-a]", b"-"), Some((0, 1)));
    assert_eq!(whole(b"[a-]", b"-"), Some((0, 1)));
    // A class at the very start of the pattern: the `[:name:]` name offset is
    // measured from the candidate's own `[`, not from the pattern's start.
    assert_eq!(whole(b"[[:digit:]]", b"1"), Some((0, 1)));
    // A middle member is a member, not the start of a range: `[abd]` is the
    // set `{a, b, d}`, so `c` is outside it.
    assert_eq!(whole(b"[abd]", b"c"), None);
    assert_eq!(whole(b"[abd]", b"b"), Some((0, 1)));
    assert_eq!(whole(b"[0-9]+", b"abc123"), Some((3, 6)));
}

/// A long non-matching subject: the single pass scans it once, so the
/// answer is `None` without timing assertions (a restart loop would
/// rescan the subject at every start position).
#[test]
fn long_non_matching_subject_rows() {
    assert_eq!(whole(b"zzz", &vec![b'a'; 5_000]), None);
    assert_eq!(whole(b"a+z", &vec![b'a'; 5_000]), None);
}

/// The mask decides the `-` arm's quoted test too: a quoted byte behind a `-`
/// is a member, not the end of a range, so `[a-"b]` is the set `{a, -, ", b}`
/// and an unquoted `"` there would instead open the range `a-"`.
#[test]
fn a_quoted_byte_behind_a_dash_is_a_member() {
    let mut mask = vec![MaskBit::Unquoted; 6];
    *mask.get_mut(3).unwrap() = MaskBit::QuotedStart;
    assert_eq!(
        match_ere(b"[a-\"b]", &mask, b"-").unwrap(),
        Some(vec![Some((0, 1))])
    );
    assert_eq!(
        match_ere(b"[a-\"b]", &mask, b"a").unwrap(),
        Some(vec![Some((0, 1))])
    );
    assert_eq!(match_ere(b"[a-\"b]", &mask, b"c").unwrap(), None);
}

/// The mask decides the `$` anchor's lookahead too: a quoted `)` behind a `$`
/// is data, so the `$` stays the literal byte it is and the whole word is the
/// three-byte literal.
#[test]
fn a_quoted_byte_behind_a_dollar_is_data() {
    let mut mask = vec![MaskBit::Unquoted; 3];
    *mask.get_mut(2).unwrap() = MaskBit::QuotedStart;
    assert_eq!(
        match_ere(b"a$)", &mask, b"a$)").unwrap(),
        Some(vec![Some((0, 3))])
    );
    assert_eq!(match_ere(b"a$)", &mask, b"a").unwrap(), None);
}

/// A quoted byte is data: the mask carries it, so no metacharacter fires on it —
/// inside a bracket expression too, where a quoted `^` is a member and not the
/// negation marker (the one row where bash's own unquoting disagrees;
/// `POSIX_COMPATIBILITY.md` records it).
#[test]
fn quoted_bytes_are_data() {
    let mut mask = vec![MaskBit::Unquoted; 3];
    mask.iter_mut().for_each(|bit| *bit = MaskBit::Quoted);
    assert_eq!(
        match_ere(b"a|b", &mask, b"a|b").unwrap(),
        Some(vec![Some((0, 3))])
    );
    let dot = vec![MaskBit::Quoted; 1];
    assert_eq!(
        match_ere(b".", &dot, b".").unwrap(),
        Some(vec![Some((0, 1))])
    );
    // `a[^"x"]`: the `^` is quoted, so the class is the member set `{^, x}` and
    // not the negation of `{x}`.
    let mut class = vec![MaskBit::Unquoted; 7];
    *class.get_mut(3).unwrap() = MaskBit::QuotedStart;
    *class.get_mut(4).unwrap() = MaskBit::Quoted;
    let pat = b"a[^\"x\"]";
    assert_eq!(
        match_ere(pat, &class, b"a^").unwrap(),
        Some(vec![Some((0, 2))])
    );
    assert_eq!(match_ere(pat, &class, b"ax").unwrap(), None);
}

/// A single-arm alternation needs no `Split`: its second target would be the
/// alternation's own end, a path that skips the arm's code and seeds the
/// visit-once rule with a bogus empty match that then wins the group's span.
#[test]
fn a_nested_single_arm_keeps_its_group() {
    assert_eq!(whole(b"(a|b)", b"cab"), Some((1, 2)));
    assert_eq!(
        match_ere(b"(a|b)", &Vec::new(), b"cab").unwrap(),
        Some(vec![Some((1, 2)), Some((1, 2))])
    );
    assert_eq!(whole(b"(a|ab)", b"cab"), Some((1, 3)));
}

/// A pattern nested past the shared data-depth cap reports `NestingTooDeep`
/// instead of overflowing the stack: the descent is guarded like every other
/// data-driven one (`depth::guarded`, `MAX_DATA_DEPTH`). The cap's depth is past
/// what a **debug** build's stack frames fit in the test thread's default stack
/// (the shipped release build fits it — the nix binary answers the same pattern
/// with the guard, not a crash), so the descent runs on a thread with a sized
/// stack; the guard must fire before the stack gives out. Measured in a debug
/// build, the guard fires at 3,120,000 bytes and overflows at 3,110,000 bytes
/// (~3.12 MiB, ~3.1 KiB per nesting level for the 1,001-deep pattern), so
/// 8 MiB — the smallest power of two at least twice that minimum (~2.6x
/// headroom over the measured descent) — reserves only 1/16 of the 128 MiB
/// address-space cap the test wrapper imposes.
#[test]
fn nesting_past_the_data_depth_cap_reports_too_deep() {
    std::thread::Builder::new()
        .stack_size(8 * 1024 * 1024)
        .spawn(|| {
            let err = match_ere(&vec![b'('; 1_001], &Vec::new(), b"a").unwrap_err();
            assert!(matches!(err.current_context(), CmdError::NestingTooDeep));
        })
        .unwrap()
        .join()
        .unwrap();
}

/// A pathological pattern's instruction count past the NFA builder's cap is the
/// malformed pattern, not an exhausted address space (the host libc answers
/// `Regular expression too big`).
#[test]
fn the_instruction_cap_rejects_a_pathological_pattern() {
    assert!(match_ere(b"(a{999}){999}", &Vec::new(), b"a").is_err());
}
