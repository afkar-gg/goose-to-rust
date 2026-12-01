# goose-to-rust

Rust rewrite of `dcbot` (Goose Discord bot) with SQLite persistence, Docker packaging, and 1:1 BYOK AES-256-GCM compatibility.

## Local Setup

1. Copy `.env.example` to `.env` and fill in `DISCORD_TOKEN` (and optional provider keys).
   - You can also place a `config.json` in the working directory; keys in `config.json` override `.env` / environment variables, matching `dcbot`.
2. (Optional) Import existing `dcbot/data/*.json` into SQLite:

```bash
cargo run -- --import-json ../dcbot/data
```

3. Run the service:

```bash
cargo run
```

## Docker Deployment

```bash
cp .env.example .env
# Edit .env (set GROQ_KEY_QUEUE_BASE_URL=http://host.docker.internal:3006 if scapi runs on the host)
docker compose up -d --build
```

Data is persisted in `./data/goose.db` (mounted to `/app/data`). The container exposes `/health` on port `8080`.

## Development Checks

```bash
cargo test
cargo clippy --all-targets -- -D warnings
```
