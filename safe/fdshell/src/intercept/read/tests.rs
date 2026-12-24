use super::collect::{collect_targets, first_rejected};
use super::flags::Prompt;
use super::flags::ReadFlags;
use super::flags::SourceFd;
use super::flags::source_is_tty;
use super::io::read_line;
use super::line::{Line, LineEnd};
use super::read_from_fd::read_line_from_fd;
use super::words::prompt_text;
use super::words::split_fields;
use super::*;
use crate::capture::Capture;
use crate::mask::MaskBit;
use crate::parse::{BuiltinPrefix, CommandLine};
use crate::substitute::{Origin, split_word};
use alloc::format;
use alloc::string::String;
use alloc::string::ToString;
use alloc::vec;
use alloc::vec::Vec;
use sys::ImportedStr;
use sys::ShortCStr;
use sys::SyscallError;
use sys::siginfo::WaitStatus;

/// The default `IFS`, what bash starts every shell with and what
/// `ShellState::default_ifs` carries.
const DEFAULT_IFS: &[u8] = b" \t\n";

fn make_flags(
    delim: Option<&'static [u8]>,
    raw: bool,
    max: Option<usize>,
    timeout: Option<u64>,
) -> ReadFlags<'static> {
    ReadFlags {
        source: SourceFd::Stdin,
        max_bytes: max,
        prompt: None,
        raw,
        delim,
        timeout,
        array: None,
    }
}

/// The flags of an accepted parse; the two complaints have their own pins.
fn flags_of<'a>(args: &'a [ShortCStr]) -> ReadFlags<'a> {
    match parse_flags(args).unwrap() {
        Parsed::Accepted { flags, .. } => flags,
        other => panic!("{other:?}"),
    }
}

/// The operand list of an accepted parse.
fn operands_of(args: &[ShortCStr]) -> &[ShortCStr] {
    match parse_flags(args).unwrap() {
        Parsed::Accepted { operands, .. } => operands,
        other => panic!("{other:?}"),
    }
}

/// The `-a` array name as text, so an assertion reads as a name.
fn array_name(flags: &ReadFlags) -> String {
    flags
        .array
        .as_ref()
        .map(|name| name.to_string())
        .unwrap_or_default()
}

fn make_read_cmdline(args: &[ShortCStr]) -> CommandLine {
    CommandLine {
        prefix: BuiltinPrefix::None,
        command: c"read".into(),
        command_mask: vec![],
        command_span: vec![],
        command_quoted: false,
        env_assigns: vec![],
        args_mask: vec![vec![]; args.len()],
        args_span: vec![vec![]; args.len()],
        args_quoted: vec![false; args.len()],
        args: args.to_vec(),
        captures: vec![],
        redirects: vec![],
        pidvar: None,
        bg_force: false,
    }
}

fn make_read_cell() -> ForkCell<ShellState> {
    ForkCell::new(ShellState::new())
}

fn make_read_line(args: &[&str]) -> Vec<u8> {
    args.join(" ").into_bytes()
}

fn text(bytes: &[u8]) -> sys::ScriptText {
    sys::ScriptText::new(
        ShortCStr::from_vec(bytes.to_vec()).unwrap(),
        sys::Position::new(1, 1),
        sys::Origin::Shell,
    )
}

#[test]
fn test_split_fields_single() {
    let fields = split_fields(b"hello world", 1, DEFAULT_IFS);
    assert_eq!(fields, vec![b"hello world".to_vec()]);
}

#[test]
fn test_split_fields_two_exact() {
    let fields = split_fields(b"hello world", 2, DEFAULT_IFS);
    assert_eq!(fields, vec![b"hello".to_vec(), b"world".to_vec()]);
}

#[test]
fn test_split_fields_two_extra() {
    let fields = split_fields(b"a b c d", 2, DEFAULT_IFS);
    assert_eq!(fields, vec![b"a".to_vec(), b"b c d".to_vec()]);
}

#[test]
fn test_split_fields_two_few() {
    let fields = split_fields(b"hello", 3, DEFAULT_IFS);
    assert_eq!(fields, vec![b"hello".to_vec(), Vec::new(), Vec::new()]);
}

#[test]
fn test_split_fields_tabs() {
    let fields = split_fields(b"a\tb\tc", 3, DEFAULT_IFS);
    assert_eq!(fields, vec![b"a".to_vec(), b"b".to_vec(), b"c".to_vec()]);
}

#[test]
fn test_split_fields_leading_spaces() {
    let fields = split_fields(b"  a  b  ", 3, DEFAULT_IFS);
    assert_eq!(fields, vec![b"a".to_vec(), b"b".to_vec(), Vec::new()]);
}

#[test]
fn test_collect_targets_empty_is_ok() {
    let args: Vec<ShortCStr> = vec![];
    let empty: Vec<ShortCStr> = vec![];
    let result = collect_targets(&args);
    assert_eq!(result.unwrap(), empty);
}

#[test]
fn test_fdvar_target_rejected() {
    let args = vec![c"%myvar".into()];
    let result = collect_targets(&args);
    assert!(result.is_err());
}

// parse_flags tests

/// The no-option shape: stdin, no cap, no prompt, cooked, no delimiter, no
/// timeout, no array — and no operands.
#[test]
fn test_parse_flags_empty() {
    let args: Vec<ShortCStr> = vec![];
    let flags = flags_of(&args);
    assert!(matches!(flags.source, SourceFd::Stdin));
    assert!(flags.max_bytes.is_none());
    assert!(flags.prompt.is_none());
    assert!(!flags.raw);
    assert!(flags.delim.is_none());
    assert!(flags.timeout.is_none());
    assert!(flags.array.is_none());
    assert!(operands_of(&args).is_empty());
}

#[test]
fn test_parse_flags_u_numeric() {
    let args = vec![c"-u".into(), c"3".into()];
    assert!(matches!(flags_of(&args).source, SourceFd::RawFd(_)));
}

#[test]
fn test_parse_flags_u_negative() {
    let args = vec![c"-u".into(), c"-1".into()];
    assert!(matches!(flags_of(&args).source, SourceFd::RawFd(_)));
}

#[test]
fn test_parse_flags_u_fdvar() {
    let args = vec![c"-u".into(), c"%MYVAR".into()];
    assert!(matches!(
        flags_of(&args).source,
        SourceFd::FdVar(v) if v.as_bytes().unwrap() == b"MYVAR"
    ));
}

#[test]
fn test_parse_flags_u_invalid() {
    let args = vec![c"-u".into(), c"abc".into()];
    assert!(matches!(flags_of(&args).source, SourceFd::RawFd(_)));
}

#[test]
fn test_parse_flags_n_positive() {
    let args = vec![c"-n".into(), c"10".into()];
    assert_eq!(flags_of(&args).max_bytes, Some(10));
}

#[test]
fn test_parse_flags_n_zero() {
    let args = vec![c"-n".into(), c"0".into()];
    assert_eq!(flags_of(&args).max_bytes, Some(0));
}

/// Task #600 (the verified-unknown sibling): `-n` parses its count through
/// bash's `legal_number` grammar; the grammar itself lives in `numarg`.
#[test]
fn test_parse_flags_n_accepts_legal_number_shapes() {
    for arg in [" 3", "+3", "03"] {
        let arg_word = ShortCStr::from_vec(arg.as_bytes().to_vec()).unwrap();
        let args = vec![c"-n".into(), arg_word];
        assert_eq!(flags_of(&args).max_bytes, Some(3), "{arg:?}");
    }
}

#[test]
fn test_parse_flags_n_rejects_outside_grammar() {
    for arg in ["abc", "1x", "-1", "0x3", "1.5"] {
        let arg_word = ShortCStr::from_vec(arg.as_bytes().to_vec()).unwrap();
        let args = vec![c"-n".into(), arg_word];
        assert!(parse_flags(&args).is_err(), "{arg:?} must be rejected");
    }
}

#[test]
fn test_parse_flags_n_invalid() {
    let args = vec![c"-n".into(), c"abc".into()];
    assert!(parse_flags(&args).is_err());
}

#[test]
fn test_parse_flags_p_prompt() {
    let args = vec![c"-p".into(), c"Enter: ".into()];
    assert!(matches!(flags_of(&args).prompt, Some(Prompt::Word(1))));
}

#[test]
fn test_parse_flags_r_raw() {
    let args = vec![c"-r".into(), c"x".into()];
    assert!(flags_of(&args).raw);
}

#[test]
fn test_parse_flags_d_delim() {
    let args = vec![c"-d".into(), c":".into()];
    assert_eq!(flags_of(&args).delim, Some(b":" as &[u8]));
}

#[test]
fn test_parse_flags_d_empty_delim() {
    let args = vec![c"-d".into(), c"".into()];
    assert_eq!(flags_of(&args).delim, Some(b"" as &[u8]));
}

#[test]
fn test_parse_flags_t_seconds() {
    let args = vec![c"-t".into(), c"5".into()];
    assert_eq!(flags_of(&args).timeout, Some(5000));
    assert_eq!(flags_of(&args).timeout_ms(), Some(5000));
}

#[test]
fn test_parse_flags_t_zero() {
    let args = vec![c"-t".into(), c"0".into()];
    assert_eq!(flags_of(&args).timeout, Some(0));
    assert_eq!(flags_of(&args).timeout_ms(), Some(0));
}

#[test]
fn test_parse_flags_t_overflow_saturates_infinite() {
    let args = vec![c"-t".into(), c"4294967295".into()];
    assert_eq!(flags_of(&args).timeout_ms(), Some(-1));
}

#[test]
fn test_parse_flags_t_saturation_boundary() {
    // A `-t` value below the millisecond cap passes through the saturation
    // rule; task #600 moved the field to whole milliseconds.
    let args = vec![c"-t".into(), c"2147483".into()];
    assert_eq!(flags_of(&args).timeout_ms(), Some(2147483000));
}

#[test]
fn test_parse_flags_t_saturation_exact_boundary() {
    // Exactly `i32::MAX` milliseconds — a measured grammar shape (the
    // fraction attaches) — must pass the saturation rule unmoved.
    let args = vec![c"-t".into(), c"2147483.647".into()];
    assert_eq!(flags_of(&args).timeout_ms(), Some(i32::MAX));
}

#[test]
fn test_parse_flags_t_well_below_saturation_boundary() {
    let args = vec![c"-t".into(), c"1000".into()];
    assert_eq!(flags_of(&args).timeout_ms(), Some(1000000));
}

#[test]
fn test_parse_flags_t_invalid() {
    let args = vec![c"-t".into(), c"abc".into()];
    assert!(parse_flags(&args).is_err());
}

#[test]
fn test_parse_flags_t_negative() {
    let args = vec![c"-t".into(), c"-1".into()];
    assert!(parse_flags(&args).is_err());
}

#[test]
fn test_parse_flags_t_fraction_accepted() {
    // Task #600 (#608): bash's `read -t` grammar accepts fractions; the old
    // `FromStr` path rejected them.
    let args = vec![c"-t".into(), c"0.5".into()];
    assert_eq!(flags_of(&args).timeout, Some(500));
    assert_eq!(flags_of(&args).timeout_ms(), Some(500));
}

#[test]
fn test_parse_flags_combined() {
    let args = vec![
        c"-u".into(),
        c"3".into(),
        c"-n".into(),
        c"5".into(),
        c"-p".into(),
        c"hi".into(),
        c"-r".into(),
        c"-d".into(),
        c":".into(),
        c"-t".into(),
        c"2".into(),
    ];
    let flags = flags_of(&args);
    assert!(matches!(flags.source, SourceFd::RawFd(_)));
    assert_eq!(flags.max_bytes, Some(5));
    assert!(matches!(flags.prompt, Some(Prompt::Word(5))));
    assert!(flags.raw);
    assert_eq!(flags.delim, Some(b":" as &[u8]));
    assert_eq!(flags.timeout, Some(2000));
    assert!(operands_of(&args).is_empty());
}

#[test]
fn test_parse_flags_d_last_wins() {
    let args = vec![c"-d".into(), c":".into(), c"-d".into(), c"|".into()];
    assert_eq!(flags_of(&args).delim, Some(b"|" as &[u8]));
}

#[test]
fn test_parse_flags_t_last_wins() {
    let args = vec![c"-t".into(), c"5".into(), c"-t".into(), c"2".into()];
    assert_eq!(flags_of(&args).timeout, Some(2000));
}

#[test]
fn test_parse_flags_u_missing_arg() {
    let args = vec![c"-u".into()];
    assert!(matches!(
        parse_flags(&args).unwrap(),
        Parsed::MissingOperand { letter: b'u' }
    ));
}

#[test]
fn test_parse_flags_n_missing_arg() {
    let args = vec![c"-n".into()];
    assert!(matches!(
        parse_flags(&args).unwrap(),
        Parsed::MissingOperand { letter: b'n' }
    ));
}

#[test]
fn test_parse_flags_p_missing_arg() {
    let args = vec![c"-p".into()];
    assert!(matches!(
        parse_flags(&args).unwrap(),
        Parsed::MissingOperand { letter: b'p' }
    ));
}

#[test]
fn test_parse_flags_d_missing_arg() {
    let args = vec![c"-d".into()];
    assert!(matches!(
        parse_flags(&args).unwrap(),
        Parsed::MissingOperand { letter: b'd' }
    ));
}

#[test]
fn test_parse_flags_t_missing_arg() {
    let args = vec![c"-t".into()];
    assert!(matches!(
        parse_flags(&args).unwrap(),
        Parsed::MissingOperand { letter: b't' }
    ));
}

/// Task #719: a value letter with no operand left is getopt's complaint — an
/// outcome the caller reports at status 2, never an error report.
#[test]
fn test_parse_flags_missing_operand_is_an_outcome() {
    for word in ["-a", "-i", "-N"] {
        let args = vec![ShortCStr::from_vec(word.as_bytes().to_vec()).unwrap()];
        assert!(
            matches!(parse_flags(&args).unwrap(), Parsed::MissingOperand { .. }),
            "{word} must answer a missing operand"
        );
    }
}

