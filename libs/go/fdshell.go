// Package fdshell is a sender client for the fdshell FDSHELL_SOCKET
// protocol (version 1). It sends one file descriptor per sendmsg under
// a user-chosen tag; the caller's descriptor is duplicated
// (close-on-exec) before sending and stays open and untouched.
// Standard library only.
package fdshell

import (
	"errors"
	"fmt"
	"os"
	"strconv"
	"strings"
	"syscall"
)

// ProtocolVersion is the protocol version this package speaks.
const ProtocolVersion = 1

// TagMax is the maximum tag length in bytes, including the NUL.
const TagMax = 4096

// SocketFD returns the socket number from FDSHELL_SOCKET.
func SocketFD() (int, error) {
	value, ok := os.LookupEnv("FDSHELL_SOCKET")
	if !ok {
		return 0, errors.New("FDSHELL_SOCKET is not set")
	}
	parsed, err := strconv.Atoi(value)
	if err != nil {
		return 0, fmt.Errorf("FDSHELL_SOCKET is not a valid file descriptor number: %w", err)
	}
	if parsed < 0 {
		return 0, errors.New("FDSHELL_SOCKET is not a valid file descriptor number")
	}
	return parsed, nil
}

// ProtocolVersionFromEnv returns FDSHELL_PROTOCOL capped at
// ProtocolVersion. Absent, non-numeric, negative or 0 values mean a
// pre-spec parent and answer ProtocolVersion.
func ProtocolVersionFromEnv() uint32 {
	value, ok := os.LookupEnv("FDSHELL_PROTOCOL")
	if !ok {
		return ProtocolVersion
	}
	parsed, err := strconv.Atoi(value)
	if err != nil || parsed <= 0 {
		return ProtocolVersion
	}
	if parsed > ProtocolVersion {
		return ProtocolVersion
	}
	return uint32(parsed)
}

// SendFD sends one file descriptor over sock under tag. Neither sock
// nor fd is closed by the library. The tag is sent NUL-terminated, at
// most TagMax bytes including the NUL: a longer tag fails with
// syscall.E2BIG and a tag containing a NUL byte with an error. The
// source descriptor is duplicated before sending, so duplicates and
// shared offsets are preserved. The underlying errno is preserved on
// failure; version 1 has no wire error reporting.
func SendFD(sock, fd int, tag string) error {
	if strings.Contains(tag, "\x00") {
		return errors.New("tag contains a NUL byte")
	}
	if len(tag)+1 > TagMax {
		return syscall.E2BIG
	}
	dup, err := dupCloexec(fd)
	if err != nil {
		return err
	}
	defer syscall.Close(dup)
	data := append([]byte(tag), 0)
	return sendmsg(sock, dup, data)
}

func dupCloexec(fd int) (int, error) {
	r1, _, errno := syscall.Syscall(syscall.SYS_FCNTL, uintptr(fd),
		uintptr(syscall.F_DUPFD_CLOEXEC), uintptr(3))
	if errno != 0 {
		return -1, errno
	}
	return int(r1), nil
}

func sendmsg(sock, dup int, data []byte) error {
	return syscall.Sendmsg(sock, data, syscall.UnixRights(dup), nil, 0)
}
