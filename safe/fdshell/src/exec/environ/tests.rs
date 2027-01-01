use super::*;
use alloc::format;
use alloc::vec;
use hashbrown::HashMap;

fn is_(value: &'static core::ffi::CStr) -> ImportedStr {
    ImportedStr::shell(value.into())
}

fn entry_has_prefix(entries: &[ExportedCStr], prefix: &[u8]) -> bool {
    entries
        .iter()
        .any(|e| e.as_ref().to_bytes().starts_with(prefix))
}

fn count_prefix(entries: &[ExportedCStr], prefix: &[u8]) -> usize {
    entries
        .iter()
        .filter(|e| e.as_ref().to_bytes().starts_with(prefix))
        .count()
}

fn find_entry<'a>(entries: &'a [ExportedCStr], prefix: &[u8]) -> Option<&'a str> {
    entries
        .iter()
        .find(|e| e.as_ref().to_bytes().starts_with(prefix))
        .map(|e| e.to_str().unwrap())
}

#[test]
fn get_environ_includes_pid() {
    let exports: HashMap<ShortCStr, Option<ImportedStr>> = HashMap::new();
    let filter = EnvFilter::new();
    let result = get_environ(
        sys::Pid::from_raw(12345),
        &[],
        &exports,
        &filter,
        None,
        None,
    );

    assert!(
        entry_has_prefix(&result, b"FDSHELL_PID="),
        "FDSHELL_PID should be present"
    );
    let pid_entry = find_entry(&result, b"FDSHELL_PID=").unwrap();
    assert_eq!(pid_entry, "FDSHELL_PID=12345");
}

#[test]
fn get_environ_excludes_socket_when_none() {
    let exports: HashMap<ShortCStr, Option<ImportedStr>> = HashMap::new();
    let filter = EnvFilter::new();
    let result = get_environ(sys::Pid::from_raw(1), &[], &exports, &filter, None, None);

    assert!(
        !entry_has_prefix(&result, b"FDSHELL_SOCKET="),
        "FDSHELL_SOCKET should not be present when exec_sock is None"
    );
}

#[test]
fn get_environ_merges_exports() {
    let mut exports = HashMap::new();
    exports.insert(c"MY_VAR".into(), Some(is_(c"my_value")));
    exports.insert(c"OTHER_VAR".into(), Some(is_(c"other_value")));
    let filter = EnvFilter::new();
    let result = get_environ(sys::Pid::from_raw(1), &[], &exports, &filter, None, None);

    assert!(entry_has_prefix(&result, b"MY_VAR="));
    assert!(entry_has_prefix(&result, b"OTHER_VAR="));
    assert_eq!(find_entry(&result, b"MY_VAR=").unwrap(), "MY_VAR=my_value");
    assert_eq!(
        find_entry(&result, b"OTHER_VAR=").unwrap(),
        "OTHER_VAR=other_value"
    );
}

#[test]
fn get_environ_filters_exports_by_deny() {
    let mut exports = HashMap::new();
    exports.insert(c"ALLOWED".into(), Some(is_(c"yes")));
    exports.insert(c"DENIED".into(), Some(is_(c"no")));

    let mut filter = EnvFilter::new();
    filter.deny.push(c"DENIED".into());

    let result = get_environ(sys::Pid::from_raw(1), &[], &exports, &filter, None, None);

    assert!(entry_has_prefix(&result, b"ALLOWED="));
    assert!(
        !entry_has_prefix(&result, b"DENIED="),
        "DENIED var should be filtered out"
    );
}

#[test]
fn get_environ_filters_exports_by_allow() {
    let mut exports = HashMap::new();
    exports.insert(c"ALLOWED".into(), Some(is_(c"yes")));
    exports.insert(c"NOT_ALLOWED".into(), Some(is_(c"no")));

    let mut filter = EnvFilter::new();
    filter.allow.push(c"ALLOWED".into());

    let result = get_environ(sys::Pid::from_raw(1), &[], &exports, &filter, None, None);

    assert!(entry_has_prefix(&result, b"ALLOWED="));
    assert!(
        !entry_has_prefix(&result, b"NOT_ALLOWED="),
        "NOT_ALLOWED var should be filtered out by allowlist"
    );
}

#[test]
fn get_environ_excludes_fdshell_vars_from_environ() {
    // Ensure FDSHELL_PID and FDSHELL_SOCKET are not in current environ
    // (they shouldn't be in test env, but verify the function handles them)
    let exports: HashMap<ShortCStr, Option<ImportedStr>> = HashMap::new();
    let filter = EnvFilter::new();
    let result = get_environ(sys::Pid::from_raw(999), &[], &exports, &filter, None, None);

    // Should have exactly one FDSHELL_PID (added by function)
    assert_eq!(count_prefix(&result, b"FDSHELL_PID="), 1);
}

