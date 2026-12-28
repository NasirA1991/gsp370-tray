# Usage, CLI and configuration

This page covers the day-to-day behaviour of GSP 370 Tray. For installation,
see [Installation](installation.md); for the serial protocol, see
[Protocol notes](protocol.md).

## Running the tray

```bash
gsp370-tray
```

The tray uses StatusNotifierItem, so it needs a compatible system-tray host.
The app is single-instance: starting it again exits without creating a second
tray icon. On KDE Plasma 6, the icon is placed with normal application status
items rather than under “Hardware”.

Click the tray icon to open the menu. It contains:

| Item | Behaviour |
|---|---|
| Status line | Current headset state and battery percentage. |
| **Sidetone** | `Off` or 10–100 % in 10 % steps. Enabled only while the headset is connected. |
| **Restore sidetone on reconnect** | Apply the saved tray level on the first connection after starting the tray and after a detected disconnect. Off by default. |
| **Fix device permissions…** | Shown only when the serial node is denied. Installs the udev rule through `pkexec`, or explains the manual commands when the rule is already present, `pkexec` is unavailable or the app runs in a Flatpak. |
| **Refresh now** | Forces an immediate status probe. |
| **Low battery alerts** | Enables or disables the configured notifications. |
| **Start at login** | Creates or removes an XDG autostart entry for the normal binary, the AppImage or `flatpak run`. |
| **Tray icon** | Submenu for the icon style (**Digits**, **Headphone dial**) and colour. **Colour (follows battery)** is offered for **Headphone dial**; both styles offer **Light monochrome (dark panels)** and **Dark monochrome (light panels)**. |
| **Quit** | Stops the tray. |

On hosts that forward scroll events, scroll vertically over the connected
tray icon to change sidetone in 10 % steps. The tray groups rapid scrolls
and saves the new level after the headset accepts it. Restoration uses this
saved value, including Off. A one-shot CLI change lasts until the next
restore or manual adjustment.

The tooltip shows the same status, the last sidetone value saved from the menu,
and the serial device path when connected.

Settings are stored in `$XDG_CONFIG_HOME/gsp370-tray/config`, or
`~/.config/gsp370-tray/config` when `XDG_CONFIG_HOME` is unset. A Flatpak
install keeps its settings under
`~/.var/app/io.github.NasirA1991.Gsp370Tray/config/gsp370-tray/config`.

## Tray icon styles

Inside the **Tray icon** submenu, the style group switches between two looks:

- **Digits** (the default) shows the battery percentage. At 16–24 px the
  digits fill the icon on a transparent background; at 32 px and larger they
  sit inside a battery progress ring.
- **Headphone dial** puts a headphone glyph inside the battery progress ring.
  At 48 px and larger the percentage is drawn below the glyph with a `%`
  sign; at smaller sizes the ring and glyph are used and the tooltip carries
  the percentage.

Switching from **Digits** to **Headphone dial** selects **Colour (follows
battery)** automatically. The tray host closes the menu after any selection, so
reopen the menu to see the colour choice.

The colour group in the same submenu offers the palettes that fit the selected
style. **Colour (follows battery)** is available only for **Headphone dial**;
**Digits** always uses one of the two monochrome modes:

- **Colour (follows battery)** (the default) adapts its text to light and dark
  panels. The headphone glyph and ring use the state colour: green for a normal
  charge,
  amber at 21–40 %, orange at 11–20 %, red at 10 % or less, and muted grey
  while the headset is off or disconnected.
- **Light monochrome (dark panels)** uses white ink and ignores the status
  colours, which suits dark panels.
- **Dark monochrome (light panels)** uses near-black ink and ignores the
  status colours, which suits light panels.

The monochrome modes still show battery progress: the filled part of the ring
is opaque while the remainder and disabled state are translucent. The style
and colour choices are saved as `icon_style` and `icon_color` in the config
file. If an existing config has `icon_color=color` while `icon_style=digits`,
the tray converts it to the monochrome mode that matches the current panel.
Switching from `digits` to `headset` selects `icon_color=color`.

## Low-battery notifications

When alerts are enabled, the tray sends a desktop notification the first time
the battery reaches a configured threshold (20 %, 10 % and 5 % by default).
If the first reading is 4 %, only the critical warning appears. Alerts reset
when the battery exceeds the highest threshold by more than five points or
rises by more than two points in a single reading. The tray calls the desktop notification service directly through the
D-Bus `org.freedesktop.Notifications` interface and falls back to `notify-send`
from `libnotify` if D-Bus fails. If neither is available, the tray continues
to work without notifications.

Desktop notification settings, such as Do Not Disturb, still apply.

## Command-line interface

The binary has both a tray mode and one-shot CLI actions. With no arguments it
starts the tray. `--device` may be used alone to start the tray with an explicit
serial path.

```text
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
```

Choose one action per invocation. Conflicting actions exit 1 before opening the device.
Both `--device <path>` and `--device=<path>` are accepted.
`--set-sidetone=<value>` is accepted as well.

### `--battery`

Prints only the battery percentage as an integer, or `off` when the dongle
reports that the headset is switched off or out of range.

