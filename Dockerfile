FROM node:24-bookworm-slim AS frontend
WORKDIR /app
COPY package.json package-lock.json ./
RUN npm ci
COPY vite.config.ts tsconfig.json ./
COPY resources ./resources
COPY public ./public
RUN npm run build

FROM rust:1.100-bookworm AS backend
WORKDIR /app
COPY Cargo.toml Cargo.lock build.rs ./
COPY src ./src
COPY database ./database
RUN cargo build --release --locked

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 --create-home app
WORKDIR /app
COPY --from=backend /app/target/release/registros_camaras2 /usr/local/bin/registros_camaras2
COPY --chmod=755 docker-entrypoint.sh /usr/local/bin/consignas-entrypoint
COPY --from=frontend /app/public ./public
COPY resources/views ./resources/views
RUN mkdir -p storage/app/private storage/app/public storage/framework storage/logs \
    && chown -R app:app storage
USER app
ENV APP_ENV=production APP_DEBUG=false APP_BASE_PATH=/app LOG_CHANNEL=stderr \
    SERVER_HOST=0.0.0.0 SERVER_PORT=8000
EXPOSE 8000
ENTRYPOINT ["consignas-entrypoint"]
CMD ["start"]
