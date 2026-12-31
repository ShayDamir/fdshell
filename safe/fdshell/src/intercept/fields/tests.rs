use super::*;
use alloc::vec;
use error_stack::Report;

fn words(list: &[&[u8]]) -> Vec<ShortCStr> {
    list.iter()
        .map(|raw| ShortCStr::from_slice(raw).unwrap())
        .collect()
}

fn bytes(list: &[&ShortCStr]) -> Vec<Vec<u8>> {
    list.iter()
        .map(|word| word.as_bytes().unwrap().to_vec())
        .collect()
}

fn single_ok<'a>(fields: &'a [ShortCStr], command: &'static str) -> Option<&'a ShortCStr> {
    single(fields, command).unwrap()
}

#[test]
fn single_answers_none_for_no_fields() {
    assert!(single_ok(&[], "exit").is_none());
}

#[test]
fn single_answers_the_only_field() {
    let fields = words(&[b"3"]);
    assert_eq!(
        single_ok(&fields, "exit").map(|word| word.as_bytes().unwrap()),
        Some(&b"3"[..])
    );
}

#[test]
fn single_reports_too_many_for_two_or_more_fields() {
    for list in [
        vec![&b"3"[..], &b"extra"[..]],
        vec![&b"1"[..], &b"2"[..], &b"3"[..]],
    ] {
        let fields = words(&list);
        let err: Report<CmdError> = single(&fields, "exit").unwrap_err();
        assert!(
            matches!(
                err.current_context(),
                CmdError::TooManyArgs { command: "exit" }
            ),
            "{err:?}"
        );
    }
}

#[test]
fn take_flag_consumes_a_leading_flag() {
    let fields = words(&[b"-p", b"foo"]);
    let (seen, rest) = take_flag(&fields, b'p');
    assert!(seen);
    assert_eq!(bytes(&rest), vec![b"foo".to_vec()]);
}

#[test]
fn take_flag_consumes_repeated_and_clustered_flags() {
    for list in [vec![&b"-p"[..], &b"-p"[..]], vec![&b"-pp"[..]]] {
        let fields = words(&list);
        let (seen, rest) = take_flag(&fields, b'p');
        assert!(seen);
        assert!(rest.is_empty());
    }
}

#[test]
fn take_flag_stops_at_the_first_operand() {
    let fields = words(&[b"foo", b"-p"]);
    let (seen, rest) = take_flag(&fields, b'p');
    assert!(!seen);
    assert_eq!(bytes(&rest), vec![b"foo".to_vec(), b"-p".to_vec()]);
}

#[test]
fn take_flag_treats_flag_like_operands_as_operands() {
    for word in [&b"-p=x"[..], &b"-pa"[..], &b"-"[..], &b"--"[..]] {
        let fields = words(&[word]);
        let (seen, rest) = take_flag(&fields, b'p');
        assert!(!seen, "{word:?}");
        assert_eq!(bytes(&rest), vec![word.to_vec()], "{word:?}");
    }
}

#[test]
fn take_flag_answers_no_flag_for_empty_input() {
    let (seen, rest) = take_flag(&[], b'a');
    assert!(!seen);
    assert!(rest.is_empty());
}

#[test]
fn take_flag_only_consumes_its_own_letter() {
    let fields = words(&[b"-a", b"-p"]);
    let (seen, rest) = take_flag(&fields, b'a');
    assert!(seen);
    assert_eq!(bytes(&rest), vec![b"-p".to_vec()]);
}
