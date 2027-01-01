package fdshell

import (
	"errors"
	"os"
	"strings"
	"syscall"
	"testing"
)

func socketpair(t *testing.T) (int, int) {
	t.Helper()
	fds, err := syscall.Socketpair(syscall.AF_UNIX, syscall.SOCK_STREAM, 0)
	if err != nil {
		t.Fatalf("socketpair: %v", err)
	}
	return fds[0], fds[1]
}

func pipe(t *testing.T) (int, int) {
	t.Helper()
	var fds [2]int
	if err := syscall.Pipe2(fds[:], syscall.O_CLOEXEC); err != nil {
		t.Fatalf("pipe2: %v", err)
	}
	return fds[0], fds[1]
}

func recvOne(t *testing.T, peer int) ([]byte, int) {
	t.Helper()
	var data [TagMax]byte
	oob := make([]byte, syscall.CmsgSpace(4))
	n, oobn, _, _, err := syscall.Recvmsg(peer, data[:], oob[:], 0)
	if err != nil {
		t.Fatalf("recvmsg: %v", err)
	}
	msgs, err := syscall.ParseSocketControlMessage(oob[:oobn])
	if err != nil {
		t.Fatalf("ParseSocketControlMessage: %v", err)
	}
	if len(msgs) != 1 {
		t.Fatalf("expected exactly one control message, got %d", len(msgs))
	}
	fds, err := syscall.ParseUnixRights(&msgs[0])
	if err != nil {
		t.Fatalf("ParseUnixRights: %v", err)
	}
	if len(fds) != 1 {
		t.Fatalf("expected exactly one fd, got %v", fds)
	}
	return data[:n], fds[0]
}

func readAll(t *testing.T, fd int) []byte {
	t.Helper()
	var out []byte
	buf := make([]byte, 64)
	for {
		n, err := syscall.Read(fd, buf)
		if err != nil {
			t.Fatalf("read: %v", err)
		}
		if n == 0 {
			return out
		}
		out = append(out, buf[:n]...)
	}
}

func assertOpen(t *testing.T, fd int) {
	t.Helper()
	if _, _, errno := syscall.Syscall(syscall.SYS_FCNTL, uintptr(fd),
		uintptr(syscall.F_GETFD), 0); errno != 0 {
		t.Fatalf("fd %d closed: %v", fd, errno)
	}
}

func TestSendFD(t *testing.T) {
	sock, peer := socketpair(t)
	rd, wr := pipe(t)
	defer syscall.Close(sock)
	defer syscall.Close(peer)
	defer syscall.Close(rd)
	defer syscall.Close(wr)
	if _, err := syscall.Write(wr, []byte("42")); err != nil {
		t.Fatalf("write: %v", err)
	}
	if err := SendFD(sock, rd, "hello"); err != nil {
		t.Fatalf("SendFD: %v", err)
	}
	assertOpen(t, rd)
	data, received := recvOne(t, peer)
	defer syscall.Close(received)
	if string(data) != "hello\x00" {
		t.Fatalf("tag = %q, want %q", data, "hello\x00")
	}
	// Close the write end so the read reaches EOF.
	syscall.Close(wr)
	if got := readAll(t, received); string(got) != "42" {
		t.Fatalf("fd content = %q, want %q", got, "42")
	}
}

func TestSendFDTagAtMax(t *testing.T) {
	sock, peer := socketpair(t)
	rd, wr := pipe(t)
	defer syscall.Close(sock)
	defer syscall.Close(peer)
	defer syscall.Close(rd)
	defer syscall.Close(wr)
	if err := SendFD(sock, rd, strings.Repeat("a", TagMax-1)); err != nil {
		t.Fatalf("SendFD at max: %v", err)
	}
	data, received := recvOne(t, peer)
	defer syscall.Close(received)
	if len(data) != TagMax || data[TagMax-1] != 0 {
		t.Fatalf("tag length = %d, want %d ending in NUL", len(data), TagMax)
	}
}

func TestSendFDDuplicateDeliversTwice(t *testing.T) {
	sock, peer := socketpair(t)
	rd, wr := pipe(t)
	defer syscall.Close(sock)
	defer syscall.Close(peer)
	defer syscall.Close(rd)
	defer syscall.Close(wr)
	if _, err := syscall.Write(wr, []byte("x")); err != nil {
		t.Fatalf("write: %v", err)
	}
	if err := SendFD(sock, rd, "dup"); err != nil {
		t.Fatalf("first SendFD: %v", err)
	}
	if err := SendFD(sock, rd, "dup"); err != nil {
		t.Fatalf("second SendFD: %v", err)
	}
	assertOpen(t, rd)
	data1, fd1 := recvOne(t, peer)
	data2, fd2 := recvOne(t, peer)
	defer syscall.Close(fd1)
	defer syscall.Close(fd2)
	// Close the write end so the shared description reaches EOF.
	// (The deferred close of wr above then reports EBADF, ignored.)
	syscall.Close(wr)
	if string(data1) != "dup\x00" || string(data2) != "dup\x00" {
		t.Fatalf("tags = %q, %q", data1, data2)
	}
	// Both frames name the same pipe description, so its offset is
	// shared: the first read consumes "x", the second sees EOF.
	if got := readAll(t, fd1); string(got) != "x" {
		t.Fatalf("first fd content = %q", got)
	}
	if got := readAll(t, fd2); len(got) != 0 {
		t.Fatalf("second fd content = %q, want EOF", got)
	}
}

func TestSendFDOverLongTag(t *testing.T) {
	sock, _ := socketpair(t)
	defer syscall.Close(sock)
	err := SendFD(sock, 0, strings.Repeat("a", TagMax))
	if !errors.Is(err, syscall.E2BIG) {
		t.Fatalf("err = %v, want E2BIG", err)
	}
}

func TestSendFDInteriorNul(t *testing.T) {
	sock, _ := socketpair(t)
	defer syscall.Close(sock)
	if err := SendFD(sock, 0, "a\x00b"); err == nil {
		t.Fatal("expected error for interior NUL")
	}
}

func TestSendFDBadSourceFD(t *testing.T) {
	sock, _ := socketpair(t)
	defer syscall.Close(sock)
	if err := SendFD(sock, -1, "tag"); !errors.Is(err, syscall.EBADF) {
		t.Fatalf("err = %v, want EBADF", err)
	}
}

func TestSocketFD(t *testing.T) {
	t.Setenv("FDSHELL_SOCKET", "7")
	if got, err := SocketFD(); err != nil || got != 7 {
		t.Fatalf("SocketFD = %d, %v", got, err)
	}
	for _, bad := range []string{"abc", "-1", "3x", ""} {
		t.Setenv("FDSHELL_SOCKET", bad)
		if _, err := SocketFD(); err == nil {
			t.Fatalf("SocketFD(%q) expected error", bad)
		}
	}
}

func TestProtocolVersionFromEnv(t *testing.T) {
	cases := []struct {
		value string
		want  uint32
	}{
		{"0", 1}, {"abc", 1}, {"-3", 1}, {"1", 1}, {"99", 1},
	}
	for _, c := range cases {
		t.Setenv("FDSHELL_PROTOCOL", c.value)
		if got := ProtocolVersionFromEnv(); got != c.want {
			t.Fatalf("ProtocolVersionFromEnv(%q) = %d, want %d", c.value, got, c.want)
		}
	}
	if err := os.Unsetenv("FDSHELL_PROTOCOL"); err != nil {
		t.Fatalf("unsetenv: %v", err)
	}
	if got := ProtocolVersionFromEnv(); got != 1 {
		t.Fatalf("absent protocol = %d, want 1", got)
	}
}
