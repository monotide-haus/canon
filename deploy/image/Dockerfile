# The canon server image, ghcr.io/monotide-haus/canon-server:<version>: two static binaries (`canon-server`, and `canon`, which
# it runs for every operation), the web pages, git and the CA certificates, as the non-root user `canon` (uid 1000).
# It runs with a read-only root file system: it writes to /var/lib/canon (the one volume), to /tmp (small and short-lived,
# a tmpfs) and, when the settings name a backup folder, to that. `tini` is process 1, so a stop signal ends the server at once.
#
# Two ways in, one runtime:
#   release (the default): what publish.yml pushes. The binaries and the web pages are those build-native.yml built and its
#     manifest attests, staged at bin/<arch>/ and web.tar of the build context:
#     docker buildx build --platform linux/amd64,linux/arm64 -f deploy/image/Dockerfile <context>
#   source: compiled here from the repository, for deploy/compose (`target: source`, the repository root as the context):
#     docker build --target source -f deploy/image/Dockerfile .

# The toolchain of rust-toolchain.toml (bump it with `channel`), as a multi-arch index so it builds on either host.
FROM rust:1.100.0-alpine3.24@sha256:8d0e82abfdf9a38071e07cabc5afba4ddbe077631a80e4e742a760c38beadc33 AS build
RUN apk add --no-cache musl-dev make
WORKDIR /src
COPY . .
RUN cargo build --locked --release -p canon-server -p canon-cli --bin canon-server --bin canon

# The Bun of package.json's `packageManager`.
FROM oven/bun:1.5.0-alpine@sha256:7e147893b5d516a55e86dddb9e2613c9ff255533f43d88ae870f5fc86e897645 AS web
WORKDIR /src
COPY . .
RUN bun install --frozen-lockfile && bun run --cwd packages/dashboard build

FROM alpine:3.25@sha256:deacde40308b959536d03736c06b3d40e090189155a25fe244ec5c606cf9dc2e AS runtime
RUN apk add --no-cache git ca-certificates tini \
    && adduser -D -u 1000 canon \
    && install -d -o canon -g canon -m 0750 /var/lib/canon /var/backup/canon
ARG VERSION=unreleased
ARG REVISION=unknown
LABEL org.opencontainers.image.title="canon-server" \
      org.opencontainers.image.description="The canon server: it keeps the canon records of the repositories it serves and answers canon's operations over HTTP" \
      org.opencontainers.image.source="https://github.com/monotide-haus/canon" \
      org.opencontainers.image.version="${VERSION}" \
      org.opencontainers.image.revision="${REVISION}"
USER canon
ENTRYPOINT ["/sbin/tini", "--", "/usr/local/bin/canon-server"]
CMD ["serve", "--config", "/etc/canon/canon-server.yaml", "--listen", "0.0.0.0:8080"]

FROM runtime AS source
COPY --from=build /src/target/release/canon-server /src/target/release/canon /usr/local/bin/
COPY --from=web /src/packages/dashboard/dist-web /usr/share/canon/web
# Both binaries are of one build: the build stops when the server was compiled with another list of operations than canon has.
RUN ["canon-server", "check"]

FROM runtime AS release
ARG TARGETARCH
COPY --chmod=0755 bin/${TARGETARCH}/canon-server bin/${TARGETARCH}/canon /usr/local/bin/
ADD web.tar /usr/share/canon/web/
RUN ["canon-server", "check"]
