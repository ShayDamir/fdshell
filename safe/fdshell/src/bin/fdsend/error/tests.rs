use alloc::string::ToString;

use crate::error::FdsendError;

#[test]
fn every_variant_names_itself() {
    assert!(FdsendError::Init.to_string().contains("initialize"));
    assert!(FdsendError::MissingTag.to_string().contains("missing tag"));
    assert!(
        FdsendError::MissingFd
            .to_string()
            .contains("missing file descriptor")
    );
    assert!(
        FdsendError::InvalidFd
            .to_string()
            .contains("invalid file descriptor")
    );
    assert!(
        FdsendError::MissingSocket
            .to_string()
            .contains("FDSHELL_SOCKET")
    );
    assert!(
        FdsendError::InvalidSocket
            .to_string()
            .contains("FDSHELL_SOCKET")
    );
    assert!(FdsendError::FdFailed.to_string().contains("duplicate"));
    assert!(FdsendError::SendFailed.to_string().contains("send"));
}

#[test]
fn ready_takes_no_fds_names_itself() {
    assert!(
        FdsendError::ReadyTakesNoFds
            .to_string()
            .contains("ready takes no file descriptors")
    );
}
