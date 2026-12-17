.PHONY: check fmt format lint test ci
check:
	$(CARGO) check --workspace --all-targets --locked

fmt:
	$(CARGO) fmt --all -- --check

format:
	$(CARGO) fmt --all

lint: fmt
	$(CARGO) clippy --workspace --all-targets --locked -- $(CLIPPY_FLAGS)

test:
	$(CARGO) test --workspace --locked

ci: check lint test smoke package-check

.PHONY: audit deny machete outdated
audit:
	$(CARGO) audit

deny:
	$(CARGO) deny check

machete:
	$(CARGO) machete

outdated:
	$(CARGO) outdated --workspace