/// Task #719: an unknown letter is bash's pair of lines, not a name.
#[test]
fn test_parse_flags_unknown_letter_rejects() {
    let args = vec![c"-x".into(), c"value".into()];
    assert!(matches!(
        parse_flags(&args).unwrap(),
        Parsed::Rejected { letter: b'x' }
    ));
}

/// The message names the **letter**, never the word: `-rx` is `-x`.
#[test]
fn test_parse_flags_rejection_names_the_letter() {
    let args = vec![c"-rx".into()];
    assert!(matches!(
        parse_flags(&args).unwrap(),
        Parsed::Rejected { letter: b'x' }
    ));
}

/// bash's `:` markers are not letters: `-e:` rejects `:`.
#[test]
fn test_parse_flags_colon_is_not_a_letter() {
    let args = vec![c"-e:".into()];
    assert!(matches!(
        parse_flags(&args).unwrap(),
        Parsed::Rejected { letter: b':' }
    ));
}

/// Task #779: `--help` at a word start answers `Help` before any value letter
/// consumed it; after a rejected letter the rejection wins, and `--` or a
/// data word makes it a name.
#[test]
fn test_parse_flags_help_at_a_word_start() {
    let args = vec![c"--help".into()];
    assert!(matches!(parse_flags(&args).unwrap(), Parsed::Help));
    let args = vec![c"-r".into(), c"--help".into()];
    assert!(matches!(parse_flags(&args).unwrap(), Parsed::Help));
    let args = vec![c"-x".into(), c"--help".into()];
    assert!(matches!(
        parse_flags(&args).unwrap(),
        Parsed::Rejected { letter: b'x' }
    ));
    let args = vec![c"--".into(), c"--help".into()];
    let want: Vec<ShortCStr> = vec![c"--help".into()];
    assert_eq!(operands_of(&args), want.as_slice());
}

/// A value letter consumes `--help` as its operand: `-p --help` is a prompt,
/// not a help word.
#[test]
fn test_parse_flags_value_letter_consumes_help() {
    let args = vec![c"-p".into(), c"--help".into()];
    let flags = flags_of(&args);
    assert!(flags.prompt.is_some());
    assert!(operands_of(&args).is_empty());
}

/// `--` ends the options and is consumed, so the operands start after it; a lone
/// `-` is a name and stays one.
#[test]
fn test_parse_flags_terminator_and_lone_dash() {
    let args = vec![c"--".into(), c"-x".into()];
    let want: Vec<ShortCStr> = vec![c"-x".into()];
    assert_eq!(operands_of(&args), want.as_slice());

    let args = vec![c"-".into(), c"echo".into()];
    let want: Vec<ShortCStr> = vec![c"-".into(), c"echo".into()];
    assert_eq!(operands_of(&args), want.as_slice());
}

/// Options stop at the first operand, so an option-shaped word behind one is a
/// name and stays in the operand list.
#[test]
fn test_parse_flags_options_stop_at_the_first_operand() {
    let args = vec![c"a".into(), c"-x".into()];
    let want: Vec<ShortCStr> = vec![c"a".into(), c"-x".into()];
    assert_eq!(operands_of(&args), want.as_slice());
}

#[test]
fn test_parse_flags_multiple_u_last_wins() {
    let args = vec![c"-u".into(), c"3".into(), c"-u".into(), c"5".into()];
    assert!(matches!(flags_of(&args).source, SourceFd::RawFd(_)));
}

// The glued spellings task #719 lands.

/// `-n1` is `-n 1`, `-u3` is `-u 3`, `-d:` is `-d :`, `-t1` is `-t 1`, `-N2` is
/// `-N 2` under `-n`'s own grammar.
#[test]
fn test_parse_flags_glued_values() {
    let args = vec![c"-n1".into()];
    assert_eq!(flags_of(&args).max_bytes, Some(1));

    let args = vec![c"-u3".into()];
    assert!(matches!(
        flags_of(&args).source,
        SourceFd::RawFd(fd) if fd.as_bytes().unwrap() == b"3"
    ));

    let args = vec![c"-d:".into()];
    assert_eq!(flags_of(&args).delim, Some(b":" as &[u8]));

    let args = vec![c"-t1".into()];
    assert_eq!(flags_of(&args).timeout, Some(1000));

    let args = vec![c"-N2".into()];
    assert_eq!(flags_of(&args).max_bytes, Some(2));
}

/// `-n1c` is `-n` with the value `1c`, which `legal_number` rejects: the value
/// grammar is untouched, so the complaint stays an error report.
#[test]
fn test_parse_flags_glued_value_keeps_its_grammar() {
    let args = vec![c"-n1c".into()];
    assert!(parse_flags(&args).is_err());
}

/// A cluster: `-rp` is `-r` plus `-p` with the next word as its operand, `-prP`
/// is `-p` with the **glued** `rP` (so no `-r`), and `-rn1` is `-r` plus `-n 1`.
#[test]
fn test_parse_flags_clusters() {
    let args = vec![c"-rp".into(), c"P".into(), c"c".into()];
    let flags = flags_of(&args);
    assert!(flags.raw);
    assert!(matches!(flags.prompt, Some(Prompt::Word(1))));
    let want: Vec<ShortCStr> = vec![c"c".into()];
    assert_eq!(operands_of(&args), want.as_slice());

    let args = vec![c"-prP".into(), c"c".into()];
    let flags = flags_of(&args);
    assert!(!flags.raw);
    assert!(matches!(flags.prompt, Some(Prompt::Glued(b"rP"))));

    let args = vec![c"-rn1".into()];
    let flags = flags_of(&args);
    assert!(flags.raw);
    assert_eq!(flags.max_bytes, Some(1));
}

/// `-a` names the array the fields go into, and the last `-a` wins.
#[test]
fn test_parse_flags_array() {
    let args = vec![c"-a".into(), c"arr".into(), c"v".into()];
    assert_eq!(array_name(&flags_of(&args)), "arr");
    let want: Vec<ShortCStr> = vec![c"v".into()];
    assert_eq!(operands_of(&args), want.as_slice());

    let args = vec![c"-a".into(), c"one".into(), c"-a".into(), c"two".into()];
    assert_eq!(array_name(&flags_of(&args)), "two");
}

/// `-a` is a value letter, so `-aa` names the array `a` and leaves the next word
/// a name.
#[test]
fn test_parse_flags_glued_array_name() {
    let args = vec![c"-aa".into(), c"arr".into()];
    assert_eq!(array_name(&flags_of(&args)), "a");
    let want: Vec<ShortCStr> = vec![c"arr".into()];
    assert_eq!(operands_of(&args), want.as_slice());
}

/// `-e`, `-s` and `-E` are accepted no-ops, and `-i` consumes its operand: bash's
/// readline letters and its seeded text have nothing to drive here.
#[test]
fn test_parse_flags_readline_letters_are_no_ops() {
    let args = vec![
        c"-e".into(),
        c"-s".into(),
        c"-E".into(),
        c"-i".into(),
        c"text".into(),
    ];
    let flags = flags_of(&args);
    assert!(!flags.raw);
    assert!(flags.max_bytes.is_none());
    assert!(operands_of(&args).is_empty());
}

/// The `-p` prompt's two shapes: a spaced operand is a word index, a glued one
/// the bytes the word carries. An empty operand word is still a word.
#[test]
fn test_parse_flags_prompt_shapes() {
    let args = vec![c"-p".into(), c"P".into()];
    assert!(matches!(flags_of(&args).prompt, Some(Prompt::Word(1))));

    let args = vec![c"-pP".into()];
    assert!(matches!(flags_of(&args).prompt, Some(Prompt::Glued(b"P"))));

    let args = vec![c"-p".into(), c"".into()];
    assert!(matches!(flags_of(&args).prompt, Some(Prompt::Word(1))));
}

/// The `-p` prompt bytes: the field at the operand's index for a spaced operand,
/// the glued bytes for `-pWORD`, and nothing for no prompt or an index past the
/// list.
#[test]
fn test_prompt_text_answers_both_shapes() {
    let fields = vec![c"cmd".into(), c"prompt".into(), c"name".into()];
    assert_eq!(
        prompt_text(&fields, Some(&Prompt::Word(1))),
        Some(b"prompt".as_slice())
    );
    assert_eq!(
        prompt_text(&fields, Some(&Prompt::Glued(b"glued"))),
        Some(b"glued".as_slice())
    );
    assert_eq!(prompt_text(&fields, None), None);
    assert_eq!(prompt_text(&fields, Some(&Prompt::Word(9))), None);
}

// collect_targets tests

#[test]
fn test_collect_targets_single() {
    assert_eq!(
        collect_targets(&[c"var1".into()]).unwrap(),
        vec![c"var1".into()]
    );
}

#[test]
fn test_collect_targets_multiple() {
    let args = vec![c"a".into(), c"b".into(), c"c".into()];
    assert_eq!(collect_targets(&args).unwrap().len(), 3);
}

#[test]
fn test_collect_targets_fdvar_in_targets_rejected() {
    let args = vec![c"var1".into(), c"%fd".into()];
    assert!(collect_targets(&args).is_err());
}

// Line accumulator tests (pure, no fds)

#[test]
fn test_line_default_newline_delimiter() {
    let mut line = Line::new(None, false, None);
    for &b in b"abc" {
        line.feed(b);
    }
    line.feed(b'\n');
    assert!(line.finished());
    assert_eq!(line.buf, b"abc");
    assert_eq!(line.end(), LineEnd::Delim);
}

#[test]
fn test_line_backslash_newline_continuation_dropped() {
    let mut line = Line::new(None, false, None);
    // `a` + backslash + newline + `b`: the continuation pair is dropped.
    for &b in b"a\\\nb" {
        line.feed(b);
    }
    assert_eq!(line.buf, b"ab");
    assert_eq!(line.end(), LineEnd::Eof);
}

#[test]
fn test_line_backslash_drops_backslash_keeps_byte() {
    let mut line = Line::new(None, false, None);
    for &b in b"a\\:b" {
        line.feed(b);
    }
    assert_eq!(line.buf, b"a:b");
}

#[test]
fn test_line_trailing_backslash_at_eof_dropped() {
    let mut line = Line::new(None, false, None);
    for &b in b"a\\" {
        line.feed(b);
    }
    // bash: a backslash at EOF is dropped, not kept.
    assert_eq!(line.buf, b"a");
    assert_eq!(line.end(), LineEnd::Eof);
}

#[test]
fn test_line_raw_keeps_all_backslashes() {
    let mut line = Line::new(None, true, None);
    for &b in b"a\\nb" {
        line.feed(b);
    }
    assert_eq!(line.buf, b"a\\nb");
}

#[test]
fn test_line_single_char_delimiter() {
    let mut line = Line::new(Some(b":"), false, None);
    for &b in b"a:b:c" {
        line.feed(b);
    }
    assert!(line.finished());
    assert_eq!(line.buf, b"a");
    assert_eq!(line.end(), LineEnd::Delim);
}

#[test]
fn test_line_multi_char_delimiter_set() {
    let mut line = Line::new(Some(b":|"), false, None);
    for &b in b"ab|cd" {
        line.feed(b);
    }
    assert!(line.finished());
    assert_eq!(line.buf, b"ab");
    assert_eq!(line.end(), LineEnd::Delim);
}

#[test]
fn test_line_empty_delim_reads_to_eof() {
    let mut line = Line::new(Some(b""), false, None);
    for &b in b"a:b:c" {
        line.feed(b);
    }
    assert!(!line.finished());
    assert_eq!(line.buf, b"a:b:c");
    // bash: EOF is still a failure even when the delimiter set is empty.
    assert_eq!(line.end(), LineEnd::Eof);
}

#[test]
fn test_line_escaped_delimiter_kept() {
    let mut line = Line::new(Some(b":"), false, None);
    for &b in b"a\\:b:c" {
        line.feed(b);
    }
    assert!(line.finished());
    assert_eq!(line.buf, b"a:b");
}

#[test]
fn test_line_max_cap_post_processing() {
    let mut line = Line::new(None, false, Some(2));
    for &b in b"a\\bc" {
        line.feed(b);
    }
    assert!(line.finished());
    assert_eq!(line.buf, b"ab");
    assert_eq!(line.end(), LineEnd::Delim);
}

#[test]
fn test_line_n_zero_done_before_any_feed() {
    let mut line = Line::new(None, false, Some(0));
    line.feed(b'a');
    assert!(line.finished());
    assert!(line.buf.is_empty());
    assert_eq!(line.end(), LineEnd::Delim);
}

#[test]
fn test_line_feed_noop_after_finished() {
    let mut line = Line::new(None, false, Some(1));
    for &b in b"ab" {
        line.feed(b);
    }
    assert_eq!(line.buf, b"a");
}

// read_from_fd tests

#[test]
fn test_read_line_from_fd_eof() {
    let (read_end, write_end) = sys::pipe::pipe2(0).unwrap();
    // Close write end immediately → EOF
    drop(write_end);

    let mut line = Line::new(None, false, None);
    read_line_from_fd(|b: &mut [u8]| read_end.read(b), &mut Vec::new(), &mut line).unwrap();
    assert_eq!(line.end(), LineEnd::Eof);
    assert!(line.buf.is_empty());
}

#[test]
fn test_read_line_from_fd_max_bytes() {
    let (read_end, write_end) = sys::pipe::pipe2(0).unwrap();
    let data = b"hello world";
    write_end.write(data).unwrap();
    drop(write_end);

    let mut line = Line::new(None, false, Some(5));
    read_line_from_fd(|b: &mut [u8]| read_end.read(b), &mut Vec::new(), &mut line).unwrap();
    assert_eq!(line.buf, b"hello");
    assert_eq!(line.end(), LineEnd::Delim);
}

#[test]
fn test_read_line_from_fd_stops_at_newline() {
    let (read_end, write_end) = sys::pipe::pipe2(0).unwrap();
    let data = b"line1\nline2";
    write_end.write(data).unwrap();
    drop(write_end);

    let mut line = Line::new(None, false, None);
    read_line_from_fd(|b: &mut [u8]| read_end.read(b), &mut Vec::new(), &mut line).unwrap();
    assert_eq!(line.buf, b"line1");
    assert_eq!(line.end(), LineEnd::Delim);
}

