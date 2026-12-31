use crate::{
    autostart::{autostart_enabled, remove_autostart, write_autostart},
    config::{save_config, Config},
    history,
    icon::{self, IconColorMode, IconStyle, TrayState},
    notifications::{notify, reset_low_notifications, take_low_notification},
    permissions::{
        existing_rule_guidance, fix_device_permissions, permission_item_visible, rule_installed,
    },
    probe_with_restore,
    serial::{Device, ErrorCode},
    state_name, status, Probe, APP_ID,
};
use ksni::blocking::Handle;
use ksni::menu::{CheckmarkItem, MenuItem, RadioGroup, RadioItem, StandardItem, Submenu};
use ksni::{Category, Status, ToolTip};
use std::{
    cell::RefCell,
    sync::mpsc::{self, Receiver, Sender},
    thread,
    time::{Duration, Instant},
};

const STATUS_REFRESH_INTERVAL: Duration = Duration::from_secs(40);
// Allow time for theme lookup and serial I/O around the next scheduled poll.
const STATUS_POLL_MARGIN: Duration = Duration::from_secs(5);

#[derive(Debug)]
pub(crate) enum Command {
    Quit,
    AutostartChanged,
    Refresh,
    SetSidetone(u8),
    SetAlerts(bool),
    SetRestore(bool),
    Scroll(i8),
    SetIconStyle(IconStyle),
    SetIconColor(IconColorMode),
}

#[derive(PartialEq, Eq)]
struct IconKey {
    state: TrayState,
    battery: Option<u8>,
    text_color: [u8; 3],
    style: IconStyle,
    color: IconColorMode,
}

#[derive(PartialEq, Eq)]
struct ProbeView {
    state: TrayState,
    battery: Option<u8>,
    detail: String,
    autostart: bool,
    text_color: [u8; 3],
}

#[derive(PartialEq, Eq)]
struct StatusKey {
    state: TrayState,
    battery: Option<u8>,
    device: String,
}

fn should_write_status(
    previous: Option<&(StatusKey, Instant)>,
    current: &StatusKey,
    poll_interval: Duration,
    now: Instant,
) -> bool {
    match previous {
        Some((last_key, last_written)) => {
            let age = now.saturating_duration_since(*last_written);
            last_key != current
                || age >= STATUS_REFRESH_INTERVAL
                || age + poll_interval + STATUS_POLL_MARGIN >= status::MAX_AGE
        }
        None => true,
    }
}

pub(crate) fn theme_for(mode: IconColorMode) -> [u8; 3] {
    mode.ink().unwrap_or_else(icon::theme_text_color)
}

pub(crate) struct AppTray {
    battery: Option<u8>,
    state: TrayState,
    detail: String,
    pixmaps: RefCell<Option<(IconKey, Vec<ksni::Icon>)>>,
    sidetone: u8,
    alerts: bool,
    restore: bool,
    autostart: bool,
    icon_style: IconStyle,
    icon_color: IconColorMode,
    text_color: [u8; 3],
    tx: Sender<Command>,
}

impl Drop for AppTray {
    fn drop(&mut self) {
        // The hotplug and bus listeners may still hold command senders.
        let _ = self.tx.send(Command::Quit);
    }
}

