#![allow(clippy::unwrap_used)]

use super::*;

/// The two surfaces' data, exactly as they pass it: bash's optstrings, the name
/// each message carries, and the usage line bash renders from the optstring.
static COMMAND: Spec = Spec {
    letters: b"pvV",
    name: b"command",
    usage: b"command [-pVv] command [arg ...]",
    help: Some(b"    command help\n"),
};

static TYPE: Spec = Spec {
    letters: b"afptP",
    name: b"type",
    usage: b"type [-afptP] name [name ...]",
    help: Some(b"    type help\n"),
};

static NOHELP: Spec = Spec {
    letters: b"pvV",
    name: b"command",
    usage: b"command [-pVv] command [arg ...]",
    help: None,
};

fn ok(letters: &[u8], operands_from: usize) -> Outcome {
    Outcome::Accepted {
        letters: letters.to_vec(),
        operands_from,
    }
}

/// The word boundary, both answers of each of its three decisions: a plain word
/// and the lone `-` are data, `--` is the terminator, and an option word is an
/// option word whatever its letters are (the letter set is the surface's).
#[test]
fn word_class_names_the_three_sides() {
    assert_eq!(word_class(b"echo"), Boundary::Data);
    assert_eq!(word_class(b"$v"), Boundary::Data);
    assert_eq!(word_class(b""), Boundary::Data);
    assert_eq!(word_class(b"-"), Boundary::Data);
    assert_eq!(word_class(b"--"), Boundary::Terminator);
    assert_eq!(word_class(b"-p"), Boundary::OptionWord);
    assert_eq!(word_class(b"-x"), Boundary::OptionWord);
    assert_eq!(word_class(b"-at"), Boundary::OptionWord);
}

/// A leading option word is read, and every word after the first non-option word
/// is operands: the scan answers the letters it accepted, in the order it read
/// them, and where the operands begin.
#[test]
fn the_grammar_reads_the_leading_option_words() {
    assert_eq!(scan(&[b"-v"], &COMMAND), ok(b"v", 1));
    assert_eq!(scan(&[b"-p", b"-v", b"echo"], &COMMAND), ok(b"pv", 2));
    assert_eq!(scan(&[b"-t", b"echo"], &TYPE), ok(b"t", 1));
    assert_eq!(scan(&[b"-a", b"echo"], &TYPE), ok(b"a", 1));
    assert_eq!(scan(&[b"-pVv", b"echo"], &COMMAND), ok(b"pVv", 1));
}

/// A cluster is read letter by letter, in order, and a letter that repeats is
/// counted twice — the grammar counts, it does not deduplicate.
#[test]
fn a_cluster_is_read_letter_by_letter() {
    assert_eq!(scan(&[b"-pv", b"echo"], &COMMAND), ok(b"pv", 1));
    assert_eq!(scan(&[b"-vp", b"echo"], &COMMAND), ok(b"vp", 1));
    assert_eq!(scan(&[b"-at", b"echo"], &TYPE), ok(b"at", 1));
    assert_eq!(scan(&[b"-ta", b"echo"], &TYPE), ok(b"ta", 1));
    assert_eq!(scan(&[b"-pp", b"echo"], &COMMAND), ok(b"pp", 1));
    assert_eq!(scan(&[b"-afptP", b"echo"], &TYPE), ok(b"afptP", 1));
}

/// The accepted set is the surface's data, so the same word is an accepted letter
/// for one surface and a rejection for the other; a rejection names the letter
/// that is not in the set, wherever it sits in the cluster (bash's message for
/// `-px` says `-x`, measured).
#[test]
fn the_letter_set_belongs_to_the_surface() {
    assert_eq!(scan(&[b"-a", b"echo"], &TYPE), ok(b"a", 1));
    assert_eq!(scan(&[b"-a", b"echo"], &COMMAND), rejected(b'a'));
    assert_eq!(scan(&[b"-v", b"echo"], &COMMAND), ok(b"v", 1));
    assert_eq!(scan(&[b"-v", b"echo"], &TYPE), rejected(b'v'));
    assert_eq!(scan(&[b"-x", b"echo"], &COMMAND), rejected(b'x'));
    assert_eq!(scan(&[b"-px", b"echo"], &COMMAND), rejected(b'x'));
    assert_eq!(scan(&[b"-xp", b"echo"], &COMMAND), rejected(b'x'));
    assert_eq!(scan(&[b"-tx", b"echo"], &TYPE), rejected(b'x'));
    assert_eq!(scan(&[b"-tpx", b"echo"], &TYPE), rejected(b'x'));
}

fn rejected(letter: u8) -> Outcome {
    Outcome::Rejected { letter }
}

/// `--` ends the options and is consumed — the operands start after it, never with
/// it — while a lone `-` is data and stays the operand it is (bash runs a command
/// named `-`, and reports a name `-` it cannot find).
#[test]
fn the_terminator_is_consumed_and_the_lone_dash_is_not() {
    assert_eq!(scan(&[b"--", b"echo"], &COMMAND), ok(b"", 1));
    assert_eq!(scan(&[b"-v", b"--", b"echo"], &COMMAND), ok(b"v", 2));
    assert_eq!(scan(&[b"-t", b"--", b"echo"], &TYPE), ok(b"t", 2));
    assert_eq!(scan(&[b"-v", b"echo"], &COMMAND), ok(b"v", 1));
    assert_eq!(scan(&[b"-", b"echo"], &COMMAND), ok(b"", 0));
    assert_eq!(scan(&[b"-v", b"-", b"echo"], &COMMAND), ok(b"v", 1));
    assert_eq!(scan(&[b"-t", b"-", b"echo"], &TYPE), ok(b"t", 1));
}