#[test]
fn test_read_line_from_fd_empty_delim_whole_stream() {
    let (read_end, write_end) = sys::pipe::pipe2(0).unwrap();
    let data = b"a:b:c";
    write_end.write(data).unwrap();
    drop(write_end);

    let mut line = Line::new(Some(b""), false, None);
    read_line_from_fd(|b: &mut [u8]| read_end.read(b), &mut Vec::new(), &mut line).unwrap();
    assert_eq!(line.buf, b"a:b:c");
    assert_eq!(line.end(), LineEnd::Eof);
}

#[test]
fn test_read_line_from_fd_colon_delimiter() {
    let (read_end, write_end) = sys::pipe::pipe2(0).unwrap();
    let data = b"a:b:c\n";
    write_end.write(data).unwrap();
    drop(write_end);

    let mut line = Line::new(Some(b":"), false, None);
    read_line_from_fd(|b: &mut [u8]| read_end.read(b), &mut Vec::new(), &mut line).unwrap();
    assert_eq!(line.buf, b"a");
    assert_eq!(line.end(), LineEnd::Delim);
}

#[test]
fn test_read_line_from_fd_backslash_processed() {
    let (read_end, write_end) = sys::pipe::pipe2(0).unwrap();
    let data = b"a\\nb\n";
    write_end.write(data).unwrap();
    drop(write_end);

    let mut line = Line::new(None, false, None);
    read_line_from_fd(|b: &mut [u8]| read_end.read(b), &mut Vec::new(), &mut line).unwrap();
    assert_eq!(line.buf, b"anb");
}

#[test]
fn test_read_line_from_fd_raw_keeps_backslash() {
    let (read_end, write_end) = sys::pipe::pipe2(0).unwrap();
    let data = b"a\\nb\n";
    write_end.write(data).unwrap();
    drop(write_end);

    let mut line = Line::new(None, true, None);
    read_line_from_fd(|b: &mut [u8]| read_end.read(b), &mut Vec::new(), &mut line).unwrap();
    assert_eq!(line.buf, b"a\\nb");
}

#[test]
fn test_read_line_from_fd_error() {
    let mut line = Line::new(None, false, None);
    let result = read_line_from_fd(
        |_b: &mut [u8]| Err(SyscallError::EBADF("read")),
        &mut Vec::new(),
        &mut line,
    );
    assert!(result.is_err());
    assert!(matches!(
        result.unwrap_err().current_context(),
        CmdError::Read
    ));
    assert!(!line.finished());
    assert!(line.buf.is_empty());
}

#[test]
fn test_read_line_from_fd_multi_chunk() {
    // The writer runs in a forked child: pre-writing >4 KiB into a pipe
    // deadlocks when the kernel has shrunk the pipe (system pipe-page
    // pressure), because the write blocks before any reader exists.
    let (read_end, write_end) = sys::pipe::pipe2(0).unwrap();
    let data = [b'x'; 8192];
    let (_, pidfd_opt) = sys::fork_pidfd::fork_pidfd().unwrap();
    match pidfd_opt {
        None => {
            // Child: the write may block until the parent drains the pipe.
            write_end.write(&data).unwrap();
            write_end.write(b"\n").unwrap();
            drop(write_end);
            sys::exit(0);
        }
        Some(pidfd) => {
            let mut line = Line::new(None, false, None);
            read_line_from_fd(|b: &mut [u8]| read_end.read(b), &mut Vec::new(), &mut line).unwrap();
            assert_eq!(line.end(), LineEnd::Delim);
            assert_eq!(line.buf.len(), 8192);
            assert!(line.buf.iter().all(|b| *b == b'x'));
            drop(read_end);
            match pidfd.wait_pidfd().unwrap() {
                WaitStatus::Exited(0) => {}
                other => panic!("unexpected status {}", other.exit_code()),
            }
        }
    }
}

// read_line tests via SourceFd::RawFd

fn rawfd_source(read_end: &sys::LocalFd) -> SourceFd {
    let exported = read_end.export().unwrap();
    SourceFd::RawFd(
        sys::ShortCStr::from_vec(format!("{}", exported.as_raw()).into_bytes()).unwrap(),
    )
}

#[test]
fn test_read_line_rawfd_eof() {
    let (read_end, write_end) = sys::pipe::pipe2(0).unwrap();
    drop(write_end);

    let source = rawfd_source(&read_end);
    let result = read_line(
        &source,
        None,
        &make_flags(None, false, None, None),
        &mut Vec::new(),
    );
    assert!(result.is_ok());
    let (buf, end) = result.unwrap();
    assert_eq!(end, LineEnd::Eof);
    assert!(buf.is_empty());
}

#[test]
fn test_read_line_rawfd_data() {
    let (read_end, write_end) = sys::pipe::pipe2(0).unwrap();
    let data = b"hello world\n";
    write_end.write(data).unwrap();
    drop(write_end);

    let source = rawfd_source(&read_end);
    let result = read_line(
        &source,
        None,
        &make_flags(None, false, None, None),
        &mut Vec::new(),
    );
    assert!(result.is_ok());
    let (buf, end) = result.unwrap();
    assert_eq!(end, LineEnd::Delim);
    assert_eq!(buf, b"hello world");
}

#[test]
fn test_read_line_rawfd_max_bytes() {
    let (read_end, write_end) = sys::pipe::pipe2(0).unwrap();
    let data = b"hello world\n";
    write_end.write(data).unwrap();
    drop(write_end);

    let source = rawfd_source(&read_end);
    let result = read_line(
        &source,
        None,
        &make_flags(None, false, Some(5), None),
        &mut Vec::new(),
    );
    assert!(result.is_ok());
    let (buf, end) = result.unwrap();
    assert_eq!(end, LineEnd::Delim);
    assert_eq!(buf, b"hello");
}

#[test]
fn test_read_line_rawfd_stops_at_newline() {
    let (read_end, write_end) = sys::pipe::pipe2(0).unwrap();
    let data = b"first\nsecond\n";
    write_end.write(data).unwrap();
    drop(write_end);

    let source = rawfd_source(&read_end);
    let result = read_line(
        &source,
        None,
        &make_flags(None, false, None, None),
        &mut Vec::new(),
    );
    assert!(result.is_ok());
    let (buf, end) = result.unwrap();
    assert_eq!(end, LineEnd::Delim);
    assert_eq!(buf, b"first");
}

#[test]
fn test_read_line_rawfd_empty_delim() {
    let (read_end, write_end) = sys::pipe::pipe2(0).unwrap();
    let data = b"a:b:c";
    write_end.write(data).unwrap();
    drop(write_end);

    let source = rawfd_source(&read_end);
    let result = read_line(
        &source,
        None,
        &make_flags(Some(b""), false, None, None),
        &mut Vec::new(),
    );
    assert!(result.is_ok());
    let (buf, end) = result.unwrap();
    assert_eq!(end, LineEnd::Eof);
    assert_eq!(buf, b"a:b:c");
}

#[test]
fn test_read_line_rawfd_colon_delimiter() {
    let (read_end, write_end) = sys::pipe::pipe2(0).unwrap();
    let data = b"a:b:c\n";
    write_end.write(data).unwrap();
    drop(write_end);

    let source = rawfd_source(&read_end);
    let result = read_line(
        &source,
        None,
        &make_flags(Some(b":"), false, None, None),
        &mut Vec::new(),
    );
    assert!(result.is_ok());
    let (buf, end) = result.unwrap();
    assert_eq!(end, LineEnd::Delim);
    assert_eq!(buf, b"a");
}

#[test]
fn test_read_line_rawfd_n_zero() {
    let (read_end, write_end) = sys::pipe::pipe2(0).unwrap();
    let data = b"hello\n";
    write_end.write(data).unwrap();
    drop(write_end);

    let source = rawfd_source(&read_end);
    let result = read_line(
        &source,
        None,
        &make_flags(None, false, Some(0), None),
        &mut Vec::new(),
    );
    assert!(result.is_ok());
    let (buf, end) = result.unwrap();
    assert_eq!(end, LineEnd::Delim);
    assert!(buf.is_empty());
}

#[test]
fn test_read_line_rawfd_timeout_zero_data_ready() {
    let (read_end, write_end) = sys::pipe::pipe2(0).unwrap();
    let data = b"hi\n";
    write_end.write(data).unwrap();
    drop(write_end);

    let source = rawfd_source(&read_end);
    let result = read_line(
        &source,
        None,
        &make_flags(None, false, None, Some(0)),
        &mut Vec::new(),
    );
    assert!(result.is_ok());
    let (buf, end) = result.unwrap();
    assert_eq!(end, LineEnd::Delim);
    assert_eq!(buf, b"hi");
}

#[test]
fn test_read_line_rawfd_timeout_zero_no_data() {
    let (read_end, write_end) = sys::pipe::pipe2(0).unwrap();
    // Keep the write end open: an empty pipe with no EOF is not ready.
    let source = rawfd_source(&read_end);
    let result = read_line(
        &source,
        None,
        &make_flags(None, false, None, Some(0)),
        &mut Vec::new(),
    );
    assert!(result.is_ok());
    let (buf, end) = result.unwrap();
    assert_eq!(end, LineEnd::Timeout);
    assert!(buf.is_empty());
    drop(write_end);
}

#[test]
fn test_read_line_fdvar_no_clone() {
    let source = SourceFd::FdVar(c"MYVAR".into());
    let result = read_line(
        &source,
        None,
        &make_flags(None, false, None, None),
        &mut Vec::new(),
    );
    assert!(result.is_ok());
    let (buf, end) = result.unwrap();
    assert_eq!(end, LineEnd::Eof);
    assert!(buf.is_empty());
}

#[test]
fn test_read_line_fdvar_with_clone() {
    let (read_end, write_end) = sys::pipe::pipe2(0).unwrap();
    let data = b"from var\n";
    write_end.write(data).unwrap();
    drop(write_end);

    let source = SourceFd::FdVar(c"MYVAR".into());
    let result = read_line(
        &source,
        Some(&read_end),
        &make_flags(None, false, None, None),
        &mut Vec::new(),
    );
    assert!(result.is_ok());
    let (buf, end) = result.unwrap();
    assert_eq!(end, LineEnd::Delim);
    assert_eq!(buf, b"from var");
}

// read_line tests via SourceFd::Stdin (fork + dup2 onto fd 0)

fn stdin_read_line(data: &[u8], flags: &ReadFlags) -> (Vec<u8>, LineEnd) {
    let (res_r, res_w) = sys::pipe::pipe2(0).unwrap();
    let (data_r, data_w) = sys::pipe::pipe2(0).unwrap();
    if !data.is_empty() {
        data_w.write(data).unwrap();
    }
    drop(data_w);

    match sys::fork_pidfd::fork_pidfd().unwrap().1 {
        None => {
            data_r.export_to(0).unwrap();
            drop(data_r);
            let (buf, end) = match read_line(&SourceFd::Stdin, None, flags, &mut Vec::new()) {
                Ok(v) => v,
                Err(_) => sys::exit(3),
            };
            res_w.write(&buf).unwrap();
            let code = match end {
                LineEnd::Delim => 0u8,
                LineEnd::Eof => 1,
                LineEnd::Timeout => 2,
            };
            res_w.write(&[code]).unwrap();
            drop(res_w);
            sys::exit(0);
        }
        Some(pidfd) => {
            drop(res_w);
            let mut out = Vec::new();
            let mut chunk = [0u8; 4096];
            loop {
                let n = res_r.read(&mut chunk).unwrap();
                if n == 0 {
                    break;
                }
                if let Some(part) = chunk.get(..n) {
                    out.extend_from_slice(part);
                }
            }
            match pidfd.wait_pidfd().unwrap() {
                WaitStatus::Exited(0) => {}
                other => panic!("child failed: {}", other.exit_code()),
            }
            let end = match out.pop().unwrap_or(0) {
                0 => LineEnd::Delim,
                1 => LineEnd::Eof,
                _ => LineEnd::Timeout,
            };
            (out, end)
        }
    }
}

#[test]
fn test_read_line_stdin_data() {
    let (buf, end) = stdin_read_line(b"abc\n", &make_flags(None, false, None, None));
    assert_eq!(end, LineEnd::Delim);
    assert_eq!(buf, b"abc");
}

#[test]
fn test_read_line_stdin_eof() {
    let (buf, end) = stdin_read_line(b"", &make_flags(None, false, None, None));
    assert_eq!(end, LineEnd::Eof);
    assert!(buf.is_empty());
}

#[test]
fn test_read_line_stdin_max_bytes() {
    let (buf, end) = stdin_read_line(b"hello world\n", &make_flags(None, false, Some(5), None));
    assert_eq!(end, LineEnd::Delim);
    assert_eq!(buf, b"hello");
}

// words.rs edge cases

#[test]
fn test_split_fields_empty_data() {
    let fields = split_fields(b"", 1, DEFAULT_IFS);
    assert_eq!(fields, vec![b"".to_vec()]);
}

#[test]
fn test_split_fields_empty_data_multiple() {
    let fields = split_fields(b"", 3, DEFAULT_IFS);
    assert_eq!(fields, vec![b"".to_vec(), Vec::new(), Vec::new()]);
}

#[test]
fn test_split_fields_only_spaces() {
    let fields = split_fields(b"   ", 2, DEFAULT_IFS);
    assert_eq!(fields, vec![Vec::new(), Vec::new()]);
}

#[test]
fn test_split_fields_trailing_space() {
    let fields = split_fields(b"hello ", 2, DEFAULT_IFS);
    assert_eq!(fields, vec![b"hello".to_vec(), Vec::new()]);
}

#[test]
fn test_split_fields_mixed_separators() {
    let fields = split_fields(b"a  b\tc", 3, DEFAULT_IFS);
    assert_eq!(fields, vec![b"a".to_vec(), b"b".to_vec(), b"c".to_vec()]);
}

// Task #604: bash trims IFS whitespace at the line's edges, and the last
// variable gets the trimmed line's tail verbatim — separator text included,
// never rejoined with a fixed byte. Every expectation is bash 5.3.9-measured.

#[test]
fn test_split_fields_last_keeps_separator_tabs() {
    // `a··b⇥c`, x y → a / `b⇥c`.
    let fields = split_fields(b"a  b\tc", 2, DEFAULT_IFS);
    assert_eq!(fields, vec![b"a".to_vec(), b"b\tc".to_vec()]);
}