```console
$ gsp370-tray --battery
87
```

| Result | Stdout | Exit code |
|---|---|---:|
| Connected | percentage, for example `87` | 0 |
| Headset off/out of range | `off` | 2 |
| Device or permission error | nothing | 1 |

Errors are written to stderr.

### `--probe`

Prints a diagnostic key-value report: the serial device, link status and, when
available, the battery.

```console
$ gsp370-tray --probe
device=/dev/ttyACM0
status=on
battery=87
```

A headset that is off produces `status=headset-off` and exit code 2. A dongle
or permission failure produces a `status=` diagnostic value for the underlying
error and exit code 1. `--probe` is intended for diagnosis and bug reports; use
`--status` for scripts.

### `--status`

Returns the tray's cached status when the cache is fresh, and otherwise probes
the dongle once. It is the interface used by the Plasma widget.

```console
$ gsp370-tray --status
state=on
battery=87
device=/dev/ttyACM0
```

The fields are:

| Field | Meaning |
|---|---|
| `state` | `on`, `off`, `no-dongle`, `permission`, `error` or `unknown` |
| `battery` | Percentage, present only when the state is `on` |
| `device` | Serial device path, present when it is known |

The exit codes are stable for scripting:

| State | Exit code |
|---|---:|
| `on` or `unknown` | 0 |
| `off` | 2 |
| `no-dongle`, `permission`, `error` | 1 |

A fresh cache is reused for up to 90 seconds. After that, `--status` performs
one probe. Both `--device` and a nonempty `GSP370_TTY` bypass the cache.

### JSON and Waybar

`gsp370-tray --status --json` keeps the same exit codes. Unavailable fields
are JSON `null`. A connected headset produces a single line like this.

```json
{"state":"on","battery":87,"device":"/dev/ttyACM0"}
```

For Waybar, install `jq` and ensure `gsp370-tray` is on the panel's PATH.
From the repository root, install the [helper](../examples/waybar/gsp370.sh).

```sh
install -Dm755 examples/waybar/gsp370.sh ~/.config/waybar/gsp370.sh
```

Merge [the example module](../examples/waybar/config.json) into your Waybar
configuration, append `custom/gsp370` to your existing module list and reload
Waybar. Style low readings with `#custom-gsp370.low` in the Waybar stylesheet.

### Battery history

Set `history=1` while the tray is stopped and restart it. The tray records
the first connected reading of each session and subsequent percentage changes.
Run `gsp370-tray --history` to export the most recent 1,024 entries as CSV
with columns `unix_seconds,battery`. An empty history prints only the header.
The file is `$XDG_STATE_HOME/gsp370-tray/history.csv`, normally
`~/.local/state/gsp370-tray/history.csv`. Setting `history=0` stops recording.
Delete the file while the tray is stopped to erase previous readings.

### `--set-sidetone`

Sets sidetone to an integer from 0 to 100, where 0 is off and 100 is the
maximum. The device exposes eleven audible levels; the app maps the requested
percentage onto those levels. The tray menu uses 10 % steps, while this option
accepts any integer in the range.

```console
$ gsp370-tray --set-sidetone 30
sidetone=30%
```

A successful command exits 0. A headset that is off exits 2; any other error
exits 1.

The CLI does **not** update the tray's saved sidetone value. Use the tray menu
if you want the selected value to persist and appear in the menu. The headset
does not report its current sidetone level, so the menu can only show the last
value saved from the menu.

Sidetone is audible only while the microphone stream is open. Resetting the
headset or setting sidetone from another host can make the displayed value
stale.

### `--device`

Overrides automatic dongle detection for any action, or for tray mode when used
without another action:

```bash
gsp370-tray --device /dev/ttyACM1
gsp370-tray --device /dev/ttyACM1 --battery
gsp370-tray --device=/dev/serial/by-id/usb-... --probe
```

The path is resolved with `realpath`-style canonicalisation and must resolve
under `/dev`; symlinks such as `/dev/serial/by-id/...` are accepted as long as
their target remains under `/dev`. This prevents pointing the app at arbitrary
files outside the device tree. An explicit `--device` takes precedence over
`GSP370_TTY`; if neither is set, the app scans `/sys/class/tty/ttyACM*` for USB
vendor/product `1395:009a`.

## Configuration

The config file is:

```text
$XDG_CONFIG_HOME/gsp370-tray/config
```

or `~/.config/gsp370-tray/config` if `XDG_CONFIG_HOME` is unset. It is a small
`key=value` file written by the app:

```ini
# gsp370-tray config v1
sidetone=50
alerts=1
thresholds=20,10,5
restore_sidetone=0
history=0
poll_connected=60
poll_off=20
poll_no_dongle=15
poll_permission=60
poll_error=30
icon_style=digits
icon_color=light
```

