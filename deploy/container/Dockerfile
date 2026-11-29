FROM rust:1.100.0-bookworm AS build
WORKDIR /build
COPY Cargo.toml Cargo.lock ./
COPY apps ./apps
COPY crates ./crates
COPY examples ./examples
COPY tests ./tests
RUN --mount=type=secret,id=cargo-root-ca \
    if [ -s /run/secrets/cargo-root-ca ]; then \
        cat /etc/ssl/certs/ca-certificates.crt /run/secrets/cargo-root-ca > /tmp/sculk-build-ca.pem; \
        export CARGO_HTTP_CAINFO=/tmp/sculk-build-ca.pem; \
    fi \
    && cargo build -p sculk --release --locked --features web -j 2 \
    && rm -f /tmp/sculk-build-ca.pem

FROM debian:bookworm-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && install -d -o 1000 -g 1000 -m 0700 /var/lib/sculk
COPY --from=build /build/target/release/sculk /usr/local/bin/sculk
USER 1000:1000
WORKDIR /var/lib/sculk
ENTRYPOINT ["/usr/local/bin/sculk"]
CMD ["web"]
