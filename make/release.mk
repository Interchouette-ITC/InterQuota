PYTHON ?= python3

.PHONY: release package package-check version-check \
	package-installers package-rpm package-native

release:
	$(CARGO) build --release --workspace --locked

package:
	@set -eu; \
	target="$(TARGET)"; \
	if [ -z "$$target" ]; then \
		host="$$(rustc -vV)"; \
		target="$$(printf '%s\n' "$$host" | sed -n 's/^host: //p')"; \
	fi; \
	if [ -z "$$target" ]; then echo "Could not determine Rust host target" >&2; exit 1; fi; \
	$(CARGO) build --release --workspace --locked --target "$$target"; \
	TARGET="$$target" VERSION="$(VERSION)" $(PYTHON) make/release/package.py; \
	suffix=""; \
	case "$$target" in *windows*) suffix=".exe" ;; esac; \
	build_dir="$${CARGO_TARGET_DIR:-target}/$$target/release"; \
	for name in interquota interquota-mcp interquota-ui; do \
		test -f "$$build_dir/$$name$$suffix" || { echo "missing $$name$$suffix" >&2; exit 1; }; \
	done; \
	if [ -n "$(VERSION)" ]; then \
		archive="dist/interquota-v$(VERSION)-$$target.tar.gz"; \
	else \
		archive="dist/interquota-$$target.tar.gz"; \
	fi; \
	test -f "$$archive"; \
	test -f "$$archive.sha256"; \
	echo "Created $$archive and its SHA-256 checksum"

package-check:
	bash make/release/check-package-names.sh

package-installers:
	@set -eu; \
	formats="$(FORMATS)"; \
	if [ -z "$$formats" ]; then \
		case "$$(uname -s)" in \
			Linux*) formats="deb,appimage" ;; \
			Darwin*) formats="dmg" ;; \
			MINGW*|MSYS*|CYGWIN*|Windows_NT) formats="nsis,wix" ;; \
			*) echo "Set FORMATS=..." >&2; exit 1 ;; \
		esac; \
	fi; \
	$(CARGO) build --release --workspace --locked; \
	CSC_IDENTITY_AUTO_DISCOVERY=false \
		cargo packager --release -p interquota-ui --formats "$$formats" \
			--out-dir dist/installers; \
	echo "Installers written under dist/installers"

package-rpm:
	bash make/release/build-rpm.sh

package-native: package-installers package-rpm
