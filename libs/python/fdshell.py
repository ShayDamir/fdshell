"""Sender client for the fdshell ``FDSHELL_SOCKET`` protocol (version 1).

Standard library only. Sends one file descriptor per ``sendmsg`` under a
user-chosen tag; the caller's descriptor is duplicated (close-on-exec)
before sending and stays open and untouched.
"""

import errno
import os
import socket
from array import array

__all__ = ["PROTOCOL_VERSION", "TAG_MAX", "protocol_version", "send_fd", "socket_fd"]

PROTOCOL_VERSION = 1
TAG_MAX = 4096


def socket_fd() -> int:
    """Return the socket number from ``FDSHELL_SOCKET``.

    Raises ``OSError`` naming ``FDSHELL_SOCKET`` when it is missing,
    non-numeric or negative.
    """
    value = os.environ.get("FDSHELL_SOCKET")
    if value is None:
        raise OSError(errno.EINVAL, "FDSHELL_SOCKET is not set")
    try:
        parsed = int(value, 10)
    except ValueError:
        raise OSError(
            errno.EINVAL, "FDSHELL_SOCKET is not a valid file descriptor number"
        ) from None
    if parsed < 0:
        raise OSError(errno.EINVAL, "FDSHELL_SOCKET is not a valid file descriptor number")
    return parsed


def protocol_version() -> int:
    """Return ``FDSHELL_PROTOCOL`` capped at this module's version.

    Absent, non-numeric, negative or ``0`` values mean a pre-spec parent
    and answer ``PROTOCOL_VERSION``.
    """
    value = os.environ.get("FDSHELL_PROTOCOL")
    if value is None:
        return PROTOCOL_VERSION
    try:
        parsed = int(value, 10)
    except ValueError:
        return PROTOCOL_VERSION
    if parsed <= 0:
        return PROTOCOL_VERSION
    return min(parsed, PROTOCOL_VERSION)


def send_fd(sock: int, fd: int, tag: str | bytes) -> None:
    """Send one file descriptor over ``sock`` under ``tag``.

    ``sock`` and ``fd`` are integer file descriptors owned by the caller;
    neither is closed. The tag is sent NUL-terminated, at most
    ``TAG_MAX`` bytes including the NUL: a longer tag raises
    ``OSError`` with ``errno.E2BIG`` and an embedded NUL with
    ``errno.EINVAL``. The source descriptor is duplicated before
    sending, so duplicates and shared offsets are preserved. The
    underlying ``errno`` is preserved on failure; version 1 has no wire
    error reporting.
    """
    if isinstance(tag, str):
        data = tag.encode("utf-8")
    elif isinstance(tag, bytes):
        data = tag
    else:
        raise TypeError("tag must be str or bytes")
    if b"\x00" in data:
        raise OSError(errno.EINVAL, "tag contains a NUL byte")
    if len(data) + 1 > TAG_MAX:
        raise OSError(errno.E2BIG, "tag exceeds TAG_MAX including the NUL byte")
    sock_dup = os.dup(sock)
    try:
        dup = os.dup(fd)
    except BaseException:
        os.close(sock_dup)
        raise
    try:
        ancdata = [(socket.SOL_SOCKET, socket.SCM_RIGHTS, array("i", [dup]))]
        # ``sock`` is the AF_UNIX SOCK_STREAM descriptor the protocol
        # hands out. Wrapping a fileno takes ownership of it, so wrap a
        # dup and let the view close that dup only. If wrapping fails
        # (e.g. ``sock`` is a pipe), no view exists to close the dup,
        # so close it here before re-raising.
        try:
            view = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM, fileno=sock_dup)
        except BaseException:
            os.close(sock_dup)
            raise
        try:
            view.sendmsg([data + b"\x00"], ancdata, 0)
        finally:
            view.close()
    finally:
        os.close(dup)
