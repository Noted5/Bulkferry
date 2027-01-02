# Bulkferry Server for amd64 and arm64. Build it from the main folder of the repository:
#   docker build -f docker/Dockerfile -t bulkferry-server .
FROM --platform=$BUILDPLATFORM tonistiigi/xx:1.9.0 AS xx

FROM --platform=$BUILDPLATFORM node:24-alpine AS web
WORKDIR /src/web
COPY web/package.json web/package-lock.json ./
COPY web/packages/ui/package.json packages/ui/
COPY web/apps/server/package.json apps/server/
COPY web/apps/linux/package.json apps/linux/
RUN npm ci --no-audit --no-fund
COPY assets/sounds /src/assets/sounds
COPY web ./
RUN npm run build

FROM --platform=$BUILDPLATFORM rust:1.101-alpine AS build
COPY --from=xx / /
RUN apk add --no-cache clang lld
ARG TARGETPLATFORM
RUN xx-apk add --no-cache gcc musl-dev
WORKDIR /src
# The compiler has the same version as everywhere else, whatever the image above contains.
COPY rust-toolchain.toml .
RUN rustup toolchain install
COPY . .
# The website becomes part of the program.
COPY --from=web /src/web/apps/server/dist web/apps/server/dist
# The caches make the next build faster. Each platform has its own, because both are built at the same time.
RUN --mount=type=cache,target=/usr/local/cargo/registry,id=bulkferry-registry-$TARGETPLATFORM \
    --mount=type=cache,target=/target,id=bulkferry-$TARGETPLATFORM \
    xx-cargo build --release --locked -p bf-server --target-dir /target \
    && cp "/target/$(xx-cargo --print-target-triple)/release/bulkferry-server" /bulkferry-server \
    && xx-verify --static /bulkferry-server
# Writable for any user, because PUID and PGID can be changed. New Docker volumes take this over.
RUN mkdir -p /volumes/data /volumes/files /volumes/scanner /volumes/storage/2 /volumes/storage/3 /volumes/storage/4 \
    && chmod 777 /volumes/data /volumes/files /volumes/scanner /volumes/storage/*

# So that the server can check who it talks to, for example when it sends messages to Discord.
RUN apk add --no-cache ca-certificates-bundle

FROM scratch
COPY --from=build /etc/ssl/certs/ca-certificates.crt /etc/ssl/certs/ca-certificates.crt
COPY --from=build /bulkferry-server /bulkferry-server
COPY --from=build /volumes/ /
COPY LICENSE THIRD_PARTY_LICENSES.txt /
USER 1000:1000
WORKDIR /data
VOLUME ["/data", "/files"]
EXPOSE 8080
HEALTHCHECK --interval=30s --timeout=5s --start-period=10s CMD ["/bulkferry-server", "health"]
ENTRYPOINT ["/bulkferry-server"]
