include make/common.mk
include make/run.mk
include make/quality.mk
include make/quality/doc.mk
include make/quality/coverage.mk
include make/smoke.mk
include make/release.mk
include make/version.mk
include make/docker.mk

.DEFAULT_GOAL := help

.PHONY: help
help:
	@echo "Run: make ui (or run) | cli | mcp [ARGS='...']"
	@echo "Graphics workaround: make ui-software (Linux Mesa; unset WGPU_BACKEND)"
	@echo "Build: make build | release | package [TARGET=...] [VERSION=...]"
	@echo "Native: make package-installers [FORMATS=...] | package-rpm | package-native"
	@echo "Docker: make docker-build-dev | docker-build-release"
	@echo "Quality: make check | fmt | format | lint | test | smoke | package-check | ci"
	@echo "Documentation and version: make doc | version | version-check TAG=vX.Y.Z"
	@echo "Dependencies: make audit | deny | machete | outdated"
	@echo "Coverage: make coverage | coverage-summary | coverage-html"
	@echo "Docs: docs/README.md | docs/desktop.md | docs/cli.md | docs/mcp.md | docs/RELEASING.md"
