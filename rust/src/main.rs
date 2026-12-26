mod icon;
mod protocol;
mod serial;
mod status;

use icon::{IconColorMode, IconStyle, TrayState};
use ksni::blocking::{Handle, TrayMethods};
use ksni::menu::{CheckmarkItem, MenuItem, RadioGroup, RadioItem, StandardItem, SubMenu};
use ksni::{Category, Status, ToolTip};
use serial::{Device, ErrorCode};

use std::env;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::os::fd::AsRawFd;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::Command as ProcessCommand;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const VERSION: &str = env!("CARGO_PKG_VERSION");
const APP_ID: &str = "gsp370-tray";
const FLATPAK_APP_ID: &str = "io.github.NasirA1991.Gsp370Tray";
const RULE_FILE_NAME: &str = "70-gsp370.rules";
const RULE_TEXT: &str = include_str!("../../packaging/70-gsp370.rules");
const RULE_PATHS: [&str; 3] = [
    "/etc/udev/rules.d/70-gsp370.rules",
    "/usr/lib/udev/rules.d/70-gsp370.rules",
    "/usr/local/lib/udev/rules.d/70-gsp370.rules",
];
const PERMISSION_HELP: &str =
    "Install the udev rule from the source tree or release bundle, then replug the dongle:\n\n\
sudo install -Dm644 70-gsp370.rules /etc/udev/rules.d/70-gsp370.rules\n\
sudo udevadm control --reload-rules\n\
sudo udevadm trigger --subsystem-match=tty\n\n\
See docs/installation.md#dongle-permissions for details.";

#[derive(Clone, Debug)]
struct Config {
    sidetone: u8,
    alerts: bool,
    icon_style: IconStyle,
    icon_color: IconColorMode,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            sidetone: 50,
            alerts: true,
            icon_style: IconStyle::Digits,
            icon_color: IconColorMode::Colour,
        }
    }
}

fn config_home() -> PathBuf {
    if let Ok(xdg) = env::var("XDG_CONFIG_HOME") {
        if !xdg.is_empty() {
            return PathBuf::from(xdg);
        }
    }
    PathBuf::from(env::var("HOME").unwrap_or_else(|_| ".".into())).join(".config")
}

fn config_path() -> PathBuf {
    config_home().join(APP_ID).join("config")
}

fn parse_config(text: &str) -> Config {
    let mut config = Config::default();
    for line in text.lines() {
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        match key.trim() {
            "sidetone" => {
                if let Ok(v) = value.trim().parse::<u8>() {
                    config.sidetone = v.min(100);
                }
            }
            "alerts" => {
                config.alerts = !matches!(value.trim(), "0" | "false" | "no");
            }
            "icon_style" => {
                if let Some(style) = IconStyle::parse(value) {
                    config.icon_style = style;
                }
            }
            "icon_color" => {
                if let Some(mode) = IconColorMode::parse(value) {
                    config.icon_color = mode;
                }
            }
            _ => {}
        }
    }
    config
}

fn load_config() -> Config {
    let mut config = fs::read_to_string(config_path())
        .map(|text| parse_config(&text))
        .unwrap_or_default();
    config.icon_color = icon_color_for_style(
        config.icon_style,
        config.icon_color,
        icon::theme_text_color(),
    );
    config
}

fn save_config(config: &Config) {
    let path = config_path();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let body = format!(
        "# gsp370-tray config v1\nsidetone={}\nalerts={}\nicon_style={}\nicon_color={}\n",
        config.sidetone,
        if config.alerts { 1 } else { 0 },
        config.icon_style.as_str(),
        config.icon_color.as_str()
    );
    if let Err(error) = status::atomic_write(&path, body.as_bytes()) {
        eprintln!("gsp370-tray: cannot save {}: {error}", path.display());
    }
}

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

fn autostart_enabled() -> bool {
    autostart_path().is_file()
}

fn desktop_quote(path: &Path) -> String {
    let text = path
        .to_string_lossy()
        .replace('\\', "\\\\")
        .replace('"', "\\\"");
    format!("\"{text}\"")
}

fn in_flatpak() -> bool {
    env::var_os("FLATPAK_ID").is_some() || Path::new("/.flatpak-info").is_file()
}

