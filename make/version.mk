.PHONY: version version-check
version:
	@version=$$($(CARGO) pkgid -p interquota-core --locked --offline) || exit $$?; \
	printf '%s\n' "$$version" | sed 's/.*[#@]//'

version-check:
	@set -eu; \
	tag="$(TAG)"; \
	if [ -z "$$tag" ]; then echo "usage: make version-check TAG=vX.Y.Z" >&2; exit 1; fi; \
	case "$$tag" in \
		v[0-9]*.[0-9]*.[0-9]*) ;; \
		*) echo "TAG must be vMAJOR.MINOR.PATCH, got $$tag" >&2; exit 1 ;; \
	esac; \
	want="$${tag#v}"; \
	have="$$($(MAKE) -s version)"; \
	if [ "$$have" != "$$want" ]; then \
		echo "workspace version $$have does not match tag $$tag" >&2; \
		exit 1; \
	fi; \
	echo "version-check ok: $$tag == $$have"
