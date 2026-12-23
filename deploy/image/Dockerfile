# The canon server image, ghcr.io/monotide-haus/canon-server:<version>: one static binary (musl), git (which `check` and
# `backup` run) and the CA certificates, as the non-root user `canon` (uid 1000, the user the chart runs it as).
# The subcommands are `serve`, `prepare`, `check`, `sweep` and `backup`, each with `--config <file>`.
#
# Two ways in, one runtime:
#   release (the default): what publish.yml pushes. The binary is the one build-native.yml built and its manifest attests,
#     staged at bin/<arch>/canon-server of the build context: docker buildx build --platform linux/amd64,linux/arm64 -f deploy/image/Dockerfile <context>
#   source: compiled here from the repository, for deploy/compose (`target: source`, the repository root as the context):
#     docker build --target source -f deploy/image/Dockerfile .

# The toolchain of rust-toolchain.toml (bump it with `channel`), as a multi-arch index so it builds on either host.
FROM rust:1.100.0-alpine3.24@sha256:8d0e82abfdf9a38071e07cabc5afba4ddbe077631a80e4e742a760c38beadc33 AS build
RUN apk add --no-cache musl-dev
WORKDIR /src
COPY . .
RUN cargo build --locked --release -p canon-server --bin canon-server

FROM alpine:3.25@sha256:deacde40308b959536d03736c06b3d40e090189155a25fe244ec5c606cf9dc2e AS runtime
RUN apk add --no-cache git ca-certificates && adduser -D -u 1000 canon
ARG VERSION=unreleased
ARG REVISION=unknown
LABEL org.opencontainers.image.title="canon-server" \
      org.opencontainers.image.description="The canon server of remote mode: Forgejo tokens narrowed to one records repository" \
      org.opencontainers.image.source="https://github.com/monotide-haus/canon" \
      org.opencontainers.image.version="${VERSION}" \
      org.opencontainers.image.revision="${REVISION}"
USER canon
ENTRYPOINT ["/usr/local/bin/canon-server"]
CMD ["serve", "--config", "/etc/canon/canon-server.yaml", "--listen", "0.0.0.0:8080"]

FROM runtime AS source
COPY --from=build /src/target/release/canon-server /usr/local/bin/canon-server

FROM runtime AS release
ARG TARGETARCH
COPY --chmod=0755 bin/${TARGETARCH}/canon-server /usr/local/bin/canon-server
