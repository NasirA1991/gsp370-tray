#!/usr/bin/env python3
"""Generate packaging/flatpak/cargo-sources.json from rust/Cargo.lock.

This is the same format as flatpak-cargo-generator.py, implemented with only
the Python standard library so it can run in CI without extra packages.
"""

from __future__ import annotations

import argparse
import json
import sys
import tomllib
from pathlib import Path

CRATES_IO = "https://static.crates.io/crates"


def generate(lock_path: Path) -> list[dict]:
    lock = tomllib.loads(lock_path.read_text(encoding="utf-8"))
    sources: list[dict] = []
    for package in lock["package"]:
        source = package.get("source")
        if source is None:
            # The local gsp370-tray package has no source.
            continue
        if not source.startswith("registry+https://github.com/rust-lang/crates.io-index"):
            raise SystemExit(f"unsupported Cargo source for {package['name']}: {source}")
        name = package["name"]
        version = package["version"]
        checksum = package["checksum"]
        dest = f"cargo/vendor/{name}-{version}"
        sources.append(
            {
                "type": "archive",
                "archive-type": "tar-gzip",
                "url": f"{CRATES_IO}/{name}/{name}-{version}.crate",
                "sha256": checksum,
                "dest": dest,
            }
        )
        sources.append(
            {
                "type": "inline",
                "contents": json.dumps({"package": checksum, "files": {}}),
                "dest": dest,
                "dest-filename": ".cargo-checksum.json",
            }
        )
    sources.append(
        {
            "type": "inline",
            "contents": (
                "[source.crates-io]\n"
                'replace-with = "vendored-sources"\n\n'
                "[source.vendored-sources]\n"
                'directory = "cargo/vendor"\n'
            ),
            "dest": "cargo",
            "dest-filename": "config.toml",
        }
    )
    return sources


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument(
        "lock",
        nargs="?",
        default="rust/Cargo.lock",
        help="path to Cargo.lock (default: rust/Cargo.lock)",
    )
    parser.add_argument(
        "-o",
        "--output",
        default="packaging/flatpak/cargo-sources.json",
        help="output path",
    )
    parser.add_argument(
        "--check",
        action="store_true",
        help="exit non-zero if the output file would change",
    )
    args = parser.parse_args()

    output = Path(args.output)
    generated = json.dumps(generate(Path(args.lock)), indent=2) + "\n"
    if args.check:
        if not output.exists() or output.read_text(encoding="utf-8") != generated:
            print(f"{output} is out of date; run {sys.argv[0]}", file=sys.stderr)
            return 1
        return 0
    output.parent.mkdir(parents=True, exist_ok=True)
    output.write_text(generated, encoding="utf-8")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
