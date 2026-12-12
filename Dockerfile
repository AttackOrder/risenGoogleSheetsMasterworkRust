# One image with both programs: `risen-bot` (default) and `risen-backend`.
# Linux image: runs under Docker Desktop on Windows (WSL 2) and macOS (Intel or Apple Silicon),
# natively on Linux. It builds for the machine's own chip.

FROM rust:1-bookworm AS build
WORKDIR /src
COPY . .
RUN cargo build --release --locked -p risen-bot -p risen-backend

FROM debian:bookworm-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 risen
COPY --from=build /src/target/release/risen-bot /src/target/release/risen-backend /usr/local/bin/
WORKDIR /app
ENV RISEN_CONFIG=/app/config.toml
USER risen
EXPOSE 8080
CMD ["risen-bot"]