#[test]
fn get_environ_empty_exports() {
    let exports: HashMap<ShortCStr, Option<ImportedStr>> = HashMap::new();
    let filter = EnvFilter::new();
    let result = get_environ(sys::Pid::from_raw(42), &[], &exports, &filter, None, None);

    assert_eq!(count_prefix(&result, b"FDSHELL_PID="), 1);
    assert!(!entry_has_prefix(&result, b"FDSHELL_SOCKET="));
}

/// An attribute-only row (`None`, a bare `export NAME` on an unset name — task
/// #768) ships **no** child row: bash's exported-unset carries no value into the
/// environment, and the `export EMPTY=""` control keeps its row.
#[test]
fn an_attribute_only_row_ships_no_child_row() {
    let mut exports: HashMap<ShortCStr, Option<ImportedStr>> = HashMap::new();
    exports.insert(c"ATTRIBUTE".into(), None);
    exports.insert(c"EMPTY".into(), Some(is_(c"")));
    let filter = EnvFilter::new();
    let result = get_environ(sys::Pid::from_raw(1), &[], &exports, &filter, None, None);

    assert!(
        !entry_has_prefix(&result, b"ATTRIBUTE"),
        "the attribute-only row has no value to ship"
    );
    assert_eq!(
        find_entry(&result, b"EMPTY=").unwrap(),
        "EMPTY=",
        "the exported-empty control keeps its row"
    );
}

#[test]
fn get_environ_exports_override_inherited() {
    let environ = vec![(c"MY_VAR".into(), c"inherited".into())];

    let mut exports = HashMap::new();
    exports.insert(c"MY_VAR".into(), Some(is_(c"overridden")));

    let filter = EnvFilter::new();
    let result = get_environ(
        sys::Pid::from_raw(1),
        &environ,
        &exports,
        &filter,
        None,
        None,
    );

    assert_eq!(count_prefix(&result, b"MY_VAR="), 1);
    assert_eq!(
        find_entry(&result, b"MY_VAR=").unwrap(),
        "MY_VAR=overridden"
    );
}

/// A duplicate inherited key ships once, first row wins: the borrowed
/// `seen` set gates the second row exactly as it gates an export override.
#[test]
fn get_environ_dedupes_duplicate_inherited_keys() {
    let environ = vec![
        (c"DUP".into(), c"first".into()),
        (c"DUP".into(), c"second".into()),
    ];
    let exports: HashMap<ShortCStr, Option<ImportedStr>> = HashMap::new();
    let filter = EnvFilter::new();
    let result = get_environ(
        sys::Pid::from_raw(1),
        &environ,
        &exports,
        &filter,
        None,
        None,
    );

    assert_eq!(count_prefix(&result, b"DUP="), 1);
    assert_eq!(find_entry(&result, b"DUP=").unwrap(), "DUP=first");
}

#[test]
fn get_environ_keeps_unique_inherited_when_not_exported() {
    let environ = vec![(c"INHERITED".into(), c"val".into())];

    let mut exports = HashMap::new();
    exports.insert(c"EXPORTED".into(), Some(is_(c"val2")));

    let filter = EnvFilter::new();
    let result = get_environ(
        sys::Pid::from_raw(1),
        &environ,
        &exports,
        &filter,
        None,
        None,
    );

    assert!(entry_has_prefix(&result, b"INHERITED="));
    assert_eq!(find_entry(&result, b"INHERITED=").unwrap(), "INHERITED=val");
    assert!(entry_has_prefix(&result, b"EXPORTED="));
    assert_eq!(find_entry(&result, b"EXPORTED=").unwrap(), "EXPORTED=val2");
}

/// A dirfd built for real: `open(".")` → `LocalFd` → `export()` → `ExportedFd`
/// (STYLE §5.6), so every expected row is this value's own `Display` and no pin
/// hardcodes a number — the fd table at fork time decides it.
fn dirfd() -> ExportedFd {
    let fd = sys::openat2::open(c".", sys::fcntl::O_DIRECTORY).unwrap();
    fd.export().unwrap()
}

/// A capture socket built for real: one `socketpair()` end, `export()`ed
/// (`sys::net::socketpair` in `unsafe/sys/src/net.rs`), so the protocol row
/// is tested through the same `exec_sock` gate as `FDSHELL_SOCKET`.
fn sock() -> ExportedFd {
    let (fd, _peer) = sys::net::socketpair().unwrap();
    fd.export().unwrap()
}

