<p align="center">
  <img src="packaging/gsp370-tray.svg" width="88" alt="">
</p>

<h1 align="center">GSP 370 Tray</h1>

<p align="center">
  <strong>Keep an eye on your Sennheiser/EPOS GSP 370 on Linux.</strong><br>
  See the battery percentage, set sidetone and get low-battery alerts from the system tray.
</p>

<p align="center">
  <a href="https://github.com/NasirA1991/gsp370-tray/releases/latest"><img src="https://img.shields.io/github/v/release/NasirA1991/gsp370-tray?label=release" alt="Latest release"></a>
  <a href="https://aur.archlinux.org/packages/gsp370-tray"><img src="https://img.shields.io/aur/version/gsp370-tray?label=AUR" alt="Arch User Repository"></a>
  <a href="https://github.com/NasirA1991/gsp370-tray/actions/workflows/ci.yml"><img src="https://github.com/NasirA1991/gsp370-tray/actions/workflows/ci.yml/badge.svg" alt="Build and tests"></a>
  <a href="LICENSE"><img src="https://img.shields.io/github/license/NasirA1991/gsp370-tray" alt="MIT licence"></a>
</p>

<p align="center">
  <a href="#install"><strong>Install</strong></a> &nbsp; · &nbsp;
  <a href="#screenshots">Screenshots</a> &nbsp; · &nbsp;
  <a href="#tray-icons">Tray icons</a> &nbsp; · &nbsp;
  <a href="docs/troubleshooting.md">Get help</a> &nbsp; · &nbsp;
  <a href="docs/README.md">All guides</a>
</p>

<p align="center">
  <img src="docs/tray-icon.png" width="640" alt="Headphone dial and compact digit tray icons in colour and monochrome">
  <br><sub>Headphone dial and compact Digits · colour follows battery · light and dark monochrome</sub>
</p>

GSP 370 Tray is a small native Rust app for Linux. It talks directly to the
GSP 370 USB dongle over its serial interface — no Qt, GTK, web view, audio
server or separate daemon needed.

## What it does

- **Battery at a glance** — battery percentage in the tray icon and tooltip,
  with automatic reconnection when the headset is switched back on.
- **Sidetone from the tray** — turn sidetone off or pick a level in 10 % steps,
  scroll over the icon, or set it from a script with `--set-sidetone`.
  Optionally restore the saved level on reconnect.
- **Two tray icon styles** — compact **Digits**, or a **Headphone dial** with a
  battery ring. Both offer light and dark monochrome palettes; the dial can
  also follow the battery level in colour.
