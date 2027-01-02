#![allow(clippy::unwrap_used)]

use sys::ShortCStr;

use super::resolve;

fn name(value: &'static core::ffi::CStr) -> ShortCStr {
    ShortCStr::from(value)
}

#[test]
fn an_absolute_xdg_config_home_wins() {
    let xdg = name(c"/xdg");
    let home = name(c"/home/user");
    let path = resolve(Some(&xdg), Some(&home)).unwrap();
    assert_eq!(path.as_bytes().unwrap(), b"/xdg/fdshell/config.fdshell");
}

#[test]
fn a_relative_xdg_config_home_falls_back_to_home() {
    let xdg = name(c"relative/xdg");
    let home = name(c"/home/user");
    let path = resolve(Some(&xdg), Some(&home)).unwrap();
    assert_eq!(
        path.as_bytes().unwrap(),
        b"/home/user/.config/fdshell/config.fdshell"
    );
}

#[test]
fn an_empty_xdg_config_home_falls_back_to_home() {
    let xdg = name(c"");
    let home = name(c"/home/user");
    let path = resolve(Some(&xdg), Some(&home)).unwrap();
    assert_eq!(
        path.as_bytes().unwrap(),
        b"/home/user/.config/fdshell/config.fdshell"
    );
}

#[test]
fn an_unset_xdg_config_home_falls_back_to_home() {
    let home = name(c"/home/user");
    let path = resolve(None, Some(&home)).unwrap();
    assert_eq!(
        path.as_bytes().unwrap(),
        b"/home/user/.config/fdshell/config.fdshell"
    );
}

#[test]
fn no_home_answers_no_config() {
    assert!(resolve(None, None).is_none());
    let xdg = name(c"relative/xdg");
    assert!(resolve(Some(&xdg), None).is_none());
}

#[test]
fn an_empty_home_answers_no_config() {
    let home = name(c"");
    assert!(resolve(None, Some(&home)).is_none());
    let xdg = name(c"relative/xdg");
    assert!(resolve(Some(&xdg), Some(&home)).is_none());
}
