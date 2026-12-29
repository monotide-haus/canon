# The canon server image, ghcr.io/monotide-haus/canon-server:<version>: two static binaries (`canon-server`, and `canon`, which
# it runs for every operation), the web pages, git with git-lfs, the CA certificates and DuckDB, as the non-root user `canon`
# (uid 1000). DuckDB runs only when the settings have `archive`.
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
FROM rust:1.101.0-alpine3.24@sha256:2f9eeb0e956710d5c1b119d41ce874662fbfa2e53cf9dd05b8e78584c16ab013 AS build
RUN apk add --no-cache musl-dev make
WORKDIR /src
COPY . .
RUN cargo build --locked --release -p canon-server -p canon-cli --bin canon-server --bin canon

# The Bun of package.json's `packageManager`.
FROM oven/bun:1.5.0-alpine@sha256:7e147893b5d516a55e86dddb9e2613c9ff255533f43d88ae870f5fc86e897645 AS web
WORKDIR /src
COPY . .
RUN bun install --frozen-lockfile && bun run --cwd packages/dashboard build

# DuckDB and the three extensions of its release that reach the lake, each by its hash. The server loads them from here and never
# downloads one. A new version of DuckDB may write another format of DuckLake: read docs/remote/080-archive.md before you change it.
FROM --platform=$BUILDPLATFORM alpine:3.25@sha256:deacde40308b959536d03736c06b3d40e090189155a25fe244ec5c606cf9dc2e AS duckdb
ARG TARGETARCH
ARG DUCKDB=2.0.1
WORKDIR /duckdb
RUN case "$TARGETARCH" in \
      amd64) sums="a4b71ca703c143b1ee198a1d2d4c49778fc6660157098782acb94973a3ebcea1 46e157994a81bd9a7cc92585abeccb3dd6768a89641f99ea8b0dd88ab6c12449 c59532e3fd564e68159bad46e2b4e2c26d05e25933eab5d954db67d2d7b55a0d 4f7bf8659f37280075450a7ed0bf4bf59728854ef1023bc67024625856aad4b8" ;; \
      arm64) sums="70b9c629688ba8a76e15021b4b9e2ee5687e04d835d2d2f14367ea698bcca913 d8b217e2ec8cf3768ae98e478841cce62fb6d07d27e6e57105e7c71bad5c7195 3023ad1d8f3fd5e323146aa4581d010d57ef3388fea3d9e2d32d356edd062d2b 8df84563e689276d97a90f558c806b9671663177a0f9c510945ac09d8b727621" ;; \
      *) echo "no DuckDB for $TARGETARCH" >&2; exit 1 ;; \
    esac; set -eu; set -- $sums; \
    fetch() { wget -q -O "$1" "$2"; echo "$3  $1" | sha256sum -c -; }; \
    fetch cli.tar.gz "https://github.com/duckdb/duckdb/releases/download/v$DUCKDB/duckdb-cli-linux-$TARGETARCH-musl.tar.gz" "$1"; \
    tar xzf cli.tar.gz duckdb; rm cli.tar.gz; shift; \
    for name in ducklake postgres_scanner httpfs; do \
      fetch "$name.duckdb_extension.gz" "https://extensions.duckdb.org/v$DUCKDB/linux_${TARGETARCH}_musl/$name.duckdb_extension.gz" "$1"; \
      gunzip "$name.duckdb_extension.gz"; shift; \
    done; \
    chmod 0755 duckdb; chmod 0644 *.duckdb_extension

FROM alpine:3.25@sha256:deacde40308b959536d03736c06b3d40e090189155a25fe244ec5c606cf9dc2e AS runtime
RUN apk add --no-cache git git-lfs ca-certificates tini libstdc++ \
    && adduser -D -u 1000 canon \
    && install -d -o canon -g canon -m 0750 /var/lib/canon /var/backup/canon
COPY --from=duckdb /duckdb /usr/lib/canon/duckdb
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
