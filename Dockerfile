FROM node:24-bookworm-slim AS site
WORKDIR /build
ENV ASTRO_TELEMETRY_DISABLED=1
RUN apt-get update && apt-get install -y --no-install-recommends fonts-dejavu-core && apt-get clean
COPY web/package*.json ./
RUN npm ci --no-audit --no-fund
COPY web/ ./
ARG SITE_URL=http://localhost:8080
RUN npm run build

FROM rust:1.101-bookworm AS api
WORKDIR /build
COPY Cargo.toml Cargo.lock ./
COPY src/ src/
COPY migrations/ migrations/
RUN cargo build --locked --release

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates curl && apt-get clean
WORKDIR /srv
COPY --from=api /build/target/release/refercent /usr/local/bin/
COPY --from=site /build/dist web/dist
USER 65532:65532
EXPOSE 8080
HEALTHCHECK --start-period=90s --interval=30s --timeout=5s CMD curl -fsS http://127.0.0.1:8080/health || exit 1
ENTRYPOINT ["refercent"]