fn flatpak_id() -> String {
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

fn write_autostart() -> std::io::Result<()> {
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

fn remove_autostart() -> std::io::Result<()> {
    match fs::remove_file(autostart_path()) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

fn notify_dbus(title: &str, body: &str) -> bool {
    use std::collections::HashMap;
    use zbus::zvariant::Value;

    let Ok(connection) = zbus::blocking::Connection::session() else {
        return false;
    };
    let Ok(proxy) = zbus::blocking::Proxy::new(
        &connection,
        "org.freedesktop.Notifications",
        "/org/freedesktop/Notifications",
        "org.freedesktop.Notifications",
    ) else {
        return false;
    };
    let actions: Vec<&str> = Vec::new();
    let hints: HashMap<&str, Value<'_>> = HashMap::new();
    let call: Result<u32, _> = proxy.call(
        "Notify",
        &(
            "GSP 370 Tray",
            0u32,
            "gsp370-tray",
            title,
            body,
            actions,
            hints,
            -1i32,
        ),
    );
    call.is_ok()
}

fn notify(title: &str, body: &str) {
    if notify_dbus(title, body) {
        return;
    }
    let _ = ProcessCommand::new("notify-send")
        .args([
            "-a",
            "GSP 370 Tray",
            "-i",
            "gsp370-tray",
            "-u",
            "normal",
            title,
            body,
        ])
        .status();
}

fn permission_help(in_flatpak: bool) -> String {
    if in_flatpak {
        return format!(
            "Flatpak cannot install udev rules from inside its sandbox.\n\n\
On the host, copy the bundled rule and reload udev:\n\n\
flatpak run --command=cat {FLATPAK_APP_ID} /app/share/gsp370-tray/{RULE_FILE_NAME} \\\n\
  | sudo tee /etc/udev/rules.d/{RULE_FILE_NAME} >/dev/null\n\
sudo udevadm control --reload-rules\n\
sudo udevadm trigger --subsystem-match=tty\n\n\
Then replug the dongle. See docs/installation.md#flatpak for details."
        );
    }
    PERMISSION_HELP.to_owned()
}

fn rule_installed_in(paths: &[&str]) -> bool {
    paths.iter().any(|path| Path::new(path).is_file())
}

fn rule_installed() -> bool {
    rule_installed_in(&RULE_PATHS)
}

fn permission_item_visible(state: TrayState) -> bool {
    state == TrayState::Permission
}

fn logind_available() -> bool {
    Path::new("/run/systemd/seats").is_dir()
}

fn detect_serial_group() -> Option<&'static str> {
    ["uucp", "dialout"].into_iter().find(|group| {
        ProcessCommand::new("getent")
            .arg("group")
            .arg(group)
            .status()
            .is_ok_and(|status| status.success())
    })
}

fn existing_rule_guidance_with(logind: bool, group: Option<&str>) -> String {
    if logind {
        return "Rule installed. Unplug and replug the dongle.".into();
    }
    let group = group.unwrap_or("dialout");
    format!(
        "The udev rule is installed, but this system has no logind seat ACL support. Add your user to the serial group:\n\nsudo usermod -aG {group} $USER\n\nThen log out and back in."
    )
}

fn existing_rule_guidance() -> String {
    existing_rule_guidance_with(logind_available(), detect_serial_group())
}

fn command_on_path(name: &str) -> bool {
    env::var_os("PATH").is_some_and(|paths| {
        env::split_paths(&paths).any(|directory| directory.join(name).is_file())
    })
}

fn write_temp_rule() -> std::io::Result<PathBuf> {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let path = env::temp_dir().join(format!("gsp370-{}-{stamp}.rules", std::process::id()));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)?;
    file.write_all(RULE_TEXT.as_bytes())?;
    Ok(path)
}

fn fix_device_permissions() {
    let help = permission_help(in_flatpak());
    if in_flatpak() {
        notify("GSP 370 permissions", &help);
        return;
    }
    if !command_on_path("pkexec") {
        notify("GSP 370 permissions", &help);
        return;
    }

    let temp = match write_temp_rule() {
        Ok(path) => path,
        Err(error) => {
            notify(
                "GSP 370 permissions",
                &format!("Could not prepare the udev rule: {error}\n\n{help}"),
            );
            return;
        }
    };

    let shell = format!(
        "install -Dm644 \"$1\" /etc/udev/rules.d/{RULE_FILE_NAME} && \
         udevadm control --reload-rules && \
         udevadm trigger --subsystem-match=tty"
    );
    let status = ProcessCommand::new("pkexec")
        .arg("sh")
        .arg("-c")
        .arg(shell)
        .arg("sh")
        .arg(&temp)
        .status();
    let _ = fs::remove_file(&temp);

    match status {
        Ok(status) if status.success() => {
            if logind_available() {
                notify(
                    "GSP 370 permissions",
                    "Rule installed. Unplug and replug the dongle.",
                );
            } else {
                notify("GSP 370 permissions", &existing_rule_guidance());
            }
        }
        _ => {
            notify(
                "GSP 370 permissions",
                &format!("Permission prompt cancelled or failed.\n\n{help}"),
            );
        }
    }
}

#[derive(Debug)]
enum Command {
    Refresh,
    SetSidetone(u8),
    SetAlerts(bool),
    SetIconStyle(IconStyle),
    SetIconColor(IconColorMode),
}

struct AppTray {
    battery: Option<u8>,
    state: TrayState,
    detail: String,
    device: String,
    sidetone: u8,
    alerts: bool,
    autostart: bool,
    icon_style: IconStyle,
    icon_color: IconColorMode,
    text_color: [u8; 3],
    tx: Sender<Command>,
}

impl AppTray {
    fn new(tx: Sender<Command>, config: &Config) -> Self {
        Self {
            battery: None,
            state: TrayState::Unknown,
            detail: "Starting…".into(),
            device: String::new(),
            sidetone: config.sidetone,
            alerts: config.alerts,
            autostart: autostart_enabled(),
            icon_style: config.icon_style,
            icon_color: config.icon_color,
            text_color: icon::theme_text_color(),
            tx,
        }
    }

    fn status_label(&self) -> String {
        match self.state {
            TrayState::Connected => match self.battery {
                Some(b) => format!("Battery: {b}%"),
                None => "Connected".into(),
            },
            TrayState::Off => "Headset off".into(),
            TrayState::NoDongle => "Dongle not found".into(),
            TrayState::Permission => "Serial permission denied".into(),
            TrayState::Error => "Connection problem".into(),
            TrayState::Unknown => "Starting…".into(),
        }
    }

    fn display_detail(&self) -> String {
        if self.state == TrayState::Permission && rule_installed() {
            // The serial error still carries the generic install hint.  Once
            // the rule is present, the tooltip supplies the more specific
            // "replug" guidance instead of repeating an install command.
            return self
                .detail
                .split(". Install packaging/")
                .next()
                .unwrap_or(&self.detail)
                .to_owned();
        }
        self.detail.clone()
    }

    fn tooltip(&self) -> String {
        let mut lines = vec![self.status_label()];
        if self.state == TrayState::Connected {
            lines.push(format!("Sidetone: {}% (last set)", self.sidetone));
        }
        if self.state == TrayState::Permission {
            if rule_installed() {
                lines.push("The udev rule is installed. Unplug and replug the dongle.".into());
            } else {
                lines.push(
                    "Use \"Fix device permissions…\" in the menu, or install the udev rule (docs/installation.md#dongle-permissions)."
                        .into(),
                );
            }
        }
        let detail = self.display_detail();
        if !detail.is_empty() {
            lines.push(detail);
        }
        lines.join("\n")
    }

    fn sidetone_index(&self) -> usize {
        sidetone_index_for(self.sidetone)
    }
}

impl ksni::Tray for AppTray {
    const MENU_ON_ACTIVATE: bool = true;

    fn id(&self) -> String {
        APP_ID.into()
    }

    fn title(&self) -> String {
        "GSP 370 Tray".into()
    }

    fn category(&self) -> Category {
        // KDE groups tray entries by category.  ApplicationStatus places this
        // next to ordinary apps instead of under "Hardware", which also moves
        // it left in the tray's default ordering.
        Category::ApplicationStatus
    }

    fn status(&self) -> Status {
        // Plasma's "only show when relevant" mode hides Passive items.
        // The headset being off is exactly the not-relevant state.
        if self.state == TrayState::Off {
            return Status::Passive;
        }
        if self.state == TrayState::Connected && self.battery.is_some_and(|b| b <= 10) {
            Status::NeedsAttention
        } else {
            Status::Active
        }
    }

    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        icon::icons(
            self.state,
            self.battery,
            self.text_color,
            self.icon_style,
            self.icon_color,
        )
    }

    fn tool_tip(&self) -> ToolTip {
        ToolTip {
            title: "GSP 370".into(),
            description: self.tooltip(),
            ..Default::default()
        }
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let connected = self.state == TrayState::Connected;
        let mut items: Vec<MenuItem<Self>> = Vec::with_capacity(12);

        items.push(
            StandardItem {
                label: self.status_label(),
                enabled: false,
                ..Default::default()
            }
            .into(),
        );
        let detail = self.display_detail();
        if !detail.is_empty() {
            items.push(
                StandardItem {
                    label: detail,
                    enabled: false,
                    ..Default::default()
                }
                .into(),
            );
        }

        if permission_item_visible(self.state) {
            items.push(
                StandardItem {
                    label: "Fix device permissions…".into(),
                    activate: Box::new(|_| {
                        if rule_installed() {
                            notify("GSP 370 permissions", &existing_rule_guidance());
                        } else {
                            thread::spawn(fix_device_permissions);
                        }
                    }),
                    ..Default::default()
                }
                .into(),
            );
        }

        items.push(MenuItem::Separator);

        let levels = [0u8, 10, 20, 30, 40, 50, 60, 70, 80, 90, 100];
        let options = levels
            .iter()
            .map(|&percent| RadioItem {
                label: if percent == 0 {
                    "Off".into()
                } else {
                    format!("{percent}%")
                },
                enabled: connected,
                ..Default::default()
            })
            .collect();

        items.push(
            SubMenu {
                label: format!("Sidetone ({}%)", self.sidetone),
                enabled: connected,
                submenu: vec![RadioGroup {
                    selected: self.sidetone_index(),
                    select: Box::new(|this: &mut Self, index: usize| {
                        let percent = if index == 0 { 0 } else { index as u8 * 10 };
                        let _ = this.tx.send(Command::SetSidetone(percent));
                    }),
                    options,
                }
                .into()],
                ..Default::default()
            }
            .into(),
        );

        items.push(MenuItem::Separator);
        items.push(
            StandardItem {
                label: "Refresh now".into(),
                activate: Box::new(|this: &mut Self| {
                    let _ = this.tx.send(Command::Refresh);
                }),
                ..Default::default()
            }
            .into(),
        );
        items.push(
            CheckmarkItem {
                label: "Low battery alerts".into(),
                checked: self.alerts,
                activate: Box::new(|this: &mut Self| {
                    this.alerts = !this.alerts;
                    let _ = this.tx.send(Command::SetAlerts(this.alerts));
                }),
                ..Default::default()
            }
            .into(),
        );
        items.push(
            CheckmarkItem {
                label: "Start at login".into(),
                checked: self.autostart,
                activate: Box::new(|this: &mut Self| {
                    let target = !this.autostart;
                    let result = if target {
                        write_autostart()
                    } else {
                        remove_autostart()
                    };
                    match result {
                        Ok(()) => this.autostart = target,
                        Err(error) => {
                            this.detail = format!("Autostart failed: {error}");
                        }
                    }
                }),
                ..Default::default()
            }
            .into(),
        );

        let style_options = [IconStyle::Digits, IconStyle::Headset]
            .into_iter()
            .map(|style| RadioItem {
                label: match style {
                    IconStyle::Digits => "Digits".into(),
                    IconStyle::Headset => "Headphone dial".into(),
                },
                ..Default::default()
            })
            .collect();
        let color_modes = icon_color_modes(self.icon_style);
        let effective_color =
            icon_color_for_style(self.icon_style, self.icon_color, self.text_color);
        let color_options = color_modes
            .iter()
            .copied()
            .map(|mode| RadioItem {
                label: icon_color_option_label(mode).into(),
                ..Default::default()
            })
            .collect();
        items.push(
            SubMenu {
                label: "Tray icon".into(),
                submenu: vec![
                    RadioGroup {
                        selected: match self.icon_style {
                            IconStyle::Digits => 0,
                            IconStyle::Headset => 1,
                        },
                        select: Box::new(|this: &mut Self, index: usize| {
                            let style = if index == 0 {
                                IconStyle::Digits
                            } else {
                                IconStyle::Headset
                            };
                            this.icon_style = style;
                            let _ = this.tx.send(Command::SetIconStyle(style));
                        }),
                        options: style_options,
                    }
                    .into(),
                    MenuItem::Separator,
                    RadioGroup {
                        selected: color_modes
                            .iter()
                            .position(|&mode| mode == effective_color)
                            .unwrap_or(0),
                        select: Box::new(|this: &mut Self, index: usize| {
                            let Some(&mode) = icon_color_modes(this.icon_style).get(index) else {
                                return;
                            };
                            this.icon_color = mode;
                            let _ = this.tx.send(Command::SetIconColor(mode));
                        }),
                        options: color_options,
                    }
                    .into(),
                ],
                ..Default::default()
            }
            .into(),
        );
        items.push(MenuItem::Separator);
        items.push(
            StandardItem {
                label: "Quit".into(),
                activate: Box::new(|_| std::process::exit(0)),
                ..Default::default()
            }
            .into(),
        );
        items
    }

    fn menu_about_to_show(&mut self) {
        let _ = self.tx.send(Command::Refresh);
    }

    fn secondary_activate(&mut self, _x: i32, _y: i32) {
        let _ = self.tx.send(Command::Refresh);
    }
}

