// The dangling-`\` arm (task #766): `read_line` strips the newline that would
// close a `\<newline>` pair, so the buffer ends on the pair's `\` alone and the
// pair only forms once PS2 has been asked for. The run is counted from the end
// because consumption is greedy left-to-right: an odd run leaves the last `\`
// unpaired, an even run's last `\` is an escaped backslash.
//
// Measured under a pty against bash 5.3.20: `echo a\` + `echo b` draws PS2 and
// prints `aecho b`, while `echo a\\` + `echo b` draws none and prints `a\` then
// `b`. The comment arm is measured too — `echo a # \` + `echo b` draws **no**
// PS2 in bash, because comment text is never scanned for escapes.

#[test]
fn an_odd_backslash_run_is_dangling_and_an_even_run_is_not() {
    assert!(
        super::trailing_open(b"echo a\\"),
        "one `\\` is the pair's head"
    );
    assert!(
        !super::trailing_open(b"echo a\\\\"),
        "two are an escaped backslash"
    );
    assert!(
        super::trailing_open(b"echo a\\\\\\"),
        "three: the last is the head"
    );
    assert!(
        !super::trailing_open(b"echo a\\\\\\\\"),
        "four: two escaped backslashes"
    );
}

#[test]
fn the_run_is_counted_from_the_end_of_the_buffer() {
    // A `\` the walk already consumed inside an escape pair is not a dangling
    // head, whatever sits behind it: only the tail's run counts.
    assert!(
        super::dangling_escape(b"a\\\\b\\"),
        "the tail `\\` is the head"
    );
    assert!(
        !super::dangling_escape(b"a\\\\b\\\\"),
        "the tail's run is even"
    );
    assert!(!super::dangling_escape(b"a\\b"), "no backslash at the tail");
}

#[test]
fn a_formed_pair_or_a_terminated_line_is_complete() {
    assert!(
        !super::trailing_open(b"echo a\\\n"),
        "the pair's newline is the tail"
    );
    assert!(
        !super::trailing_open(b"echo a\\ "),
        "an escaped space is no head"
    );
    assert!(
        !super::trailing_open(b"echo a\\  "),
        "whitespace behind the `\\`"
    );
    assert!(!super::trailing_open(b"echo a"), "no backslash at all");
}

#[test]
fn a_comment_covers_the_tail_and_a_word_hash_does_not() {
    assert!(
        super::comment_covers_tail(b"echo a # \\"),
        "a bare `#` opens the comment"
    );
    assert!(
        !super::comment_covers_tail(b"echo a#\\"),
        "a `#` behind a word is word data"
    );
    assert!(
        !super::trailing_open(b"echo a # \\"),
        "a comment never leaves a dangling head"
    );
    assert!(
        super::trailing_open(b"echo a#\\"),
        "a word-data `#` keeps the continuation"
    );
    assert!(
        !super::trailing_open(b"echo a; # c \\"),
        "a comment behind a `;` covers the tail too"
    );
}

#[test]
fn the_comment_gate_reads_only_the_last_physical_line() {
    // The gate restarts at the buffer's last break, so a comment on a line the
    // buffer has already left says nothing about the tail. Tested at the gate's
    // own granularity: a joined buffer can carry several physical lines.
    assert!(
        !super::comment_covers_tail(b"echo a\necho b # c\n\\"),
        "the comment is behind a line break"
    );
    assert!(
        super::comment_covers_tail(b"echo a\necho b # c"),
        "the tail line is the one that counts"
    );
}