- **Low-battery alerts** — configurable desktop notifications at 20 %, 10 % and 5 % by default.
- **Battery history** — optional [local CSV log](docs/usage.md#battery-history).
- **Waybar** — [JSON output and a sample module](docs/usage.md#json-and-waybar).
- **Start at login** — works for normal installs, AppImage and Flatpak.
- **Optional KDE Plasma 6 widget** — battery text or a headphone dial, following
  your tray icon style and palette.
- **Scriptable CLI** — `--battery`, `--probe`, `--status` and `--set-sidetone`.

## Supported hardware

| Headset | USB ID | Status |
| --- | --- | --- |
| **Sennheiser / EPOS GSP 370** | `1395:009a` | Tested with the GSP 370 USB dongle |

Only the GSP 370 is supported. The app uses the dongle's CDC-ACM serial
interface, so the headset must be paired with its dongle.

## Install

| If you use… | Start here |
| --- | --- |
| Arch Linux, CachyOS or another Arch derivative | `paru -S gsp370-tray` or `yay -S gsp370-tray` |
| A desktop with Flatpak | [Install the Flatpak bundle](docs/installation.md#flatpak) |
| A portable app or another distribution | [AppImage](docs/installation.md#appimage) · [Prebuilt archive](docs/installation.md#prebuilt-release-archive) |
| A local checkout or want to build it yourself | [Build from source](docs/installation.md#build-from-source) |

[Download the latest release](https://github.com/NasirA1991/gsp370-tray/releases/latest) · [Dongle permissions](docs/installation.md#dongle-permissions) · [Uninstall](docs/installation.md#uninstall)

The AppImage, Flatpak, prebuilt archive and Arch package are built from each
tagged release and verified by the release workflow.

The AUR package installs the tray app, udev rule, desktop entry and optional
Plasma widget. Replug the dongle once if the tray reports a permission error
after installing.

## Getting started

1. **Connect** the dongle and turn on the headset. Start `gsp370-tray` from your
   application menu or a terminal. Open **Start at login** in the tray menu if
   you want it to start with your desktop.
2. **Fix permissions if asked.** If the tray shows **Fix device permissions…**,
   click it, then replug the dongle. Detailed steps are in
   [Dongle permissions](docs/installation.md#dongle-permissions).
3. **Open the tray icon.** The menu shows battery status, sidetone steps,
   refresh, low-battery alerts, start-at-login, **Tray icon** and quit.
4. **Optional:** add the **GSP 370 Battery** widget from the KDE Plasma panel's
   edit mode. It follows the **Tray icon** settings: choose **Headphone dial**
   there to show the dial instead of the battery text. The widget is not
   included in the AppImage or Flatpak bundle.

```bash
gsp370-tray --battery          # print the battery percentage
gsp370-tray --status           # cached status, with a probe fallback
gsp370-tray --status --json    # JSON for scripts and panels
gsp370-tray --history          # export recorded changes as CSV
gsp370-tray --set-sidetone 30  # 0 = off, 100 = maximum
```

## Tray icons

Pick **Tray icon** in the menu. The submenu has a style group and, directly
below it, the colour palettes available for that style.

- **Headphone dial** — a headphone glyph inside a battery progress ring. In
  **Colour (follows battery)** mode the ring is green normally, amber at
  21–40 %, orange at 11–20 % and red at 10 % or less. At larger sizes the
  percentage is also drawn below the glyph.
- **Digits** — the compact percentage icon. At 16–24 px the digits fill the
  icon; at 32 px and larger they sit inside a battery ring.

**Digits** has no colour accent, so its menu offers only **Light monochrome
(dark panels)** and **Dark monochrome (light panels)**. Choosing it converts an
existing colour palette to the monochrome mode that matches your panel.
Choosing **Headphone dial** from **Digits** selects **Colour (follows
battery)** automatically, ready for the next time you open the menu. The tray
host closes the menu after any selection, so reopen it to switch palettes.

The style and colour choices are saved as `icon_style` and `icon_color` in the
config file, and the optional Plasma widget follows the same settings.

## Screenshots

<p align="center">
  <img src="docs/screenshots/tray-menu.png" width="380" alt="Tray menu showing battery, sidetone, low-battery alerts, start at login and the Tray icon submenu">
  <br><sub>Battery, sidetone, alerts and the <strong>Tray icon</strong> submenu.</sub>
</p>

<p align="center">
  <img src="docs/screenshots/plasma-widget.png" width="600" alt="KDE Plasma panel showing the optional battery widget as a headphone dial next to the clock">
  <br><sub>Optional KDE Plasma 6 panel widget — the headphone dial replaces the text, following the tray icon settings.</sub>
</p>

## Common questions

**The tray icon is missing.** Check your tray host first: KDE Plasma 6 works
out of the box; GNOME needs the AppIndicator and KStatusNotifierItem Support
extension. Look in the system tray's overflow menu and follow
[No tray icon](docs/troubleshooting.md#no-tray-icon) if it is still hidden.

**The app cannot open the device.** Install the udev rule and replug the
dongle, or use **Fix device permissions…** in the tray menu. Do not run the
tray as root. See [Permission denied](docs/troubleshooting.md#permission-denied).

**Why does the sidetone value look wrong?** The headset cannot report its
actual sidetone level. The menu shows the last value selected there, while
`--set-sidetone` changes the headset without updating that saved value.
Sidetone is audible only while the microphone is in use; see
[Sidetone does not work](docs/troubleshooting.md#sidetone-does-not-work).

**Does it work with other Sennheiser or EPOS headsets?** No. Only the GSP 370
dongle (`1395:009a`) is supported; other models have not been tested.

**Does it replace the EPOS Gaming Suite?** No. GSP 370 Tray covers battery and
sidetone only. Equalizer, surround, microphone processing and firmware updates
are outside its scope.

**Where are settings stored?** In
`~/.config/gsp370-tray/config` (or `$XDG_CONFIG_HOME/gsp370-tray/config`). A
Flatpak install uses
`~/.var/app/io.github.NasirA1991.Gsp370Tray/config/gsp370-tray/config`.

## Limitations

- Linux only, with a StatusNotifierItem tray host. KDE Plasma 6 is tested;
  other compliant hosts may work.
- Only the GSP 370 with USB ID `1395:009a` is supported.
- Sidetone cannot be read back from the headset. Charging state, firmware
  version, equalizer, surround and microphone processing are not exposed.
- Hiding the icon while the headset is off depends on KDE's **Only show when
  relevant** system-tray setting; other hosts may keep it visible.
- AppImage, Flatpak and prebuilt archive builds are x86_64 only. AppImage and
  Flatpak do not include the Plasma widget, and the Flatpak is distributed via
  GitHub Releases rather than Flathub.

## Documentation

[All guides](docs/README.md) · [Installation](docs/installation.md) · [Usage and CLI](docs/usage.md) · [Troubleshooting](docs/troubleshooting.md) · [Security](SECURITY.md) · [Changelog](CHANGELOG.md)

[Contributing](CONTRIBUTING.md) · [Architecture](docs/architecture.md) · [Protocol notes](docs/protocol.md)

## Contributing and support

Bug reports and feature requests are welcome in the
[issue tracker](https://github.com/NasirA1991/gsp370-tray/issues). Include the
output of `gsp370-tray --probe` and your installation method when reporting a
device problem. Before opening a pull request, see
[Contributing](CONTRIBUTING.md).

GSP 370 Tray is an independent community project distributed under the
[MIT licence](LICENSE). The embedded Noto Sans Medium digit subset is under the
[SIL Open Font License 1.1](rust/assets/NotoSans-OFL.txt). It is not affiliated
with or endorsed by EPOS, Sennheiser or Demant. Development includes AI
assistance.
