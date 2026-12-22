FROM rust:1-bookworm AS builder
WORKDIR /app
COPY Cargo.toml Cargo.lock ./
COPY src ./src
COPY tests ./tests
RUN cargo build --release --locked

FROM debian:bookworm-slim
LABEL org.opencontainers.image.source="https://github.com/er-anubhav/diffzero"
LABEL org.opencontainers.image.description="Fast, incremental, local directory comparison — built in Rust."
LABEL org.opencontainers.image.licenses="MIT"
COPY --from=builder /app/target/release/diffzero /usr/local/bin/diffzero
ENTRYPOINT ["/usr/local/bin/diffzero"]
