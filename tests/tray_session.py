"""Run with dbus-run-session -- python3 tests/tray_session.py BINARY.

Uses python3-dbus and PyGObject to stand in for a desktop tray host.
"""
import fcntl
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import threading
import time

import dbus
import dbus.service
from dbus.mainloop import NULL_MAIN_LOOP
from dbus.mainloop.glib import DBusGMainLoop
from gi.repository import GLib

from e2e_pty import FakeDongle


class Portal(dbus.service.Object):
    queries = 0
    stall_next = False

    @dbus.service.method("org.freedesktop.portal.Settings", in_signature="ss", out_signature="v",
                         async_callbacks=("reply", "error"))
    def ReadOne(self, namespace, key, reply, error):
        if (namespace, key) == ("org.freedesktop.appearance", "color-scheme"):
            self.queries += 1
        if self.stall_next:
            self.stall_next = False
            return  # Deliberately withhold one reply without blocking the mock bus.
        reply(dbus.UInt32(1))


class Notifications(dbus.service.Object):
    def __init__(self, bus):
        super().__init__(bus, "/org/freedesktop/Notifications")
        self.messages = []
        self.pending_reply = None

    @dbus.service.method("org.freedesktop.Notifications", in_signature="susssasa{sv}i",
                         out_signature="u", async_callbacks=("reply", "error"))
    def Notify(self, app, replaces, icon, title, body, actions, hints, timeout, reply, error):
        self.messages.append(str(body))
        if len(self.messages) == 2:
            self.pending_reply = reply
        else:
            reply(len(self.messages))


class Watcher(dbus.service.Object):
    service = None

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
    portal.stall_next = True
    proc = subprocess.Popen([binary, "-d", d.path], env=env)

    def scroll():
        subprocess.run(["gdbus", "call", "--session", "--dest", watcher.service,
                        "--object-path", "/StatusNotifierItem", "--method",
                        "org.kde.StatusNotifierItem.Scroll", "120", "vertical"],
                       check=True, timeout=5)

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
        # The first automatic colour lookup must time out before this probe.
        battery(85)
        # A newer headset-off reply during restore supersedes the battery sample.
        assert d.next_command() == (0xA0, b"")
        d.reply(0xA0, 0x0C)
        assert d.next_command(4) == (0x9C, b"")
        status = root / "runtime/status"
        assert "state=off" in status.read_text(), status.read_text()
        d.reply(0x9C, 0, bytes([80]))
        sidetone(9)  # retry on the next connection
        # Simulate wall time advancing across suspend without advancing the
        # worker's monotonic clock. The first unchanged probe must refresh it.
        assert d.next_command() == (0x9C, b"")
        expired = time.time() - 120
        os.utime(status, (expired, expired))
        d.reply(0x9C, 0, bytes([80]))
        assert d.next_command() == (0x9C, b"")  # no second restore
        assert status.stat().st_mtime > expired + 90
        assert not portal.stall_next
        d.reply(0x9C, 0x0C)
        battery(79)
        sidetone(9)
        deadline = time.monotonic() + 3
        while "battery=79" not in status.read_text() or notifications.pending_reply is None:
            assert time.monotonic() < deadline
            time.sleep(0.02)
        scroll()
        # The worker must start adjusting sidetone before Notify returns.
        assert d.next_command(1.5) == (0xA0, b"")
        notifications.pending_reply(2)
        d.reply(0xA0)
        assert d.next_command() == (0xA2, bytes([10]))
        d.reply(0xA2)
        battery(79)
        assert portal.queries == 1, portal.queries
        assert len(notifications.messages) == 2, notifications.messages
        assert "80%" in notifications.messages[0] and "79%" in notifications.messages[1]
        assert "sidetone=50\n" in config.read_text()
        out = subprocess.check_output([binary, "--history"], env=env, text=True)
        assert [line.split(",")[1] for line in out.splitlines()] == ["battery", "80", "79"]
        duplicate = subprocess.run([binary, "-d", d.path], env=env, timeout=3,
                                   capture_output=True, text=True, check=True)
        assert "another instance" in duplicate.stderr
        assert status.exists()

        client = dbus.SessionBus(private=True, mainloop=NULL_MAIN_LOOP)
        client.set_exit_on_disconnect(False)
        menu = dbus.Interface(client.get_object(watcher.service, "/MenuBar"),
                              "com.canonical.dbusmenu")

        def click(label):
            _, layout = menu.GetLayout(0, -1, ["label"], timeout=3)
            items = [layout]
            while items:
                item, props, children = items.pop()
                if props.get("label") == label:
                    menu.Event(item, "clicked", dbus.Int32(0, variant_level=1), 0, timeout=3)
                    return
                items.extend(children)
            raise AssertionError(f"Missing menu item: {label}")

        tray = dbus.Interface(client.get_object(watcher.service, "/StatusNotifierItem"),
                              "org.kde.StatusNotifierItem")
        # Keep the serial worker busy so both clicks use the old Headband menu.
        assert d.next_command() == (0x9C, b"")
        click("Headband")
        d.reply(0x9C, 0, bytes([78]))
        assert d.next_command() == (0x9C, b"")
        # A battery-only change must bypass the 40-second throttle.
        assert "battery=78" in status.read_text()
        written = status.stat().st_mtime_ns
        assert "icon_style=headband\n" in config.read_text()
        click("Digits")
        click("Colour (follows battery)")
        d.reply(0x9C, 0, bytes([78]))
        assert d.next_command() == (0x9C, b"")
        assert status.stat().st_mtime_ns == written
        assert "icon_style=digits\n" in config.read_text()
        assert "icon_color=light\n" in config.read_text()

        # Queue a burst during a probe. Only one follow-up may precede Scroll.
        for _ in range(5):
            tray.SecondaryActivate(0, 0, timeout=2)
        scroll()
        d.reply(0x9C, 0, bytes([78]))
        battery(78)
        # Quit between the two device commands. The tray must finish and save
        # the new level before it closes its connection and removes the cache.
        assert d.next_command() == (0xA0, b"")
        click("Quit")
        d.reply(0xA0)
        assert d.next_command() == (0xA2, bytes([11]))
        d.reply(0xA2)
        assert proc.wait(timeout=5) == 0
        assert "sidetone=60\n" in config.read_text()
        assert not status.exists()
        with (root / "runtime/tray.lock").open() as lock:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        client.close()
    finally:
        proc.kill()
        proc.wait(timeout=5)
        d.close()