#[test]
fn test_split_fields_last_keeps_double_spaces() {
    // `a··b··c`, x y → a / `b··c`.
    let fields = split_fields(b"a  b  c", 2, DEFAULT_IFS);
    assert_eq!(fields, vec![b"a".to_vec(), b"b  c".to_vec()]);
}

#[test]
fn test_split_fields_single_target_trims_edges() {
    // `··a··b··`, x → `a··b`: edges go, internal separators stay.
    let fields = split_fields(b"  a  b  ", 1, DEFAULT_IFS);
    assert_eq!(fields, vec![b"a  b".to_vec()]);
}

#[test]
fn test_split_fields_trimmed_edges_exact_count() {
    // `··a··b··`, x y → a / b.
    let fields = split_fields(b"  a  b  ", 2, DEFAULT_IFS);
    assert_eq!(fields, vec![b"a".to_vec(), b"b".to_vec()]);
}

#[test]
fn test_split_fields_whitespace_only_line_yields_empty() {
    // `···`, x → empty: nothing survives the trim, so the single target pads.
    let fields = split_fields(b"   ", 1, DEFAULT_IFS);
    assert_eq!(fields, vec![Vec::new()]);
}

#[test]
fn test_split_fields_tab_edges_trimmed() {
    // `⇥a⇥b⇥`, x → `a⇥b`.
    let fields = split_fields(b"\ta\tb\t", 1, DEFAULT_IFS);
    assert_eq!(fields, vec![b"a\tb".to_vec()]);
}

#[test]
fn test_split_fields_tab_edges_and_separator() {
    // `⇥a⇥b⇥c⇥`, x y → a / `b⇥c`.
    let fields = split_fields(b"\ta\tb\tc\t", 2, DEFAULT_IFS);
    assert_eq!(fields, vec![b"a".to_vec(), b"b\tc".to_vec()]);
}

#[test]
fn test_split_fields_newline_edges_trimmed() {
    // The newline arm of the trim (reached through `-d ''` EOF reads):
    // `\na·b·`, x → `a·b`.
    let fields = split_fields(b"\na b\n", 1, DEFAULT_IFS);
    assert_eq!(fields, vec![b"a b".to_vec()]);
}

#[test]
fn test_split_fields_newline_inside_tail_kept() {
    // `a·b\n·c··d`, x → `a b\nc  d`: the newline is IFS whitespace and splits
    // inside (task #158), but one target takes the tail from its first field's
    // start — the whole trimmed text — so the expectation is the old one.
    let fields = split_fields(b"a b\nc  d\n", 1, DEFAULT_IFS);
    assert_eq!(fields, vec![b"a b\nc  d".to_vec()]);
}

#[test]
fn test_split_fields_cr_is_content_not_ifs() {
    // `\ra·`, x → `\ra`: CR is not IFS whitespace and bash does not strip it.
    let fields = split_fields(b"\ra ", 1, DEFAULT_IFS);
    assert_eq!(fields, vec![b"\ra".to_vec()]);
}

#[test]
fn test_split_fields_cr_field_with_double_space_separator() {
    // `\ra··b·`, x y → `\ra` / `b`.
    let fields = split_fields(b"\ra  b ", 2, DEFAULT_IFS);
    assert_eq!(fields, vec![b"\ra".to_vec(), b"b".to_vec()]);
}

#[test]
fn test_split_fields_run_before_last_field_is_consumed() {
    // `a···b`, x y → a / b: a separator run before the tail's first field is
    // one boundary, so the run belongs to no field.
    let fields = split_fields(b"a   b", 2, DEFAULT_IFS);
    assert_eq!(fields, vec![b"a".to_vec(), b"b".to_vec()]);
}

// Task #158: the split is driven by `state.ifs` — every expectation below is
// bash 5.3.20-measured through `exec < in`, as the integration file runs them.

#[test]
fn test_split_fields_colon_ifs_zero_length_field_kept() {
    // `a::b:c`, x y z → a / (empty) / `b:c`: each `:` is its own boundary, so
    // the two adjacent ones keep the zero-length field between them, and the
    // last target takes the tail from its first field's start.
    let fields = split_fields(b"a::b:c", 3, b":");
    assert_eq!(fields, vec![b"a".to_vec(), Vec::new(), b"b:c".to_vec()]);
}

#[test]
fn test_split_fields_leading_delimiter_yields_leading_empty_field() {
    // `:a:b`, x y z → (empty) / a / b: a delimiter at the text's start delimits
    // the leading empty field (the `split_word` pin `:a` → (empty)/a shape).
    let fields = split_fields(b":a:b", 3, b":");
    assert_eq!(fields, vec![Vec::new(), b"a".to_vec(), b"b".to_vec()]);
}

#[test]
fn test_split_fields_no_trailing_empty_field() {
    // `a:b:`, x y z → a / b / (empty): the delimiter at the very end produces
    // no trailing empty field; the third target pads.
    let fields = split_fields(b"a:b:", 3, b":");
    assert_eq!(fields, vec![b"a".to_vec(), b"b".to_vec(), Vec::new()]);
}

#[test]
fn test_split_fields_mixed_ifs_run_delimiter_run_merges() {
    // `IFS=' :'`, `a·:·b`, x y → a / b: whitespace run + one delimiter is ONE
    // boundary (POSIX's merged delimiter). `split_word`'s pins keep the
    // non-merge for a run before the delimiter (bash 5.3.9, expansion); the
    // read splitter follows bash's measured read answer.
    let fields = split_fields(b"a : b", 2, b" :");
    assert_eq!(fields, vec![b"a".to_vec(), b"b".to_vec()]);
    // The pure-run arm of the same rule: a collapsed run is one boundary.
    let fields = split_fields(b"a  b", 2, b" :");
    assert_eq!(fields, vec![b"a".to_vec(), b"b".to_vec()]);
}

#[test]
fn test_split_fields_mixed_ifs_two_delimiters_keep_the_empty_field() {
    // `a·:·:·b`, x y z → a / (empty) / b: two merged delimiters, and the zero-
    // length field between them survives into the tail rule's range.
    let fields = split_fields(b"a : : b", 3, b" :");
    assert_eq!(fields, vec![b"a".to_vec(), Vec::new(), b"b".to_vec()]);
}

#[test]
fn test_split_fields_empty_ifs_keeps_the_whole_untrimmed_line() {
    // An empty `IFS` disables splitting, and nothing trims edges it cannot
    // split on: the first target takes the whole line, the rest pad.
    let fields = split_fields(b" a:b ", 2, b"");
    assert_eq!(fields, vec![b" a:b ".to_vec(), Vec::new()]);
    // One target: the whole line, edges included.
    let fields = split_fields(b" a:b ", 1, b"");
    assert_eq!(fields, vec![b" a:b ".to_vec()]);
    // An `IFS` with no whitespace byte trims nothing either: the spaces are
    // content, and they ride along on both sides of the colon's fields.
    let fields = split_fields(b" a:b ", 2, b":");
    assert_eq!(fields, vec![b" a".to_vec(), b"b ".to_vec()]);
}

#[test]
fn test_split_fields_default_ifs_newline_splits_multi_target() {
    // `a·b\n·c· d`, x y z → a / b / `c d`: with the newline in the IFS it is a
    // delimiter everywhere, and the tail's internal space rides along.
    let fields = split_fields(b"a b\nc d", 3, DEFAULT_IFS);
    assert_eq!(fields, vec![b"a".to_vec(), b"b".to_vec(), b"c d".to_vec()]);
}

#[test]
fn test_split_fields_matches_split_word_on_pure_delimiter_ifs() {
    // One rule, two call sites: for an `IFS` with no whitespace byte, the byte
    // scanner and `split_word` (no mask, all-splittable origin) must agree on
    // the field texts — the pattern positional.rs and array_fields use. Exact
    // field counts, so the tail rule is the degenerate case on both sides.
    // Exact field counts, each ending with real content at the text's end, so
    // the tail rule is the degenerate case; a padded or verbatim-tail count
    // would compare a `read`-only field against `split_word`'s list.
    for (input, ifs, targets) in [("a:b:c", ":", 3usize), ("a::b:c", ":", 4), (":a:b", ":", 3)] {
        let word = ShortCStr::from_vec(input.as_bytes().to_vec()).unwrap();
        let ifs_str = ShortCStr::from_vec(ifs.as_bytes().to_vec()).unwrap();
        let expected: Vec<Vec<u8>> = split_word(&word, &[], &ifs_str, &Origin::all(input.len()))
            .unwrap()
            .iter()
            .map(|(field, _)| field.as_bytes().unwrap().to_vec())
            .collect();
        let fields = split_fields(input.as_bytes(), targets, ifs.as_bytes());
        assert_eq!(fields, expected, "input={input}");
    }
}

// collect.rs edge cases

/// The operand list is the name list (task #719): the option words and their
/// operands are consumed by the walk, so what reaches this is only the names.
#[test]
fn test_collect_targets_takes_the_operand_list_as_is() {
    let args = vec![c"var1".into(), c"var2".into()];
    assert_eq!(collect_targets(&args).unwrap().len(), 2);
}

#[test]
fn test_collect_targets_dollar_var_allowed() {
    let args = vec![c"$FOO".into()];
    let targets = collect_targets(&args).unwrap();
    assert_eq!(targets, vec![c"$FOO".into()]);
}

/// The rule answers the FIRST name it rejects, in order, and it judges the name
/// the write would use: a `$name` target is judged on its stripped remainder (the
/// pin above), a bare `$` strips to the empty name and is the error. Both orders
/// are measured on bash 5.3.20 — `read v x-y` assigns `v` then reports, `read x-y
/// v` reports and assigns nothing — so the position is where assignment stops.
#[test]
fn the_first_rejected_target_is_the_one_bash_reports() {
    let cases = [
        (vec![c"v".into(), c"x-y".into()], Some(1)),
        (vec![c"x-y".into(), c"v".into()], Some(0)),
        (vec![c"v".into(), c"x_1".into()], None),
        (vec![c"$FOO".into()], None),
        (vec![c"$".into()], Some(0)),
    ];
    for (targets, want) in cases {
        assert_eq!(first_rejected(&targets), want, "{targets:?}");
    }
}

// run_read integration tests

fn make_read_u_cmdline(args: &[ShortCStr], fd: i32) -> CommandLine {
    let fd_str = ShortCStr::from_vec(fd.to_string().into_bytes()).unwrap();
    let mut all: Vec<ShortCStr> = vec![c"-u".into(), fd_str];
    all.extend(args.iter().cloned());
    make_read_cmdline(&all)
}

fn make_read_u_line(args: &[ShortCStr], fd: i32) -> Vec<u8> {
    let fd_str = fd.to_string();
    let mut result = b"read -u ".to_vec();
    result.extend(fd_str.into_bytes());
    for (i, arg) in args.iter().enumerate() {
        if i > 0 {
            result.push(b' ');
        }
        result.extend(arg.as_bytes().unwrap());
    }
    result
}

#[test]
fn run_read_simple() {
    let (read_end, write_end) = sys::pipe::pipe2(0).unwrap();
    let data = b"hello world\n";
    write_end.write(data).unwrap();
    drop(write_end);

    let exported = read_end.export().unwrap();
    let fd = exported.as_raw();
    let line = make_read_u_line(&[c"var1".into(), c"var2".into()], fd);
    let cmdline = make_read_u_cmdline(&[c"var1".into(), c"var2".into()], fd);
    let cell = make_read_cell();

    let result = run_read(&line, &cmdline, &text(&line), &cell);
    assert!(result.is_ok());
    assert!(result.is_ok());

    let state = cell.borrow().unwrap();
    assert_eq!(
        state
            .strings
            .get::<ShortCStr>(&c"var1".into())
            .map(|v| &v.value),
        Some(&c"hello".into())
    );
    assert_eq!(
        state
            .strings
            .get::<ShortCStr>(&c"var2".into())
            .map(|v| &v.value),
        Some(&c"world".into())
    );
}

#[test]
fn run_read_eof_returns_status_1() {
    let (read_end, write_end) = sys::pipe::pipe2(0).unwrap();
    drop(write_end);

    let exported = read_end.export().unwrap();
    let fd = exported.as_raw();
    let line = make_read_u_line(&[c"var1".into()], fd);
    let cmdline = make_read_u_cmdline(&[c"var1".into()], fd);
    let cell = make_read_cell();

    let result = run_read(&line, &cmdline, &text(&line), &cell);
    assert!(result.is_ok());
    assert!(result.is_ok());

    let state = cell.borrow().unwrap();
    assert!(matches!(state.last_status, WaitStatus::Exited(1)));
}

#[test]
fn run_read_builtin_not_supported() {
    let line = make_read_line(&["builtin", "read", "var1"]);
    let cmdline = make_read_cmdline(&[c"var1".into()]);
    let mut cmdline = cmdline;
    cmdline.prefix = BuiltinPrefix::Builtin;
    let cell = make_read_cell();
    let result = run_read(&line, &cmdline, &text(&line), &cell);
    assert!(result.is_err());
    let report = result.unwrap_err();
    assert!(matches!(
        report.current_context(),
        CmdError::BuiltinKeywordNotSupported { .. }
    ));
}

#[test]
fn run_read_captures_not_supported() {
    let line = make_read_line(&["read", "var1"]);
    let cmdline = make_read_cmdline(&[c"var1".into()]);
    let mut cmdline = cmdline;
    cmdline.captures = vec![Capture {
        var: c"fd".into(),
        tag: None,
        force: false,
        cap: None,
        set_at: sys::Position::new(1, 1),
    }];
    let cell = make_read_cell();
    let result = run_read(&line, &cmdline, &text(&line), &cell);
    assert!(result.is_err());
    let report = result.unwrap_err();
    assert!(matches!(
        report.current_context(),
        CmdError::CapturesNotSupported { .. }
    ));
}

