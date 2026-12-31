"""Exercise the Plasma widget's actual shell command with isolated fake installs."""
import json
import os
from pathlib import Path
import shlex
import subprocess
import tempfile


def main():
    root = Path(__file__).resolve().parents[1]
    qml = (root / "packaging/plasmoid/gsp370battery/contents/ui/main.qml").read_text()
    command = next(line.split("statusCommand: ", 1)[1] for line in qml.splitlines()
                   if "property string statusCommand:" in line)
    with tempfile.TemporaryDirectory() as tmp:
        home = Path(tmp)
        env = dict(os.environ, HOME=tmp, XDG_CONFIG_HOME=tmp)
        cmd = shlex.split(json.loads(command).replace("/usr/", tmp + "/usr/"))
        first = home / ".local/bin/gsp370-tray"
        second = home / "usr/bin/gsp370-tray"

        def run():
            return subprocess.check_output(cmd, text=True, env=env)

        assert run() == ""
        third = home / "usr/local/bin/gsp370-tray"
        for path in (first, second, third):
            path.parent.mkdir(parents=True)
            path.touch(mode=0o755)
        third.write_text("#!/bin/sh\necho state=off\nexit 2\n")
        second.write_text("#!/bin/sh\necho state=error\n")
        for code, state in [(0, "on"), (1, "no-dongle"), (2, "off")]:
            first.write_text(f"#!/bin/sh\necho state={state}\nexit {code}\n")
            assert run() == f"state={state}\n"
        first.unlink()
        assert run() == "state=error\n"
        second.unlink()
        config = home / "gsp370-tray/config"
        config.parent.mkdir()
        config.write_text("sidetone=20\nicon_style=headband\nicon_color=white\n")
        assert run().splitlines() == ["state=off", "icon_style=headband", "icon_color=white"]
    print("PASS widget status command")


if __name__ == "__main__":
    main()
