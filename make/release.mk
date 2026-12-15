PYTHON ?= python3

.PHONY: release package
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
	TARGET="$$target" $(PYTHON) make/release/package.py; \
	echo "Created dist/interquota-$$target.tar.gz and its SHA-256 checksum"