#[test]
fn run_read_with_prompt() {
    let (read_end, write_end) = sys::pipe::pipe2(0).unwrap();
    let data = b"answer\n";
    write_end.write(data).unwrap();
    drop(write_end);

    let exported = read_end.export().unwrap();
    let fd = exported.as_raw();
    let line = make_read_u_line(&[c"-p".into(), c"Enter: ".into(), c"var1".into()], fd);
    let cmdline = make_read_u_cmdline(&[c"-p".into(), c"Enter: ".into(), c"var1".into()], fd);
    let cell = make_read_cell();

    let result = run_read(&line, &cmdline, &text(&line), &cell);
    assert!(result.is_ok());
    assert!(result.is_ok());

    let state = cell.borrow().unwrap();
    assert_eq!(
        state
            .strings
            .get::<ShortCStr>(&c"var1".into())
            .map(|v| &v.value),
        Some(&c"answer".into())
    );
}

#[test]
fn run_read_data_without_newline_sets_vars() {
    let (read_end, write_end) = sys::pipe::pipe2(0).unwrap();
    write_end.write(b"hello").unwrap();
    drop(write_end);

    let exported = read_end.export().unwrap();
    let fd = exported.as_raw();
    let line = make_read_u_line(&[c"var1".into()], fd);
    let cmdline = make_read_u_cmdline(&[c"var1".into()], fd);
    let cell = make_read_cell();

    let result = run_read(&line, &cmdline, &text(&line), &cell);
    assert!(result.is_ok());
    assert!(result.is_ok());

    let state = cell.borrow().unwrap();
    assert_eq!(
        state
            .strings
            .get::<ShortCStr>(&c"var1".into())
            .map(|v| &v.value),
        Some(&c"hello".into())
    );
    // bash: EOF before the delimiter → status 1, even with partial data.
    assert!(matches!(state.last_status, WaitStatus::Exited(1)));
}

/// Runs `body` in a forked child whose stderr is a pipe and returns the bytes the
/// child wrote there. `body` reports whether the outcome it saw is the one the test
/// expects (the child exits 0 only then); the child must `sys::exit` and must not
/// panic (LESSONS), so every assertion lives in the parent.
fn run_in_a_child_with_a_pipe_on_stderr(body: impl FnOnce() -> bool) -> Vec<u8> {
    let (err_r, err_w) = sys::pipe::pipe2(0).unwrap();
    match sys::fork_pidfd::fork_pidfd().unwrap().1 {
        None => {
            err_w.export_to(2).unwrap();
            drop(err_w);
            sys::exit(if body() { 0 } else { 1 });
        }
        Some(pidfd) => {
            drop(err_w);
            let mut captured = Vec::new();
            let mut chunk = [0u8; 4096];
            loop {
                let n = err_r.read(&mut chunk).unwrap();
                if n == 0 {
                    break;
                }
                if let Some(part) = chunk.get(..n) {
                    captured.extend_from_slice(part);
                }
            }
            match pidfd.wait_pidfd().unwrap() {
                WaitStatus::Exited(0) => {}
                other => panic!("child failed: {}", other.exit_code()),
            }
            captured
        }
    }
}

/// Task #607 (bash 5.3.9 measured): the prompt is drawn only when the fd `read`
/// reads from is a terminal — a pipe is not, so stderr stays empty.
#[test]
fn run_read_prompt_stays_silent_on_a_pipe() {
    let (data_r, data_w) = sys::pipe::pipe2(0).unwrap();
    data_w.write(b"answer\n").unwrap();
    drop(data_w);

    let exported = data_r.export().unwrap();
    let fd = exported.as_raw();
    let line = make_read_u_line(&[c"-p".into(), c"Enter: ".into(), c"var1".into()], fd);
    let cmdline = make_read_u_cmdline(&[c"-p".into(), c"Enter: ".into(), c"var1".into()], fd);
    let cell = make_read_cell();

    let captured = run_in_a_child_with_a_pipe_on_stderr(|| {
        run_read(&line, &cmdline, &text(&line), &cell).is_ok()
    });
    assert!(captured.is_empty(), "a non-tty source draws no prompt");
}

/// Task #607: the same read on a *tty* source fd does draw the prompt — the
/// pty here is an fd var's clone, pre-fed from its master so the child's read
/// returns at once.
#[test]
fn run_read_prompt_is_drawn_on_a_tty_fd_var() {
    let (_master, slave) = sys::pty::openpty().unwrap();
    let cell = make_read_cell();
    {
        let mut state = cell.borrow_mut().unwrap();
        state.fds.insert(
            c"MYFD".into(),
            crate::state::FdVar {
                fd: slave,
                trace: sys::Trace::boundary(sys::Origin::Shell),
            },
        );
    }
    _master.write(b"answer\n").unwrap();

    let args = vec![
        c"-u".into(),
        c"%MYFD".into(),
        c"-p".into(),
        c"Enter: ".into(),
        c"var1".into(),
    ];
    let line = make_read_line(&["read", "-u", "%MYFD", "-p", "Enter: ", "var1"]);
    let cmdline = make_read_cmdline(&args);

    let captured = run_in_a_child_with_a_pipe_on_stderr(|| {
        run_read(&line, &cmdline, &text(&line), &cell).is_ok()
    });
    assert_eq!(captured, b"Enter: ");
}

/// Task #607: resolving the source fd comes before the prompt write, so a
/// missing fd var answers with its error and no prompt. The report itself never
/// reaches this level (the caller prints it), so an empty stderr is the pin.
#[test]
fn run_read_reports_a_missing_fd_var_before_writing_the_prompt() {
    let cell = make_read_cell();
    let args = vec![
        c"-u".into(),
        c"%MISSING".into(),
        c"-p".into(),
        c"Enter: ".into(),
        c"var1".into(),
    ];
    let line = make_read_line(&["read", "-u", "%MISSING", "-p", "Enter: ", "var1"]);
    let cmdline = make_read_cmdline(&args);

    let captured = run_in_a_child_with_a_pipe_on_stderr(|| {
        run_read(&line, &cmdline, &text(&line), &cell).is_err()
    });
    assert!(captured.is_empty(), "the error precedes the prompt");
}

/// Task #607 (the decision pinned): a fd var with no clone has no fd to test,
/// so it is not a terminal — the same visible answer as the non-tty branch.
#[test]
fn source_is_tty_a_clone_less_fd_var_is_not_a_terminal() {
    let args = vec![c"-u".into(), c"%MYFD".into()];
    assert!(!source_is_tty(&flags_of(&args).source, None).unwrap());
}

/// Task #607: the pair to the pin above — a fd var whose clone is a pty is a
/// terminal, so the prompt is drawn.
#[test]
fn source_is_tty_a_fd_var_clone_on_a_pty_is_a_terminal() {
    let (_master, slave) = sys::pty::openpty().unwrap();
    let args = vec![c"-u".into(), c"%MYFD".into()];
    assert!(source_is_tty(&flags_of(&args).source, Some(&slave)).unwrap());
}

/// Task #623: the setup `run_read_prompt_is_drawn_on_a_tty_fd_var` builds by hand
/// — an fd var on a pty slave, pre-fed from its master so the child's read answers
/// at once — wrapped around the stderr harness. The master outlives the child, and
/// the captured bytes are the prompt alone: the report never reaches this level.
fn run_on_a_pty_fd_var(cell: &ForkCell<ShellState>, body: impl FnOnce() -> bool) -> Vec<u8> {
    let (master, slave) = sys::pty::openpty().unwrap();
    master.write(b"answer\n").unwrap();
    {
        let mut state = cell.borrow_mut().unwrap();
        state.fds.insert(
            c"MYFD".into(),
            crate::state::FdVar {
                fd: slave,
                trace: sys::Trace::boundary(sys::Origin::Shell),
            },
        );
    }
    run_in_a_child_with_a_pipe_on_stderr(body)
}

/// Task #623 (bash 5.3.9 measured 2026-11-20: `P[V] `): the `-p` operand is an
/// ordinary word, and what is drawn is the pipeline's answer, not the word text.
#[test]
fn run_read_draws_the_expanded_operand() {
    let cell = make_read_cell();
    cell.borrow_mut()
        .unwrap()
        .strings
        .insert(c"v".into(), ImportedStr::shell(ShortCStr::from(c"V")));
    let args = vec![
        c"-u".into(),
        c"%MYFD".into(),
        c"-p".into(),
        c"P[$v]".into(),
        c"var1".into(),
    ];
    let cmdline = make_read_cmdline(&args);
    let line = make_read_line(&["read", "-u", "%MYFD", "-p", "P[$v]", "var1"]);

    let captured = run_on_a_pty_fd_var(&cell, || {
        run_read(&line, &cmdline, &text(&line), &cell).is_ok()
    });
    assert_eq!(captured, b"P[V]");
}

/// Task #623 (bash 5.3.9 measured 2026-11-20: the operand `A B` draws `A`): the
/// operand slot takes the **first** field of the expansion — the word is split by
/// the pipeline first. Which name the second field becomes is the
/// expansion-policy task's question, so this pin stops at the prompt.
#[test]
fn run_read_draws_the_first_field_of_a_split_operand() {
    let cell = make_read_cell();
    cell.borrow_mut()
        .unwrap()
        .strings
        .insert(c"v".into(), ImportedStr::shell(ShortCStr::from(c"A B")));
    let args = vec![
        c"-u".into(),
        c"%MYFD".into(),
        c"-p".into(),
        c"$v".into(),
        c"var1".into(),
    ];
    let cmdline = make_read_cmdline(&args);
    let line = make_read_line(&["read", "-u", "%MYFD", "-p", "$v", "var1"]);

    let captured = run_on_a_pty_fd_var(&cell, || {
        run_read(&line, &cmdline, &text(&line), &cell).is_ok()
    });
    assert_eq!(captured, b"A");
}

/// Task #623 (bash 5.3.9 measured 2026-11-20 on `P[$(touch made)]`: the file is
/// made and nothing is drawn): an operand that expands to nothing draws nothing,
/// and the read itself runs on. The assignment is checked by the child, which
/// reports it as its exit status (LESSONS: the child must not panic).
#[test]
fn run_read_draws_nothing_for_an_operand_that_expands_empty() {
    let cell = make_read_cell();
    cell.borrow_mut()
        .unwrap()
        .strings
        .insert(c"v".into(), ImportedStr::shell(ShortCStr::from(c"")));
    let args = vec![
        c"-u".into(),
        c"%MYFD".into(),
        c"-p".into(),
        c"$v".into(),
        c"var1".into(),
    ];
    let cmdline = make_read_cmdline(&args);
    let line = make_read_line(&["read", "-u", "%MYFD", "-p", "$v", "var1"]);

    let captured = run_on_a_pty_fd_var(&cell, || {
        let read_ran = run_read(&line, &cmdline, &text(&line), &cell).is_ok();
        let state = cell.borrow().unwrap();
        read_ran
            && state
                .strings
                .get::<ShortCStr>(&c"var1".into())
                .map(|v| &v.value)
                == Some(&c"answer".into())
    });
    assert!(captured.is_empty(), "nothing to draw: {captured:?}");
}

/// Task #623 (bash 5.3.9 measured 2026-11-20: nothing): with no `-p`, a terminal
/// source draws no prompt — the word pipeline serves the operand slot, and here
/// there is no operand to serve.
#[test]
fn run_read_draws_nothing_without_a_prompt_flag() {
    let cell = make_read_cell();
    let args = vec![c"-u".into(), c"%MYFD".into(), c"var1".into()];
    let cmdline = make_read_cmdline(&args);
    let line = make_read_line(&["read", "-u", "%MYFD", "var1"]);

    let captured = run_on_a_pty_fd_var(&cell, || {
        run_read(&line, &cmdline, &text(&line), &cell).is_ok()
    });
    assert!(captured.is_empty(), "no `-p`, no prompt: {captured:?}");
}

/// Task #623 (bash 5.3.9 measured 2026-11-20: `nope: unbound variable`, and the
/// builtin does not run): the operand's expansion failing is the answer, before
/// any prompt byte and before any assignment. The report itself is the caller's,
/// so an empty stderr is the pin; the child checks that nothing was assigned.
#[test]
fn run_read_reports_an_unbound_operand_and_runs_nothing() {
    let cell = make_read_cell();
    cell.borrow_mut().unwrap().options |= crate::options::NOUNSET;
    let args = vec![
        c"-u".into(),
        c"%MYFD".into(),
        c"-p".into(),
        c"P[$nope]".into(),
        c"var1".into(),
    ];
    let cmdline = make_read_cmdline(&args);
    let line = make_read_line(&["read", "-u", "%MYFD", "-p", "P[$nope]", "var1"]);

    let captured = run_on_a_pty_fd_var(&cell, || {
        let failed = run_read(&line, &cmdline, &text(&line), &cell).is_err();
        let state = cell.borrow().unwrap();
        failed && state.strings.get::<ShortCStr>(&c"var1".into()).is_none()
    });
    assert!(
        captured.is_empty(),
        "the report is the caller's: {captured:?}"
    );
}

/// Task #623 (bash 5.3.9 measured 2026-11-20 on `"P[$v]*"`: `P[V]* `): a quoted
/// operand still expands — quoting protects the word from `IFS` splitting and
/// pathname expansion (the no-glob half is pinned end to end in `tests/read.rs`),
/// never from the expansion arms.
#[test]
fn run_read_expands_a_quoted_operand_and_keeps_its_glob_char() {
    let cell = make_read_cell();
    cell.borrow_mut()
        .unwrap()
        .strings
        .insert(c"v".into(), ImportedStr::shell(ShortCStr::from(c"V")));
    let args = vec![
        c"-u".into(),
        c"%MYFD".into(),
        c"-p".into(),
        c"P[$v]*".into(),
        c"var1".into(),
    ];
    let mut cmdline = make_read_cmdline(&args);
    let quoted = vec![MaskBit::from_quoted(true); 6];
    cmdline.args_mask = vec![vec![], vec![], vec![], quoted, vec![]];
    let line = make_read_line(&["read", "-u", "%MYFD", "-p", "P[$v]*", "var1"]);

    let captured = run_on_a_pty_fd_var(&cell, || {
        run_read(&line, &cmdline, &text(&line), &cell).is_ok()
    });
    assert_eq!(captured, b"P[V]*");
}

