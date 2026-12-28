"""Run with dbus-run-session -- python3 tests/tray_session.py BINARY.

Uses python3-dbus and PyGObject to stand in for a desktop tray host.
"""
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import threading
import time

import dbus
import dbus.service
from dbus.mainloop.glib import DBusGMainLoop
from gi.repository import GLib

from e2e_pty import FakeDongle


class Portal(dbus.service.Object):
    queried = False

    @dbus.service.method("org.freedesktop.portal.Settings", in_signature="ss", out_signature="v")
    def ReadOne(self, namespace, key):
        self.queried = (namespace, key) == ("org.freedesktop.appearance", "color-scheme")
        return dbus.UInt32(1)


class Notifications(dbus.service.Object):
    def __init__(self, bus):
        super().__init__(bus, "/org/freedesktop/Notifications")
        self.messages = []

    @dbus.service.method("org.freedesktop.Notifications", in_signature="susssasa{sv}i",
                         out_signature="u")
    def Notify(self, app, replaces, icon, title, body, actions, hints, timeout):
        self.messages.append(str(body))
        return len(self.messages)


class Watcher(dbus.service.Object):
    @dbus.service.method("org.freedesktop.DBus.Properties", in_signature="ss", out_signature="v")
    def Get(self, interface, prop):
        return dbus.Boolean(True)

    @dbus.service.method("org.kde.StatusNotifierWatcher", in_signature="s")
    def RegisterStatusNotifierItem(self, service):
        self.service = str(service)


def exercise(binary, root):
    d = FakeDongle()
    config = root / "gsp370-tray/config"
    config.parent.mkdir()
    config.write_text("restore_sidetone=1\nsidetone=40\nhistory=1\n"
                      "poll_connected=1\npoll_off=1\nalerts=1\nthresholds=80,79\n")
    env = dict(os.environ, XDG_CONFIG_HOME=str(root), XDG_STATE_HOME=str(root),
               GSP370_STATE_DIR=str(root / "runtime"))
    env.pop("GSP370_TEXT_COLOR", None)
    proc = subprocess.Popen([binary, "-d", d.path], env=env)

    def battery(level):
        assert d.next_command(6) == (0x9C, b"")
        if level is None:
            d.reply(0x9C, 0x0C)
        else:
            d.reply(0x9C, 0, bytes([level]))

    def sidetone(level):
        assert d.next_command() == (0xA0, b"")
        d.reply(0xA0)
        assert d.next_command() == (0xA2, bytes([level]))
        d.reply(0xA2)

    try:
        battery(80)
        sidetone(9)
        battery(80)  # no second restore on a connected poll
        battery(None)
        battery(79)
        sidetone(9)
        status = root / "runtime/status"
        deadline = time.monotonic() + 3
        while "battery=79" not in status.read_text():
            assert time.monotonic() < deadline
            time.sleep(0.02)
        subprocess.run(["gdbus", "call", "--session", "--dest", watcher.service,
                        "--object-path", "/StatusNotifierItem", "--method",
                        "org.kde.StatusNotifierItem.Scroll", "120", "vertical"],
                       check=True, timeout=5)
        sidetone(10)
        battery(79)
        assert portal.queried
        assert len(notifications.messages) == 2, notifications.messages
        assert "80%" in notifications.messages[0] and "79%" in notifications.messages[1]
        assert "sidetone=50\n" in config.read_text()
        out = subprocess.check_output([binary, "--history"], env=env, text=True)
        assert [line.split(",")[1] for line in out.splitlines()] == ["battery", "80", "79"]
    finally:
        proc.terminate()
        proc.wait(timeout=5)
        d.close()


if __name__ == "__main__":
    DBusGMainLoop(set_as_default=True)
    bus = dbus.SessionBus()
    name = dbus.service.BusName("org.kde.StatusNotifierWatcher", bus, do_not_queue=True)
    portal_name = dbus.service.BusName("org.freedesktop.portal.Desktop", bus, do_not_queue=True)
    portal = Portal(bus, "/org/freedesktop/portal/desktop")
    notify_name = dbus.service.BusName("org.freedesktop.Notifications", bus, do_not_queue=True)
    notifications = Notifications(bus)
    watcher = Watcher(bus, "/StatusNotifierWatcher")
    loop = GLib.MainLoop()
    threading.Thread(target=loop.run, daemon=True).start()
    with tempfile.TemporaryDirectory() as tmp:
        exercise(sys.argv[1], Path(tmp))
    print("PASS tray session")
