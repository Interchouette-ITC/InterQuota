.PHONY: coverage coverage-summary coverage-html
coverage:
	mkdir -p coverage
	$(CARGO) llvm-cov -p interquota-core --locked --lcov --output-path coverage/lcov.info

coverage-summary:
	$(CARGO) llvm-cov -p interquota-core --locked --summary-only

coverage-html:
	mkdir -p coverage
	$(CARGO) llvm-cov -p interquota-core --locked --html --output-dir coverage
