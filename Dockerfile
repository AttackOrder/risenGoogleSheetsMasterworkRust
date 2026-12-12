# One image with both programs: `risen-bot` (default) and `risen-backend`.
# Linux image: runs under Docker Desktop on Windows (WSL 2) and macOS (Intel or Apple Silicon),
# natively on Linux. It builds for the machine's own chip.

FROM rust:1-bookworm AS build
WORKDIR /src
COPY . .
RUN cargo build --release --locked -p risen-bot -p risen-backend

FROM debian:bookworm-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates python3 python3-venv python3-tk chromium chromium-driver xvfb xauth \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --create-home --uid 10001 risen
COPY serverBackend/requirements.txt /tmp/requirements.txt
RUN python3 -m venv /opt/venv \
    && /opt/venv/bin/pip install --no-cache-dir -r /tmp/requirements.txt \
    && rm -f /tmp/requirements.txt \
    && chown -R risen:risen /opt/venv
COPY --from=build /src/target/release/risen-bot /src/target/release/risen-backend /usr/local/bin/
COPY serverBackend/scraper/scrape_account.py /usr/local/share/risen/scrape_account.py
WORKDIR /app
ENV RISEN_CONFIG=/app/config.toml \
    PYTHON_BIN=/opt/venv/bin/python \
    SCRAPER_SCRIPT=/usr/local/share/risen/scrape_account.py \
    CHROME_BINARY=/usr/bin/chromium
USER risen
EXPOSE 8080
CMD ["risen-bot"]
