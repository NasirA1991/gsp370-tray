# Architecture

GSP 370 Tray is a small Rust application with one optional companion: a KDE
Plasma widget that reads the same status through the CLI. There is no daemon,
no network service and no public library API.

## Project layout

| Path | Responsibility |
|---|---|
| `rust/src/main.rs` | Startup, single-instance lock and probe results |
| `rust/src/cli.rs`, `config.rs` | Argument parsing, output and saved settings |
| `rust/src/tray.rs`, `hotplug.rs` | Tray menu, serial worker, cache updates and udev events |
| `rust/src/history.rs`, `notifications.rs` | Battery history and alerts |
| `rust/src/autostart.rs`, `permissions.rs` | Desktop integration and device permissions |
| `rust/src/serial.rs` | USB tty discovery, `/dev` path validation, termios setup and device commands |
| `rust/src/protocol.rs` | Frame constants, command construction, reply parser and sidetone mapping |
| `rust/src/status.rs` | Runtime state directory, status cache, atomic writes and single-instance lock path |
| `rust/src/icon.rs` | Tray pixmaps, theme-aware text colour and small-size bitmap faces |
| `tests/e2e_pty.py` | Pseudo-terminal integration test with a fake dongle |
| `tests/tray_session.py` | Simulated tray, notifications, Quit and session bus loss |
| `tests/widget_status.py` | Plasma status command with multiple local installs |
| `packaging/` | udev rule, desktop entries, icon, AppStream metadata, AUR template, Plasma widget, AppImage and Flatpak manifests |
| `scripts/generate-cargo-sources.py` | Generates the Flatpak offline Cargo source manifest from `rust/Cargo.lock` |
| `.github/workflows/` | CI and tagged-release automation, including post-release verification |

## Runtime model

With no CLI action, the process has four cooperating parts:

1. **StatusNotifierItem service.** `ksni` publishes the tray icon and menu over
   D-Bus. A shared portal connection tracks session bus shutdown.
2. **Serial worker.** The main thread handles tray access to the dongle. It
   polls the device, applies menu commands and writes the shared status cache.
3. **Status cache.** A small file under the per-user runtime directory lets
   the Plasma widget and `--status` read the last result without opening the
   serial port concurrently.
4. **Hotplug listener.** When available, a netlink socket receives processed
   udev events on group 2. Adding or removing a ttyACM device queues a refresh.
   The worker still checks the USB identity during automatic discovery.

```text
 tray menu ──Command──┐
                      ▼
                serial worker ──probe──► dongle (/dev/ttyACM*)
                      │
                      ├──Handle::update──► StatusNotifierItem
                      └──status::write───► status cache
                                               ▲
 Plasma widget ──gsp370-tray --status──────────┘
```

In tray mode, the tray's own polling and menu commands go through the serial
worker. The widget never opens `/dev/ttyACM*` directly; it invokes the CLI,
which either reads a fresh cache entry or performs one probe. One-shot CLI
commands can still open the device while the tray is running and may briefly
contend with the worker.

### Single instance

Tray mode takes an exclusive `flock` on `tray.lock` inside the state directory.
A second tray process exits successfully without creating another icon. CLI
actions (`--battery`, `--probe`, `--status`, `--set-sidetone`) do not take the
tray lock. Each direct operation takes an exclusive advisory lock on the device
before configuring or flushing it. The lock spans both sidetone commands and
is released on close. A competing operation waits up to four seconds.

### Commands and polling

The tray menu communicates with the serial worker through a
`std::sync::mpsc` channel:

- `Quit` stops the worker after the current operation. The tray shuts down,
  clears its cache and releases the lock. Session bus loss uses the same path.
- `Refresh` wakes the worker immediately. Consecutive queued requests share
  one probe. A refresh arriving during that probe can trigger another one.
- `AutostartChanged` invalidates the cached display state after toggling
  **Start at login**.
- `Scroll` combines wheel steps into one sidetone change.
- `SetRestore` saves the preference for restoring sidetone on reconnect.
- `SetIconColor` changes the icon palette.
- `SetSidetone(percent)` opens the device, applies the level and saves the
  new value only after success;
- `SetAlerts(enabled)` updates the config and the menu.
- `SetIconStyle(style)` updates the config and redraws the tray icon.
  Switching to `digits` also converts `icon_color=color` to a monochrome mode;
  switching from `digits` to `headband` selects `icon_color=color`.

The worker sleeps until the next poll or a command. Poll intervals depend on
the last state. These are the configurable defaults.

| State | Interval |
|---|---:|
| connected | 60 s |
| headset off | 20 s |
| dongle missing | 15 s |
| permission denied | 60 s |
| serial/protocol error | 30 s |
| starting/unknown | 5 s |

