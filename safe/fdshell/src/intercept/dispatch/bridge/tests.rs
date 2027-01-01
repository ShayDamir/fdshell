#![allow(clippy::unwrap_used)]
//! The four split-enum bridges' contract (task #809): `Ok` passes through
//! untouched, a runtime report lands on `CmdError::BuiltinFailed` with its
//! domain message still in the chain, and a `Never` stays `Never`.

use alloc::format;
use alloc::vec;
use error_stack::Report;

use super::*;
use crate::error::cmd::CmdError;

#[test]
fn bridge_fc_passes_ok_and_maps_runtime_and_never() {
    assert!(matches!(
        super::bridge_fc(Ok(Some((None, None)))),
        Ok(Some((None, None)))
    ));
    let report = super::bridge_fc(Err(Report::new(FcError::NoCommand))).unwrap_err();
    assert!(matches!(report.current_context(), CmdError::BuiltinFailed));
    assert!(
        format!("{report:?}").contains("fc: no command found"),
        "the domain message must stay in the chain: {report:?}"
    );
    let report = super::bridge_fc(Err(Report::new(FcError::Never))).unwrap_err();
    assert!(matches!(report.current_context(), CmdError::Never));
}

#[test]
fn bridge_history_passes_ok_and_maps_runtime_and_never() {
    assert!(matches!(
        super::bridge_history(Ok(Some((None, None)))),
        Ok(Some((None, None)))
    ));
    let report = super::bridge_history(Err(Report::new(HistoryError::AnrwExclusive))).unwrap_err();
    assert!(matches!(report.current_context(), CmdError::BuiltinFailed));
    assert!(
        format!("{report:?}").contains("history: cannot use more than one of -anrw"),
        "the domain message must stay in the chain: {report:?}"
    );
    let report = super::bridge_history(Err(Report::new(HistoryError::Never))).unwrap_err();
    assert!(matches!(report.current_context(), CmdError::Never));
}

#[test]
fn bridge_timeout_passes_ok_and_maps_runtime_and_never() {
    assert!(matches!(
        super::bridge_timeout(Ok(Some((None, None)))),
        Ok(Some((None, None)))
    ));
    let report =
        super::bridge_timeout(Err(Report::new(TimeoutError::TimeoutMissingSeconds))).unwrap_err();
    assert!(matches!(report.current_context(), CmdError::BuiltinFailed));
    assert!(
        format!("{report:?}").contains("timeout: missing seconds argument"),
        "the domain message must stay in the chain: {report:?}"
    );
    let report = super::bridge_timeout(Err(Report::new(TimeoutError::Never))).unwrap_err();
    assert!(matches!(report.current_context(), CmdError::Never));
}

#[test]
fn bridge_sendmsg_passes_ok_and_maps_runtime_and_never() {
    assert!(matches!(
        super::bridge_sendmsg(Ok(Some((None, None)))),
        Ok(Some((None, None)))
    ));
    let report =
        super::bridge_sendmsg(Err(Report::new(SendmsgError::SendmsgBadSocket))).unwrap_err();
    assert!(matches!(report.current_context(), CmdError::BuiltinFailed));
    assert!(
        format!("{report:?}").contains("sendmsg: socket must be an fd variable"),
        "the domain message must stay in the chain: {report:?}"
    );
    let report = super::bridge_sendmsg(Err(Report::new(SendmsgError::Never))).unwrap_err();
    assert!(matches!(report.current_context(), CmdError::Never));
}

/// `bridge_landlock` names the validator/expansion frames back, rides the
/// rest under `BuiltinFailed`, and keeps `Never` as `Never`.
#[test]
fn bridge_landlock_names_each_frame_back() {
    type Case = (LandlockError, fn(&CmdError) -> bool);
    let cases: Vec<Case> = vec![
        (LandlockError::Never, |c| matches!(c, CmdError::Never)),
        (LandlockError::Resolve, |c| matches!(c, CmdError::Resolve)),
        (
            LandlockError::BuiltinKeywordNotSupported {
                command: "landlock",
            },
            |c| matches!(c, CmdError::BuiltinKeywordNotSupported { command } if *command == "landlock"),
        ),
        (
            LandlockError::CapturesNotSupported {
                command: "landlock",
            },
            |c| matches!(c, CmdError::CapturesNotSupported { command } if *command == "landlock"),
        ),
        (LandlockError::LandlockNoRule, |c| {
            matches!(c, CmdError::BuiltinFailed)
        }),
        (
            LandlockError::LandlockBadFlag {
                value: sys::ShortCStr::from(c"--bogus"),
            },
            |c| matches!(c, CmdError::BuiltinFailed),
        ),
    ];
    for (error, expect) in cases {
        let report = super::bridge_landlock(Err::<_, _>(Report::new(error))).unwrap_err();
        assert!(expect(report.current_context()), "for {report:?}");
    }
}

/// `bridge_local` names each `LocalError` frame back (task #798): a deleted
/// arm would ride under `BuiltinFailed` instead.
#[test]
#[allow(clippy::type_complexity)]
fn bridge_local_names_each_frame_back() {
    use crate::error::cmd::local::LocalError;
    let cases: Vec<(LocalError, fn(&CmdError) -> bool)> = vec![
        (LocalError::Never, |c| matches!(c, CmdError::Never)),
        (LocalError::Resolve, |c| matches!(c, CmdError::Resolve)),
        (
            LocalError::BuiltinKeywordNotSupported { command: "local" },
            |c| matches!(c, CmdError::BuiltinKeywordNotSupported { command } if *command == "local"),
        ),
        (
            LocalError::CapturesNotSupported { command: "local" },
            |c| matches!(c, CmdError::CapturesNotSupported { command } if *command == "local"),
        ),
        (LocalError::WriteFailed, |c| {
            matches!(c, CmdError::ListingWriteFailed("local"))
        }),
        (LocalError::OutsideFunction, |c| {
            matches!(c, CmdError::BuiltinFailed)
        }),
        (
            LocalError::BadName {
                name: sys::ShortCStr::from(c"x"),
            },
            |c| matches!(c, CmdError::BuiltinFailed),
        ),
    ];
    for (local, expect) in cases {
        let report = super::bridge_local(Err::<_, _>(Report::new(local))).unwrap_err();
        assert!(expect(report.current_context()), "for {report:?}");
    }
}
