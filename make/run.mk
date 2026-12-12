.PHONY: run ui ui-software cli mcp build
run: ui

ui:
	$(CARGO) run --locked -p interquota-ui -- $(ARGS)

ui-software:
	INTERQUOTA_UI_NATIVE_GPU=0 $(CARGO) run --locked -p interquota-ui -- $(ARGS)

cli:
	$(CARGO) run --locked -p interquota-cli -- $(ARGS)

mcp:
	$(CARGO) run --locked -p interquota-mcp -- $(ARGS)

build:
	$(CARGO) build --workspace --locked
