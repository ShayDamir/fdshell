#include "fdshell.h"

#include <stdio.h>
#include <string.h>

static int failures = 0;

static void check(int ok, const char *what) {
    if (!ok) {
        fprintf(stderr, "FAIL: %s\n", what);
        failures++;
    }
}

static int recv_one(int peer, char *data, size_t cap, int *out_fd) {
    char ctrl[CMSG_SPACE(sizeof(int))];
    struct iovec iov = {data, cap};
    struct msghdr msg = {0};
    msg.msg_iov = &iov;
    msg.msg_iovlen = 1;
    msg.msg_control = ctrl;
    msg.msg_controllen = sizeof(ctrl);
    ssize_t n = recvmsg(peer, &msg, 0);
    if (n < 0) {
        return -1;
    }
    struct cmsghdr *cmsg = CMSG_FIRSTHDR(&msg);
    if (cmsg == NULL || cmsg->cmsg_level != SOL_SOCKET ||
        cmsg->cmsg_type != SCM_RIGHTS) {
        return -1;
    }
    memcpy(out_fd, CMSG_DATA(cmsg), sizeof(*out_fd));
    return (int)n;
}

int main(void) {
    int socks[2];
    int fds[2];
    if (socketpair(AF_UNIX, SOCK_STREAM, 0, socks) != 0) {
        perror("socketpair");
        return 1;
    }
    if (pipe(fds) != 0) {
        perror("pipe");
        return 1;
    }
    if (write(fds[1], "42", 2) != 2) {
        perror("write");
        return 1;
    }

    check(fdshell_send_fd(socks[0], fds[0], "hello") == 0, "send_fd succeeds");
    check(fcntl(fds[0], F_GETFD) != -1, "source fd stays open after send");

    char data[FDSHELL_TAG_MAX];
    int received = -1;
    int n = recv_one(socks[1], data, sizeof(data), &received);
    check(n == 6, "received tag length including NUL");
    check(n == 6 && memcmp(data, "hello\0", 6) == 0, "received tag bytes");
    char buf[8];
    ssize_t got = received >= 0 ? read(received, buf, sizeof(buf)) : -1;
    check(got == 2 && memcmp(buf, "42", 2) == 0, "received fd readable");

    /* Duplicate send of the same fd delivers twice. */
    check(fdshell_send_fd(socks[0], fds[0], "dup") == 0, "first dup send");
    check(fdshell_send_fd(socks[0], fds[0], "dup") == 0, "second dup send");
    int first = -1;
    int second = -1;
    check(recv_one(socks[1], data, sizeof(data), &first) == 4, "first dup frame");
    check(recv_one(socks[1], data, sizeof(data), &second) == 4, "second dup frame");
    check(first != second && first >= 0 && second >= 0, "dup frames carry distinct fds");

    /* Over-long tag: 4096 bytes + NUL exceeds TAG_MAX. */
    char long_tag[FDSHELL_TAG_MAX + 1];
    memset(long_tag, 'a', FDSHELL_TAG_MAX);
    long_tag[FDSHELL_TAG_MAX] = '\0';
    errno = 0;
    check(fdshell_send_fd(socks[0], fds[0], long_tag) == -1 && errno == E2BIG,
          "over-long tag answers E2BIG");

    /* Bad source fd preserves EBADF. */
    errno = 0;
    check(fdshell_send_fd(socks[0], -1, "tag") == -1 && errno == EBADF,
          "bad source fd answers EBADF");

    /* Environment parsing. */
    unsetenv("FDSHELL_SOCKET");
    errno = 0;
    check(fdshell_socket() == -1 && errno == EINVAL,
          "missing FDSHELL_SOCKET errors naming EINVAL");
    setenv("FDSHELL_SOCKET", "notanumber", 1);
    check(fdshell_socket() == -1, "non-numeric FDSHELL_SOCKET errors");
    setenv("FDSHELL_SOCKET", "-1", 1);
    check(fdshell_socket() == -1, "negative FDSHELL_SOCKET errors");
    setenv("FDSHELL_SOCKET", "7", 1);
    check(fdshell_socket() == 7, "FDSHELL_SOCKET parses");

    unsetenv("FDSHELL_PROTOCOL");
    check(fdshell_protocol_version() == 1, "absent protocol is 1");
    setenv("FDSHELL_PROTOCOL", "0", 1);
    check(fdshell_protocol_version() == 1, "zero protocol is 1");
    setenv("FDSHELL_PROTOCOL", "abc", 1);
    check(fdshell_protocol_version() == 1, "non-numeric protocol is 1");
    setenv("FDSHELL_PROTOCOL", "99", 1);
    check(fdshell_protocol_version() == 1, "protocol above own is capped");

    if (received >= 0) {
        close(received);
    }
    if (first >= 0) {
        close(first);
    }
    if (second >= 0) {
        close(second);
    }
    close(fds[0]);
    close(fds[1]);
    close(socks[0]);
    close(socks[1]);
    if (failures != 0) {
        fprintf(stderr, "%d check(s) failed\n", failures);
        return 1;
    }
    printf("fdshell C client tests passed\n");
    return 0;
}