#[test]
fn run_read_with_n_max_bytes() {
    let (read_end, write_end) = sys::pipe::pipe2(0).unwrap();
    let data = b"hello world\n";
    write_end.write(data).unwrap();
    drop(write_end);

    let exported = read_end.export().unwrap();
    let fd = exported.as_raw();
    let line = make_read_u_line(&[c"-n".into(), c"3".into(), c"var1".into()], fd);
    let cmdline = make_read_u_cmdline(&[c"-n".into(), c"3".into(), c"var1".into()], fd);
    let cell = make_read_cell();

    let result = run_read(&line, &cmdline, &text(&line), &cell);
    assert!(result.is_ok());
    assert!(result.is_ok());

    let state = cell.borrow().unwrap();
    assert_eq!(
        state
            .strings
            .get::<ShortCStr>(&c"var1".into())
            .map(|v| &v.value),
        Some(&c"hel".into())
    );
}

#[test]
fn run_read_with_u_fdvar() {
    let (read_end, write_end) = sys::pipe::pipe2(0).unwrap();
    let data = b"from var\n";
    write_end.write(data).unwrap();
    drop(write_end);

    let cell = make_read_cell();
    {
        let mut state = cell.borrow_mut().unwrap();
        state.fds.insert(
            c"MYFD".into(),
            crate::state::FdVar {
                fd: read_end,
                trace: sys::Trace::boundary(sys::Origin::Shell),
            },
        );
    }

    let line = make_read_line(&["read", "-u", "%MYFD", "var1"]);
    let cmdline = make_read_cmdline(&[c"-u".into(), c"%MYFD".into(), c"var1".into()]);
    let result = run_read(&line, &cmdline, &text(&line), &cell);
    assert!(result.is_ok());
    assert!(result.is_ok());

    let state = cell.borrow().unwrap();
    assert_eq!(
        state
            .strings
            .get::<ShortCStr>(&c"var1".into())
            .map(|v| &v.value),
        Some(&c"from var".into())
    );
}

#[test]
fn run_read_with_u_fdvar_not_found() {
    let line = make_read_line(&["read", "-u", "%NONEXISTENT", "var1"]);
    let cmdline = make_read_cmdline(&[c"-u".into(), c"%NONEXISTENT".into(), c"var1".into()]);
    let cell = make_read_cell();
    let result = run_read(&line, &cmdline, &text(&line), &cell);
    assert!(result.is_err());
    let report = result.unwrap_err();
    assert!(matches!(report.current_context(), CmdError::Read));
}

#[test]
fn run_read_nul_byte_error() {
    let (read_end, write_end) = sys::pipe::pipe2(0).unwrap();
    let data = b"a\0b\n";
    write_end.write(data).unwrap();
    drop(write_end);

    let exported = read_end.export().unwrap();
    let fd = exported.as_raw();
    let line = make_read_u_line(&[c"var1".into()], fd);
    let cmdline = make_read_u_cmdline(&[c"var1".into()], fd);
    let cell = make_read_cell();

    let result = run_read(&line, &cmdline, &text(&line), &cell);
    assert!(result.is_err());
    let report = result.unwrap_err();
    assert!(matches!(report.current_context(), CmdError::Read));
}

#[test]
fn run_read_multiple_targets() {
    let (read_end, write_end) = sys::pipe::pipe2(0).unwrap();
    let data = b"a b c\n";
    write_end.write(data).unwrap();
    drop(write_end);

    let exported = read_end.export().unwrap();
    let fd = exported.as_raw();
    let line = make_read_u_line(&[c"x".into(), c"y".into(), c"z".into()], fd);
    let cmdline = make_read_u_cmdline(&[c"x".into(), c"y".into(), c"z".into()], fd);
    let cell = make_read_cell();

    let result = run_read(&line, &cmdline, &text(&line), &cell);
    assert!(result.is_ok());
    assert!(result.is_ok());

    let state = cell.borrow().unwrap();
    assert_eq!(
        state
            .strings
            .get::<ShortCStr>(&c"x".into())
            .map(|v| &v.value),
        Some(&c"a".into())
    );
    assert_eq!(
        state
            .strings
            .get::<ShortCStr>(&c"y".into())
            .map(|v| &v.value),
        Some(&c"b".into())
    );
    assert_eq!(
        state
            .strings
            .get::<ShortCStr>(&c"z".into())
            .map(|v| &v.value),
        Some(&c"c".into())
    );
}

#[test]
fn run_read_fewer_fields_than_targets() {
    let (read_end, write_end) = sys::pipe::pipe2(0).unwrap();
    let data = b"only_one\n";
    write_end.write(data).unwrap();
    drop(write_end);

    let exported = read_end.export().unwrap();
    let fd = exported.as_raw();
    let line = make_read_u_line(&[c"x".into(), c"y".into(), c"z".into()], fd);
    let cmdline = make_read_u_cmdline(&[c"x".into(), c"y".into(), c"z".into()], fd);
    let cell = make_read_cell();

    let result = run_read(&line, &cmdline, &text(&line), &cell);
    assert!(result.is_ok());
    assert!(result.is_ok());

    let state = cell.borrow().unwrap();
    assert_eq!(
        state
            .strings
            .get::<ShortCStr>(&c"x".into())
            .map(|v| &v.value),
        Some(&c"only_one".into())
    );
    assert_eq!(
        state
            .strings
            .get::<ShortCStr>(&c"y".into())
            .map(|v| &v.value),
        Some(&ShortCStr::new())
    );
    assert_eq!(
        state
            .strings
            .get::<ShortCStr>(&c"z".into())
            .map(|v| &v.value),
        Some(&ShortCStr::new())
    );
}

#[test]
fn run_read_more_fields_than_targets() {
    let (read_end, write_end) = sys::pipe::pipe2(0).unwrap();
    let data = b"a b c d\n";
    write_end.write(data).unwrap();
    drop(write_end);

    let exported = read_end.export().unwrap();
    let fd = exported.as_raw();
    let line = make_read_u_line(&[c"x".into()], fd);
    let cmdline = make_read_u_cmdline(&[c"x".into()], fd);
    let cell = make_read_cell();

    let result = run_read(&line, &cmdline, &text(&line), &cell);
    assert!(result.is_ok());
    assert!(result.is_ok());

    let state = cell.borrow().unwrap();
    assert_eq!(
        state
            .strings
            .get::<ShortCStr>(&c"x".into())
            .map(|v| &v.value),
        Some(&c"a b c d".into())
    );
}

#[test]
fn run_read_status_0_on_success() {
    let (read_end, write_end) = sys::pipe::pipe2(0).unwrap();
    let data = b"hello\n";
    write_end.write(data).unwrap();
    drop(write_end);

    let exported = read_end.export().unwrap();
    let fd = exported.as_raw();
    let line = make_read_u_line(&[c"var1".into()], fd);
    let cmdline = make_read_u_cmdline(&[c"var1".into()], fd);
    let cell = make_read_cell();

    let result = run_read(&line, &cmdline, &text(&line), &cell);
    assert!(result.is_ok());
    assert!(result.is_ok());

    let state = cell.borrow().unwrap();
    assert!(matches!(state.last_status, WaitStatus::Exited(0)));
}

#[test]
fn run_read_strip_prefix_dollar() {
    let (read_end, write_end) = sys::pipe::pipe2(0).unwrap();
    let data = b"value\n";
    write_end.write(data).unwrap();
    drop(write_end);

    let exported = read_end.export().unwrap();
    let fd = exported.as_raw();
    // Task #632 R1: the words expand, so the literal-`$` target is the spelling
    // the tokenizer stores — a single-quoted word in the double-quote escape
    // form (`\$MYVAR`) — and the name rule judges the name the write would use
    // (`assign.rs`'s strip).
    let word = ShortCStr::from(c"\\$MYVAR");
    let len = word.as_bytes().unwrap().len();
    let one = core::slice::from_ref(&word);
    let line = make_read_u_line(one, fd);
    let mut cmdline = make_read_u_cmdline(one, fd);
    if let Some(mask) = cmdline.args_mask.get_mut(2) {
        mask.push(crate::mask::MaskBit::QuotedStart);
        mask.resize(len, crate::mask::MaskBit::Quoted);
    }
    let cell = make_read_cell();

    let result = run_read(&line, &cmdline, &text(&line), &cell);
    assert!(result.is_ok());

    let state = cell.borrow().unwrap();
    assert_eq!(
        state
            .strings
            .get::<ShortCStr>(&c"MYVAR".into())
            .map(|v| &v.value),
        Some(&c"value".into())
    );
}

#[test]
fn run_read_empty_data_eof() {
    let (read_end, write_end) = sys::pipe::pipe2(0).unwrap();
    drop(write_end);

    let exported = read_end.export().unwrap();
    let fd = exported.as_raw();
    let line = make_read_u_line(&[c"var1".into()], fd);
    let cmdline = make_read_u_cmdline(&[c"var1".into()], fd);
    let cell = make_read_cell();

    let result = run_read(&line, &cmdline, &text(&line), &cell);
    assert!(result.is_ok());
    assert!(result.is_ok());

    let state = cell.borrow().unwrap();
    assert!(matches!(state.last_status, WaitStatus::Exited(1)));
    assert!(
        !state
            .strings
            .contains_key::<sys::ShortCStr>(&c"var1".into())
    );
}

#[test]
fn run_read_newline_stops_reading() {
    let (read_end, write_end) = sys::pipe::pipe2(0).unwrap();
    let data = b"first\nsecond\n";
    write_end.write(data).unwrap();
    drop(write_end);

    let exported = read_end.export().unwrap();
    let fd = exported.as_raw();
    let line = make_read_u_line(&[c"var1".into()], fd);
    let cmdline = make_read_u_cmdline(&[c"var1".into()], fd);
    let cell = make_read_cell();

    let result = run_read(&line, &cmdline, &text(&line), &cell);
    assert!(result.is_ok());
    assert!(result.is_ok());

    let state = cell.borrow().unwrap();
    assert_eq!(
        state
            .strings
            .get::<ShortCStr>(&c"var1".into())
            .map(|v| &v.value),
        Some(&c"first".into())
    );
}

#[test]
fn run_read_default_backslash_processing() {
    let (read_end, write_end) = sys::pipe::pipe2(0).unwrap();
    write_end.write(b"a\\nb\n").unwrap();
    drop(write_end);

    let exported = read_end.export().unwrap();
    let fd = exported.as_raw();
    let line = make_read_u_line(&[c"var1".into()], fd);
    let cmdline = make_read_u_cmdline(&[c"var1".into()], fd);
    let cell = make_read_cell();

    let result = run_read(&line, &cmdline, &text(&line), &cell);
    assert!(result.is_ok());
    assert!(result.is_ok());

    let state = cell.borrow().unwrap();
    assert_eq!(
        state
            .strings
            .get::<ShortCStr>(&c"var1".into())
            .map(|v| &v.value),
        Some(&c"anb".into())
    );
    assert!(matches!(state.last_status, WaitStatus::Exited(0)));
}

#[test]
fn run_read_r_keeps_backslash_literal() {
    let (read_end, write_end) = sys::pipe::pipe2(0).unwrap();
    write_end.write(b"a\\nb\n").unwrap();
    drop(write_end);

    let exported = read_end.export().unwrap();
    let fd = exported.as_raw();
    let args = vec![c"-r".into(), c"var1".into()];
    let line = make_read_u_line(&args, fd);
    let cmdline = make_read_u_cmdline(&args, fd);
    let cell = make_read_cell();

    let result = run_read(&line, &cmdline, &text(&line), &cell);
    assert!(result.is_ok());
    assert!(result.is_ok());

    let state = cell.borrow().unwrap();
    assert_eq!(
        state
            .strings
            .get::<ShortCStr>(&c"var1".into())
            .map(|v| &v.value),
        Some(&c"a\\nb".into())
    );
}

#[test]
fn run_read_empty_delim_reads_to_eof() {
    let (read_end, write_end) = sys::pipe::pipe2(0).unwrap();
    write_end.write(b"a:b:c").unwrap();
    drop(write_end);

    let exported = read_end.export().unwrap();
    let fd = exported.as_raw();
    let args = vec![c"-d".into(), c"".into(), c"var1".into()];
    let line = make_read_u_line(&args, fd);
    let cmdline = make_read_u_cmdline(&args, fd);
    let cell = make_read_cell();

    let result = run_read(&line, &cmdline, &text(&line), &cell);
    assert!(result.is_ok());
    assert!(result.is_ok());

    let state = cell.borrow().unwrap();
    assert_eq!(
        state
            .strings
            .get::<ShortCStr>(&c"var1".into())
            .map(|v| &v.value),
        Some(&c"a:b:c".into())
    );
    // bash: EOF is a failure even for `-d ''` → status 1, data kept.
    assert!(matches!(state.last_status, WaitStatus::Exited(1)));
}

#[test]
fn run_read_colon_delimiter() {
    let (read_end, write_end) = sys::pipe::pipe2(0).unwrap();
    write_end.write(b"a:b:c\n").unwrap();
    drop(write_end);

    let exported = read_end.export().unwrap();
    let fd = exported.as_raw();
    let args = vec![c"-d".into(), c":".into(), c"var1".into()];
    let line = make_read_u_line(&args, fd);
    let cmdline = make_read_u_cmdline(&args, fd);
    let cell = make_read_cell();

    let result = run_read(&line, &cmdline, &text(&line), &cell);
    assert!(result.is_ok());
    assert!(result.is_ok());

    let state = cell.borrow().unwrap();
    assert_eq!(
        state
            .strings
            .get::<ShortCStr>(&c"var1".into())
            .map(|v| &v.value),
        Some(&c"a".into())
    );
    assert!(matches!(state.last_status, WaitStatus::Exited(0)));
}

#[test]
fn run_read_timeout_zero_no_data_status_1_unset() {
    let (read_end, write_end) = sys::pipe::pipe2(0).unwrap();
    // Keep the write end open: no data, no EOF.
    let exported = read_end.export().unwrap();
    let fd = exported.as_raw();
    let args = vec![c"-t".into(), c"0".into(), c"var1".into()];
    let line = make_read_u_line(&args, fd);
    let cmdline = make_read_u_cmdline(&args, fd);
    let cell = make_read_cell();

    let result = run_read(&line, &cmdline, &text(&line), &cell);
    assert!(result.is_ok());
    assert!(result.is_ok());

    let state = cell.borrow().unwrap();
    assert!(matches!(state.last_status, WaitStatus::Exited(1)));
    assert!(
        !state
            .strings
            .contains_key::<sys::ShortCStr>(&c"var1".into())
    );
    drop(write_end);
}

