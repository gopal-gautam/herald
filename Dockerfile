# syntax=docker/dockerfile:1

FROM rust:1-slim-bookworm AS builder
WORKDIR /src
# Cache dependencies separately from the application source.
COPY Cargo.toml Cargo.lock ./
RUN mkdir src && echo "fn main() {}" > src/main.rs && echo "" > src/lib.rs \
    && cargo build --release --locked 2>/dev/null || true
COPY . .
RUN touch src/main.rs src/lib.rs && cargo build --release --locked \
    && mkdir -p /data

FROM gcr.io/distroless/cc-debian12:nonroot
LABEL org.opencontainers.image.title="Herald" \
      org.opencontainers.image.description="A fast, self-hosted push notification server" \
      org.opencontainers.image.source="https://github.com/gopal-gautam/herald" \
      org.opencontainers.image.licenses="MIT"
COPY --from=builder /src/target/release/herald /usr/local/bin/herald
COPY --from=builder --chown=nonroot:nonroot /data /data
ENV HERALD_LISTEN=0.0.0.0:8080 \
    HERALD_DATABASE=/data/herald.db
VOLUME ["/data"]
EXPOSE 8080
ENTRYPOINT ["/usr/local/bin/herald"]
CMD ["serve"]
