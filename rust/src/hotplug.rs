// udev multicasts processed events (after device permissions are applied)
// on group 2. Sandboxes may deny this socket, so keep periodic polling.
use crate::tray::Command;
use std::{os::fd::AsRawFd, sync::mpsc::Sender, thread};

use std::os::fd::{FromRawFd, OwnedFd};
fn relevant(message: &[u8]) -> bool {
    let mut tty = false;
    let mut action = false;
    let mut vendor = None;
    let mut model = None;
    for field in message.split(|&b| b == 0) {
        if field.starts_with(b"DEVNAME=/dev/ttyACM") {
            tty = true;
        } else if matches!(field, b"ACTION=add" | b"ACTION=remove") {
            action = true;
        } else if let Some(value) = field.strip_prefix(b"ID_VENDOR_ID=") {
            vendor = Some(value);
        } else if let Some(value) = field.strip_prefix(b"ID_MODEL_ID=") {
            model = Some(value);
        }
    }
    if !tty || !action {
        return false;
    }
    // Reject unrelated USB ACM devices when udev reports IDs, but keep
    // minimal remove events that omit them so disconnects are never missed.
    if vendor.is_some_and(|v| !v.eq_ignore_ascii_case(b"1395"))
        || model.is_some_and(|m| !m.eq_ignore_ascii_case(b"009a"))
    {
        return false;
    }
    true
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
    assert!(relevant(
        b"ACTION=add\0DEVNAME=/dev/ttyACM0\0ID_VENDOR_ID=1395\0ID_MODEL_ID=009a\0"
    ));
    assert!(relevant(
        b"ACTION=add\0DEVNAME=/dev/ttyACM0\0ID_VENDOR_ID=1395\0ID_MODEL_ID=009A\0"
    ));
    assert!(!relevant(
        b"ACTION=add\0DEVNAME=/dev/ttyACM0\0ID_VENDOR_ID=2341\0ID_MODEL_ID=0043\0"
    ));
    assert!(!relevant(
        b"ACTION=remove\0DEVNAME=/dev/ttyACM0\0ID_VENDOR_ID=1395\0ID_MODEL_ID=9999\0"
    ));
    assert!(!relevant(b"ACTION=add\0DEVNAME=/dev/sda\0"));
}
