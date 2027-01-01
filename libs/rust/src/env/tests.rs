#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use super::*;
use std::sync::Mutex;

static ENV_LOCK: Mutex<()> = Mutex::new(());

fn set_env(name: &str, value: Option<&str>) {
    // SAFETY: callers hold ENV_LOCK, so no other test mutates the
    // environment concurrently; nextest runs each test binary per process.
    unsafe {
        match value {
            Some(v) => std::env::set_var(name, v),
            None => std::env::remove_var(name),
        }
    }
}

fn with_env(name: &str, value: Option<&str>, f: impl FnOnce()) {
    let _guard = ENV_LOCK.lock().unwrap();
    let previous = std::env::var(name).ok();
    set_env(name, value);
    f();
    set_env(name, previous.as_deref());
}

#[test]
fn socket_fd_missing_names_the_variable() {
    with_env("FDSHELL_SOCKET", None, || {
        let err = socket_fd().unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
        assert!(err.to_string().contains("FDSHELL_SOCKET"), "{err}");
    });
}

#[test]
fn socket_fd_rejects_non_numeric_and_negative() {
    for bad in ["abc", "-1", "3x", ""] {
        with_env("FDSHELL_SOCKET", Some(bad), || {
            let err = socket_fd().unwrap_err();
            assert!(err.to_string().contains("FDSHELL_SOCKET"), "{err}");
        });
    }
}

#[test]
fn socket_fd_parses_a_number() {
    with_env("FDSHELL_SOCKET", Some("7"), || {
        assert_eq!(socket_fd().unwrap(), 7)
    });
    with_env("FDSHELL_SOCKET", Some("0"), || {
        assert_eq!(socket_fd().unwrap(), 0)
    });
}

#[test]
fn protocol_version_defaults_for_absent_zero_and_garbage() {
    for value in [None, Some("0"), Some("abc"), Some("-3"), Some("1.5")] {
        with_env("FDSHELL_PROTOCOL", value, || {
            assert_eq!(protocol_version(), PROTOCOL_VERSION);
        });
    }
}

#[test]
fn protocol_version_caps_above_its_own() {
    with_env("FDSHELL_PROTOCOL", Some("1"), || {
        assert_eq!(protocol_version(), 1);
    });
    with_env("FDSHELL_PROTOCOL", Some("99"), || {
        assert_eq!(protocol_version(), PROTOCOL_VERSION);
    });
}
