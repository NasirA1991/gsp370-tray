CARGO ?= cargo
MANIFEST ?= rust/Cargo.toml
BINARY ?= rust/target/release/gsp370-tray

.PHONY: all build test e2e widget-test fmt clippy check validate appimage flatpak

all: build

build:
	$(CARGO) build --release --locked --manifest-path $(MANIFEST)

test:
	$(CARGO) test --locked --manifest-path $(MANIFEST)

e2e: build
	python3 tests/e2e_pty.py $(BINARY)

fmt:
	$(CARGO) fmt --all --manifest-path $(MANIFEST)

clippy:
	$(CARGO) clippy --locked --all-targets --manifest-path $(MANIFEST) -- -D warnings

widget-test:
	python3 tests/widget_status.py

check: fmt clippy test e2e widget-test

validate:
	python3 scripts/generate-cargo-sources.py --check
	appstreamcli validate --no-net packaging/io.github.NasirA1991.Gsp370Tray.metainfo.xml
	desktop-file-validate packaging/gsp370-tray.desktop
	desktop-file-validate packaging/io.github.NasirA1991.Gsp370Tray.desktop

appimage:
	./packaging/appimage/build.sh dist

flatpak:
	./packaging/flatpak/build.sh dist
