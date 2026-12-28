use crate::{config::config_home, status, FLATPAK_APP_ID};
use std::{
    env, fs,
    path::{Path, PathBuf},
};

fn autostart_config_home(
    flatpak: bool,
    config_home: PathBuf,
    host_xdg: Option<PathBuf>,
    home: PathBuf,
) -> PathBuf {
    if !flatpak {
        return config_home;
    }
    // Inside Flatpak, XDG_CONFIG_HOME points into ~/.var/app/<id>/config.
    // When the host sets XDG_CONFIG_HOME it is exported with a HOST_ prefix.
    // Otherwise the host uses ~/.config, and HOME is still the host home.
    // The autostart file has to live in the host directory or the desktop
    // session ignores it.
    host_xdg.unwrap_or_else(|| home.join(".config"))
}

fn autostart_path() -> PathBuf {
    let from_env = |name: &str| {
        env::var_os(name)
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
    };
    let base = autostart_config_home(
        in_flatpak(),
        config_home(),
        from_env("HOST_XDG_CONFIG_HOME"),
        PathBuf::from(env::var("HOME").unwrap_or_else(|_| ".".into())),
    );
    base.join("autostart").join("gsp370-tray.desktop")
}

pub(crate) fn autostart_enabled() -> bool {
    autostart_path().is_file()
}

fn desktop_quote(path: &Path) -> String {
    let text = path
        .to_string_lossy()
        .replace('\\', "\\\\")
        .replace('"', "\\\"");
    format!("\"{text}\"")
}

pub(crate) fn in_flatpak() -> bool {
    env::var_os("FLATPAK_ID").is_some() || Path::new("/.flatpak-info").is_file()
}

pub(crate) fn flatpak_id() -> String {
    env::var("FLATPAK_ID")
        .ok()
        .filter(|id| !id.is_empty())
        .unwrap_or_else(|| FLATPAK_APP_ID.to_owned())
}

/// Build the `Exec=` value for the autostart entry.
///
/// AppImage sets `APPIMAGE` to the real file, while `current_exe()` points
/// into the temporary mount. Flatpak needs `flatpak run` because the host
/// cannot execute `/app/bin/gsp370-tray` directly.
fn autostart_exec_command(
    flatpak: Option<&str>,
    appimage: Option<&Path>,
    appdir: Option<&Path>,
    exe: &Path,
) -> String {
    if let Some(id) = flatpak {
        return format!("flatpak run {id}");
    }
    if let Some(image) = appimage {
        return desktop_quote(image);
    }
    if let Some(dir) = appdir {
        return desktop_quote(&dir.join("AppRun"));
    }
    desktop_quote(exe)
}

fn autostart_exec() -> std::io::Result<String> {
    let flatpak = in_flatpak().then(flatpak_id);
    let appimage = env::var_os("APPIMAGE")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from);
    let appdir = env::var_os("APPDIR")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from);
    let exe = if flatpak.is_some() || appimage.is_some() || appdir.is_some() {
        PathBuf::new()
    } else {
        env::current_exe()?
    };
    Ok(autostart_exec_command(
        flatpak.as_deref(),
        appimage.as_deref(),
        appdir.as_deref(),
        &exe,
    ))
}

pub(crate) fn write_autostart() -> std::io::Result<()> {
    let path = autostart_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let exec = autostart_exec()?;
    let body = format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Version=1.0\n\
         Name=GSP 370 Tray\n\
         Comment=Battery and sidetone for the Sennheiser/EPOS GSP 370\n\
         Exec={}\n\
         Icon=gsp370-tray\n\
         Terminal=false\n\
         Categories=Utility;\n\
         X-GNOME-Autostart-enabled=true\n",
        exec
    );
    status::atomic_write(&path, body.as_bytes())
}

pub(crate) fn remove_autostart() -> std::io::Result<()> {
    match fs::remove_file(autostart_path()) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn autostart_exec_handles_flatpak_appimage_and_plain_installs() {
        let exe = Path::new("/usr/local/bin/gsp370-tray");
        assert_eq!(
            autostart_exec_command(Some(FLATPAK_APP_ID), None, None, Path::new("")),
            format!("flatpak run {FLATPAK_APP_ID}")
        );
        assert_eq!(
            autostart_exec_command(
                None,
                Some(Path::new("/home/user/Apps/GSP 370.AppImage")),
                None,
                Path::new(""),
            ),
            "\"/home/user/Apps/GSP 370.AppImage\""
        );
        assert_eq!(
            autostart_exec_command(
                None,
                None,
                Some(Path::new("/tmp/.mount_gsp")),
                Path::new(""),
            ),
            "\"/tmp/.mount_gsp/AppRun\""
        );
        assert_eq!(
            autostart_exec_command(None, None, None, exe),
            "\"/usr/local/bin/gsp370-tray\""
        );
    }

    #[test]
    fn flatpak_autostart_uses_the_host_config_directory() {
        let sandbox = PathBuf::from("/home/user/.var/app/io.github.NasirA1991.Gsp370Tray/config");
        let host = PathBuf::from("/home/user/.config");
        assert_eq!(
            autostart_config_home(
                true,
                sandbox.clone(),
                Some(host.clone()),
                PathBuf::from("/home/user"),
            ),
            host
        );
        assert_eq!(
            autostart_config_home(true, sandbox.clone(), None, PathBuf::from("/home/user"),),
            PathBuf::from("/home/user/.config")
        );
        assert_eq!(
            autostart_config_home(
                false,
                sandbox.clone(),
                Some(host.clone()),
                PathBuf::from("/home/user"),
            ),
            sandbox
        );
    }
}
