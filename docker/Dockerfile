ARG RUST_IMAGE=rust:slim-trixie
ARG RUNTIME_IMAGE=gcr.io/distroless/cc-debian13:nonroot

FROM ${RUST_IMAGE} AS builder
WORKDIR /app
RUN apt-get update \
	&& apt-get install -y --no-install-recommends pkg-config libssl-dev ca-certificates \
	&& rm -rf /var/lib/apt/lists/*
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
RUN cargo build --release --locked -p interquota-mcp \
	&& mkdir -p /data \
	&& chown 65532:65532 /data

FROM ${RUNTIME_IMAGE}
COPY --from=builder /app/target/release/interquota-mcp /usr/local/bin/interquota-mcp
COPY --from=builder --chown=65532:65532 /data /data
ENV INTERQUOTA_MCP_BIND=0.0.0.0:8787 \
	INTERQUOTA_MCP_ALLOW_NON_LOOPBACK=1 \
	INTERQUOTA_HOME=/data
VOLUME ["/data"]
EXPOSE 8787
ENTRYPOINT ["/usr/local/bin/interquota-mcp", "--transport", "http"]
