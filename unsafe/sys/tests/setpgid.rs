#![allow(clippy::unwrap_used)]

use sys::env::getpid;
use sys::fork_pidfd::fork_pidfd;
use sys::pipe::pipe2;
use sys::setpgid::{ProcessGroup, setpgid};
use sys::siginfo::WaitStatus;
use sys::signal::SIGKILL;

/// The parent, not the child, sets the group after the fork — the shape the shell
/// uses for a job — and the group's id is the pid of the job's **first** process.
/// Here that leader is a second process, so the number the moved child reads back is
/// neither its own pid nor the test process's group: `setpgid` has to have done
/// something, the leader-pid rule has to hold, and the group argument has to have
/// been read (a group argument of `0` is the kernel's "group id = the first argument",
/// a different number here). The child compares its own group with the number the
/// parent writes it and answers through its exit code: 0 = match.
#[test]
fn a_group_is_led_by_the_pid_of_the_jobs_first_process() {
    let (reader, writer) = pipe2(0).unwrap();

    // The leader stays alive as a group leader until the parent is done with it.
    let (leader_pid, leader_fd) = fork_pidfd().unwrap();
    if leader_pid.as_raw() == 0 {
        // SAFETY: `pause()` takes no arguments and blocks until a signal is
        // delivered; the parent's `SIGKILL` is the one that ends this child.
        unsafe { libc::pause() };
        sys::exit(0);
    }
    setpgid(&leader_pid, &ProcessGroup::from_leader(&leader_pid)).unwrap();

    let (child_pid, child_fd) = fork_pidfd().unwrap();
    if child_pid.as_raw() == 0 {
        let mut expected = [0u8; 4];
        let read = reader.read(&mut expected).unwrap();
        assert_eq!(read, 4, "one process-group id");
        let expected = ProcessGroup::from_raw(i32::from_ne_bytes(expected));
        sys::exit(i32::from(ProcessGroup::of_self().unwrap() != expected));
    }
    setpgid(&child_pid, &ProcessGroup::from_leader(&leader_pid)).unwrap();

    writer
        .write_all(&leader_pid.as_raw().to_ne_bytes())
        .unwrap();
    assert_eq!(
        child_fd.unwrap().wait_pidfd().unwrap(),
        WaitStatus::Exited(0),
        "the group id is the leader's pid, not the child's own"
    );

    sys::signal::kill(leader_pid, SIGKILL).unwrap();
    assert_eq!(
        leader_fd.unwrap().wait_pidfd().unwrap(),
        WaitStatus::Signaled(SIGKILL),
        "the leader outlived the check, so it is reaped here"
    );
}

/// A process moved into a group led by its own pid *is* that group's leader: the
/// child sets its own group and reads it back with `getpgrp`, and exits 0 when the
/// two agree.
#[test]
fn a_child_that_sets_its_own_group_leads_it() {
    let (child_pid, pidfd_opt) = fork_pidfd().unwrap();
    match pidfd_opt {
        None => {
            let own = ProcessGroup::from_leader(&getpid());
            setpgid(&own_as_pid(&own), &own).unwrap();
            sys::exit(i32::from(ProcessGroup::of_self().unwrap() != own));
        }
        Some(pidfd) => {
            assert_ne!(child_pid.as_raw(), 0, "the parent holds the child's pid");
            assert_eq!(pidfd.wait_pidfd().unwrap(), WaitStatus::Exited(0));
        }
    }
}

/// The leader-pid rule in the other direction: the group this child leads is led by
/// the pid the newtype was built from.
fn own_as_pid(group: &ProcessGroup) -> sys::Pid {
    sys::Pid::from_raw(group.as_raw())
}
