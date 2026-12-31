#!/usr/bin/env bash
# Build the x86_64 AppImage.
#   ./packaging/appimage/build.sh [output-directory]
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$root"
out="${1:-$root/dist}"
version="$(sed -n 's/^version = "\(.*\)"/\1/p' rust/Cargo.toml | head -n1)"
app_id="io.github.NasirA1991.Gsp370Tray"

case "${1:-}" in
    -h|--help)
        echo "usage: $0 [output-directory]"
        exit 0
        ;;
esac

if [[ "$(uname -m)" != "x86_64" ]]; then
    echo "build.sh: the AppImage build currently supports x86_64 only" >&2
    exit 1
fi

mkdir -p "$out"

if [[ "${SKIP_BUILD:-0}" != "1" ]]; then
    command -v cargo >/dev/null || { echo "build.sh: cargo is required" >&2; exit 1; }
    cargo build --release --locked --manifest-path rust/Cargo.toml
fi

target_dir="${CARGO_TARGET_DIR:-$root/rust/target}"
binary="$target_dir/release/gsp370-tray"
if [[ ! -x "$binary" ]]; then
    echo "build.sh: release binary not found at $binary" >&2
    exit 1
fi

work="$(mktemp -d)"
trap 'rm -rf -- "$work"' EXIT
appdir="$work/AppDir"

install -Dm755 "$binary" "$appdir/usr/bin/gsp370-tray"
install -Dm755 packaging/appimage/AppRun "$appdir/AppRun"
install -Dm644 "packaging/$app_id.desktop" "$appdir/$app_id.desktop"
install -Dm644 "packaging/$app_id.desktop" "$appdir/usr/share/applications/$app_id.desktop"
install -Dm644 packaging/gsp370-tray.svg "$appdir/$app_id.svg"
install -Dm644 packaging/gsp370-tray.svg "$appdir/usr/share/icons/hicolor/scalable/apps/$app_id.svg"
cp packaging/gsp370-tray.svg "$appdir/.DirIcon"
# appimagetool 1.9.x looks for the legacy .appdata.xml filename when embedding
# AppStream metadata; the same file is .metainfo.xml in Flatpak and the repo.
install -Dm644 "packaging/$app_id.metainfo.xml" "$appdir/usr/share/metainfo/$app_id.appdata.xml"
install -Dm644 packaging/70-gsp370.rules "$appdir/usr/share/gsp370-tray/70-gsp370.rules"
install -Dm644 LICENSE "$appdir/usr/share/doc/gsp370-tray/LICENSE"
install -Dm644 rust/assets/NotoSans-OFL.txt "$appdir/usr/share/doc/gsp370-tray/NotoSans-OFL.txt"
install -Dm644 README.md "$appdir/usr/share/doc/gsp370-tray/README.md"
chmod -R a+rX "$appdir"

tool="${APPIMAGETOOL:-$work/appimagetool-1.9.1-x86_64.AppImage}"
if [[ -z "${APPIMAGETOOL:-}" ]]; then
    curl -fsSL --retry 2 \
        "https://github.com/AppImage/appimagetool/releases/download/1.9.1/appimagetool-x86_64.AppImage" \
        -o "$tool"
    printf '%s  %s\n' "ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0" "$tool" | sha256sum -c -
    chmod +x "$tool"
fi

runtime="${APPIMAGE_RUNTIME_FILE:-$work/appimage-runtime-20251108-x86_64}"
if [[ -z "${APPIMAGE_RUNTIME_FILE:-}" ]]; then
    curl -fsSL --retry 2 \
        "https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64" \
        -o "$runtime"
    printf '%s  %s\n' "2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d" "$runtime" | sha256sum -c -
fi

output="$out/gsp370-tray-${version}-x86_64.AppImage"
ARCH=x86_64 "$tool" --appimage-extract-and-run \
    --runtime-file "$runtime" "$appdir" "$output"
echo "built $output"
