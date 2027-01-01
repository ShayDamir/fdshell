#![allow(clippy::unwrap_used)]

use super::split;

fn row(word: &[u8]) -> (&[u8], &[u8], Option<&[u8]>) {
    let split = split(word);
    (split.prefix, split.fragment, split.dir_part)
}

fn bytes(b: &[u8]) -> &[u8] {
    b
}

#[test]
fn no_slash_is_all_fragment() {
    assert_eq!(row(b"al"), (bytes(b""), bytes(b"al"), None));
    assert_eq!(row(b""), (bytes(b""), bytes(b""), None));
    assert_eq!(row(b".h"), (bytes(b""), bytes(b".h"), None));
}

#[test]
fn slash_splits_into_prefix_fragment_and_dir_part() {
    assert_eq!(
        row(b"sub/al"),
        (bytes(b"sub/"), bytes(b"al"), Some(bytes(b"sub")))
    );
    assert_eq!(
        row(b"sub/"),
        (bytes(b"sub/"), bytes(b""), Some(bytes(b"sub")))
    );
    assert_eq!(
        row(b"/abs/al"),
        (bytes(b"/abs/"), bytes(b"al"), Some(bytes(b"/abs")))
    );
    assert_eq!(row(b"/"), (bytes(b"/"), bytes(b""), Some(bytes(b""))));
}

#[test]
fn the_last_slash_wins() {
    assert_eq!(
        row(b"a/b/c"),
        (bytes(b"a/b/"), bytes(b"c"), Some(bytes(b"a/b")))
    );
    assert_eq!(
        row(b"a//b"),
        (bytes(b"a//"), bytes(b"b"), Some(bytes(b"a/")))
    );
}