/// Options stop at the first operand, so an option-shaped word behind one is a
/// name (`unset a -f` is the precedent the house documents), and the operand list
/// keeps it.
#[test]
fn options_stop_at_the_first_operand() {
    assert_eq!(scan(&[b"echo", b"-v"], &COMMAND), ok(b"", 0));
    assert_eq!(scan(&[b"echo", b"--", b"-v"], &COMMAND), ok(b"", 0));
    assert_eq!(scan(&[b"-v", b"echo", b"-v"], &COMMAND), ok(b"v", 1));
    assert_eq!(scan(&[b"-t", b"echo", b"-t"], &TYPE), ok(b"t", 1));
}

/// An empty list answers nothing on either side: no letters, no operands.
#[test]
fn the_empty_list_has_no_letters_and_no_operands() {
    assert_eq!(scan(&[], &COMMAND), ok(b"", 0));
    assert_eq!(scan(&[], &TYPE), ok(b"", 0));
}

/// The two spelling layers hand in their own lists and the grammar reads what it
/// is given: a quoted spelling is the same bytes after quote removal, so it reads
/// the same at both layers, while a word whose bytes arrive from an expansion is
/// an option word only for the layer that reads the expansion.
#[test]
fn the_two_layers_hand_in_their_own_lists() {
    assert_eq!(word_class(b"-v"), Boundary::OptionWord);
    assert_eq!(word_class(b"$v"), Boundary::Data);
    assert_eq!(scan(&[b"-v", b"echo"], &COMMAND), ok(b"v", 1));
    assert_eq!(scan(&[b"$v", b"echo"], &COMMAND), ok(b"", 0));
    assert_eq!(scan(&[b"-t", b"echo"], &TYPE), ok(b"t", 1));
    assert_eq!(scan(&[b"$n", b"echo"], &TYPE), ok(b"", 0));
}

/// bash's pair of lines, assembled from the spec's own name and usage line —
/// which is why the letters and the message cannot drift. No `line N:` field:
/// the house rule for runtime reports.
#[test]
fn the_message_is_bashs_pair() {
    assert_eq!(
        rejected_message(&COMMAND, b'x'),
        b"command: -x: invalid option\ncommand: usage: command [-pVv] command [arg ...]\n"
    );
    assert_eq!(
        rejected_message(&TYPE, b'x'),
        b"type: -x: invalid option\ntype: usage: type [-afptP] name [name ...]\n"
    );
    assert_eq!(
        rejected_message(&COMMAND, b'n'),
        b"command: -n: invalid option\ncommand: usage: command [-pVv] command [arg ...]\n"
    );
}

/// The same loop's other complaint (task #719): a value letter with no operand
/// left answers the pair's skeleton with getopt's own wording, and the same
/// status. Measured on bash 5.3.20 for `read -p`, `-a`, `-u` and `-t` — all four
/// are this exact shape.
#[test]
fn the_missing_operand_message_shares_the_pair() {
    static READ: Spec = Spec {
        letters: b"EersadinpNtu",
        name: b"read",
        usage: b"read [-Eers] [-a array] [-d delim] [-i text] [-n nchars] [-N nchars] \
                [-p prompt] [-t timeout] [-u fd] [name ...]",
        help: None,
    };
    assert_eq!(
        missing_operand_message(&READ, b'p'),
        b"read: -p: option requires an argument\nread: usage: read [-Eers] [-a array] \
          [-d delim] [-i text] [-n nchars] [-N nchars] [-p prompt] [-t timeout] [-u fd] \
          [name ...]\n"
    );
    assert_eq!(
        missing_operand_message(&TYPE, b'P'),
        b"type: -P: option requires an argument\ntype: usage: type [-afptP] name [name ...]\n"
    );
}

/// `--help` at a word start answers `Help` on a surface carrying a body, after
/// any accepted option word; a rejected letter before it wins, and `--` or a
/// data word ends the options before it can be seen (bash 5.3.20, task #779).
#[test]
fn help_is_a_word_start_answer_on_help_surfaces() {
    assert_eq!(scan(&[b"--help"], &COMMAND), Outcome::Help);
    assert_eq!(scan(&[b"-p", b"--help"], &COMMAND), Outcome::Help);
    assert_eq!(scan(&[b"-a", b"--help"], &TYPE), Outcome::Help);
    assert_eq!(scan(&[b"-x", b"--help"], &COMMAND), rejected(b'x'));
    assert_eq!(scan(&[b"-p--help"], &COMMAND), rejected(b'-'));
    assert_eq!(scan(&[b"-h"], &COMMAND), rejected(b'h'));
    assert_eq!(scan(&[b"--", b"--help"], &COMMAND), ok(b"", 1));
    assert_eq!(scan(&[b"echo", b"--help"], &COMMAND), ok(b"", 0));
}

/// A surface with `help: None` keeps the pair answer for `--help` (its first
/// letter is `-`), byte for byte with the other rejected letters.
#[test]
fn help_is_rejected_on_surfaces_without_a_body() {
    assert_eq!(scan(&[b"--help"], &NOHELP), rejected(b'-'));
}

/// The long documentation is assembled from the spec's own name and usage,
/// then the body; `None` when the surface carries no body.
#[test]
fn help_message_derives_the_first_line_from_the_spec() {
    assert_eq!(
        help_message(&COMMAND),
        Some(b"command: command [-pVv] command [arg ...]\n    command help\n".to_vec())
    );
    assert_eq!(
        help_message(&TYPE),
        Some(b"type: type [-afptP] name [name ...]\n    type help\n".to_vec())
    );
    assert_eq!(help_message(&NOHELP), None);
}
