use alloc::vec::Vec;
use error_stack::Report;
use sys::ShortCStr;
use sys::landlock::{
    ACCESS_FS_EXECUTE, ACCESS_FS_MAKE_DIR, ACCESS_FS_MAKE_FIFO, ACCESS_FS_MAKE_REG,
    ACCESS_FS_MAKE_SOCK, ACCESS_FS_MAKE_SYM, ACCESS_FS_READ_DIR, ACCESS_FS_READ_FILE,
    ACCESS_FS_REFER, ACCESS_FS_REMOVE_DIR, ACCESS_FS_REMOVE_FILE, ACCESS_FS_TRUNCATE,
    ACCESS_FS_WRITE_FILE,
};

use super::parse::{Parsed, check_version, handled_access, parse};
use crate::error::cmd::landlock::LandlockError;

fn run(words: &[&str]) -> Result<Parsed, Report<LandlockError>> {
    let args: Vec<ShortCStr> = words
        .iter()
        .map(|w| ShortCStr::from_vec(w.as_bytes().to_vec()).unwrap())
        .collect();
    parse(&args)
}

fn rights_of(parsed: &Parsed, idx: usize) -> u64 {
    parsed.rules.get(idx).map(|(_, r)| *r).unwrap()
}

#[test]
fn allow_ro_rights() {
    let p = run(&["--allow-ro", "%src", "--restrict"]).unwrap();
    assert_eq!(p.rules.len(), 1);
    assert_eq!(p.rules.first().unwrap().0.as_bytes().unwrap(), b"%src");
    assert_eq!(rights_of(&p, 0), ACCESS_FS_READ_FILE + ACCESS_FS_READ_DIR);
    assert!(p.restrict);
}

#[test]
fn allow_rw_rights() {
    let p = run(&["--allow-rw", "%src", "--restrict"]).unwrap();
    let expected = ACCESS_FS_READ_FILE
        + ACCESS_FS_WRITE_FILE
        + ACCESS_FS_TRUNCATE
        + ACCESS_FS_READ_DIR
        + ACCESS_FS_MAKE_REG
        + ACCESS_FS_MAKE_DIR
        + ACCESS_FS_MAKE_SYM
        + ACCESS_FS_MAKE_SOCK
        + ACCESS_FS_MAKE_FIFO
        + ACCESS_FS_REMOVE_FILE
        + ACCESS_FS_REMOVE_DIR
        + ACCESS_FS_REFER;
    assert_eq!(rights_of(&p, 0), expected);
    // Every bit is a distinct single bit; the sum must not double-count.
    assert_eq!(expected.count_ones(), 12);
}

#[test]
fn allow_exec_rights() {
    let p = run(&["--allow-exec", "%bin", "--restrict"]).unwrap();
    assert_eq!(rights_of(&p, 0), ACCESS_FS_EXECUTE);
}

#[test]
fn repeatable_rules_keep_order() {
    let p = run(&[
        "--allow-ro",
        "%a",
        "--allow-exec",
        "%b",
        "--allow-rw",
        "%a",
        "--restrict",
    ])
    .unwrap();
    assert_eq!(p.rules.len(), 3);
    assert_eq!(p.rules.first().unwrap().0.as_bytes().unwrap(), b"%a");
    assert_eq!(p.rules.get(1).unwrap().0.as_bytes().unwrap(), b"%b");
    assert_eq!(rights_of(&p, 1), ACCESS_FS_EXECUTE);
    assert!(rights_of(&p, 2) & ACCESS_FS_TRUNCATE != 0);
}

#[test]
fn missing_restrict_is_error() {
    let r = run(&["--allow-rw", "%src"]);
    assert!(matches!(
        r.unwrap_err().current_context(),
        LandlockError::LandlockNoRestrict
    ));
}

#[test]
fn no_rule_is_error() {
    let r = run(&["--restrict"]);
    assert!(matches!(
        r.unwrap_err().current_context(),
        LandlockError::LandlockNoRule
    ));
}

#[test]
fn empty_args_is_no_rule() {
    let r = run(&[]);
    assert!(matches!(
        r.unwrap_err().current_context(),
        LandlockError::LandlockNoRule
    ));
}

#[test]
fn duplicate_restrict_is_error() {
    let r = run(&["--allow-rw", "%src", "--restrict", "--restrict"]);
    assert!(matches!(
        r.unwrap_err().current_context(),
        LandlockError::LandlockBadFlag { .. }
    ));
}

#[test]
fn unknown_flag_is_error() {
    let r = run(&["--allow-rw", "%src", "--bogus", "--restrict"]);
    assert!(matches!(
        r.unwrap_err().current_context(),
        LandlockError::LandlockBadFlag { .. }
    ));
}

#[test]
fn missing_value_is_error() {
    let r = run(&["--allow-rw"]);
    assert!(matches!(
        r.unwrap_err().current_context(),
        LandlockError::LandlockBadFlag { .. }
    ));
}

#[test]
fn non_percent_var_is_error() {
    let r = run(&["--allow-rw", "src", "--restrict"]);
    assert!(matches!(
        r.unwrap_err().current_context(),
        LandlockError::LandlockNoVar
    ));
}

#[test]
fn stray_positional_is_error() {
    let r = run(&["--allow-rw", "%src", "extra", "--restrict"]);
    assert!(matches!(
        r.unwrap_err().current_context(),
        LandlockError::LandlockBadFlag { .. }
    ));
}

/// `handled_access_fs` names every known right, not just granted ones: an
/// unhandled right is unrestricted, so `--allow-ro` must still handle
/// `MAKE_REG` for a create to be denied (measured with a C probe).
#[test]
fn handled_access_names_every_right_from_abi_3() {
    let handled = handled_access(3);
    for right in [
        ACCESS_FS_EXECUTE,
        ACCESS_FS_WRITE_FILE,
        ACCESS_FS_READ_FILE,
        ACCESS_FS_READ_DIR,
        ACCESS_FS_REMOVE_DIR,
        ACCESS_FS_REMOVE_FILE,
        ACCESS_FS_MAKE_DIR,
        ACCESS_FS_MAKE_REG,
        ACCESS_FS_MAKE_SOCK,
        ACCESS_FS_MAKE_FIFO,
        ACCESS_FS_MAKE_SYM,
        ACCESS_FS_REFER,
        ACCESS_FS_TRUNCATE,
    ] {
        assert_ne!(handled & right, 0, "handled must include {right}");
    }
}

#[test]
fn handled_access_drops_truncate_below_abi_3() {
    let handled = handled_access(2);
    assert_eq!(handled & ACCESS_FS_TRUNCATE, 0);
    assert_ne!(handled & ACCESS_FS_MAKE_REG, 0);
}

#[test]
fn version_gate_rejects_truncate_below_abi_3() {
    let r = check_version(1, &[ACCESS_FS_TRUNCATE]);
    assert!(matches!(
        r.unwrap_err().current_context(),
        LandlockError::LandlockVersion
    ));
    assert!(check_version(2, &[ACCESS_FS_READ_FILE + ACCESS_FS_TRUNCATE]).is_err());
}

#[test]
fn version_gate_accepts_truncate_from_abi_3() {
    assert!(check_version(3, &[ACCESS_FS_TRUNCATE]).is_ok());
    assert!(check_version(12, &[ACCESS_FS_TRUNCATE]).is_ok());
}

#[test]
fn version_gate_accepts_without_truncate() {
    assert!(check_version(1, &[ACCESS_FS_READ_FILE]).is_ok());
    assert!(check_version(2, &[]).is_ok());
}
