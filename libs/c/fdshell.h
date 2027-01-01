#pragma once

/* F_DUPFD_CLOEXEC, setenv/unsetenv and CMSG_* need POSIX/GNU headers
   under a strict -std=c11 compile. */
#define _DEFAULT_SOURCE 1
#define _POSIX_C_SOURCE 200809L

#include <errno.h>
#include <fcntl.h>
#include <limits.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/types.h>
#include <unistd.h>

#define FDSHELL_PROTOCOL_VERSION 1
#define FDSHELL_TAG_MAX 4096

static inline int fdshell_socket(void) {
    const char *value = getenv("FDSHELL_SOCKET");
    if (value == NULL || *value == '\0') {
        errno = EINVAL;
        return -1;
    }
    long parsed = 0;
    for (const char *p = value; *p != '\0'; p++) {
        if (*p < '0' || *p > '9') {
            errno = EINVAL;
            return -1;
        }
        if (parsed > (INT_MAX - (*p - '0')) / 10) {
            errno = EINVAL;
            return -1;
        }
        parsed = parsed * 10 + (*p - '0');
    }
    return (int)parsed;
}

static inline unsigned fdshell_protocol_version(void) {
    const char *raw = getenv("FDSHELL_PROTOCOL");
    if (raw == NULL || *raw == '\0') {
        return FDSHELL_PROTOCOL_VERSION;
    }
    long parsed = 0;
    for (const char *p = raw; *p != '\0'; p++) {
        if (*p < '0' || *p > '9') {
            return FDSHELL_PROTOCOL_VERSION;
        }
        if (parsed <= FDSHELL_PROTOCOL_VERSION) {
            parsed = parsed * 10 + (*p - '0');
        }
    }
    if (parsed <= 0 || parsed > FDSHELL_PROTOCOL_VERSION) {
        return FDSHELL_PROTOCOL_VERSION;
    }
    return (unsigned)parsed;
}

static inline int fdshell_send_fd(int sock, int fd, const char *tag) {
    if (tag == NULL) {
        errno = EINVAL;
        return -1;
    }
    size_t len = strlen(tag);
    if (len + 1 > FDSHELL_TAG_MAX) {
        errno = E2BIG;
        return -1;
    }
    int dup = fcntl(fd, F_DUPFD_CLOEXEC, 3);
    if (dup == -1) {
        return -1;
    }
    char data[FDSHELL_TAG_MAX];
    memcpy(data, tag, len);
    data[len] = '\0';
    struct iovec iov = {data, len + 1};
    char ctrl[CMSG_SPACE(sizeof(int))];
    struct msghdr msg = {0};
    msg.msg_iov = &iov;
    msg.msg_iovlen = 1;
    msg.msg_control = ctrl;
    msg.msg_controllen = sizeof(ctrl);
    struct cmsghdr *cmsg = CMSG_FIRSTHDR(&msg);
    cmsg->cmsg_len = CMSG_LEN(sizeof(int));
    cmsg->cmsg_level = SOL_SOCKET;
    cmsg->cmsg_type = SCM_RIGHTS;
    memcpy(CMSG_DATA(cmsg), &dup, sizeof(dup));
    int ret = sendmsg(sock, &msg, 0);
    if (ret == -1) {
        int saved = errno;
        close(dup);
        errno = saved;
        return -1;
    }
    close(dup);
    return 0;
}
