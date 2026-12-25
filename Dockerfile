# syntax=docker/dockerfile:1.7
#
# tektomancer-server + tektomancer CLI. Two variants from one file:
#   docker build -t tektomancer:local .                           # placeholder library only
#   docker build -t tektomancer:local-ai \
#       --build-context artlib=/abs/path/to/out/art-gen/lib .     # AI library stacked on top
# The AI library is never required and the published image does not carry it.

# Fallback for the optional named context: an empty tree, replaced by
# `--build-context artlib=<dir>` when given.
FROM scratch AS artlib

# Pinned image and toolchain: rust-toolchain.toml says "stable", which would
# otherwise move under a pinned image.
FROM rust:1.98.1-bookworm AS build
ENV RUSTUP_TOOLCHAIN=1.98.1
WORKDIR /src
COPY . .
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    cargo build --release --locked -p tektomancer-cli -p tektomancer-server \
    && install -D target/release/tektomancer target/release/tektomancer-server -t /out/bin

FROM debian:bookworm-slim@sha256:7c7b2c966bc9ee8cedfeef67e0e279108992c77681fa595db4a9d65c06ccc587
ARG VERSION=dev
ARG REVISION=unknown
LABEL org.opencontainers.image.source="https://github.com/DiceMasterIO/tektomancer" \
      org.opencontainers.image.version="${VERSION}" \
      org.opencontainers.image.revision="${REVISION}" \
      org.opencontainers.image.licenses="Apache-2.0" \
      org.opencontainers.image.title="tektomancer"
RUN groupadd --gid 10001 tektomancer && useradd --uid 10001 --gid 10001 --create-home tektomancer
COPY --from=build /out/bin/tektomancer /out/bin/tektomancer-server /usr/local/bin/
COPY tools/docker-entrypoint.sh /usr/local/bin/tektomancer-entrypoint
COPY assets/tactical/placeholder /opt/tektomancer/library/placeholder
COPY --from=artlib / /opt/tektomancer/library/ai
WORKDIR /opt/tektomancer
VOLUME ["/worlds"]
EXPOSE 8787
USER tektomancer
HEALTHCHECK --interval=15s --timeout=5s --start-period=30s --retries=3 \
    CMD ["tektomancer-server", "--probe"]
ENTRYPOINT ["tektomancer-entrypoint"]
