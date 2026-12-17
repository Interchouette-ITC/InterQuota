.PHONY: smoke
smoke:
	$(CARGO) build --locked -p interquota-mcp -p interquota-cli
	bash make/smoke/stdio.sh
	bash make/smoke/http-unauthorized.sh