fn icon_color_option_label(mode: IconColorMode) -> &'static str {
    match mode {
        IconColorMode::Colour => "Colour (follows battery)",
        IconColorMode::Light => "Light monochrome (dark panels)",
        IconColorMode::Dark => "Dark monochrome (light panels)",
    }
}

fn icon_color_modes(style: IconStyle) -> &'static [IconColorMode] {
    const DIGITS: [IconColorMode; 2] = [IconColorMode::Light, IconColorMode::Dark];
    const HEADSET: [IconColorMode; 3] = [
        IconColorMode::Colour,
        IconColorMode::Light,
        IconColorMode::Dark,
    ];
    match style {
        IconStyle::Digits => &DIGITS,
        IconStyle::Headset => &HEADSET,
    }
}

fn icon_color_for_style(
    style: IconStyle,
    mode: IconColorMode,
    text_color: [u8; 3],
) -> IconColorMode {
    if style == IconStyle::Headset || mode != IconColorMode::Colour {
        return mode;
    }
    // Digits have no accent colour. Pair them with the monochrome ink that
    // matches the panel (the theme text colour contrasts with the panel).
    let brightness = 299u32 * u32::from(text_color[0])
        + 587u32 * u32::from(text_color[1])
        + 114u32 * u32::from(text_color[2]);
    if brightness > 128_000 {
        IconColorMode::Light
    } else {
        IconColorMode::Dark
    }
}