#[test]
fn run_read_timeout_zero_data_ready_status_0() {
    let (read_end, write_end) = sys::pipe::pipe2(0).unwrap();
    write_end.write(b"hi\n").unwrap();
    drop(write_end);

    let exported = read_end.export().unwrap();
    let fd = exported.as_raw();
    let args = vec![c"-t".into(), c"0".into(), c"var1".into()];
    let line = make_read_u_line(&args, fd);
    let cmdline = make_read_u_cmdline(&args, fd);
    let cell = make_read_cell();

    let result = run_read(&line, &cmdline, &text(&line), &cell);
    assert!(result.is_ok());
    assert!(result.is_ok());

    let state = cell.borrow().unwrap();
    assert_eq!(
        state
            .strings
            .get::<ShortCStr>(&c"var1".into())
            .map(|v| &v.value),
        Some(&c"hi".into())
    );
    assert!(matches!(state.last_status, WaitStatus::Exited(0)));
}

#[test]
fn run_read_n_zero_empty_vars_status_0() {
    let (read_end, write_end) = sys::pipe::pipe2(0).unwrap();
    write_end.write(b"hello\n").unwrap();
    drop(write_end);

    let exported = read_end.export().unwrap();
    let fd = exported.as_raw();
    let args = vec![c"-n".into(), c"0".into(), c"var1".into()];
    let line = make_read_u_line(&args, fd);
    let cmdline = make_read_u_cmdline(&args, fd);
    let cell = make_read_cell();

    let result = run_read(&line, &cmdline, &text(&line), &cell);
    assert!(result.is_ok());
    assert!(result.is_ok());

    let state = cell.borrow().unwrap();
    assert_eq!(
        state
            .strings
            .get::<ShortCStr>(&c"var1".into())
            .map(|v| &v.value),
        Some(&ShortCStr::new())
    );
    assert!(matches!(state.last_status, WaitStatus::Exited(0)));
}

// ---- task #609: the tail of a chunk feeds the next read on the same source ----

// bash keeps the bytes one `read(2)` chunk carried past the end of the line and
// answers them to the next read on that source; every expectation below is bash
// 5.3.9 measured (the task's table). The pipes are pre-written in one write of at
// most 4 KiB — no forked writer needed, no deadlock (LESSONS "Pre-writing more
// than 4 KiB into a fresh pipe can deadlock…").

/// The args of `read -u <number> <target>`, the shape whose buffer key is the fd
/// number as the script spelled it.
fn u_args(number: i32, target: ShortCStr) -> Vec<ShortCStr> {
    vec![c"-u".into(), fd_arg(number), target]
}

/// The fd number as the script would spell it — the buffer key of the fd path.
fn fd_arg(number: i32) -> ShortCStr {
    ShortCStr::from_vec(number.to_string().into_bytes()).unwrap()
}

/// The args of `read -u <var> <target>`, the var spelled as the script spells it
/// (`%NAME`) — the shape whose buffer key is the var's name, because its
/// descriptor is cloned per call.
fn var_args(var: &'static core::ffi::CStr, target: &ShortCStr) -> Vec<ShortCStr> {
    vec![c"-u".into(), var.into(), target.clone()]
}

/// Puts `fd` in the state as the fd var `%name`, the way `builtin accept` does: a
/// test in the safe crate cannot close a raw fd, so reassigning a source is done
/// by replacing the var (the same move as `unset %f` followed by number reuse).
fn put_fd_var(cell: &ForkCell<ShellState>, name: &'static core::ffi::CStr, fd: sys::LocalFd) {
    let mut state = cell.borrow_mut().unwrap();
    state.fds.insert(
        name.into(),
        crate::state::FdVar {
            fd,
            trace: sys::Trace::boundary(sys::Origin::Shell),
        },
    );
}

/// Runs one `read` through `cell` and returns the target's answer and the status
/// the shell recorded: after task #609 the buffer that serves a second read lives
/// in that state, so both halves of the answer come from there.
fn read_on(
    cell: &ForkCell<ShellState>,
    args: &[ShortCStr],
    target: &ShortCStr,
) -> (ShortCStr, i32) {
    let words: Vec<&str> = core::iter::once("read")
        .chain(
            args.iter()
                .map(|arg| core::str::from_utf8(arg.as_bytes().unwrap()).unwrap()),
        )
        .collect();
    let line = make_read_line(&words);
    run_read(&line, &make_read_cmdline(args), &text(&line), cell).unwrap();
    let state = cell.borrow().unwrap();
    let value = state
        .strings
        .get::<ShortCStr>(target)
        .map(|v| v.value.clone())
        .unwrap_or_default();
    (value, state.last_status.exit_code())
}

/// Two plain reads on one pipe: the first takes the chunk and keeps its tail, the
/// second completes its line from the buffer alone — no syscall behind it, exactly
/// what bash does with bytes already in its buffer. The third finds the buffer
/// empty and learns EOF from the read that follows: bash answers the EOF status
/// with an empty variable (measured `x=a y=b z= rc=1`).
#[test]
fn two_reads_on_one_pipe_answer_the_buffered_tail() {
    let (read_end, write_end) = sys::pipe::pipe2(0).unwrap();
    write_end.write(b"a\nb\n").unwrap();
    drop(write_end);

    let exported = read_end.export().unwrap();
    let fd = exported.as_raw();
    let cell = make_read_cell();

    assert_eq!(
        read_on(&cell, &u_args(fd, c"v1".into()), &c"v1".into()),
        (c"a".into(), 0)
    );
    assert_eq!(
        read_on(&cell, &u_args(fd, c"v2".into()), &c"v2".into()),
        (c"b".into(), 0)
    );
    assert_eq!(
        read_on(&cell, &u_args(fd, c"v3".into()), &c"v3".into()),
        (ShortCStr::new(), 1)
    );
}

/// The `-n` cap is a stop reason like the delimiter: the bytes past the cap belong
/// to the next read (bash: `x=ab`, then `y=cdef`).
#[test]
fn a_capped_read_leaves_the_rest_of_the_chunk_for_the_next_one() {
    let (read_end, write_end) = sys::pipe::pipe2(0).unwrap();
    write_end.write(b"abcdef\n").unwrap();
    drop(write_end);

    let exported = read_end.export().unwrap();
    let fd = exported.as_raw();
    let cell = make_read_cell();

    let cap = vec![
        c"-u".into(),
        fd_arg(fd),
        c"-n".into(),
        c"2".into(),
        c"v1".into(),
    ];
    assert_eq!(read_on(&cell, &cap, &c"v1".into()), (c"ab".into(), 0));
    assert_eq!(
        read_on(&cell, &u_args(fd, c"v2".into()), &c"v2".into()),
        (c"cdef".into(), 0)
    );
}

/// A `-d` delimiter is the third stop reason (bash: `x=a`, then `y=b`).
#[test]
fn a_delimited_read_leaves_the_rest_of_the_chunk_for_the_next_one() {
    let (read_end, write_end) = sys::pipe::pipe2(0).unwrap();
    write_end.write(b"a:b:c\n").unwrap();
    drop(write_end);

    let exported = read_end.export().unwrap();
    let fd = exported.as_raw();
    let cell = make_read_cell();

    let first = vec![
        c"-u".into(),
        fd_arg(fd),
        c"-d".into(),
        c":".into(),
        c"v1".into(),
    ];
    let second = vec![
        c"-u".into(),
        fd_arg(fd),
        c"-d".into(),
        c":".into(),
        c"v2".into(),
    ];
    assert_eq!(read_on(&cell, &first, &c"v1".into()), (c"a".into(), 0));
    assert_eq!(read_on(&cell, &second, &c"v2".into()), (c"b".into(), 0));
}

/// The fd var's buffer is keyed by the var's **name**, because `run_read` clones
/// the var's descriptor per call and the clone is a fresh number each time — here
/// a clone held by the test guarantees the two reads clone to different numbers,
/// and both lines still arrive.
#[test]
fn two_reads_through_an_fd_var_answer_the_buffered_tail() {
    let (read_end, write_end) = sys::pipe::pipe2(0).unwrap();
    write_end.write(b"one\ntwo\n").unwrap();
    drop(write_end);

    let cell = make_read_cell();
    put_fd_var(&cell, c"MYFD", read_end);
    // Held here so each read's clone lands on a different fd number.
    let _kept = {
        let state = cell.borrow().unwrap();
        state
            .fds
            .get::<ShortCStr>(&c"MYFD".into())
            .unwrap()
            .fd
            .try_clone()
            .unwrap()
    };

    let first = var_args(c"%MYFD", &c"v1".into());
    let second = var_args(c"%MYFD", &c"v2".into());
    assert_eq!(read_on(&cell, &first, &c"v1".into()), (c"one".into(), 0));
    assert_eq!(read_on(&cell, &second, &c"v2".into()), (c"two".into(), 0));
}

/// Buffered data short-circuits the `-t` poll: the bytes are already in hand and
/// bash answers them. Deterministic — the kernel buffer is empty (the write end is
/// still open), so a poll would time out and answer status 1 instead.
#[test]
fn buffered_data_answers_before_the_timeout_poll() {
    let (read_end, write_end) = sys::pipe::pipe2(0).unwrap();
    write_end.write(b"a\nb\n").unwrap();

    let exported = read_end.export().unwrap();
    let fd = exported.as_raw();
    let cell = make_read_cell();

    assert_eq!(
        read_on(&cell, &u_args(fd, c"v1".into()), &c"v1".into()),
        (c"a".into(), 0)
    );
    let timed = vec![
        c"-u".into(),
        fd_arg(fd),
        c"-t".into(),
        c"1".into(),
        c"v2".into(),
    ];
    assert_eq!(read_on(&cell, &timed, &c"v2".into()), (c"b".into(), 0));
    drop(write_end);
}

/// A reassigned source loses a stale buffer: the buffer key is stable (the fd var's
/// name), the descriptor behind it is not. bash answers the new source's first line,
/// and so must fdshell — the read after a reassignment behaves exactly as it did
/// before buffers existed. The e2E twin of this pin reassigns stdin with `exec <`.
#[test]
fn a_reassigned_source_loses_a_stale_buffer() {
    let (first_r, first_w) = sys::pipe::pipe2(0).unwrap();
    first_w.write(b"a\nb\n").unwrap();
    drop(first_w);

    let cell = make_read_cell();
    put_fd_var(&cell, c"MYFD", first_r);
    assert_eq!(
        read_on(&cell, &var_args(c"%MYFD", &c"v1".into()), &c"v1".into()),
        (c"a".into(), 0)
    );

    let (second_r, second_w) = sys::pipe::pipe2(0).unwrap();
    second_w.write(b"B\n").unwrap();
    drop(second_w);
    put_fd_var(&cell, c"MYFD", second_r);
    assert_eq!(
        read_on(&cell, &var_args(c"%MYFD", &c"v2".into()), &c"v2".into()),
        (c"B".into(), 0)
    );
}

/// The stdin twin of `stdin_read_line` for rows that do more than one read on one
/// source: the child does `reads` reads sharing one putback buffer (the fork
/// inherits it, as bash's subshell inherits its parent's buffers) and reports each
/// answer as `data`, a status byte, and a `0xFF` separator on the result pipe. The
/// child must `sys::exit` and must not panic (LESSONS), so every assertion lives in
/// the parent.
fn stdin_reads(data: &[u8], flags: &ReadFlags, reads: usize) -> Vec<(Vec<u8>, LineEnd)> {
    let (res_r, res_w) = sys::pipe::pipe2(0).unwrap();
    let (data_r, data_w) = sys::pipe::pipe2(0).unwrap();
    data_w.write(data).unwrap();
    drop(data_w);

    match sys::fork_pidfd::fork_pidfd().unwrap().1 {
        None => {
            data_r.export_to(0).unwrap();
            drop(data_r);
            let mut pending = Vec::new();
            for _ in 0..reads {
                let (buf, end) = match read_line(&SourceFd::Stdin, None, flags, &mut pending) {
                    Ok(v) => v,
                    Err(_) => sys::exit(3),
                };
                let code = match end {
                    LineEnd::Delim => 0u8,
                    LineEnd::Eof => 1,
                    LineEnd::Timeout => 2,
                };
                res_w.write(&buf).unwrap();
                res_w.write(&[code]).unwrap();
                res_w.write(&[0xFF]).unwrap();
            }
            drop(res_w);
            sys::exit(0);
        }
        Some(pidfd) => {
            drop(res_w);
            let mut all = Vec::new();
            let mut chunk = [0u8; 4096];
            loop {
                let n = res_r.read(&mut chunk).unwrap();
                if n == 0 {
                    break;
                }
                if let Some(part) = chunk.get(..n) {
                    all.extend_from_slice(part);
                }
            }
            match pidfd.wait_pidfd().unwrap() {
                WaitStatus::Exited(0) => {}
                other => panic!("child failed: {}", other.exit_code()),
            }
            parse_status_records(&all)
        }
    }
}

/// Reads the `data`, `status`, separator records [`stdin_reads`] writes.
fn parse_status_records(all: &[u8]) -> Vec<(Vec<u8>, LineEnd)> {
    all.split(|byte| *byte == 0xFF)
        .filter_map(|record| record.split_last().map(|(code, data)| (data, code)))
        .map(|(data, code)| {
            let end = match code {
                0 => LineEnd::Delim,
                1 => LineEnd::Eof,
                _ => LineEnd::Timeout,
            };
            (data.to_vec(), end)
        })
        .collect()
}

/// Task #609 on the stdin path: the first read takes the whole chunk and keeps its
/// tail, so the second answers the second line from the buffer, and the third —
/// with the buffer drained — reports the EOF status. bash 5.3.9 measured:
/// `printf 'a\nb\n' | bash -c 'read x; read y; read z; …'` gives `a`, `b`, empty
/// at status 1.
#[test]
fn stdin_two_reads_share_the_buffer_and_the_third_reports_eof() {
    let answers = stdin_reads(b"a\nb\n", &make_flags(None, false, None, None), 3);
    let mut answers = answers.iter();
    assert_eq!(answers.next().unwrap(), &(b"a".to_vec(), LineEnd::Delim));
    assert_eq!(answers.next().unwrap(), &(b"b".to_vec(), LineEnd::Delim));
    assert_eq!(answers.next().unwrap(), &(Vec::new(), LineEnd::Eof));
}

