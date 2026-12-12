.PHONY: version
version:
	@version=$$($(CARGO) pkgid -p interquota-core --locked --offline) || exit $$?; \
	printf '%s\n' "$$version" | sed 's/.*[#@]//'