fn icon_color_after_style_change(
    previous: IconStyle,
    next: IconStyle,
    mode: IconColorMode,
    text_color: [u8; 3],
) -> IconColorMode {
    if next == IconStyle::Headset && previous != IconStyle::Headset {
        return IconColorMode::Colour;
    }
    icon_color_for_style(next, mode, text_color)
}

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

fn poll_interval(state: TrayState) -> Duration {
    match state {
        TrayState::Connected => Duration::from_secs(60),
        TrayState::Off => Duration::from_secs(20),
        TrayState::NoDongle => Duration::from_secs(15),
        TrayState::Permission => Duration::from_secs(60),
        TrayState::Error => Duration::from_secs(30),
        TrayState::Unknown => Duration::from_secs(5),
    }
}

fn sidetone_index_for(percent: u8) -> usize {
    if percent == 0 {
        0
    } else {
        ((usize::from(percent) + 5) / 10).clamp(1, 10)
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

fn reset_low_notifications(battery: u8, previous: Option<u8>, low_notified: &mut u8) {
    if battery > 25 || previous.is_some_and(|last| battery > last.saturating_add(2)) {
        *low_notified = 0;
    }
}

fn take_low_notification(battery: u8, low_notified: &mut u8) -> Option<u8> {
    for threshold in [20u8, 10, 5] {
        let bit = match threshold {
            20 => 1,
            10 => 2,
            _ => 4,
        };
        if battery <= threshold && (*low_notified & bit) == 0 {
            *low_notified |= bit;
            return Some(threshold);
        }
    }
    None
}

fn update_from_probe(
    handle: &Handle<AppTray>,
    outcome: Probe,
    config: &Config,
    last_battery: &mut Option<u8>,
    low_notified: &mut u8,
) -> TrayState {
    let (state, battery, detail, device_path) = match outcome {
        Probe::Connected { battery, path } => {
            reset_low_notifications(battery, *last_battery, low_notified);
            *last_battery = Some(battery);

            if config.alerts {
                if let Some(threshold) = take_low_notification(battery, low_notified) {
                    notify(
                        "GSP 370 battery low",
                        &format!(
                            "Battery is at {battery}% (passed {threshold}%) — charge the headset."
                        ),
                    );
                }
            }

            (
                TrayState::Connected,
                Some(battery),
                format!("via {path}"),
                path,
            )
        }
        Probe::Off => (
            TrayState::Off,
            None,
            "Turn the headset on to read its battery.".into(),
            String::new(),
        ),
        Probe::NoDevice(error) => (TrayState::NoDongle, None, error, String::new()),
        Probe::Permission(error) => (TrayState::Permission, None, error, String::new()),
        Probe::Error(error) => (TrayState::Error, None, error, String::new()),
    };

    let _ = status::write(
        state_name(state),
        battery,
        if device_path.is_empty() {
            None
        } else {
            Some(&device_path)
        },
    );
    let state_for_return = state;
    let updated = handle.update(|tray| {
        tray.state = state;
        tray.battery = battery;
        tray.detail = detail;
        tray.device = device_path;
        tray.alerts = config.alerts;
        tray.autostart = autostart_enabled();
        tray.text_color = icon::theme_text_color();
    });
    if updated.is_none() {
        std::process::exit(0);
    }
    state_for_return
}

fn serial_loop(
    rx: Receiver<Command>,
    handle: Handle<AppTray>,
    mut config: Config,
    device_override: Option<String>,
) {
    let mut next_poll = Instant::now() + Duration::from_millis(250);
    let mut last_battery: Option<u8> = None;
    let mut low_notified: u8 = 0;

    loop {
        let now = Instant::now();
        let wait = next_poll.saturating_duration_since(now);
        let command = if wait.is_zero() {
            None
        } else {
            match rx.recv_timeout(wait) {
                Ok(command) => Some(command),
                Err(mpsc::RecvTimeoutError::Timeout) => None,
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        };

        if let Some(command) = command {
            match command {
                Command::Refresh => {
                    next_poll = Instant::now();
                }
                Command::SetAlerts(enabled) => {
                    config.alerts = enabled;
                    save_config(&config);
                    let _ = handle.update(|tray| tray.alerts = enabled);
                }
                Command::SetIconStyle(style) => {
                    let color = icon_color_after_style_change(
                        config.icon_style,
                        style,
                        config.icon_color,
                        icon::theme_text_color(),
                    );
                    config.icon_style = style;
                    config.icon_color = color;
                    save_config(&config);
                    let _ = handle.update(|tray| {
                        tray.icon_style = style;
                        tray.icon_color = color;
                    });
                }
                Command::SetIconColor(mode) => {
                    config.icon_color = mode;
                    save_config(&config);
                    let _ = handle.update(|tray| tray.icon_color = mode);
                }
                Command::SetSidetone(percent) => {
                    let result = Device::open(device_override.as_deref())
                        .and_then(|device| device.set_sidetone(percent));
                    match result {
                        Ok(()) => {
                            config.sidetone = percent;
                            save_config(&config);
                            let _ = handle.update(|tray| {
                                tray.sidetone = percent;
                                tray.detail = format!("Sidetone set to {percent}%");
                            });
                            next_poll = Instant::now() + Duration::from_millis(300);
                        }
                        Err(error) => {
                            let detail = error.message.clone();
                            let state = if error.code == ErrorCode::HeadsetOff {
                                Some(TrayState::Off)
                            } else {
                                None
                            };
                            let _ = handle.update(|tray| {
                                if let Some(state) = state {
                                    tray.state = state;
                                    tray.battery = None;
                                }
                                tray.detail = detail;
                            });
                            if state == Some(TrayState::Off) {
                                let _ = status::write("off", None, None);
                            }
                            next_poll = Instant::now() + Duration::from_millis(500);
                        }
                    }
                }
            }
        }

        if Instant::now() >= next_poll {
            let state = update_from_probe(
                &handle,
                probe(device_override.as_deref()),
                &config,
                &mut last_battery,
                &mut low_notified,
            );
            next_poll = Instant::now() + poll_interval(state);
        }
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

fn cli_device(args: &[String]) -> Option<String> {
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        if arg == "--device" || arg == "-d" {
            return iter.next().cloned();
        }
        if let Some(value) = arg.strip_prefix("--device=") {
            return Some(value.to_owned());
        }
    }
    None
}

fn cli_set_sidetone(args: &[String]) -> Option<Result<u8, String>> {
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        if arg == "--set-sidetone" || arg == "-s" {
            let Some(value) = iter.next() else {
                return Some(Err("missing --set-sidetone value".into()));
            };
            return Some(parse_percent(value));
        }
        if let Some(value) = arg.strip_prefix("--set-sidetone=") {
            return Some(parse_percent(value));
        }
    }
    None
}

fn parse_percent(value: &str) -> Result<u8, String> {
    let percent = value
        .parse::<u8>()
        .map_err(|_| "sidetone must be an integer from 0 to 100".to_owned())?;
    if percent > 100 {
        return Err("sidetone must be an integer from 0 to 100".into());
    }
    Ok(percent)
}

fn print_probe_status(device: Option<&str>) {
    let code = match probe(device) {
        Probe::Connected { battery, path } => {
            println!("state=on");
            println!("battery={battery}");
            println!("device={path}");
            0
        }
        Probe::Off => {
            println!("state=off");
            2
        }
        Probe::NoDevice(_) => {
            println!("state=no-dongle");
            1
        }
        Probe::Permission(_) => {
            println!("state=permission");
            1
        }
        Probe::Error(_) => {
            println!("state=error");
            1
        }
    };
    let _ = std::io::stdout().flush();
    std::process::exit(code);
}

fn status_command(device: Option<&str>) {
    if device.is_none() {
        if let Some(cached) = status::read() {
            cached.print();
            let code = match cached.state.as_str() {
                "off" => 2,
                "no-dongle" | "permission" | "error" => 1,
                _ => 0,
            };
            let _ = std::io::stdout().flush();
            std::process::exit(code);
        }
    }
    print_probe_status(device);
}

fn validate_args(args: &[String]) -> Result<(), String> {
    let mut index = 0;
    while index < args.len() {
        let arg = args[index].as_str();
        match arg {
            "--battery" | "-b" | "--probe" | "-p" | "--status" | "--help" | "-h" | "--version"
            | "-v" => {
                index += 1;
            }
            "--set-sidetone" | "-s" | "--device" | "-d" => {
                if index + 1 >= args.len() {
                    return Err(format!("{arg} requires a value"));
                }
                index += 2;
            }
            _ if arg.starts_with("--set-sidetone=") || arg.starts_with("--device=") => {
                index += 1;
            }
            _ if arg.starts_with('-') => return Err(format!("unknown option: {arg}")),
            _ => return Err(format!("unexpected argument: {arg}")),
        }
    }
    Ok(())
}

fn print_help() {
    println!(
        "gsp370-tray {VERSION}
Battery and sidetone tray for the Sennheiser/EPOS GSP 370.

Usage: gsp370-tray [options]

Options:
  -b, --battery              print battery percentage and exit
  -p, --probe                print device, link and battery status
      --status               machine-readable cached/probed status
  -s, --set-sidetone <0-100> set sidetone and exit (0 = off)
  -d, --device <path>        override serial device (CLI or tray)
  -h, --help                 show this help
  -v, --version              show version

Without options, the StatusNotifierItem tray starts."
    );
}
fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    if let Err(error) = validate_args(&args) {
        eprintln!("gsp370-tray: {error}");
        std::process::exit(1);
    }
    let cli = args.iter().any(|arg| {
        matches!(
            arg.as_str(),
            "--battery"
                | "-b"
                | "--probe"
                | "-p"
                | "--status"
                | "--set-sidetone"
                | "-s"
                | "--help"
                | "-h"
                | "--version"
                | "-v"
        ) || arg.starts_with("--set-sidetone=")
    });
    if !cli && !args.is_empty() && cli_device(&args).is_none() {
        eprintln!("gsp370-tray: no action requested; use --battery, --probe or --status");
        std::process::exit(1);
    }

    if cli {
        if args.iter().any(|arg| arg == "--help" || arg == "-h") {
            print_help();
            return;
        }
        if args.iter().any(|arg| arg == "--version" || arg == "-v") {
            println!("gsp370-tray {VERSION}");
            return;
        }
        let device = cli_device(&args);
        if let Some(result) = cli_set_sidetone(&args) {
            let percent = match result {
                Ok(percent) => percent,
                Err(error) => {
                    eprintln!("gsp370-tray: {error}");
                    std::process::exit(1);
                }
            };
            match Device::open(device.as_deref()).and_then(|d| d.set_sidetone(percent)) {
                Ok(()) => println!("sidetone={percent}%"),
                Err(error) => {
                    eprintln!("gsp370-tray: {}", error.message);
                    std::process::exit(if error.code == ErrorCode::HeadsetOff {
                        2
                    } else {
                        1
                    });
                }
            }
            return;
        }
        if args.iter().any(|arg| arg == "--status") {
            status_command(device.as_deref());
            return;
        }
        if args.iter().any(|arg| arg == "--battery" || arg == "-b") {
            match Device::open(device.as_deref()).and_then(|d| d.battery()) {
                Ok(percent) => println!("{percent}"),
                Err(error) => {
                    if error.code == ErrorCode::HeadsetOff {
                        println!("off");
                        eprintln!("gsp370-tray: {}", error.message);
                        std::process::exit(2);
                    }
                    eprintln!("gsp370-tray: {}", error.message);
                    std::process::exit(1);
                }
            }
            return;
        }
        if args.iter().any(|arg| arg == "--probe" || arg == "-p") {
            match Device::open(device.as_deref()) {
                Ok(device) => {
                    println!("device={}", device.path());
                    match device.battery() {
                        Ok(percent) => {
                            println!("status=on");
                            println!("battery={percent}");
                        }
                        Err(error) if error.code == ErrorCode::HeadsetOff => {
                            println!("status=headset-off");
                            std::process::exit(2);
                        }
                        Err(error) => {
                            println!("status={:?}", error.code);
                            eprintln!("gsp370-tray: {}", error.message);
                            std::process::exit(1);
                        }
                    }
                }
                Err(error) => {
                    println!("status={:?}", error.code);
                    eprintln!("gsp370-tray: {}", error.message);
                    std::process::exit(1);
                }
            }
            return;
        }
        print_help();
        return;
    }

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
    let tray = AppTray::new(tx, &config);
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

    let serial_handle = handle.clone();
    let device = cli_device(&args);
    let serial_config = config.clone();
    thread::spawn(move || serial_loop(rx, serial_handle, serial_config, device));

    loop {
        thread::park();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_config_with_header_and_unknown_keys() {
        let config = parse_config("# gsp370-tray config v1\nsidetone=37\nalerts=0\nfuture=value\n");
        assert_eq!(config.sidetone, 37);
        assert!(!config.alerts);

        let defaults = parse_config("garbage\nsidetone=not-a-number\n");
        assert_eq!(defaults.sidetone, Config::default().sidetone);
        assert!(defaults.alerts);
    }

    #[test]
    fn clamps_sidetone_config() {
        assert_eq!(parse_config("sidetone=250\n").sidetone, 100);
    }

    #[test]
    fn parses_icon_style_and_keeps_default_for_unknown_values() {
        assert_eq!(
            parse_config("icon_style=headset\n").icon_style,
            IconStyle::Headset
        );
        assert_eq!(
            parse_config("icon_style=digits\n").icon_style,
            IconStyle::Digits
        );
        assert_eq!(
            parse_config("icon_style=not-a-style\n").icon_style,
            Config::default().icon_style
        );
    }

    #[test]
    fn parses_icon_color_and_keeps_default_for_unknown_values() {
        assert_eq!(
            parse_config("icon_color=light\n").icon_color,
            IconColorMode::Light
        );
        assert_eq!(
            parse_config("icon_color=dark\n").icon_color,
            IconColorMode::Dark
        );
        assert_eq!(
            parse_config("icon_color=color\n").icon_color,
            IconColorMode::Colour
        );
        assert_eq!(
            parse_config("icon_color=not-a-mode\n").icon_color,
            Config::default().icon_color
        );
    }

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

    #[test]
    fn flatpak_permission_help_uses_the_bundled_rule_path() {
        let help = permission_help(true);
        assert!(help.contains("cannot install udev rules"));
        assert!(help.contains("/app/share/gsp370-tray/70-gsp370.rules"));
        assert!(permission_help(false).contains("70-gsp370.rules"));
    }

    #[test]
    fn sidetone_index_tracks_nearest_menu_step() {
        assert_eq!(sidetone_index_for(0), 0);
        assert_eq!(sidetone_index_for(30), 3);
        assert_eq!(sidetone_index_for(34), 3);
        assert_eq!(sidetone_index_for(35), 4);
        assert_eq!(sidetone_index_for(37), 4);
        assert_eq!(sidetone_index_for(100), 10);
    }

    #[test]
    fn validates_percentages() {
        assert_eq!(parse_percent("0"), Ok(0));
        assert_eq!(parse_percent("100"), Ok(100));
        assert_eq!(
            parse_percent("101"),
            Err("sidetone must be an integer from 0 to 100".into())
        );
        assert!(parse_percent("nope").is_err());
    }

    #[test]
    fn poll_intervals_are_bounded() {
        assert_eq!(poll_interval(TrayState::Connected), Duration::from_secs(60));
        assert_eq!(poll_interval(TrayState::Off), Duration::from_secs(20));
        assert_eq!(poll_interval(TrayState::NoDongle), Duration::from_secs(15));
        assert_eq!(
            poll_interval(TrayState::Permission),
            Duration::from_secs(60)
        );
        assert_eq!(poll_interval(TrayState::Error), Duration::from_secs(30));
        assert_eq!(poll_interval(TrayState::Unknown), Duration::from_secs(5));
    }

    #[test]
    fn status_names_match_the_cache_contract() {
        assert_eq!(state_name(TrayState::Connected), "on");
        assert_eq!(state_name(TrayState::Off), "off");
        assert_eq!(state_name(TrayState::NoDongle), "no-dongle");
        assert_eq!(state_name(TrayState::Permission), "permission");
        assert_eq!(state_name(TrayState::Error), "error");
        assert_eq!(state_name(TrayState::Unknown), "unknown");
    }

    #[test]
    fn low_battery_notifications_are_edge_triggered_and_reset() {
        let mut bits = 0u8;
        reset_low_notifications(50, None, &mut bits);
        assert_eq!(bits, 0);
        assert_eq!(take_low_notification(25, &mut bits), None);
        assert_eq!(take_low_notification(19, &mut bits), Some(20));
        assert_eq!(bits, 1);
        assert_eq!(take_low_notification(19, &mut bits), None);
        assert_eq!(take_low_notification(9, &mut bits), Some(10));
        assert_eq!(bits, 3);
        assert_eq!(take_low_notification(4, &mut bits), Some(5));
        assert_eq!(bits, 7);
        assert_eq!(take_low_notification(4, &mut bits), None);

        reset_low_notifications(30, Some(4), &mut bits);
        assert_eq!(bits, 0);
        assert_eq!(take_low_notification(19, &mut bits), Some(20));

        reset_low_notifications(22, Some(20), &mut bits);
        assert_eq!(bits, 1);
        reset_low_notifications(23, Some(20), &mut bits);
        assert_eq!(bits, 0);
    }

    #[test]
    fn permission_menu_is_only_visible_for_permission_state() {
        assert!(permission_item_visible(TrayState::Permission));
        for state in [
            TrayState::Connected,
            TrayState::Off,
            TrayState::NoDongle,
            TrayState::Error,
            TrayState::Unknown,
        ] {
            assert!(!permission_item_visible(state), "{state:?}");
        }
    }

    #[test]
    fn tray_icon_menu_groups_style_and_colour_choices() {
        use ksni::Tray as _;
        let color_labels = |config: Config| {
            let (tx, _rx) = mpsc::channel();
            let tray = AppTray::new(tx, &config);
            let menu = tray.menu();
            let tray_icon = menu
                .iter()
                .find_map(|item| match item {
                    MenuItem::SubMenu(submenu) if submenu.label == "Tray icon" => Some(submenu),
                    _ => None,
                })
                .expect("Tray icon submenu");
            assert_eq!(tray_icon.submenu.len(), 3);

            let style = match &tray_icon.submenu[0] {
                MenuItem::RadioGroup(group) => group,
                other => panic!("expected style radio group, got {other:?}"),
            };
            assert_eq!(
                style
                    .options
                    .iter()
                    .map(|item| item.label.as_str())
                    .collect::<Vec<_>>(),
                ["Digits", "Headphone dial"]
            );
            assert!(matches!(tray_icon.submenu[1], MenuItem::Separator));

            let colour = match &tray_icon.submenu[2] {
                MenuItem::RadioGroup(group) => group,
                other => panic!("expected colour radio group, got {other:?}"),
            };
            assert!(colour.selected < colour.options.len());
            assert!(
                !menu.iter().any(|item| matches!(
                    item,
                    MenuItem::SubMenu(submenu)
                        if submenu.label.starts_with("Icon style")
                            || submenu.label.starts_with("Icon colour")
                )),
                "style and colour should live inside the Tray icon submenu"
            );
            colour
                .options
                .iter()
                .map(|item| item.label.clone())
                .collect::<Vec<_>>()
        };

        assert_eq!(
            color_labels(Config::default()),
            [
                "Light monochrome (dark panels)",
                "Dark monochrome (light panels)",
            ]
        );
        let headset = Config {
            icon_style: IconStyle::Headset,
            icon_color: IconColorMode::Colour,
            ..Config::default()
        };
        assert_eq!(
            color_labels(headset),
            [
                "Colour (follows battery)",
                "Light monochrome (dark panels)",
                "Dark monochrome (light panels)",
            ]
        );
    }

    #[test]
    fn digits_never_keep_the_colour_mode() {
        assert_eq!(
            icon_color_for_style(IconStyle::Digits, IconColorMode::Colour, [245, 247, 250]),
            IconColorMode::Light
        );
        assert_eq!(
            icon_color_for_style(IconStyle::Digits, IconColorMode::Colour, [28, 30, 34]),
            IconColorMode::Dark
        );
        assert_eq!(
            icon_color_for_style(IconStyle::Digits, IconColorMode::Dark, [245, 247, 250]),
            IconColorMode::Dark
        );
        assert_eq!(
            icon_color_for_style(IconStyle::Headset, IconColorMode::Colour, [28, 30, 34]),
            IconColorMode::Colour
        );
        assert_eq!(
            icon_color_after_style_change(
                IconStyle::Digits,
                IconStyle::Headset,
                IconColorMode::Light,
                [245, 247, 250]
            ),
            IconColorMode::Colour
        );
        assert_eq!(
            icon_color_after_style_change(
                IconStyle::Headset,
                IconStyle::Digits,
                IconColorMode::Colour,
                [28, 30, 34]
            ),
            IconColorMode::Dark
        );
        assert_eq!(
            icon_color_after_style_change(
                IconStyle::Headset,
                IconStyle::Headset,
                IconColorMode::Light,
                [245, 247, 250]
            ),
            IconColorMode::Light
        );
    }

    #[test]
    fn no_logind_existing_rule_reports_serial_group_command() {
        let message = existing_rule_guidance_with(false, Some("uucp"));
        assert!(message.contains("serial group"));
        assert!(message.contains("sudo usermod -aG uucp $USER"));
        assert!(message.contains("log out and back in"));

        let fallback = existing_rule_guidance_with(false, None);
        assert!(fallback.contains("sudo usermod -aG dialout $USER"));
        assert!(existing_rule_guidance_with(true, None).contains("Unplug and replug"));
    }

    #[test]
    fn detects_an_installed_rule_path() {
        let path = env::temp_dir().join(format!(
            "gsp370-rule-test-{}-{}.rules",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        fs::write(&path, RULE_TEXT).unwrap();
        let path_text = path.to_string_lossy().into_owned();
        assert!(rule_installed_in(&[path_text.as_str()]));
        let _ = fs::remove_file(&path);
        assert!(!rule_installed_in(&[path_text.as_str()]));
    }

    #[test]
    fn parses_device_overrides() {
        let args = |items: &[&str]| items.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            cli_device(&args(&["--device", "/dev/ttyACM1", "--battery"])),
            Some("/dev/ttyACM1".into())
        );
        assert_eq!(
            cli_device(&args(&["-d", "/dev/ttyACM1"])),
            Some("/dev/ttyACM1".into())
        );
        assert_eq!(
            cli_device(&args(&["--device=/dev/ttyACM1"])),
            Some("/dev/ttyACM1".into())
        );
        assert_eq!(cli_device(&args(&["--battery"])), None);
    }

    #[test]
    fn rejects_unknown_cli_options_and_missing_values() {
        let args = |items: &[&str]| items.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(validate_args(&args(&["--battery"])).is_ok());
        assert!(validate_args(&args(&["--status", "--device", "/dev/ttyACM0"])).is_ok());
        assert!(validate_args(&args(&["--batter"])).is_err());
        assert!(validate_args(&args(&["--battery", "--device"])).is_err());
        assert!(validate_args(&args(&["extra"])).is_err());
    }
}
