mod autostart;
mod cli;
mod config;
mod history;
mod hotplug;
mod icon;
mod notifications;
mod permissions;
mod protocol;
mod serial;
mod status;
mod tray;

use autostart::in_flatpak;
use config::load_config;
use icon::TrayState;
use ksni::blocking::TrayMethods;
use serial::{Device, ErrorCode};
use std::{
    fs::{self, File, OpenOptions},
    os::{
        fd::AsRawFd,
        unix::fs::{OpenOptionsExt, PermissionsExt},
    },
    sync::mpsc,
    thread,
};
use tray::{serial_loop, AppTray};

const VERSION: &str = env!("CARGO_PKG_VERSION");
const APP_ID: &str = "gsp370-tray";
const FLATPAK_APP_ID: &str = "io.github.NasirA1991.Gsp370Tray";

enum Probe {
    Connected { battery: u8, path: String },
    Off,
    NoDevice(String),
    Permission(String),
    Error(String),
}

fn probe(device_override: Option<&str>) -> Probe {
    let device = match Device::open(device_override) {
        Ok(device) => device,
        Err(error) => {
            return match error.code {
                ErrorCode::NoDevice => Probe::NoDevice(error.message),
                ErrorCode::PermissionDenied => Probe::Permission(error.message),
                _ => Probe::Error(error.message),
            };
        }
    };

    match device.battery() {
        Ok(battery) => Probe::Connected {
            battery,
            path: device.path().to_owned(),
        },
        Err(error) => match error.code {
            ErrorCode::HeadsetOff => Probe::Off,
            ErrorCode::NoDevice => Probe::NoDevice(error.message),
            ErrorCode::PermissionDenied => Probe::Permission(error.message),
            _ => Probe::Error(error.message),
        },
    }
}

fn state_name(state: TrayState) -> &'static str {
    match state {
        TrayState::Connected => "on",
        TrayState::Off => "off",
        TrayState::NoDongle => "no-dongle",
        TrayState::Permission => "permission",
        TrayState::Error => "error",
        TrayState::Unknown => "unknown",
    }
}

fn acquire_single_instance() -> std::io::Result<File> {
    status::ensure_dir()?;
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(status::lock_path())?;
    let _ = file.set_permissions(fs::Permissions::from_mode(0o600));
    let rc = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
    if rc == 0 {
        Ok(file)
    } else {
        let error = std::io::Error::last_os_error();
        if error.kind() == std::io::ErrorKind::WouldBlock {
            Err(std::io::Error::new(
                std::io::ErrorKind::WouldBlock,
                "another instance is already running",
            ))
        } else {
            Err(error)
        }
    }
}

fn main() {
    let device = cli::run();
    let _lock = match acquire_single_instance() {
        Ok(lock) => lock,
        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
            eprintln!("gsp370-tray: {}", error);
            std::process::exit(0);
        }
        Err(error) => {
            eprintln!("gsp370-tray: cannot create runtime state: {error}");
            std::process::exit(1);
        }
    };
    let _ = status::write("unknown", None, None);

    let config = load_config();
    let (tx, rx) = mpsc::channel();
    let tray = AppTray::new(tx.clone(), &config);
    // Inside Flatpak the host enforces its own D-Bus policy, so the dynamic
    // `org.kde.StatusNotifierItem-<pid>-<id>` well-known name cannot be
    // requested reliably. ksni explicitly supports registering with the
    // watcher through the connection's unique name instead.
    let handle = match tray.disable_dbus_name(in_flatpak()).spawn() {
        Ok(handle) => handle,
        Err(error) => {
            eprintln!("gsp370-tray: cannot start StatusNotifierItem: {error}");
            std::process::exit(1);
        }
    };

    hotplug::watch(tx);

    thread::spawn(move || serial_loop(rx, handle, config, device));

    loop {
        thread::park();
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_names_match_the_cache_contract() {
        assert_eq!(state_name(TrayState::Connected), "on");
        assert_eq!(state_name(TrayState::Off), "off");
        assert_eq!(state_name(TrayState::NoDongle), "no-dongle");
        assert_eq!(state_name(TrayState::Permission), "permission");
        assert_eq!(state_name(TrayState::Error), "error");
        assert_eq!(state_name(TrayState::Unknown), "unknown");
    }
}
