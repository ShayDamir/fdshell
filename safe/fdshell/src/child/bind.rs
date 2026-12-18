// mutants: -C --lib -C --test -C sockets -- -E 'test(/^child::bind::/) | binary(sockets)'
//! `bind [--type stream|dgram] ADDRESS` — create a socket and bind it; the
//! new socket is captured into an fd var via `%>%var` (bounded form
//! `%>%array[N]`).
//!
//! ADDRESS: `@name` is an AF_UNIX abstract-namespace name (no filesystem
//! object); `path` is an AF_UNIX filesystem socket resolved against the
//! CWD (the script owns the path and must unlink it after use);
//! `--addr ADDR --port N` is AF_INET v4 (`--bind ADDR` is the accepted
//! historical spelling). `bind` never calls `listen(2)`, so `--backlog`
//! is rejected here — use `listen`.

use builtins::error::BuiltinError;
use error_stack::{Report, ResultExt};
use sys::LocalFd;

use super::Ctx;
use super::netaddr::{self, Address, SocketType};

pub(super) fn handle_bind(ctx: &mut Ctx) -> Result<i32, Report<BuiltinError>> {
    let cfg = netaddr::parse_net_args(ctx.refs, false)?; // bind never calls listen(2)
    let sock = shell_sock(ctx)?;
    let fd = create_socket(cfg.ty, &cfg.addr)?;
    bind_socket(&fd, &cfg.addr)?;
    sock.send_fd(&fd, c"bind")
        .change_context(BuiltinError::SendFdFailed)?;
    Ok(0)
}

/// The capture socket the parent waits on; the child must report through it.
pub(super) fn shell_sock<'a>(ctx: &'a Ctx<'_>) -> Result<&'a LocalFd, Report<BuiltinError>> {
    Ok(ctx
        .state
        .shell_sock
        .as_ref()
        .ok_or(BuiltinError::SendFdFailed)?)
}

/// Shared with `listen`: open the socket matching the address family and
/// type, and bind it to the parsed address.
pub(super) fn create_socket(
    ty: SocketType,
    addr: &Address,
) -> Result<LocalFd, Report<BuiltinError>> {
    let domain = match addr {
        Address::UdsPath(_) | Address::UdsAbstract(_) => sys::net::AF_UNIX,
        Address::Inet { .. } => sys::net::AF_INET,
    };
    let kind = match ty {
        SocketType::Stream => sys::net::SOCK_STREAM,
        SocketType::Dgram => sys::net::SOCK_DGRAM,
    };
    sys::net::socket(domain, kind).change_context(BuiltinError::Syscall)
}

pub(super) fn bind_socket(fd: &LocalFd, addr: &Address) -> Result<(), Report<BuiltinError>> {
    match addr {
        Address::UdsPath(p) => fd
            .bind_uds_path(p.export())
            .change_context(BuiltinError::Syscall),
        Address::UdsAbstract(n) => fd
            .bind_uds_abstract(n.export())
            .change_context(BuiltinError::Syscall),
        Address::Inet { addr, port } => {
            // Server side only (`connect` uses `connect_socket`): a shell
            // that actively closes an accepted connection leaves the port in
            // `TIME_WAIT`, and the option is what lets a restart rebind it.
            fd.set_reuseaddr().change_context(BuiltinError::Syscall)?;
            fd.bind_inet(addr.export(), *port)
                .change_context(BuiltinError::Syscall)
        }
    }
}

#[cfg(test)]
mod tests;