// ---- task #610: a nameless `read` fills REPLY with the raw line ----

// bash's extension over POSIX's ≥1-name rule, verified against bash 5.3.9 on
// this machine (the task's table). The value is the line as the reader produced
// it — after backslash processing, delimiter removal and the `-n`/`-d` stop —
// with no edge trim and no field splitting; an explicit `read REPLY` is an
// ordinary target and *is* trimmed, the row that keeps the two apart.

/// The args of a nameless `read` (only the flags, no targets).
fn no_target_args(flags: &[&'static core::ffi::CStr]) -> Vec<ShortCStr> {
    flags.iter().map(|flag| (*flag).into()).collect()
}

#[test]
fn run_read_no_targets_assigns_the_raw_line_to_reply() {
    let (read_end, write_end) = sys::pipe::pipe2(0).unwrap();
    write_end.write(b"  a  b  \n").unwrap();
    drop(write_end);

    let exported = read_end.export().unwrap();
    let fd = exported.as_raw();
    let args = no_target_args(&[]);
    let line = make_read_u_line(&args, fd);
    let cmdline = make_read_u_cmdline(&args, fd);
    let cell = make_read_cell();

    let result = run_read(&line, &cmdline, &text(&line), &cell);
    assert!(result.is_ok());
    assert!(result.is_ok());

    // The whole stored row — value *and* trace — pinned to the trace a named
    // target gets from the same source.
    let origin = sys::Origin::Read(ShortCStr::from_vec(fd.to_string().into_bytes()).unwrap());
    let expected = sys::ImportedStr::new(
        ShortCStr::from_vec(b"  a  b  ".to_vec()).unwrap(),
        sys::Trace::at(sys::Position::new(1, 1), origin),
    );
    let state = cell.borrow().unwrap();
    assert_eq!(
        state.strings.get::<ShortCStr>(&c"REPLY".into()),
        Some(&expected)
    );
    assert!(matches!(state.last_status, WaitStatus::Exited(0)));
}

#[test]
fn run_read_no_targets_at_eof_assigns_empty_reply() {
    let (read_end, write_end) = sys::pipe::pipe2(0).unwrap();
    drop(write_end);

    let exported = read_end.export().unwrap();
    let fd = exported.as_raw();
    let args = no_target_args(&[]);
    let line = make_read_u_line(&args, fd);
    let cmdline = make_read_u_cmdline(&args, fd);
    let cell = make_read_cell();

    let result = run_read(&line, &cmdline, &text(&line), &cell);
    assert!(result.is_ok());
    assert!(result.is_ok());

    // The counterpart of `run_read_empty_data_eof` (named: absent): bash
    // *assigns* its REPLY target at EOF — present, empty, status 1. The pair
    // is what kills the kind-branch mutants.
    let state = cell.borrow().unwrap();
    assert_eq!(
        state
            .strings
            .get::<ShortCStr>(&c"REPLY".into())
            .map(|v| &v.value),
        Some(&ShortCStr::new())
    );
    assert!(matches!(state.last_status, WaitStatus::Exited(1)));
}

#[test]
fn run_read_no_targets_timeout_leaves_reply_untouched() {
    let (read_end, write_end) = sys::pipe::pipe2(0).unwrap();
    // Keep the write end open: no data, no EOF.
    let exported = read_end.export().unwrap();
    let fd = exported.as_raw();
    let args = no_target_args(&[c"-t", c"0"]);
    let line = make_read_u_line(&args, fd);
    let cmdline = make_read_u_cmdline(&args, fd);
    let cell = make_read_cell();

    let result = run_read(&line, &cmdline, &text(&line), &cell);
    assert!(result.is_ok());
    assert!(result.is_ok());

    // bash 5.3.9 measured (the task's table): a timeout assigns nothing, for
    // either kind — the row that keeps the EOF rule from collapsing into it.
    let state = cell.borrow().unwrap();
    assert!(matches!(state.last_status, WaitStatus::Exited(1)));
    assert!(
        !state
            .strings
            .contains_key::<sys::ShortCStr>(&c"REPLY".into())
    );
    drop(write_end);
}

#[test]
fn run_read_no_targets_newline_only_assigns_empty_reply() {
    let (read_end, write_end) = sys::pipe::pipe2(0).unwrap();
    write_end.write(b"\n").unwrap();
    drop(write_end);

    let exported = read_end.export().unwrap();
    let fd = exported.as_raw();
    let args = no_target_args(&[]);
    let line = make_read_u_line(&args, fd);
    let cmdline = make_read_u_cmdline(&args, fd);
    let cell = make_read_cell();

    let result = run_read(&line, &cmdline, &text(&line), &cell);
    assert!(result.is_ok());
    assert!(result.is_ok());

    let state = cell.borrow().unwrap();
    assert_eq!(
        state
            .strings
            .get::<ShortCStr>(&c"REPLY".into())
            .map(|v| &v.value),
        Some(&ShortCStr::new())
    );
    assert!(matches!(state.last_status, WaitStatus::Exited(0)));
}

#[test]
fn run_read_no_targets_n_cap_stops_at_two_bytes() {
    let (read_end, write_end) = sys::pipe::pipe2(0).unwrap();
    write_end.write(b"abcdef\n").unwrap();
    drop(write_end);

    let exported = read_end.export().unwrap();
    let fd = exported.as_raw();
    let args = no_target_args(&[c"-n", c"2"]);
    let line = make_read_u_line(&args, fd);
    let cmdline = make_read_u_cmdline(&args, fd);
    let cell = make_read_cell();

    let result = run_read(&line, &cmdline, &text(&line), &cell);
    assert!(result.is_ok());
    assert!(result.is_ok());

    let state = cell.borrow().unwrap();
    assert_eq!(
        state
            .strings
            .get::<ShortCStr>(&c"REPLY".into())
            .map(|v| &v.value),
        Some(&c"ab".into())
    );
    assert!(matches!(state.last_status, WaitStatus::Exited(0)));
}

#[test]
fn run_read_no_targets_colon_delimiter() {
    let (read_end, write_end) = sys::pipe::pipe2(0).unwrap();
    write_end.write(b"ab:cd\n").unwrap();
    drop(write_end);

    let exported = read_end.export().unwrap();
    let fd = exported.as_raw();
    let args = no_target_args(&[c"-d", c":"]);
    let line = make_read_u_line(&args, fd);
    let cmdline = make_read_u_cmdline(&args, fd);
    let cell = make_read_cell();

    let result = run_read(&line, &cmdline, &text(&line), &cell);
    assert!(result.is_ok());
    assert!(result.is_ok());

    let state = cell.borrow().unwrap();
    assert_eq!(
        state
            .strings
            .get::<ShortCStr>(&c"REPLY".into())
            .map(|v| &v.value),
        Some(&c"ab".into())
    );
    assert!(matches!(state.last_status, WaitStatus::Exited(0)));
}

#[test]
fn run_read_no_targets_r_keeps_backslash_literal() {
    let (read_end, write_end) = sys::pipe::pipe2(0).unwrap();
    write_end.write(b"a\\nb\n").unwrap();
    drop(write_end);

    let exported = read_end.export().unwrap();
    let fd = exported.as_raw();
    let args = no_target_args(&[c"-r"]);
    let line = make_read_u_line(&args, fd);
    let cmdline = make_read_u_cmdline(&args, fd);
    let cell = make_read_cell();

    let result = run_read(&line, &cmdline, &text(&line), &cell);
    assert!(result.is_ok());
    assert!(result.is_ok());

    let state = cell.borrow().unwrap();
    assert_eq!(
        state
            .strings
            .get::<ShortCStr>(&c"REPLY".into())
            .map(|v| &v.value),
        Some(&c"a\\nb".into())
    );
    assert!(matches!(state.last_status, WaitStatus::Exited(0)));
}

#[test]
fn run_read_no_targets_n_zero_empty_reply_status_0() {
    let (read_end, write_end) = sys::pipe::pipe2(0).unwrap();
    write_end.write(b"hello\n").unwrap();
    drop(write_end);

    let exported = read_end.export().unwrap();
    let fd = exported.as_raw();
    let args = no_target_args(&[c"-n", c"0"]);
    let line = make_read_u_line(&args, fd);
    let cmdline = make_read_u_cmdline(&args, fd);
    let cell = make_read_cell();

    let result = run_read(&line, &cmdline, &text(&line), &cell);
    assert!(result.is_ok());
    assert!(result.is_ok());

    let state = cell.borrow().unwrap();
    assert_eq!(
        state
            .strings
            .get::<ShortCStr>(&c"REPLY".into())
            .map(|v| &v.value),
        Some(&ShortCStr::new())
    );
    assert!(matches!(state.last_status, WaitStatus::Exited(0)));
}

#[test]
fn run_read_no_targets_with_u_fdvar() {
    let (read_end, write_end) = sys::pipe::pipe2(0).unwrap();
    write_end.write(b"  x  \n").unwrap();
    drop(write_end);

    let cell = make_read_cell();
    {
        let mut state = cell.borrow_mut().unwrap();
        state.fds.insert(
            c"MYFD".into(),
            crate::state::FdVar {
                fd: read_end,
                trace: sys::Trace::boundary(sys::Origin::Shell),
            },
        );
    }

    let args = no_target_args(&[c"-u", c"%MYFD"]);
    let line = make_read_line(&["read", "-u", "%MYFD"]);
    let cmdline = make_read_cmdline(&args);
    let result = run_read(&line, &cmdline, &text(&line), &cell);
    assert!(result.is_ok());
    assert!(result.is_ok());

    let state = cell.borrow().unwrap();
    assert_eq!(
        state
            .strings
            .get::<ShortCStr>(&c"REPLY".into())
            .map(|v| &v.value),
        Some(&ShortCStr::from_vec(b"  x  ".to_vec()).unwrap())
    );
    assert!(matches!(state.last_status, WaitStatus::Exited(0)));
}

#[test]
fn run_read_explicit_name_reply_is_trimmed() {
    let (read_end, write_end) = sys::pipe::pipe2(0).unwrap();
    write_end.write(b"  a  b  \n").unwrap();
    drop(write_end);

    let exported = read_end.export().unwrap();
    let fd = exported.as_raw();
    let args = vec![c"REPLY".into()];
    let line = make_read_u_line(&args, fd);
    let cmdline = make_read_u_cmdline(&args, fd);
    let cell = make_read_cell();

    let result = run_read(&line, &cmdline, &text(&line), &cell);
    assert!(result.is_ok());
    assert!(result.is_ok());

    // bash 5.3.9 measured: an explicit `REPLY` is an ordinary target — the
    // named rule trims it to `a  b`, raw edges and all.
    let state = cell.borrow().unwrap();
    assert_eq!(
        state
            .strings
            .get::<ShortCStr>(&c"REPLY".into())
            .map(|v| &v.value),
        Some(&c"a  b".into())
    );
    assert!(matches!(state.last_status, WaitStatus::Exited(0)));
}

#[test]
fn run_read_no_targets_with_prompt_on_a_pipe_stays_silent() {
    let (data_r, data_w) = sys::pipe::pipe2(0).unwrap();
    data_w.write(b"answer\n").unwrap();
    drop(data_w);

    let exported = data_r.export().unwrap();
    let fd = exported.as_raw();
    let args = no_target_args(&[c"-p", c"Enter: "]);
    let line = make_read_u_line(&args, fd);
    let cmdline = make_read_u_cmdline(&args, fd);
    let cell = make_read_cell();

    let expected = c"answer".into();
    let captured = run_in_a_child_with_a_pipe_on_stderr(|| {
        run_read(&line, &cmdline, &text(&line), &cell).is_ok_and(|_| {
            cell.borrow().is_ok_and(|state| {
                state
                    .strings
                    .get::<ShortCStr>(&c"REPLY".into())
                    .map(|v| &v.value)
                    == Some(&expected)
            })
        })
    });
    assert!(captured.is_empty(), "a non-tty source draws no prompt");
}

#[test]
fn run_read_no_targets_nul_byte_error() {
    let (read_end, write_end) = sys::pipe::pipe2(0).unwrap();
    write_end.write(b"a\0b\n").unwrap();
    drop(write_end);

    let exported = read_end.export().unwrap();
    let fd = exported.as_raw();
    let args = no_target_args(&[]);
    let line = make_read_u_line(&args, fd);
    let cmdline = make_read_u_cmdline(&args, fd);
    let cell = make_read_cell();

    // The `ShortCStr::from_vec` failure path is shared with the named case
    // (`run_read_nul_byte_error`).
    let result = run_read(&line, &cmdline, &text(&line), &cell);
    assert!(result.is_err());
    let report = result.unwrap_err();
    assert!(matches!(report.current_context(), CmdError::Read));
}

/// `read -a`'s array write goes through the **readonly gate** (task #732's): a
/// marked name is refused, reported and answers 1, and the array keeps what it
/// had — bash's row, pinned at the unit level so the write door is covered.
#[test]
fn run_read_a_refuses_a_readonly_array() {
    let (read_end, write_end) = sys::pipe::pipe2(0).unwrap();
    write_end.write(b"x y\n").unwrap();
    drop(write_end);

    let exported = read_end.export().unwrap();
    let fd = exported.as_raw();
    let args = vec![c"-a".into(), c"arr".into()];
    let line = make_read_u_line(&args, fd);
    let cmdline = make_read_u_cmdline(&args, fd);
    let cell = make_read_cell();
    let name: ShortCStr = c"arr".into();
    cell.borrow_mut().unwrap().mark_readonly(&name);

    assert!(run_read(&line, &cmdline, &text(&line), &cell).is_ok());

    let state = cell.borrow().unwrap();
    assert!(matches!(state.last_status, WaitStatus::Exited(1)));
    assert!(
        !state.str_arrays.contains_key(&name),
        "the refused write leaves the array alone"
    );
}
