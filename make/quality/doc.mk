.PHONY: doc
doc:
	RUSTDOCFLAGS='-D warnings' $(CARGO) doc --workspace --no-deps --locked
	@mkdir -p docs/api-rust
	@cp -a "$${CARGO_TARGET_DIR:-target}/doc/." docs/api-rust/
	@printf '%s\n' '<!DOCTYPE html>' '<html lang="en"><head><meta charset="utf-8">' '<meta http-equiv="refresh" content="0; url=interquota_core/index.html">' '<title>InterQuota Rust API documentation</title></head>' '<body><a href="interquota_core/index.html">InterQuota Rust API documentation</a></body></html>' > docs/api-rust/index.html
	@touch docs/api-rust/.nojekyll
