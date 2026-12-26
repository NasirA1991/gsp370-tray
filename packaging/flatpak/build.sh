#!/usr/bin/env bash
# Build the x86_64 Flatpak bundle.
#   ./packaging/flatpak/build.sh [output-directory]
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$root"
out="${1:-$root/dist}"
version="$(sed -n 's/^version = "\(.*\)"/\1/p' rust/Cargo.toml | head -n1)"
app_id="io.github.NasirA1991.Gsp370Tray"
manifest="packaging/flatpak/$app_id.yml"

case "${1:-}" in
    -h|--help)
        echo "usage: $0 [output-directory]"
        exit 0
        ;;
esac

if [[ "$(uname -m)" != "x86_64" ]]; then
    echo "build.sh: the Flatpak bundle currently supports x86_64 only" >&2
    exit 1
fi

command -v flatpak-builder >/dev/null || {
    echo "build.sh: flatpak-builder is required" >&2
    exit 1
}
command -v flatpak >/dev/null || { echo "build.sh: flatpak is required" >&2; exit 1; }

python3 scripts/generate-cargo-sources.py --check
mkdir -p "$out"
work="$(mktemp -d)"
trap 'rm -rf -- "$work"' EXIT

flatpak-builder --force-clean --disable-rofiles-fuse \
    --state-dir "$work/state" --repo "$work/repo" \
    "$work/build" "$manifest"
flatpak build-bundle "$work/repo" \
    "$out/gsp370-tray-${version}-x86_64.flatpak" "$app_id" \
    --runtime-repo=https://dl.flathub.org/repo/flathub.flatpakrepo
echo "built $out/gsp370-tray-${version}-x86_64.flatpak"
