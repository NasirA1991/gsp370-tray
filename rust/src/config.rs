use crate::{
    icon::{self, IconColorMode, IconStyle, TrayState},
    notifications::notify,
    status,
    tray::icon_color_for_style,
    APP_ID,
};
use std::{env, fs, path::PathBuf, time::Duration};

#[derive(Clone, Debug)]
pub(crate) struct Config {
    pub(crate) sidetone: u8,
    pub(crate) alerts: bool,
    pub(crate) restore: bool,
    pub(crate) history: bool,
    pub(crate) thresholds: Vec<u8>,
    pub(crate) polls: [u64; 6],
    pub(crate) icon_style: IconStyle,
    pub(crate) icon_color: IconColorMode,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            sidetone: 50,
            alerts: true,
            restore: false,
            history: false,
            thresholds: vec![20, 10, 5],
            polls: [60, 20, 15, 60, 30, 5],
            icon_style: IconStyle::Digits,
            icon_color: IconColorMode::Colour,
        }
    }
}

pub(crate) fn config_home() -> PathBuf {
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
        let value = value.trim();
        if let Some(index) = POLL_KEYS.iter().position(|&name| name == key.trim()) {
            if let Ok(seconds @ 1..=3600) = value.parse() {
                config.polls[index] = seconds;
            }
            continue;
        }
        match key.trim() {
            "restore_sidetone" => config.restore = matches!(value, "1" | "true" | "yes"),
            "history" => config.history = matches!(value, "1" | "true" | "yes"),
            "thresholds" => {
                if let Ok(mut levels) = value
                    .split(',')
                    .map(|v| v.trim().parse::<u8>())
                    .collect::<Result<Vec<_>, _>>()
                {
                    levels.sort_unstable_by(|a, b| b.cmp(a));
                    levels.dedup();
                    if (1..=8).contains(&levels.len()) && levels[0] <= 100 {
                        config.thresholds = levels;
                    }
                }
            }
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

pub(crate) fn load_config() -> Config {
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

pub(crate) fn save_config(config: &Config) {
    let path = config_path();
    if let Err(error) = status::atomic_write(&path, serialize(config).as_bytes()) {
        let message = format!(
            "Cannot save {}: {error}. Changes apply only to this session.",
            path.display()
        );
        eprintln!("gsp370-tray: {message}");
        notify("GSP 370 settings", &message);
    }
}
const POLL_KEYS: [&str; 6] = [
    "poll_connected",
    "poll_off",
    "poll_no_dongle",
    "poll_permission",
    "poll_error",
    "poll_unknown",
];
impl Config {
    pub(crate) fn poll_interval(&self, state: TrayState) -> Duration {
        let i = match state {
            TrayState::Connected => 0,
            TrayState::Off => 1,
            TrayState::NoDongle => 2,
            TrayState::Permission => 3,
            TrayState::Error => 4,
            TrayState::Unknown => 5,
        };
        Duration::from_secs(self.polls[i])
    }
}
fn serialize(config: &Config) -> String {
    let mut body = format!(
        "# gsp370-tray config v1\nsidetone={}\nalerts={}\nicon_style={}\nicon_color={}\n",
        config.sidetone,
        if config.alerts { 1 } else { 0 },
        config.icon_style.as_str(),
        config.icon_color.as_str()
    );

    body.push_str(&format!(
        "restore_sidetone={}\nhistory={}\nthresholds={}\n",
        u8::from(config.restore),
        u8::from(config.history),
        config
            .thresholds
            .iter()
            .map(u8::to_string)
            .collect::<Vec<_>>()
            .join(",")
    ));
    for (key, seconds) in POLL_KEYS.iter().zip(config.polls) {
        body.push_str(&format!("{key}={seconds}\n"));
    }
    body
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
            IconStyle::Headband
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
    fn poll_intervals_are_bounded() {
        assert_eq!(
            Config::default().poll_interval(TrayState::Connected),
            Duration::from_secs(60)
        );
        assert_eq!(
            Config::default().poll_interval(TrayState::Off),
            Duration::from_secs(20)
        );
        assert_eq!(
            Config::default().poll_interval(TrayState::NoDongle),
            Duration::from_secs(15)
        );
        assert_eq!(
            Config::default().poll_interval(TrayState::Permission),
            Duration::from_secs(60)
        );
        assert_eq!(
            Config::default().poll_interval(TrayState::Error),
            Duration::from_secs(30)
        );
        assert_eq!(
            Config::default().poll_interval(TrayState::Unknown),
            Duration::from_secs(5)
        );
    }

    #[test]
    fn custom_settings_roundtrip() {
        let cfg = parse_config(
            "poll_connected=123\npoll_off=0\nthresholds=7,35,7\nrestore_sidetone=1\nhistory=1",
        );
        let cfg = parse_config(&serialize(&cfg));
        assert_eq!(cfg.polls, [123, 20, 15, 60, 30, 5]);
        assert_eq!(cfg.thresholds, [35, 7]);
        assert!(cfg.restore && cfg.history);
        assert_eq!(parse_config("thresholds=101").thresholds, [20, 10, 5]);
    }
}