#[test]
fn the_dirfd_row_names_the_number_it_is_given() {
    let exports: HashMap<ShortCStr, Option<ImportedStr>> = HashMap::new();
    let filter = EnvFilter::new();
    let dirfd = dirfd();
    let result = get_environ(
        sys::Pid::from_raw(1),
        &[],
        &exports,
        &filter,
        None,
        Some(&dirfd),
    );

    assert_eq!(count_prefix(&result, b"FDSHELL_DIRFD="), 1);
    assert_eq!(
        find_entry(&result, b"FDSHELL_DIRFD=").unwrap(),
        format!("FDSHELL_DIRFD={dirfd}")
    );
}

#[test]
fn no_dirfd_means_no_row() {
    let exports: HashMap<ShortCStr, Option<ImportedStr>> = HashMap::new();
    let filter = EnvFilter::new();
    let result = get_environ(sys::Pid::from_raw(1), &[], &exports, &filter, None, None);

    assert!(!entry_has_prefix(&result, b"FDSHELL_DIRFD="));
    assert_eq!(count_prefix(&result, b"FDSHELL_PID="), 1);
    assert!(!entry_has_prefix(&result, b"FDSHELL_SOCKET="));
}

#[test]
fn a_user_export_of_the_dirfd_name_cannot_shadow_the_injected_row() {
    let mut exports = HashMap::new();
    exports.insert(c"FDSHELL_DIRFD".into(), Some(is_(c"user")));
    let filter = EnvFilter::new();
    let dirfd = dirfd();
    let result = get_environ(
        sys::Pid::from_raw(1),
        &[],
        &exports,
        &filter,
        None,
        Some(&dirfd),
    );

    assert_eq!(count_prefix(&result, b"FDSHELL_DIRFD="), 1);
    assert_eq!(
        find_entry(&result, b"FDSHELL_DIRFD=").unwrap(),
        format!("FDSHELL_DIRFD={dirfd}"),
        "the name is on the exclusion list, like the other two"
    );
}

#[test]
fn an_inherited_dirfd_row_is_stripped() {
    let environ = vec![(c"FDSHELL_DIRFD".into(), c"inherited".into())];
    let exports: HashMap<ShortCStr, Option<ImportedStr>> = HashMap::new();
    let filter = EnvFilter::new();
    let result = get_environ(
        sys::Pid::from_raw(1),
        &environ,
        &exports,
        &filter,
        None,
        None,
    );

    assert_eq!(
        count_prefix(&result, b"FDSHELL_DIRFD="),
        0,
        "stripped, and with no fd to name there is no row at all"
    );
}

#[test]
fn the_dirfd_row_respects_a_denied_name() {
    let mut filter = EnvFilter::new();
    filter.deny.push(c"FDSHELL_DIRFD".into());
    let exports: HashMap<ShortCStr, Option<ImportedStr>> = HashMap::new();
    let dirfd = dirfd();
    let result = get_environ(
        sys::Pid::from_raw(1),
        &[],
        &exports,
        &filter,
        None,
        Some(&dirfd),
    );

    assert!(
        !entry_has_prefix(&result, b"FDSHELL_DIRFD="),
        "the filter decides this name"
    );
    assert!(
        entry_has_prefix(&result, b"FDSHELL_PID="),
        "the two unconditional injections stay"
    );
}

#[test]
fn the_dirfd_row_survives_an_allowlist_that_names_it() {
    let mut filter = EnvFilter::new();
    filter.allow.push(c"FDSHELL_DIRFD".into());
    let exports: HashMap<ShortCStr, Option<ImportedStr>> = HashMap::new();
    let dirfd = dirfd();
    let result = get_environ(
        sys::Pid::from_raw(1),
        &[],
        &exports,
        &filter,
        None,
        Some(&dirfd),
    );

    assert_eq!(
        find_entry(&result, b"FDSHELL_DIRFD=").unwrap(),
        format!("FDSHELL_DIRFD={dirfd}"),
        "the filter is per name, never per value"
    );
}

#[test]
fn the_dirfd_row_is_dropped_by_an_allowlist_that_does_not_name_it() {
    let mut filter = EnvFilter::new();
    filter.allow.push(c"OTHER_NAME".into());
    let exports: HashMap<ShortCStr, Option<ImportedStr>> = HashMap::new();
    let dirfd = dirfd();
    let result = get_environ(
        sys::Pid::from_raw(1),
        &[],
        &exports,
        &filter,
        None,
        Some(&dirfd),
    );

    assert!(
        !entry_has_prefix(&result, b"FDSHELL_DIRFD="),
        "an allowlist that does not name the name drops the row"
    );
}