impl AppTray {
    pub(crate) fn new(tx: Sender<Command>, config: &Config, text_color: [u8; 3]) -> Self {
        Self {
            battery: None,
            state: TrayState::Unknown,
            detail: "Starting…".into(),
            pixmaps: RefCell::default(),
            sidetone: config.sidetone,
            alerts: config.alerts,
            restore: config.restore,
            autostart: autostart_enabled(),
            icon_style: config.icon_style,
            icon_color: config.icon_color,
            text_color,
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
        let key = IconKey {
            state: self.state,
            battery: self.battery,
            text_color: self.text_color,
            style: self.icon_style,
            color: self.icon_color,
        };
        // ksni needs owned pixels. Keep only the most recent render.
        let mut cache = self.pixmaps.borrow_mut();
        if let Some((previous, icons)) = cache.as_ref() {
            if previous == &key {
                return icons.clone();
            }
        }
        let icons = icon::icons(key.state, key.battery, key.text_color, key.style, key.color);
        *cache = Some((key, icons.clone()));
        icons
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
                    activate: Box::new(|_, _| {
                        if rule_installed() {
                            thread::spawn(|| {
                                notify("GSP 370 permissions", &existing_rule_guidance())
                            });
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
            Submenu {
                label: format!("Sidetone ({}%)", self.sidetone),
                enabled: connected,
                submenu: vec![RadioGroup {
                    selected: self.sidetone_index(),
                    select: Box::new(|this: &mut Self, index: usize, _| {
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
                activate: Box::new(|this: &mut Self, _| {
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
                activate: Box::new(|this: &mut Self, _| {
                    this.alerts = !this.alerts;
                    let _ = this.tx.send(Command::SetAlerts(this.alerts));
                }),
                ..Default::default()
            }
            .into(),
        );
        items.push(
            CheckmarkItem {
                label: "Restore sidetone on reconnect".into(),
                checked: self.restore,
                activate: Box::new(|this: &mut Self, _| {
                    this.restore = !this.restore;
                    let _ = this.tx.send(Command::SetRestore(this.restore));
                }),
                ..Default::default()
            }
            .into(),
        );
        items.push(
            CheckmarkItem {
                label: "Start at login".into(),
                checked: self.autostart,
                activate: Box::new(|this: &mut Self, _| {
                    let target = !this.autostart;
                    let result = if target {
                        write_autostart()
                    } else {
                        remove_autostart()
                    };
                    let _ = this.tx.send(Command::AutostartChanged);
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

        let style_options = [IconStyle::Digits, IconStyle::Headband]
            .into_iter()
            .map(|style| RadioItem {
                label: match style {
                    IconStyle::Digits => "Digits".into(),
                    IconStyle::Headband => "Headband".into(),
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
            Submenu {
                label: "Tray icon".into(),
                submenu: vec![
                    RadioGroup {
                        selected: match self.icon_style {
                            IconStyle::Digits => 0,
                            IconStyle::Headband => 1,
                        },
                        select: Box::new(|this: &mut Self, index: usize, _| {
                            let style = if index == 0 {
                                IconStyle::Digits
                            } else {
                                IconStyle::Headband
                            };
                            // Publish the style and resolved theme together in the worker.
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
                        select: Box::new(|this: &mut Self, index: usize, _| {
                            let Some(&mode) = icon_color_modes(this.icon_style).get(index) else {
                                return;
                            };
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
                activate: Box::new(|tray: &mut Self, _| {
                    let _ = tray.tx.send(Command::Quit);
                }),
                ..Default::default()
            }
            .into(),
        );
        items
    }

    fn menu_about_to_show(&mut self) {
        let _ = self.tx.send(Command::Refresh);
    }

    fn scroll(&mut self, delta: i32, orientation: ksni::Orientation, _: Option<String>) {
        if self.state == TrayState::Connected
            && matches!(orientation, ksni::Orientation::Vertical)
            && delta != 0
        {
            let _ = self.tx.send(Command::Scroll(delta.signum() as i8));
        }
    }
    fn secondary_activate(&mut self, _x: i32, _y: i32, _: Option<String>) {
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
        IconStyle::Headband => &HEADSET,
    }
}

pub(crate) fn icon_color_for_style(
    style: IconStyle,
    mode: IconColorMode,
    text_color: [u8; 3],
) -> IconColorMode {
    if style == IconStyle::Headband || mode != IconColorMode::Colour {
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
    if next == IconStyle::Headband && previous != IconStyle::Headband {
        return IconColorMode::Colour;
    }
    icon_color_for_style(next, mode, text_color)
}

fn sidetone_index_for(percent: u8) -> usize {
    if percent == 0 {
        0
    } else {
        ((usize::from(percent) + 5) / 10).clamp(1, 10)
    }
}

#[derive(Default)]
struct ProbeState {
    last_battery: Option<u8>,
    low_notified: u8,
    previous: Option<ProbeView>,
    last_status: Option<(StatusKey, Instant)>,
    next_color: Option<[u8; 3]>,
}

fn update_from_probe(
    handle: &Handle<AppTray>,
    outcome: Probe,
    config: &Config,
    probe_state: &mut ProbeState,
) -> Option<TrayState> {
    let (state, battery, detail, device_path) = match outcome {
        Probe::Connected { battery, path } => {
            reset_low_notifications(
                &config.thresholds,
                battery,
                probe_state.last_battery,
                &mut probe_state.low_notified,
            );
            if config.history && probe_state.last_battery != Some(battery) {
                if let Err(err) = history::record(battery) {
                    eprintln!("gsp370-tray: cannot save history: {err}");
                }
            }
            probe_state.last_battery = Some(battery);

            if config.alerts {
                if let Some(threshold) = take_low_notification(
                    &config.thresholds,
                    battery,
                    &mut probe_state.low_notified,
                ) {
                    notify(
                        if Some(&threshold) == config.thresholds.last() {
                            "GSP 370 battery critical"
                        } else {
                            "GSP 370 battery low"
                        },
                        &format!("Battery at {battery}% — charge the headset."),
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

    let now = Instant::now();
    let status_key = StatusKey {
        state,
        battery,
        device: device_path,
    };
    if should_write_status(
        probe_state.last_status.as_ref(),
        &status_key,
        config.poll_interval(state),
        now,
    ) && status::write(
        state_name(state),
        battery,
        if status_key.device.is_empty() {
            None
        } else {
            Some(&status_key.device)
        },
    )
    .is_ok()
    {
        probe_state.last_status = Some((status_key, now));
    }
    let text_color = probe_state
        .next_color
        .take()
        .unwrap_or_else(|| theme_for(config.icon_color));
    let view = ProbeView {
        state,
        battery,
        detail,
        autostart: autostart_enabled(),
        text_color,
    };
    // Permission guidance also depends on the rule on disk. Always refresh it.
    if state != TrayState::Permission && probe_state.previous.as_ref() == Some(&view) {
        return Some(state);
    }
    handle.update(|tray| {
        tray.state = state;
        tray.battery = battery;
        tray.detail.clone_from(&view.detail);
        tray.autostart = view.autostart;
        tray.text_color = text_color;
    })?;
    probe_state.previous = Some(view);
    Some(state)
}

// Keep the first unrelated command in order. A later hotplug during the
// probe still schedules a follow-up, so a reconnect cannot be missed.
fn coalesce_refreshes(rx: &Receiver<Command>) -> Option<Command> {
    rx.try_iter()
        .find(|command| !matches!(command, Command::Refresh))
}

pub(crate) fn serial_loop(
    rx: Receiver<Command>,
    handle: Handle<AppTray>,
    mut config: Config,
    device_override: Option<String>,
    initial_color: [u8; 3],
) {
    let mut probe_state = ProbeState {
        next_color: Some(initial_color),
        ..ProbeState::default()
    };
    let mut next_poll = Instant::now() + Duration::from_millis(250);
    let mut connected = false;
    let mut pending = None;

    loop {
        let now = Instant::now();
        let wait = next_poll.saturating_duration_since(now);
        let command = if pending.is_some() {
            pending.take()
        } else {
            // A zero timeout still checks for queued commands before a due poll.
            match rx.recv_timeout(wait) {
                Ok(command) => Some(command),
                Err(mpsc::RecvTimeoutError::Timeout) => None,
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        };

        if let Some(command) = command {
            match command {
                Command::Quit => break,
                Command::AutostartChanged => probe_state.previous = None,
                Command::Refresh => {
                    pending = coalesce_refreshes(&rx);
                    if matches!(pending, Some(Command::Quit)) {
                        break;
                    }
                    next_poll = Instant::now();
                }
                Command::SetRestore(enabled) => {
                    config.restore = enabled;
                    save_config(&config);
                }
                Command::SetAlerts(enabled) => {
                    config.alerts = enabled;
                    save_config(&config);
                    let _ = handle.update(|tray| tray.alerts = enabled);
                }
                Command::SetIconStyle(style) => {
                    if config.icon_style == style {
                        continue;
                    }
                    let text_color = if style == IconStyle::Headband
                        || config.icon_color == IconColorMode::Colour
                    {
                        icon::theme_text_color()
                    } else {
                        config.icon_color.ink().unwrap()
                    };
                    let color = icon_color_after_style_change(
                        config.icon_style,
                        style,
                        config.icon_color,
                        text_color,
                    );
                    probe_state.previous = None;
                    let text_color = color.ink().unwrap_or(text_color);
                    probe_state.next_color = None;
                    config.icon_style = style;
                    config.icon_color = color;
                    save_config(&config);
                    let _ = handle.update(|tray| {
                        tray.text_color = text_color;
                        tray.icon_style = style;
                        tray.icon_color = color;
                    });
                }
                Command::SetIconColor(mode) => {
                    probe_state.previous = None;
                    probe_state.next_color = None;
                    let text_color = theme_for(mode);
                    config.icon_color = mode;
                    save_config(&config);
                    let _ = handle.update(|tray| {
                        tray.icon_color = mode;
                        tray.text_color = text_color;
                    });
                }
                Command::Scroll(_) | Command::SetSidetone(_) => {
                    let percent = match command {
                        Command::Scroll(step) => {
                            if !connected {
                                continue;
                            }
                            // A wheel burst should cost one serial transaction. Keep
                            // the first unrelated command in its original order.
                            let mut index =
                                (sidetone_index_for(config.sidetone) as i8 + step).clamp(0, 10);
                            let deadline = Instant::now() + Duration::from_millis(180);
                            while Instant::now() < deadline {
                                match rx.recv_timeout(Duration::from_millis(55)) {
                                    Ok(Command::Scroll(delta)) => {
                                        index = (index + delta).clamp(0, 10)
                                    }
                                    Ok(other) => {
                                        pending = Some(other);
                                        break;
                                    }
                                    Err(_) => break,
                                }
                            }
                            let level = index as u8 * 10;
                            if level == config.sidetone {
                                continue;
                            }
                            level
                        }
                        Command::SetSidetone(percent) => percent,
                        _ => unreachable!(),
                    };
                    probe_state.previous = None;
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
                                connected = false;
                                let _ = status::write("off", None, None);
                                probe_state.last_status = None;
                            }
                            next_poll = Instant::now() + Duration::from_millis(500);
                        }
                    }
                }
            }
        }

        if Instant::now() >= next_poll {
            let restore_sidetone = (config.restore && !connected).then_some(config.sidetone);
            let (outcome, restore_error) =
                probe_with_restore(device_override.as_deref(), restore_sidetone);
            match &outcome {
                Probe::Connected { .. } => {
                    if let Some(err) = restore_error {
                        notify("GSP 370 sidetone", &format!("Restore failed: {err}"));
                    }
                    connected = true;
                }
                Probe::Off | Probe::NoDevice(_) => connected = false,
                _ => {}
            }
            let Some(state) = update_from_probe(&handle, outcome, &config, &mut probe_state) else {
                break;
            };
            next_poll = Instant::now() + config.poll_interval(state);
        }
    }
    handle.shutdown().wait();
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn refresh_burst_preserves_interleaved_commands() {
        let (tx, rx) = mpsc::channel();
        for _ in 0..10 {
            tx.send(Command::Refresh).unwrap();
        }
        tx.send(Command::SetSidetone(40)).unwrap();
        tx.send(Command::Refresh).unwrap();
        tx.send(Command::Quit).unwrap();
        assert!(matches!(
            coalesce_refreshes(&rx),
            Some(Command::SetSidetone(40))
        ));
        assert!(matches!(rx.try_recv(), Ok(Command::Refresh)));
        assert!(matches!(coalesce_refreshes(&rx), Some(Command::Quit)));
    }

    #[test]
    fn pixmap_cache_reuses_only_matching_visual_inputs() {
        use ksni::Tray as _;
        let (tx, _rx) = mpsc::channel();
        let mut tray = AppTray::new(tx, &Config::default(), [255; 3]);
        tray.state = TrayState::Connected;
        tray.battery = Some(72);
        let original = tray.icon_pixmap();
        // Mark the cached copy so this checks reuse, not just identical output.
        tray.pixmaps.get_mut().as_mut().unwrap().1.clear();
        tray.detail = "Updated tooltip".into();
        assert!(tray.icon_pixmap().is_empty());
        tray.battery = Some(12);
        let changed = tray.icon_pixmap();
        assert_ne!(original.last().unwrap().data, changed.last().unwrap().data);
        tray.icon_style = IconStyle::Headband;
        assert_ne!(
            changed.last().unwrap().data,
            tray.icon_pixmap().last().unwrap().data
        );
    }

    #[test]
    fn status_write_throttle_respects_changes_and_interval() {
        let start = Instant::now();
        let connected = StatusKey {
            state: TrayState::Connected,
            battery: Some(80),
            device: "/dev/ttyACM0".into(),
        };
        let lower = StatusKey {
            state: TrayState::Connected,
            battery: Some(79),
            device: "/dev/ttyACM0".into(),
        };
        let off = StatusKey {
            state: TrayState::Off,
            battery: None,
            device: String::new(),
        };

        let short_poll = Duration::from_secs(10);
        assert!(should_write_status(None, &connected, short_poll, start));
        let last = (connected, start);
        let same = StatusKey {
            state: TrayState::Connected,
            battery: Some(80),
            device: "/dev/ttyACM0".into(),
        };
        assert!(!should_write_status(
            Some(&last),
            &same,
            short_poll,
            start + STATUS_REFRESH_INTERVAL - Duration::from_secs(1)
        ));
        assert!(should_write_status(
            Some(&last),
            &same,
            short_poll,
            start + STATUS_REFRESH_INTERVAL
        ));
        assert!(should_write_status(
            Some(&last),
            &lower,
            short_poll,
            start + Duration::from_secs(5)
        ));
        assert!(should_write_status(
            Some(&last),
            &off,
            short_poll,
            start + Duration::from_secs(5)
        ));
    }

    #[test]
    fn refresh_keeps_cache_fresh_until_next_poll() {
        let start = Instant::now();
        let last = (
            StatusKey {
                state: TrayState::Connected,
                battery: Some(83),
                device: "/dev/ttyACM0".into(),
            },
            start,
        );
        let poll = Config::default().poll_interval(last.0.state);
        // A manual refresh restarts the connected poll timer, even if unchanged.
        let refresh = |age, interval| {
            should_write_status(
                Some(&last),
                &last.0,
                interval,
                start + Duration::from_secs(age),
            )
        };
        assert!(!refresh(5, poll));
        assert!(refresh(33, poll));
        assert!(refresh(15, Duration::from_secs(75)));
        assert!(refresh(1, status::MAX_AGE));
    }

    #[test]
    fn menu_keeps_current_icon_until_worker_resolves_theme() {
        use ksni::Tray as _;
        let (tx, rx) = mpsc::channel();
        let config = Config {
            icon_color: IconColorMode::Dark,
            ..Config::default()
        };
        let ink = config.icon_color.ink().unwrap();
        let mut tray = AppTray::new(tx, &config, ink);
        let menu = tray.menu();
        let submenu = menu
            .iter()
            .find_map(|item| match item {
                MenuItem::Submenu(menu) if menu.label == "Tray icon" => Some(menu),
                _ => None,
            })
            .unwrap();
        let MenuItem::RadioGroup(style) = &submenu.submenu[0] else {
            panic!()
        };
        let MenuItem::RadioGroup(color) = &submenu.submenu[2] else {
            panic!()
        };
        // With no worker consuming commands the portal lookup is still pending.
        (style.select)(&mut tray, 1, None);
        assert!(matches!(
            rx.try_recv(),
            Ok(Command::SetIconStyle(IconStyle::Headband))
        ));
        assert_eq!(tray.icon_style, IconStyle::Digits);
        assert_eq!(tray.icon_color, IconColorMode::Dark);
        (color.select)(&mut tray, 0, None);
        assert!(matches!(
            rx.try_recv(),
            Ok(Command::SetIconColor(IconColorMode::Light))
        ));
        assert_eq!(tray.icon_color, IconColorMode::Dark);
        assert_eq!(tray.text_color, ink);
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
    fn tray_icon_menu_groups_style_and_colour_choices() {
        use ksni::Tray as _;
        let color_labels = |config: Config| {
            let (tx, _rx) = mpsc::channel();
            let tray = AppTray::new(tx, &config, [255; 3]);
            let menu = tray.menu();
            let tray_icon = menu
                .iter()
                .find_map(|item| match item {
                    MenuItem::Submenu(submenu) if submenu.label == "Tray icon" => Some(submenu),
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
                ["Digits", "Headband"]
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
                    MenuItem::Submenu(submenu)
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
            icon_style: IconStyle::Headband,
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
            icon_color_for_style(IconStyle::Headband, IconColorMode::Colour, [28, 30, 34]),
            IconColorMode::Colour
        );
        assert_eq!(
            icon_color_after_style_change(
                IconStyle::Digits,
                IconStyle::Headband,
                IconColorMode::Light,
                [245, 247, 250]
            ),
            IconColorMode::Colour
        );
        assert_eq!(
            icon_color_after_style_change(
                IconStyle::Headband,
                IconStyle::Digits,
                IconColorMode::Colour,
                [28, 30, 34]
            ),
            IconColorMode::Dark
        );
        assert_eq!(
            icon_color_after_style_change(
                IconStyle::Headband,
                IconStyle::Headband,
                IconColorMode::Light,
                [245, 247, 250]
            ),
            IconColorMode::Light
        );
    }
}
