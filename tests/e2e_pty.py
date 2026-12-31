#!/usr/bin/env python3
"""End-to-end test of the serial framing against a pseudo-terminal dongle.

This does not need the real headset.  It exercises Device::open(), termios
configuration, command writes, reply framing, events-before-reply, and the
CLI's exit codes.  Run it after building:

    python3 tests/e2e_pty.py ./rust/target/release/gsp370-tray
"""

from __future__ import annotations

import argparse
import json
import os
import pty
import select
import subprocess
import sys
import tempfile
import termios
import time
import tty


class FakeDongle:
    def __init__(self) -> None:
        self.master, self.slave = pty.openpty()
        tty.setraw(self.master)
        tty.setraw(self.slave)
        self.path = os.ttyname(self.slave)
        self.buffer = b""

    def close(self) -> None:
        for fd in (self.master, self.slave):
            try:
                os.close(fd)
            except OSError:
                pass

    def read_exact(self, count: int, timeout: float = 3.0) -> bytes:
        deadline = time.monotonic() + timeout
        while len(self.buffer) < count:
            remaining = deadline - time.monotonic()
            if remaining <= 0:
                raise AssertionError(
                    f"timed out waiting for {count} bytes; have {self.buffer!r}"
                )
            ready, _, _ = select.select([self.master], [], [], remaining)
            if not ready:
                raise AssertionError(
                    f"timed out waiting for {count} bytes; have {self.buffer!r}"
                )
            chunk = os.read(self.master, 256)
            if not chunk:
                raise AssertionError("dongle master closed")
            self.buffer += chunk
        result, self.buffer = self.buffer[:count], self.buffer[count:]
        return result

    def next_command(self, timeout: float = 3.0) -> tuple[int, bytes]:
        header = self.read_exact(4, timeout)
        if header[0] != 0x01 or header[2] != 0xFC:
            raise AssertionError(f"bad command header {header!r}")
        opcode = header[1]
        length = header[3]
        params = self.read_exact(length, timeout) if length else b""
        return opcode, params

    def reply(self, opcode: int, status: int = 0, values: bytes = b"") -> None:
        payload_len = 4 + len(values)  # 01 op fc status values
        frame = bytes((0x04, 0x0E, payload_len, 0x01, opcode, 0xFC, status)) + values
        os.write(self.master, frame)

    def event(self) -> None:
        os.write(self.master, b"\x04\xe9\x00")


def test_battery(binary: str) -> None:
    dongle = FakeDongle()
    try:
        proc = subprocess.Popen(
            [binary, "--battery", "--device", dongle.path],
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
        )
        opcode, params = dongle.next_command()
        dongle.event()
        assert opcode == 0x9C, hex(opcode)
        assert params == b"", params
        dongle.reply(0x9C, 0, bytes((87,)))
        out, err = proc.communicate(timeout=10)
        assert proc.returncode == 0, (proc.returncode, out, err)
        assert out.strip() == "87", repr(out)
    finally:
        dongle.close()


def test_disconnect(binary: str) -> None:
    dongle = FakeDongle()
    try:
        with subprocess.Popen([binary, "--probe", "-d", dongle.path],
                              stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True) as proc:
            assert dongle.next_command() == (0x9C, b"")
            os.close(dongle.master)
            dongle.master = -1
            out, err = proc.communicate(timeout=1)
            assert proc.returncode == 1 and "status=ReadFailed" in out, (out, err)
    finally:
        dongle.close()


def test_headset_off(binary: str) -> None:
    dongle = FakeDongle()
    try:
        proc = subprocess.Popen(
            [binary, "--battery", "--device", dongle.path],
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
        )
        opcode, _ = dongle.next_command()
        dongle.reply(opcode, 0x0C)
        out, err = proc.communicate(timeout=10)
        assert proc.returncode == 2, (proc.returncode, out, err)
        assert out.strip() == "off", repr(out)
        assert "switched off" in err, repr(err)
    finally:
        dongle.close()


def test_sidetone(binary: str) -> None:
    dongle = FakeDongle()
    try:
        proc = subprocess.Popen(
            [binary, "--set-sidetone", "50", "--device", dongle.path],
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
        )
        first_op, first_params = dongle.next_command()
        assert first_op == 0xA0, hex(first_op)
        assert first_params == b"", first_params
        dongle.reply(0xA0)

        second_op, second_params = dongle.next_command()
        assert second_op == 0xA2, hex(second_op)
        assert second_params == b"\x0a", second_params  # 50 % -> level 10
        dongle.reply(0xA2)

        out, err = proc.communicate(timeout=10)
        assert proc.returncode == 0, (proc.returncode, out, err)
        assert out.strip() == "sidetone=50%", repr(out)
    finally:
        dongle.close()


def test_help_lists_status(binary: str) -> None:
    proc = subprocess.run(
        [binary, "--help"],
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        timeout=10,
    )
    assert proc.returncode == 0, (proc.returncode, proc.stdout, proc.stderr)
    assert "--status" in proc.stdout, repr(proc.stdout)