| Key | Default | Meaning |
|---|---:|---|
| `sidetone` | `50` | Last sidetone percentage saved by the tray menu. Values 101–255 are clamped to 100; other out-of-range values are ignored. |
| `alerts` | `1` | `0`, `false` or `no` disables low-battery notifications; any other value enables them. |
| `thresholds` | `20,10,5` | One to eight distinct percentages from 0 to 100, comma separated. The lowest triggers the critical warning. |
| `restore_sidetone` | `0` | Enable with `1`, `true` or `yes`, or use the tray checkbox. |
| `history` | `0` | Enable local history with `1`, `true` or `yes`. |
| `poll_*` | See above | Seconds between probes for each state, from 1 to 3600. The internal unknown state defaults to 5 seconds. |
| `icon_style` | `digits` | `digits` or `headset` (aliases `digit`, `dial` and `headset-dial` are accepted). Unknown values are ignored. |
| `icon_color` | `color` | `color`, `light` or `dark` (aliases `colour`, `white` and `black` are accepted). `color` is only used with `icon_style=headset`; with `digits` it is converted to the `light` or `dark` mode matching the panel. `light` is for dark panels and `dark` is for light panels. Unknown values are ignored. |

The tray watches udev for serial device arrival and removal. Polling still
works when a sandbox blocks these events. The status cache expires after
90 seconds, so longer intervals can cause extra probes by status clients.

Unknown keys and lines without `=` are ignored. Invalid numeric values are
ignored. The file is written atomically when a setting changes. You can edit it
while the tray is stopped; there is no live reload.

The tray's start-at-login toggle creates or removes:

```text
$XDG_CONFIG_HOME/autostart/gsp370-tray.desktop
```

That desktop entry runs the executable path that was current when the toggle
was enabled. In an AppImage it runs the AppImage file named by `$APPIMAGE`; in
a Flatpak it runs `flatpak run io.github.NasirA1991.Gsp370Tray` and writes to
the host autostart directory (`$HOST_XDG_CONFIG_HOME/autostart`, or
`~/.config/autostart`). If you move an AppImage or reinstall a normal binary,
toggle the setting off and on again to update the path.

## Environment variables

| Variable | Purpose |
|---|---|
| `GSP370_TTY` | Default serial device when `--device` is not supplied. Ignored when `--device` is present. |
| `GSP370_TEXT_COLOR` | Icon text colour as `R,G,B` bytes, for example `245,247,250`. Useful for unusual panel themes. |
| `GSP370_STATE_DIR` | Overrides the runtime state directory. Primarily intended for tests; not needed in normal use. |

`GSP370_TTY` is useful for tests and unusual device names. The path goes through
the same `/dev` validation as `--device`.

If `GSP370_TEXT_COLOR` is unset, the **Colour** icon mode queries the
Freedesktop `org.freedesktop.appearance.color-scheme` portal setting, then
falls back to KDE's window background and `GTK_THEME`. The tray pixmap is not
recoloured by the compositor, so the app chooses a light or dark text colour
itself. The two monochrome modes use their fixed ink colour instead and ignore
`GSP370_TEXT_COLOR` and the state accents.

## Status cache

While running, the tray writes a small cache to:

```text
$XDG_RUNTIME_DIR/gsp370-tray/status
```

The fallback is `~/.cache/gsp370-tray/status`, or
`$GSP370_STATE_DIR/status` when the override is set. The tray and the Plasma
widget use this file to avoid opening the serial port concurrently. Entries
older than 90 seconds are ignored, so the widget can probe directly after the
tray exits.

The cache is an implementation detail. Use `gsp370-tray --status` rather than
reading it directly. Do not edit the file while the tray is running.

## KDE Plasma widget

The package includes the optional **GSP 370 Battery** widget for KDE Plasma 6.
It displays the battery as normal panel text (`84%`), or as a headphone dial
instead of the text when the tray's **Tray icon** style is **Headphone dial**.

To add it:

1. Right-click the panel and choose **Enter Edit Mode**.
2. Choose **Add Widgets**.
3. Search for **GSP 370 Battery** and add it.

The widget:

- refreshes every 60 seconds;
- hides while the headset is off;
- shows `!` for a missing dongle, permission failure or connection error;
- refreshes immediately when clicked;
- follows the tray's **Tray icon** style and colour palette; **Digits** shows
  text only, while **Headphone dial** replaces the text with the dial (the
  tooltip still shows the percentage);
- follows the KDE panel's light/dark background in the default colour mode.

To change the look, choose a style and palette in the tray's **Tray icon**
menu. The widget reads the same config file on its next refresh; click the
widget to apply it immediately.

It invokes `gsp370-tray --status`, looking for the binary in
`~/.local/bin`, `/usr/bin` and `/usr/local/bin`, in that order. If the widget
shows `!`, run `gsp370-tray --status` in a terminal to see the underlying state.
The widget requires `plasma-workspace`; it is not available on non-Plasma
desktops.

## Desktop integration

The desktop entry starts `gsp370-tray` without a terminal. The icon is
`gsp370-tray.svg`; the Flatpak and AppImage bundles use the reverse-DNS
desktop entry and icon `io.github.NasirA1991.Gsp370Tray`. The app does not
create a log file; run it from a terminal to see error messages:

```bash
gsp370-tray --device /dev/ttyACM0
```

For uninstall and permission setup, see [Installation](installation.md).