The worker checks `Handle::update` and skips it when the displayed
information is unchanged, except on permission errors where guidance depends
on the installed udev rule. Changes to sidetone and autostart invalidate the
previous display so temporary messages clear on the next probe. On reconnect
with `restore_sidetone` enabled, the battery query and sidetone restore share
one open device session and advisory lock. If the headset reports that it
switched off during restore, the tray discards the earlier battery reading
and retries restoration on the next connection.

The hotplug listener ignores `/dev/ttyACM*` uevents that carry a different
USB vendor/product ID than `1395:009a`, while keeping minimal events that omit
USB IDs so disconnects are never missed.

## Serial layer

`Device::open` chooses the device in this order:

1. an explicit `--device` value;
2. `GSP370_TTY`;
3. the first `/dev/ttyACM*` whose sysfs USB IDs are `1395:009a`.

Explicit paths and the environment variable are canonicalised and must resolve
under `/dev`; `/dev/serial/by-id/...` symlinks are accepted. Autodetection
reads `/sys/class/tty/ttyACM*/device/../idVendor` and `idProduct`.

The port is configured with raw termios at 921600 baud, 8 data bits, no parity,
one stop bit and no flow control. Opening waits 150 ms for the dongle to
settle. Commands use a 100 ms pacing delay and a 1.5 s reply timeout, matching
the behaviour observed in the reference implementations. See
[Protocol notes](protocol.md) for frame layout, opcodes and the evidence behind
them.

The serial worker converts command failures into `Probe` outcomes:

| Outcome | Cache/status state |
|---|---|
| battery read succeeds | `on` |
| status `0x0C` | `off` |
| dongle not found | `no-dongle` |
| `EACCES`/`EPERM` while opening | `permission` |
| other serial/protocol failure | `error` |

The CLI keeps the same mapping so `--battery`, `--probe`, `--status` and the
tray describe the device consistently.

## Status cache

`rust/src/status.rs` chooses the state directory in this order:

1. `GSP370_STATE_DIR`;
2. `$XDG_RUNTIME_DIR/gsp370-tray` for native installs or
   `$XDG_RUNTIME_DIR/app/$FLATPAK_ID/gsp370-tray` in Flatpak;
3. `$HOME/.cache/gsp370-tray`;
4. a temporary directory named after the effective UID.

The directory is created user-private (mode `0700`). `status` contains
`version=1`, `state`, optional `battery` and optional `device`; entries older
than 90 seconds are ignored. Writes go through a private temporary file and
`rename`, so readers never see a truncated file. The volatile cache skips
the file sync used for config, history and autostart writes.

The tray writes changes immediately. For unchanged readings, it skips the
write only if the last write was less than 40 seconds ago and the next poll
is due more than five seconds before expiry. The tray and `--status` both
use the file modification time, so time spent suspended counts toward expiry.
The poll interval starts when the probe finishes, before theme lookup and
tray updates. Long operations or intervals of 90 seconds or more can still
let the cache expire between polls. In that case `--status` probes directly.
An explicit `--device` or nonempty `GSP370_TTY` bypasses the cache because
the requested device may differ from the cached one.

## Icons and theme

`icon.rs` generates several pixmap sizes (`16`, `22`, `24`, `32`, `48`, `64`,
`128`) for every state, two styles and three colour modes. **Digits** uses
bitmap faces at small sizes so the percentage stays legible in a 22 px panel
slot, and puts larger digits inside a battery ring. **Headband** fills the arch
between two solid ear cups from left to right. The unfilled portion uses
32% opacity. The percentage appears below the cups at 48 px and larger,
and in the tooltip at every size. Larger text uses the embedded Noto
Sans Medium subset, which carries the digits and the percent sign. The icon
is transparent. In the **Colour** mode the text colour is selected from:

1. `GSP370_TEXT_COLOR` (`R,G,B`), if set;
2. the Freedesktop `org.freedesktop.appearance.color-scheme` portal setting;
3. KDE's `[Colors:Window]` background brightness;
4. the `GTK_THEME` name.

The tray caches one set of pixmaps keyed by connection state, battery,
foreground colour, style and palette, and parses the embedded font once per
process. Fixed monochrome palettes skip theme lookups. Automatic Digits
chooses its monochrome palette once at startup. Colour Headband checks the
theme on subsequent polls. When the user changes style or palette, the
worker resolves the theme first and publishes the new settings together so
the previous icon stays visible during a slow portal call. The worker ignores
a queued palette selection if the current style no longer offers it.

The arch uses the state accent: green for a normal charge,
amber at 21–40 %, orange at 11–20 %, red at 10 % or less, and muted grey when
off or disconnected. Disconnected, permission and error states also use their
own accents; the headset-off state uses a passive StatusNotifierItem status so
tray hosts that hide irrelevant items can hide it. The **Light monochrome**
and **Dark monochrome** modes ignore the themed text colour and state accents
and use white (`#ffffff`) or near-black (`#1a1a1a`) ink; battery progress is
shown by the opacity of the gauge. The Plasma widget provides a text
alternative for users who prefer a larger, native panel label and follows the
same style and colour settings: with **Headband** selected it draws a
small headband instead of the text.

