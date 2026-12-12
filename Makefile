include make/common.mk
include make/run.mk
include make/quality.mk
include make/quality/doc.mk
include make/quality/coverage.mk
include make/release.mk
include make/version.mk

.DEFAULT_GOAL := help

.PHONY: help
help:
	@echo "Run: make ui (or run) | cli | mcp [ARGS='...']"
	@echo "Graphics workaround: make ui-software (Linux Mesa; unset WGPU_BACKEND)"
	@echo "Build: make build | release | package [TARGET=...]"
	@echo "Quality: make check | fmt | format | lint | test | ci"
	@echo "Documentation and version: make doc | version"
	@echo "Dependencies: make audit | deny | machete | outdated"
	@echo "Coverage: make coverage | coverage-summary | coverage-html"