def test_sidetone_off(binary: str) -> None:
    dongle = FakeDongle()
    try:
        proc = subprocess.Popen(
            [binary, "--set-sidetone", "0", "--device", dongle.path],
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
        )
        first_op, first_params = dongle.next_command()
        assert first_op == 0xA1, hex(first_op)
        assert first_params == b"", first_params
        dongle.reply(0xA1)

        second_op, second_params = dongle.next_command()
        assert second_op == 0xA2, hex(second_op)
        assert second_params == b"\x00", second_params
        dongle.reply(0xA2)

        out, err = proc.communicate(timeout=10)
        assert proc.returncode == 0, (proc.returncode, out, err)
        assert out.strip() == "sidetone=0%", repr(out)
    finally:
        dongle.close()


def test_probe(binary: str, dongle: FakeDongle) -> None:
    proc = subprocess.Popen(
        [binary, "--probe", "--device", dongle.path],
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
    )
    opcode, params = dongle.next_command()
    assert opcode == 0x9C, hex(opcode)
    assert params == b"", params
    dongle.reply(0x9C, 0, bytes((87,)))
    out, err = proc.communicate(timeout=10)
    assert proc.returncode == 0, (proc.returncode, out, err)
    assert f"device={dongle.path}" in out, repr(out)
    assert "status=on" in out, repr(out)
    assert "battery=87" in out, repr(out)


def test_status_cache(binary: str) -> None:
    with tempfile.TemporaryDirectory() as state_dir:
        status_path = os.path.join(state_dir, "status")
        with open(status_path, "w", encoding="utf-8") as handle:
            handle.write("version=1\nstate=on\nbattery=87\ndevice=/dev/ttyACM0\n")
        env = os.environ.copy()
        env["GSP370_STATE_DIR"] = state_dir
        env.pop("GSP370_TTY", None)
        proc = subprocess.run(
            [binary, "--status"],
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            timeout=10,
            env=env,
        )
        assert proc.returncode == 0, (proc.returncode, proc.stdout, proc.stderr)
        assert proc.stdout.splitlines() == [
            "state=on",
            "battery=87",
            "device=/dev/ttyACM0",
        ], repr(proc.stdout)


        result = subprocess.run([binary, "--status", "--json"], env=env,
                                capture_output=True, check=True, timeout=10)
        assert json.loads(result.stdout) == dict(state="on", battery=87, device="/dev/ttyACM0")


def test_status_fallback(binary: str) -> None:
    for fresh in (True, False):
        check_override(binary, fresh)


def check_override(binary: str, fresh: bool) -> None:
    dongle = FakeDongle()
    try:
        with tempfile.TemporaryDirectory() as state_dir:
            status_path = os.path.join(state_dir, "status")
            with open(status_path, "w", encoding="utf-8") as handle:
                handle.write("version=1\nstate=on\nbattery=99\n")
            old = time.time() - 300
            if not fresh:
                os.utime(status_path, (old, old))

            env = os.environ.copy()
            env["GSP370_STATE_DIR"] = state_dir
            env["GSP370_TTY"] = dongle.path
            proc = subprocess.Popen(
                [binary, "--status"],
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                text=True,
                env=env,
            )
            opcode, params = dongle.next_command()
            assert opcode == 0x9C, hex(opcode)
            assert params == b"", params
            dongle.reply(0x9C, 0, bytes((87,)))
            out, err = proc.communicate(timeout=10)
            assert proc.returncode == 0, (proc.returncode, out, err)
            assert out.splitlines() == [
                "state=on",
                "battery=87",
                f"device={dongle.path}",
            ], repr(out)
    finally:
        dongle.close()


def test_concurrent_commands(binary: str) -> None:
    d = FakeDongle()
    try:
        def start():
            return subprocess.Popen([binary, "--battery", "-d", d.path],
                                    stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        first = start()
        assert d.next_command() == (0x9C, b"")
        second = start()
        assert not select.select([d.master], [], [], 0.4)[0], "second command interleaved"
        d.reply(0x9C, 0, bytes([78]))
        assert first.communicate(timeout=5) == (b"78\n", b"")
        assert d.next_command() == (0x9C, b"")
        d.reply(0x9C, 0, bytes([77]))
        assert second.communicate(timeout=5) == (b"77\n", b"")
    finally:
        d.close()


def test_json_off(binary: str) -> None:
    d = FakeDongle()
    try:
        proc = subprocess.Popen([binary, "--status", "--json", "-d", d.path],
                                stdout=subprocess.PIPE)
        d.reply(d.next_command()[0], 0x0C)
        out, _ = proc.communicate(timeout=5)
        assert proc.returncode == 2
        assert json.loads(out) == dict(state="off", battery=None, device=None)
    finally:
        d.close()


def test_conflicts(binary: str) -> None:
    for args in (["--battery", "-s", "50"], ["--json"], ["--device", "-p"],
                 ["--probe", "--status"], ["--device="]):
        proc = subprocess.run([binary, *args], capture_output=True, timeout=5)
        assert proc.returncode == 1 and not proc.stdout and proc.stderr


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("binary", nargs="?", default="./rust/target/release/gsp370-tray")
    args = parser.parse_args()

    for test in (
        test_battery,
        test_disconnect,
        test_headset_off,
        test_sidetone,
        test_sidetone_off,
        test_concurrent_commands,
        test_json_off,
        test_conflicts,
        test_status_cache,
        test_status_fallback,
        test_help_lists_status,
    ):
        test(args.binary)
        print(f"PASS {test.__name__}")

    probe_dongle = FakeDongle()
    try:
        test_probe(args.binary, probe_dongle)
        print("PASS test_probe")
    finally:
        probe_dongle.close()
    print("All PTY end-to-end tests passed.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
