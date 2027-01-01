import errno
import os
import socket
import unittest
from array import array
from unittest import mock

import fdshell


def recv_one(peer):
    data, ancdata, _flags, _addr = peer.recvmsg(
        fdshell.TAG_MAX, socket.CMSG_SPACE(4)
    )
    fds = []
    for level, ctype, payload in ancdata:
        if level == socket.SOL_SOCKET and ctype == socket.SCM_RIGHTS:
            fds.extend(array("i", payload).tolist())
    assert len(fds) == 1, f"expected exactly one fd, got {fds}"
    return data, fds[0]


class SendFdTests(unittest.TestCase):
    def setUp(self):
        self.sender, self.peer = socket.socketpair()
        self.rd, self.wr = os.pipe()
        os.write(self.wr, b"42")

    def tearDown(self):
        for fd in (self.rd, self.wr):
            if fd >= 0:
                os.close(fd)
        self.sender.close()
        self.peer.close()

    def test_sends_tag_and_fd_and_keeps_source_open(self):
        fdshell.send_fd(self.sender.fileno(), self.rd, "hello")
        os.fstat(self.rd)  # raises if the source was closed
        data, received = recv_one(self.peer)
        self.assertEqual(data, b"hello\x00")
        self.assertEqual(os.read(received, 8), b"42")
        os.close(received)

    def test_bytes_tag_and_tag_at_max(self):
        tag = b"a" * (fdshell.TAG_MAX - 1)
        fdshell.send_fd(self.sender.fileno(), self.rd, tag)
        data, received = recv_one(self.peer)
        self.assertEqual(data, tag + b"\x00")
        os.close(received)

    def test_duplicate_send_delivers_twice(self):
        fdshell.send_fd(self.sender.fileno(), self.rd, "dup")
        fdshell.send_fd(self.sender.fileno(), self.rd, "dup")
        data1, fd1 = recv_one(self.peer)
        data2, fd2 = recv_one(self.peer)
        self.assertEqual(data1, b"dup\x00")
        self.assertEqual(data2, b"dup\x00")
        # Close the write end so the shared description reaches EOF.
        os.close(self.wr)
        self.wr = -1
        # Both frames name the same pipe description, so its offset is
        # shared: the first read consumes "42", the second sees EOF.
        self.assertEqual(os.read(fd1, 8), b"42")
        self.assertEqual(os.read(fd2, 8), b"")
        os.close(fd1)
        os.close(fd2)

    def test_over_long_tag_answers_e2big(self):
        with self.assertRaises(OSError) as caught:
            fdshell.send_fd(self.sender.fileno(), self.rd, "a" * fdshell.TAG_MAX)
        self.assertEqual(caught.exception.errno, errno.E2BIG)

    def test_interior_nul_rejected(self):
        with self.assertRaises(OSError) as caught:
            fdshell.send_fd(self.sender.fileno(), self.rd, "a\x00b")
        self.assertEqual(caught.exception.errno, errno.EINVAL)

    def test_bad_source_fd_preserves_ebadf(self):
        with self.assertRaises(OSError) as caught:
            fdshell.send_fd(self.sender.fileno(), -1, "tag")
        self.assertEqual(caught.exception.errno, errno.EBADF)

    def test_non_socket_sock_raises_without_leaking_a_dup(self):
        before = set(os.listdir("/proc/self/fd"))
        with self.assertRaises(OSError) as caught:
            fdshell.send_fd(self.rd, self.rd, "tag")
        self.assertEqual(caught.exception.errno, errno.ENOTSOCK)
        self.assertEqual(set(os.listdir("/proc/self/fd")), before)


class EnvTests(unittest.TestCase):
    def test_socket_fd_missing_and_bad(self):
        with mock.patch.dict(os.environ, {}, clear=True):
            with self.assertRaises(OSError) as caught:
                fdshell.socket_fd()
            self.assertIn("FDSHELL_SOCKET", str(caught.exception))
        for bad in ("abc", "-1", "3x", ""):
            with mock.patch.dict(os.environ, {"FDSHELL_SOCKET": bad}):
                with self.assertRaises(OSError):
                    fdshell.socket_fd()

    def test_socket_fd_parses(self):
        with mock.patch.dict(os.environ, {"FDSHELL_SOCKET": "7"}):
            self.assertEqual(fdshell.socket_fd(), 7)

    def test_protocol_version_table(self):
        cases = [({}, 1), ({"FDSHELL_PROTOCOL": "0"}, 1),
                 ({"FDSHELL_PROTOCOL": "abc"}, 1),
                 ({"FDSHELL_PROTOCOL": "-3"}, 1),
                 ({"FDSHELL_PROTOCOL": "1"}, 1),
                 ({"FDSHELL_PROTOCOL": "99"}, 1)]
        for env, expected in cases:
            with mock.patch.dict(os.environ, env, clear=True):
                self.assertEqual(fdshell.protocol_version(), expected)


if __name__ == "__main__":
    unittest.main()
