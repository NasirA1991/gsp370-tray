# Changelog

## 2.5.0 — 2026-12-31

- Reuse unchanged tray icons and skip theme lookups for fixed monochrome
  colours.
- Apply style and colour changes together to prevent a brief flash. Ignore
  queued colour choices that the new style doesn't support.
- Combine queued refresh requests and ignore unrelated USB serial devices
  when their vendor and product IDs are available.
- Restore sidetone faster on reconnect by sharing the battery check's serial
  connection. If the headset switches off during restoration, show it as off
  and retry when it reconnects.
- Deliver notifications in the background so a slow notification service
  no longer delays sidetone controls.
- Reduce disk writes and refresh stale battery readings for widgets and
  scripts on the first poll after the computer wakes from sleep.

## 2.4.1 — 2026-12-30

- Upgrade zbus to 6.10.0 to address RUSTSEC-2026-0740.
- Report serial hangups promptly and recognize dongles removed during discovery.
- Finish the current operation on Quit, clear the cached reading and release the
  tray lock. Exit cleanly if the session bus closes.
- Reuse the session connection for theme queries and limit portal calls to two seconds.
- Store Flatpak status and lock files under the shared app runtime directory.
- Fix Plasma refresh retries, missing executable feedback and duplicate status
  probes when several versions are installed.
- Include the Noto Sans font license in AppImage and Flatpak builds.

## 2.4.0 — 2026-12-28

- Replace Headphone dial with **Headband** in the tray and Plasma widget.
  The arch shows the charge level and large tray icons retain the percentage.
  Existing dial settings select Headband automatically. Digits stays the default.
- Upgrade to ksni 0.4 and zbus 6.9 to address RUSTSEC-2026-0724.
- Refresh on udev hotplug events and configure polling intervals and battery alerts.
- Adjust sidetone by scrolling and optionally restore the tray level on reconnect.
- Add JSON status, a Waybar example and optional local battery history with CSV export.
- Serialize serial transactions, honour device overrides, reject conflicting actions
  and issue one warning when a reading crosses several thresholds.
- Show a notification when preferences cannot be saved.
- Split the tray, CLI and desktop integration into modules and add simulated
  D-Bus and serial regression tests.

## 2.3.0 — 2026-12-26

### Added

- **Headphone dial** tray icon style: a headphone glyph inside a thin battery
  ring, with the percentage below it on larger icons.
- The optional KDE Plasma widget can now show the headphone dial instead of the
  battery text, following the tray icon style and its colour/monochrome
  palette.
- One **Tray icon** menu with the style group and the colour palettes below it.
- AppImage, Flatpak and guided prebuilt archive releases, with start-at-login
  support for AppImage and Flatpak installs.
- Low-battery notifications over D-Bus, with `notify-send` as a fallback.
- A **Fix device permissions…** action in the tray menu, plus host-side udev
  guidance for Flatpak.

### Changed

- **Colour (follows battery)** is available only for **Headphone dial**.
  **Digits** uses light or dark monochrome; a saved colour choice converts to
  the panel-appropriate monochrome mode.
- Switching from **Digits** to **Headphone dial** selects **Colour** so the
  colour option is ready the next time the menu opens.
- README is now a quick-start page; detailed guides live under
  [docs/README.md](docs/README.md), with refreshed screenshots and a tray icon
  showcase.
- Simplified the release workflow into separate source, binary archive,
  AppImage, Flatpak, Arch and AUR checks, with checksums verified after upload.

## 2.2.2 — 2026-11-11

- Icon text contrast now follows the Freedesktop colour-scheme portal, with
  KDE and GTK fallbacks.
- `--device` and `GSP370_TTY` paths are resolved and restricted to `/dev`.
- Documented the sidetone read-back limitation more clearly.
- Added a RustSec audit job and a small Makefile for common tasks.

## 2.2.1 — 2026-11-08

- Corrected the minimum Rust version to 1.89 and installed the proper SIL OFL
  licence for the embedded digit font.
- Fixed 16–24 px icons at 100 % so three-digit values no longer disappear.
- Fixed reply resynchronisation, `--device` in tray mode, and the selected
  sidetone step in the menu.
- Improved the Plasma widget with a command watchdog, theme refresh and a
  visible error state; expanded the PTY tests.

## 2.2.0 — 2026-11-05

- The Plasma widget now reads the tray's status cache instead of opening the
  serial port, and distinguishes headset-off, missing-dongle, permission and
  connection errors.
- Added `--status` and stricter command-line validation.
- Made serial polling more reliable, port selection deterministic, and config
  and autostart writes atomic.
- Expanded CI with formatting, Clippy, unit tests, PTY tests and aarch64
  compile checks.
- The AUR package now builds from a generated template; installers handle the
  Plasma widget and config path.

## 2.1.2 — 2026-11-04

- Added Plasma 6 compatibility metadata so the widget appears in the Add
  Widgets dialog.

## 2.1.1 — 2026-11-04

- Fixed the Plasma widget text colour in light and dark panels.

## 2.1.0 — 2026-11-04

- Added the optional KDE Plasma panel widget, showing the battery as native
  panel text. It hides when the headset is off and refreshes every minute.
- The AUR package installs the widget alongside the tray app.

## 2.0.6 — 2026-11-04

- The tray icon hides when the headset is off and returns when it is switched
  on, using KDE's **Only show when relevant** system-tray setting.

## 2.0.5 — 2026-11-04

- Made the 22/24 px tray digits crisp at the sizes KDE actually requests, while
  keeping the transparent, light/dark adaptive text.

## 2.0.4 — 2026-11-04

- Removed the black circular icon plate; the tray icon now has a transparent
  background and text that adapts to light and dark panels.

## 2.0.3 — 2026-11-04

- Reworked the tray digits for 16–24 px panels and removed the oversized bold
  font from the compact icon.

## 2.0.2 — 2026-11-04

- Rewrote the README for end users and moved releases to GitHub Actions, which
  now build the release and update the AUR package.

## 2.0.1 — 2026-11-04

- Fixed 16–24 px tray icons by using a compact badge with large digits; the
  battery ring is kept for 32 px and larger icons.

## 2.0.0 — 2026-11-04

- Rewrote the app in Rust as a single tray process with no Qt, GTK or web
  runtime.
- Added battery display, sidetone menu, low-battery alerts, refresh, autostart,
  CLI commands and a single-instance lock.
- Added an embedded digit font, udev rule, Arch/AUR packaging and a PTY test
  suite.

## 1.0.0

- Initial Linux implementation (C++20 + Qt 6 Widgets), with hardware-tested
  battery and sidetone support.
