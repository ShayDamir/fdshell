#![allow(clippy::unwrap_used)]
use super::*;
use crate::parse::token::tokenize;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

/// The tokens of a statement, exactly as the parse layer hands them here.
fn toks(line: &[u8]) -> Vec<Token> {
    tokenize(line).unwrap()
}

fn name_of(a: &Assign) -> String {
    String::from_utf8(a.name.as_bytes().unwrap().to_vec()).unwrap()
}

/// The names of the `NAME=value` words the scoped-prefix read takes from the
/// front of the statement (`prefix_len` + `collect_range`, the pair the command
/// path runs with).
fn prefixes(line: &[u8], want: &[&str]) {
    let tokens = toks(line);
    let got: Vec<String> = collect_range(&tokens, prefix_len(&tokens))
        .iter()
        .map(name_of)
        .collect();
    let want: Vec<String> = want.iter().map(|s| s.to_string()).collect();
    assert_eq!(got, want, "line {line:?}");
}

/// Every word of an all-assignment statement as names, or `None` when the
/// all-assignment read fails.
fn all_names(line: &[u8]) -> Option<Vec<String>> {
    collect_all(&toks(line)).map(|v| v.iter().map(name_of).collect())
}

/// One expected `Assign`, so the value/mask fields of a real word are built by
/// the production parser and only the names are compared.
fn assign(name: &str) -> Assign {
    let word = ShortCStr::from_vec(format!("{name}=1").into_bytes()).unwrap();
    let mask = vec![MaskBit::Unquoted; name.len() + 2];
    assign_of(&word, &mask, &[]).unwrap()
}

/// The statement bound of the scoped-prefix walk is the **tokenizer's** `;`
/// token, read through [`crate::parse::Token::span_word`] (task #336): a quoted `";"` is word data,
/// so it bounds nothing and `X=1 ";"` keeps its prefix with the data word as the
/// command. Every row is paired with its unquoted twin, so a predicate that
/// drops the span gate is dead.
#[test]
fn the_statement_bound_is_the_unquoted_semicolon() {
    prefixes(b"X=1 cmd", &["X"]);
    prefixes(b"X=1 Y=2 cmd", &["X", "Y"]);
    // The real `;` bounds the statement, and the statement's last word is never
    // a prefix word: `X=1` alone owns the whole statement.
    prefixes(b"X=1; echo x", &[]);
    prefixes(b"X=1 ;", &[]);
    prefixes(b"X=1", &[]);
    // The quoted `";"` sits **inside** the statement, so the prefix survives and
    // the data word is the command (`X=1 ";"` runs the command `;`).
    prefixes(b"X=1 \";\" echo x", &["X"]);
    prefixes(b"X=1 \";\"", &["X"]);
    prefixes(b"X=1 ';' Y=2", &["X"]);
    // The data word is the command, so a second assignment behind it is its
    // argument, never a second prefix word.
    prefixes(b"X=1 \";\" Y=2 Z=3", &["X"]);
    // An escaped separator is a word too, and a quoted separator glued into a
    // value is one word (`X="1;2"`), read whole.
    prefixes(b"X=1 \\; echo x", &["X"]);
    prefixes(b"X=\"1;2\" cmd", &["X"]);
    // The gate needs a real word: `assign` is the parser's own reading of the
    // same shape, kept as the constructor the mask/spans contract pins.
    assert_eq!(name_of(&assign("X")), "X");
}

/// [`has_command_word`] answers on the same bound, so the quoted `";"` **is** a
/// command word and the all-assignment branch must not claim the statement.
#[test]
fn a_quoted_semicolon_is_a_command_word() {
    assert!(!has_command_word(&toks(b"X=1")));
    assert!(!has_command_word(&toks(b"X=1 Y=2")));
    // The real `;` bounds the scan: the assignment is all the statement owns.
    assert!(!has_command_word(&toks(b"X=1; echo x")));
    // The quoted and escaped spellings are word data inside the statement.
    assert!(has_command_word(&toks(b"X=1 \";\"")));
    assert!(has_command_word(&toks(b"X=1 ';' echo x")));
    assert!(has_command_word(&toks(b"X=1 \\; echo x")));
    assert!(has_command_word(&toks(b"X=1 \";\" Y=2")));
}

