// udev multicasts processed events (after device permissions are applied)
// on group 2. Sandboxes may deny this socket, so keep periodic polling.
use crate::tray::Command;
use std::{os::fd::AsRawFd, sync::mpsc::Sender, thread};

use std::os::fd::{FromRawFd, OwnedFd};
fn relevant(message: &[u8]) -> bool {
    let mut tty = false;
    let mut action = false;
    for field in message.split(|&b| b == 0) {
        tty |= field.starts_with(b"DEVNAME=/dev/ttyACM");
        action |= matches!(field, b"ACTION=add" | b"ACTION=remove");
    }
    tty && action
}
pub(crate) fn watch(tx: Sender<Command>) {
    let raw = unsafe {
        libc::socket(
            libc::AF_NETLINK,
            libc::SOCK_RAW | libc::SOCK_CLOEXEC,
            libc::NETLINK_KOBJECT_UEVENT,
        )
    };
    if raw < 0 {
        return;
    }
    let fd = unsafe { OwnedFd::from_raw_fd(raw) };
    let mut addr: libc::sockaddr_nl = unsafe { std::mem::zeroed() };
    addr.nl_family = libc::AF_NETLINK as _;
    addr.nl_groups = 2;
    if unsafe {
        libc::bind(
            raw,
            std::ptr::addr_of!(addr).cast(),
            std::mem::size_of_val(&addr) as _,
        )
    } != 0
    {
        return;
    }
    thread::spawn(move || {
        let mut buf = [0u8; 16384];
        loop {
            let n = unsafe { libc::recv(fd.as_raw_fd(), buf.as_mut_ptr().cast(), buf.len(), 0) };
            if n < 0
                && matches!(
                    std::io::Error::last_os_error().raw_os_error(),
                    Some(libc::EINTR | libc::ENOBUFS)
                )
            {
                continue;
            }
            if n <= 0 || (relevant(&buf[..n as usize]) && tx.send(Command::Refresh).is_err()) {
                break;
            }
        }
    });
}
#[test]
fn filters_events() {
    assert!(relevant(b"libudev\0ACTION=add\0DEVNAME=/dev/ttyACM1\0"));
    assert!(relevant(b"ACTION=remove\0DEVNAME=/dev/ttyACM0\0"));
    assert!(!relevant(b"ACTION=add\0DEVNAME=/dev/sda\0"));
}
