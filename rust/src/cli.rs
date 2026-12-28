use crate::{
    history, probe,
    serial::{Device, ErrorCode},
    status, Probe, VERSION,
};
use std::{env, io::Write};

#[derive(Debug, PartialEq)]
enum Action {
    Battery,
    Probe,
    Status,
    Set(u8),
    History,
    Help,
    Version,
}
#[derive(Default, Debug)]
struct Options {
    action: Option<Action>,
    device: Option<String>,
    json: bool,
}
fn parse(args: impl IntoIterator<Item = String>) -> Result<Options, String> {
    let mut opts = Options::default();
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        let (flag, inline) = match arg.split_once('=') {
            Some((flag @ ("--device" | "--set-sidetone"), value)) => (flag, Some(value.to_owned())),
            _ => (arg.as_str(), None),
        };
        let value = || {
            inline
                .or_else(|| args.next())
                .filter(|v| !v.is_empty() && !v.starts_with('-'))
                .ok_or_else(|| format!("{flag} requires a value"))
        };
        let action = match flag {
            "--device" | "-d" if opts.device.is_none() => {
                opts.device = Some(value()?);
                continue;
            }
            "--json" if !opts.json => {
                opts.json = true;
                continue;
            }
            "-b" | "--battery" => Action::Battery,
            "-p" | "--probe" => Action::Probe,
            "--status" => Action::Status,
            "--history" => Action::History,
            "-s" | "--set-sidetone" => Action::Set(parse_percent(&value()?)?),
            "-h" | "--help" => Action::Help,
            "-v" | "--version" => Action::Version,
            _ => return Err(format!("unknown or repeated argument: {arg}")),
        };
        if opts.action.replace(action).is_some() {
            return Err("choose only one action".into());
        }
    }
    if opts.json && opts.action != Some(Action::Status) {
        return Err("--json requires --status".into());
    }
    if opts.device.is_some() && opts.action == Some(Action::History) {
        return Err("--history reads local history and takes no device".into());
    }
    Ok(opts)
}
fn status_command(device: Option<&str>, json: bool) {
    let cache = if device.is_none() && env::var("GSP370_TTY").unwrap_or_default().is_empty() {
        status::read()
    } else {
        None
    };
    let result = cache.unwrap_or_else(|| {
        let (state, battery, device) = match probe(device) {
            Probe::Connected { battery, path } => ("on", Some(battery), Some(path)),
            Probe::Off => ("off", None, None),
            Probe::Permission(_) => ("permission", None, None),
            Probe::NoDevice(_) => ("no-dongle", None, None),
            Probe::Error(_) => ("error", None, None),
        };
        status::Status {
            state: state.into(),
            battery,
            device,
        }
    });
    if json {
        println!(
            "{}",
            serde_json::json!({"state":result.state,"battery":result.battery,"device":result.device})
        );
    } else {
        result.print();
    }
    let _ = std::io::stdout().flush();
    std::process::exit(match result.state.as_str() {
        "off" => 2,
        "on" | "unknown" => 0,
        _ => 1,
    })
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

fn print_help() {
    println!(
        "gsp370-tray {VERSION}
Battery and sidetone tray for the Sennheiser/EPOS GSP 370.

Usage: gsp370-tray [options]

Options:
  -b, --battery              print battery percentage and exit
  -p, --probe                print device, link and battery status
      --status               machine-readable cached/probed status
      --json                 format --status as JSON
      --history              print saved battery changes (CSV)
  -s, --set-sidetone <0-100> set sidetone and exit (0 = off)
  -d, --device <path>        override serial device (CLI or tray)
  -h, --help                 show this help
  -v, --version              show version

Without options, the StatusNotifierItem tray starts."
    );
}
pub(crate) fn run() -> Option<String> {
    let Options {
        action,
        device,
        json,
    } = parse(env::args().skip(1)).unwrap_or_else(|err| {
        eprintln!("gsp370-tray: {err}");
        std::process::exit(1)
    });
    match action {
        None => return device,
        Some(Action::Help) => print_help(),
        Some(Action::Version) => println!("gsp370-tray {VERSION}"),
        Some(Action::Status) => status_command(device.as_deref(), json),
        Some(Action::History) => match history::read() {
            Ok(body) => print!("unix_seconds,battery\n{body}"),
            Err(err) => {
                eprintln!("gsp370-tray: {err}");
                std::process::exit(1)
            }
        },
        Some(Action::Set(percent)) => {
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
        }
        Some(Action::Battery) => match Device::open(device.as_deref()).and_then(|d| d.battery()) {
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
        },
        Some(Action::Probe) => match Device::open(device.as_deref()) {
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
        },
    }
    std::process::exit(0)
}
#[cfg(test)]
mod tests {
    use super::*;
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
    fn parses_device_overrides() {
        let args = |items: &[&str]| items.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            parse(args(&["--device", "/dev/ttyACM1", "--battery"]))
                .unwrap()
                .device,
            Some("/dev/ttyACM1".into())
        );
        assert_eq!(
            parse(args(&["-d", "/dev/ttyACM1"])).unwrap().device,
            Some("/dev/ttyACM1".into())
        );
        assert_eq!(
            parse(args(&["--device=/dev/ttyACM1"])).unwrap().device,
            Some("/dev/ttyACM1".into())
        );
        assert_eq!(parse(args(&["--battery"])).unwrap().device, None);
    }

    #[test]
    fn rejects_unknown_cli_options_and_missing_values() {
        let args = |items: &[&str]| items.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(parse(args(&["--battery"])).is_ok());
        assert!(parse(args(&["--status", "--device", "/dev/ttyACM0"])).is_ok());
        assert!(parse(args(&["--batter"])).is_err());
        assert!(parse(args(&["--battery", "--device"])).is_err());
        assert!(parse(args(&["extra"])).is_err());
    }
}