#[test]
fn the_protocol_row_names_version_1_when_a_socket_is_injected() {
    let exports: HashMap<ShortCStr, Option<ImportedStr>> = HashMap::new();
    let filter = EnvFilter::new();
    let sock = sock();
    let result = get_environ(
        sys::Pid::from_raw(1),
        &[],
        &exports,
        &filter,
        Some(&sock),
        None,
    );

    assert_eq!(count_prefix(&result, b"FDSHELL_PROTOCOL="), 1);
    assert_eq!(
        find_entry(&result, b"FDSHELL_PROTOCOL=").unwrap(),
        "FDSHELL_PROTOCOL=1",
        "the hard-coded 1 pins the spec; a bump that forgets it fails here"
    );
    assert!(entry_has_prefix(&result, b"FDSHELL_SOCKET="));
}

#[test]
fn no_socket_means_no_protocol_row() {
    let exports: HashMap<ShortCStr, Option<ImportedStr>> = HashMap::new();
    let filter = EnvFilter::new();
    let result = get_environ(sys::Pid::from_raw(1), &[], &exports, &filter, None, None);

    assert!(!entry_has_prefix(&result, b"FDSHELL_PROTOCOL="));
    assert!(!entry_has_prefix(&result, b"FDSHELL_SOCKET="));
    assert_eq!(count_prefix(&result, b"FDSHELL_PID="), 1);
}

#[test]
fn an_inherited_protocol_row_is_stripped() {
    let environ = vec![(c"FDSHELL_PROTOCOL".into(), c"99".into())];
    let exports: HashMap<ShortCStr, Option<ImportedStr>> = HashMap::new();
    let filter = EnvFilter::new();
    let result = get_environ(
        sys::Pid::from_raw(1),
        &environ,
        &exports,
        &filter,
        None,
        None,
    );

    assert_eq!(
        count_prefix(&result, b"FDSHELL_PROTOCOL="),
        0,
        "stripped, and with no socket to name there is no row at all"
    );
}

#[test]
fn an_inherited_protocol_row_is_replaced_by_the_injected_one() {
    let environ = vec![(c"FDSHELL_PROTOCOL".into(), c"99".into())];
    let exports: HashMap<ShortCStr, Option<ImportedStr>> = HashMap::new();
    let filter = EnvFilter::new();
    let sock = sock();
    let result = get_environ(
        sys::Pid::from_raw(1),
        &environ,
        &exports,
        &filter,
        Some(&sock),
        None,
    );

    assert_eq!(count_prefix(&result, b"FDSHELL_PROTOCOL="), 1);
    assert_eq!(
        find_entry(&result, b"FDSHELL_PROTOCOL=").unwrap(),
        "FDSHELL_PROTOCOL=1"
    );
}

#[test]
fn a_user_export_of_the_protocol_name_cannot_shadow_the_injected_row() {
    let mut exports = HashMap::new();
    exports.insert(c"FDSHELL_PROTOCOL".into(), Some(is_(c"user")));
    let filter = EnvFilter::new();
    let sock = sock();
    let result = get_environ(
        sys::Pid::from_raw(1),
        &[],
        &exports,
        &filter,
        Some(&sock),
        None,
    );

    assert_eq!(count_prefix(&result, b"FDSHELL_PROTOCOL="), 1);
    assert_eq!(
        find_entry(&result, b"FDSHELL_PROTOCOL=").unwrap(),
        "FDSHELL_PROTOCOL=1",
        "the name is on the exclusion list, like the other three"
    );
}

#[test]
fn the_protocol_row_survives_a_denied_name() {
    let mut filter = EnvFilter::new();
    filter.deny.push(c"FDSHELL_PROTOCOL".into());
    let exports: HashMap<ShortCStr, Option<ImportedStr>> = HashMap::new();
    let sock = sock();
    let result = get_environ(
        sys::Pid::from_raw(1),
        &[],
        &exports,
        &filter,
        Some(&sock),
        None,
    );

    assert_eq!(
        find_entry(&result, b"FDSHELL_PROTOCOL=").unwrap(),
        "FDSHELL_PROTOCOL=1",
        "unconditional w.r.t. envfilter, unlike FDSHELL_DIRFD"
    );
}

#[test]
fn the_protocol_row_survives_an_allowlist_that_does_not_name_it() {
    let mut filter = EnvFilter::new();
    filter.allow.push(c"OTHER_NAME".into());
    let exports: HashMap<ShortCStr, Option<ImportedStr>> = HashMap::new();
    let sock = sock();
    let result = get_environ(
        sys::Pid::from_raw(1),
        &[],
        &exports,
        &filter,
        Some(&sock),
        None,
    );

    assert_eq!(
        find_entry(&result, b"FDSHELL_PROTOCOL=").unwrap(),
        "FDSHELL_PROTOCOL=1",
        "the allowlist decides other names, never this one"
    );
}