/// [`collect_all`] walks to the same bound: the quoted `";"` is no
/// `NAME=value` word, so the all-assignment read fails and the statement goes
/// down the command path — where bash's `sh: ;: command not found` lives.
#[test]
fn collect_all_stops_only_at_the_real_semicolon() {
    assert_eq!(all_names(b"X=1"), Some(vec!["X".to_string()]));
    assert_eq!(
        all_names(b"X=1 Y=2"),
        Some(vec!["X".to_string(), "Y".to_string()])
    );
    assert_eq!(all_names(b"X=1 ; Y=2"), Some(vec!["X".to_string()]));
    assert_eq!(all_names(b"X=1 \";\""), None);
    assert_eq!(all_names(b"X=1 ';' Y=2"), None);
}

/// Each name guard answers alone on some word (rule 8's truth table): an empty
/// lhs, a `%` prefix and a backslash in the name — one row each, so neither
/// `&&` is ever the redundant operand.
#[test]
fn each_name_guard_carries_its_own_answer() {
    let word = |w: &[u8]| ShortCStr::from_vec(w.to_vec()).unwrap();
    assert!(!is_env_assign(&word(b"=x")));
    assert!(!is_env_assign(&word(b"%x=1")));
    assert!(!is_env_assign(&word(b"a\\=1")));
    assert!(is_env_assign(&word(b"a=1")), "the plain shape stays");
}

/// The guard inside `assign_of` answers through its own door: the helper takes
/// the words the gate rejects, one row per operand (rule 19), so neither `||`
/// is ever the redundant operand.
#[test]
fn the_name_guard_answers_through_assign_of() {
    let word = |w: &[u8]| ShortCStr::from_vec(w.to_vec()).unwrap();
    assert!(assign_of(&word(b"=x"), &[], &[]).is_none());
    assert!(assign_of(&word(b"%x=1"), &[], &[]).is_none());
    assert!(assign_of(&word(b"a\\b=1"), &[], &[]).is_none());
}

/// The name rule in `assign_of` is `[A-Za-z_][A-Za-z0-9_]*` plus an
/// optional trailing `+` or `[...]` subscript (task #905): `${u=hello}`
/// splits at its `=` into the lhs `${u`, which is no name, so the word
/// stays a command word; a digit-first or dashed lhs is no name either,
/// while `_x1`, the append spelling and `a[1]` stay assignments. The loose
/// shape test `is_env_assign` still answers `true` for `${u=hello}` — the
/// array opener needs the shape, `assign_of` owns the validity.
#[test]
fn only_a_valid_name_makes_an_assignment_word() {
    let word = |w: &[u8]| ShortCStr::from_vec(w.to_vec()).unwrap();
    assert!(is_env_assign(&word(b"${u=hello}")), "shape only");
    assert!(assign_of(&word(b"${u=hello}"), &[], &[]).is_none());
    assert!(assign_of(&word(b"1X=1"), &[], &[]).is_none());
    assert!(assign_of(&word(b"a-b=1"), &[], &[]).is_none());
    assert!(assign_of(&word(b"_x1=1"), &[], &[]).is_some());
    assert_eq!(name_of(&assign_of(&word(b"a+=1"), &[], &[]).unwrap()), "a+");
    assert_eq!(
        name_of(&assign_of(&word(b"a[1]=x"), &[], &[]).unwrap()),
        "a[1]"
    );
    // An unclosed subscript is no name either.
    assert!(assign_of(&word(b"a[1=x"), &[], &[]).is_none());
}

/// The name half's mask and spans slice at offset 0 (task #632 R3): the name
/// keeps the quoting it was written with (`name_mask`), and the value keeps its
/// own (`value_mask`, at `name.len() + 1`). A span **at** the boundary belongs
/// to the value, so the name's filter is `<`, never `<=`.
#[test]
fn the_name_half_slices_the_word_at_the_offset_of_its_own_half() {
    let mask = vec![
        MaskBit::QuotedStart,
        MaskBit::Quoted,
        MaskBit::Unquoted,
        MaskBit::Unquoted,
    ];
    assert_eq!(name_mask(&mask, 1), mask.get(..1).unwrap());
    assert_eq!(name_mask(&mask, 3), mask.get(..3).unwrap());
    assert_eq!(
        value_mask(&mask, 1),
        vec![MaskBit::Unquoted, MaskBit::Unquoted]
    );
    let spans = vec![0, 1, 2, 3];
    assert_eq!(name_spans(&spans, 2), vec![0, 1]);
    assert_eq!(value_spans(&spans, 1), vec![0, 1]);
}