## Configuration and desktop integration

The tray reads `key=value` settings from the following file by default.

```text
~/.config/gsp370-tray/config
```

`sidetone` is the last value saved by the tray menu; `alerts` controls
low-battery notifications; `icon_style` selects `digits` (default) or
`headband`; `icon_color` selects `color` (default), `light` or `dark`. Since
**Digits** has no accent colour, `color` is normalized to the `light` or
`dark` mode that matches the panel; the menu omits the **Colour** choice for
that style. Switching from `digits` to `headband` selects `color` so the
headband gauge's colour palette is ready immediately. The parser is
deliberately small and the file is rewritten
atomically.

The start-at-login menu item writes or removes an XDG autostart entry. For a
normal install its `Exec=` is the current executable path; for an AppImage it
is the real AppImage file (`$APPIMAGE`), and for a Flatpak it is
`flatpak run io.github.NasirA1991.Gsp370Tray`. A Flatpak writes the file to the
host config directory (`$HOST_XDG_CONFIG_HOME`, or `~/.config`), not its
sandboxed config directory. The source and prebuilt uninstallers remove that
autostart entry but keep the config.

A background thread starts on the first notification. It tries
`org.freedesktop.Notifications` on the shared session connection and falls
back to `notify-send`. Up to eight messages can wait for delivery. If the queue
fills, the tray skips new messages and logs a warning. Shutdown does not wait
for outstanding notifications.
Notifications are evaluated in the serial worker only when the battery is
readable, and each threshold is latched until the battery recovers.

## Packaging and release flow

The project has five installation paths:

- **AUR**: `packaging/aur/PKGBUILD.in` is rendered by the release workflow with
  the new version and source checksum, then committed to the AUR repository.
- **Prebuilt archive**: the release workflow builds a binary bundle containing
  `install.sh`, `uninstall.sh`, `INSTALL.txt`, the desktop files, udev rule,
  widget, docs and licences.
- **AppImage**: `packaging/appimage/build.sh` wraps the release binary,
  reverse-DNS desktop entry, icon, AppStream metadata, udev rule and docs in a
  single x86_64 file using pinned appimagetool and runtime downloads.
- **Flatpak**: `packaging/flatpak/io.github.NasirA1991.Gsp370Tray.yml` builds
  against `org.freedesktop.Platform//25.08` with the Rust SDK extension and
  vendored crates from `packaging/flatpak/cargo-sources.json`. The sandbox
  cannot install the host udev rule, so the tray shows the host-side command.
- **Source**: `scripts/install.sh` builds as the user and re-runs itself under
  sudo to install into `/usr/local`; it writes
  `share/gsp370-tray/install-manifest.txt` for the uninstaller.

`packaging/70-gsp370.rules` grants the active seat access (`uaccess`) and tells
ModemManager to ignore the dongle. It deliberately leaves the distribution's
default tty group alone; the installer detects `uucp` or `dialout` only for
non-logind guidance. The AUR install hook reloads udev. The widget is installed
under `share/plasma/plasmoids/` and is optional.

The release workflow is tag-driven:

```text
v* tag -> source tests + source/binary archives
       -> AppImage ─┐
       -> Flatpak ──┼-> GitHub release + SHA256SUMS -> AUR commit
       -> Arch ─────┘                    │
                                         └-> post-release verification
```

CI runs formatting, clippy, unit tests, the PTY suite, the MSRV check, an
aarch64 compile check, `cargo audit`, AppImage build/smoke checks and Flatpak
build/smoke checks. See
[`.github/workflows/ci.yml`](https://github.com/NasirA1991/gsp370-tray/blob/main/.github/workflows/ci.yml)
for the exact matrix.

## Tests

- Unit tests live beside the modules in `rust/src/*.rs`: protocol framing and
  resynchronisation, serial helpers, status parsing, config parsing, sidetone
  mapping, notification thresholds and icon invariants.
- `tests/e2e_pty.py` creates a pseudo-terminal, emulates the dongle and
  exercises termios setup, command/reply framing, asynchronous event skipping,
  timeout/error statuses and the sidetone sequence.
- The e2e suite does not require the real headset. Hardware-only behaviour,
  such as the actual battery gauge or audible sidetone, is noted in
  [Protocol notes](protocol.md#evidence) rather than asserted by tests.

## Design boundaries

- One process and one serial worker keep device contention and state
  synchronisation simple.
- The status cache is a compatibility boundary between the tray and the
  widget, not a general-purpose API.
- The app does not implement audio routing, equalizer processing or firmware
  flashing; those are outside the observed control protocol and the project
  scope.
- Linux and a StatusNotifierItem host are required. The widget additionally
  requires KDE Plasma 6.