def exercise_bus_loss(binary, root):
    # Only stop our own private daemon. The outer session runs the other tests.
    with subprocess.Popen(["dbus-daemon", "--session", "--nofork", "--print-address=1"],
                          stdout=subprocess.PIPE, text=True) as daemon:
        try:
            address = daemon.stdout.readline().strip()
            private = dbus.bus.BusConnection(address)
            private.set_exit_on_disconnect(False)
            private.request_name("org.kde.StatusNotifierWatcher")
            host = Watcher(private, "/StatusNotifierWatcher")
            runtime = root / "private"
            env = dict(os.environ, DBUS_SESSION_BUS_ADDRESS=address,
                       GSP370_STATE_DIR=str(runtime), GSP370_TEXT_COLOR="255,255,255",
                       XDG_CONFIG_HOME=str(runtime))
            proc = subprocess.Popen([binary, "-d", "/dev/gsp370-test-missing"], env=env)
            try:
                deadline = time.monotonic() + 5
                while not (host.service and (runtime / "status").exists()):
                    assert proc.poll() is None and time.monotonic() < deadline
                    if not GLib.MainContext.default().iteration(False):
                        time.sleep(0.01)
                daemon.terminate()
                assert proc.wait(timeout=5) == 0
                assert not (runtime / "status").exists()
            finally:
                proc.kill()
                proc.wait()
        finally:
            daemon.terminate()


if __name__ == "__main__":
    DBusGMainLoop(set_as_default=True)
    # Construct and dispatch the private connection on one thread. A running
    # GLib loop can otherwise dispatch messages before dbus-python finishes setup.
    with tempfile.TemporaryDirectory() as tmp:
        exercise_bus_loss(sys.argv[1], Path(tmp))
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
