//! Command dispatch errors (run.rs, cond.rs).

pub(crate) mod error;
pub(crate) mod fc;
pub(crate) mod history;
pub(crate) mod landlock;
pub(crate) mod local;
pub(crate) mod sendmsg;
pub(crate) mod timeout;

pub(crate) use error::CmdError;
