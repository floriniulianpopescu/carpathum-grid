# syntax=docker/dockerfile:1.7
# Static musl binary in a tiny Alpine image (~20 MB). Build in CI, not on the VPS:
# compiling needs several GB of RAM.
FROM rust:1.95-alpine AS build
RUN apk add --no-cache musl-dev
WORKDIR /src
COPY . .
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    cargo build --release --locked -p server \
 && cp target/release/carpathum-server /carpathum-server

FROM alpine:3.22
LABEL org.opencontainers.image.source="https://github.com/floriniulianpopescu/carpathum-grid" \
      org.opencontainers.image.description="Carpathum Grid API server" \
      org.opencontainers.image.licenses="EUPL-1.2"
RUN apk add --no-cache ca-certificates tzdata wget \
 && adduser -D -H -u 10001 carpathum
COPY --from=build /carpathum-server /usr/local/bin/carpathum-server
USER carpathum
ENV BIND=0.0.0.0:8080 LOG_FORMAT=json
EXPOSE 8080
HEALTHCHECK --interval=30s --timeout=3s --start-period=20s CMD wget -qO- http://127.0.0.1:8080/health || exit 1
ENTRYPOINT ["carpathum-server"]
CMD ["serve"]
