# Goose-to-Rust Rewrite Roadmap

Target repo: `git@github.com:afkar-gg/goose-to-rust.git`
Reference Node.js codebase: `dcbot` (~23k LOC CommonJS, `discord.js` + `@napi-rs/canvas` + `chart.js`)

## Locked-In Architectural Decisions

| Area | Choice | Notes |
|---|---|---|
| **Discord** | `serenity` (0.12) + `tokio` | Supports slash commands, context menus, components, `UserInstall` / `PrivateChannel` contexts, and running `DISCORD_TOKEN` + `ADMIN_BOT_TOKEN` in one runtime. |
| **Database** | SQLite via `sqlx` | Embedded SQL migrations (`migrations/0001_initial.sql`) + WAL mode + `--import-json <DIR>` one-time migration from `dcbot/data/*.json`. |
| **HTTP & AI** | `reqwest` + `serde_json` | Unified async client for Groq, HuggingFace, Gemini, Serper web search, WEAO, and key-queue pollers. |
| **BYOK Crypto** | `aes-gcm` + `sha2` + `hex` | 1:1 compatible with `dcbot` (`enc:<iv_hex>:<tag_hex>:<ciphertext_hex>`, `SHA-256(BYOK_ENCRYPTION_KEY)`, 12-byte IV). |
| **Charts** | `plotters` (PNG bitmap) | Replaces `@napi-rs/canvas` + `chart.js` for the 960x440 flat bar chart. |
| **Ops & Packaging** | Multi-stage `Dockerfile` + `docker-compose.yml` + `tracing` + `axum` | Structured logs, `GET /health`, internal key intake endpoint (replacing TTY stdin watcher), and `SIGINT`/`SIGTERM` graceful shutdown. |
| **`!update` command** | Kept (dev-only) | Runs configurable `UPDATE_HOOK_CMD` shell/deploy hook instead of JS `require.cache` purging. |

---

## Phase 1: Foundation, Config, Crypto, SQLite, Docker (Completed)

Implemented and verified at commit `370dd59`:
- `Cargo.toml`, `.gitignore`, `.env.example`, `README.md`, `Dockerfile`, `docker-compose.yml`
- `prompts/ai_system_prompt.json` and `prompts/raw_system_prompt.json` (copied from `dcbot/src/ai/prompts/`)
- `src/config.rs`: `config.json` overrides `.env`/env vars, preserves legacy `BYESU_*` and `GROQ_KEY_QUEUE_*` -> `HF_KEY_QUEUE_*` fallbacks, separates `validate_for_bot()` from `load()`
- `src/crypto.rs`: `encrypt_secret`, `decrypt_secret`, `mask_api_key` verified against a Node-generated AES-256-GCM golden ciphertext
- `migrations/0001_initial.sql`, `src/db/mod.rs`, `src/db/import_json.rs`: SQLite tables (`global_settings`, `guilds`, `provider_keys`, `ai_blacklist`, `creator_whitelist`, `user_memory`, `graph_stats`, `welcomed_guilds`) + idempotent `--import-json` CLI
- `src/http_api.rs` & `src/main.rs`: `GET /health` endpoint + graceful shutdown

Checks passed: `cargo test` (7/7), `cargo clippy --all-targets -- -D warnings` (0 warnings), scratch `--import-json` against real `dcbot/data/`.

---

## Phase 2: Pure Logic, Guards, and Chart Renderer

**Goal:** Port stateless domain logic, input/output guards, and PNG chart rendering before touching network or Discord APIs.

### Files to Create
- `src/ai/guards.rs`:
  - Output sanitizer (port `dcbot/src/ai/outputSanitizer.js` + `sanitizedFallback.js`)
  - Locale guard (port `dcbot/src/ai/localeGuard.js`)
  - Trigger detector (port `dcbot/src/ai/triggerDetector.js` + `autorespond.js`)
- `src/utils/mod.rs`:
  - `time.rs` (`dcbot/src/utils/time.js`, timezone `BOT_TIMEZONE` / `BOT_TIME_LOCALE`)
  - `retry_after.rs` (`dcbot/src/utils/retryAfter.js`, `retry.js`)
  - `sanitize.rs` (`dcbot/src/utils/sanitize.js`, `text.js`, `url.js`)
  - `permissions.rs` (`dcbot/src/utils/permissions.js`, `creatorBypass.js`, `cooldown.js`, `providerOrder.js`)
- `src/services/graph.rs`:
  - Port `dcbot/src/utils/graphRenderer.js` + `dcbot/src/services/graphStatsService.js`
  - Render 960x440 flat bar chart PNG using `plotters` (`joins`: `#4c8dff`, `replies`: `#7c5cff`)

### Verification
- Port unit test cases from `dcbot/test/` (`outputGuard.test.js`, `triggerDetectorDm.test.js`, `sanitize.test.js`, `timeRequest.test.js`, `utils/*.test.js`).
- Add a test asserting `render_bar_chart` returns valid PNG bytes (`\x89PNG` header, non-empty).
- Run `cargo test` and `cargo clippy --all-targets -- -D warnings`.

---

## Phase 3: External HTTP Services & Inference Subsystem

**Goal:** Port all external API integrations and provider routing with mocked HTTP tests.

### Files to Create
- `src/services/providers.rs`:
  - Port `inferenceProviderSubsystem.js`, `aiInferenceHelper.js`, `groqService.js`, `huggingfaceService.js`, `geminiTunnelService.js`, `domainFallbackService.js`
  - Provider ordering (`gemini`, `groq`, `huggingface`), model fallback lists, `429 Retry-After` cooldowns, and guild BYOK decryption via `crypto::decrypt_secret`
- `src/services/key_queue.rs`:
  - Background `tokio::spawn` pollers for `GROQ_KEY_QUEUE_BASE_URL` and `HF_KEY_QUEUE_BASE_URL` (`groqKeyQueueService.js`, `hfKeyQueueService.js`), persisting keys into SQLite `provider_keys`
- `src/services/web_search.rs`:
  - Port `dcbot/src/utils/webSearch.js` (Serper API search + fetched page extraction)
- `src/services/weao.rs`:
  - Port `dcbot/src/services/weaoService.js` (WEAO API client + executor matching)
- `src/services/media.rs`:
  - Port `dcbot/src/ai/attachmentContext.js`, `mediaDescriber.js`, `geminiMediaService.js` (text attachments + image OCR/vision with size/timeout caps)
- `src/services/translate.rs`:
  - Port `dcbot/src/services/translateService.js` and `summarizeService.js`

### Verification
- Add mocked HTTP tests (`wiremock` or local `axum` test server) covering `429 Retry-After`, provider failover, BYOK key override, Serper parsing, and key-queue ingestion.
- Run `cargo test` and `cargo clippy --all-targets -- -D warnings`.

---

## Phase 4: AI Pipeline & Skills

**Goal:** Decompose `dcbot/src/ai/createAiChatHandler.js` (3,620 LOC) into explicit, borrow-checker-friendly stages.

### Files to Create
- `src/ai/reply_tracker.rs`:
  - Bounded TTL reply-chain tracker (`AI_REPLY_TRACKER_MAX_IDS`, `AI_REPLY_TRACKER_TTL_MS`), reply-chain depth limit (`AI_REPLY_CHAIN_MAX_DEPTH`), and per-minute rate limits (`AI_RATE_LIMIT_PER_MINUTE`, `AI_RATE_LIMIT_PING_ONLY_PER_MINUTE`)
- `src/ai/member_facts.rs`:
  - Port `dcbot/src/ai/memberFacts.js` with TTL cache (`AI_MEMBER_FACTS_CACHE_TTL_MS`)
- `src/ai/skills.rs`:
  - Port `skillRegistry.js`, `skillRunner.js`, `discordContextSkill.js`, `memorySkill.js` (backed by SQLite `user_memory`), `webSearchSkill.js`, `weaoSkill.js`
- `src/ai/pipeline.rs`:
  - Explicit pipeline stages:
    1. Trigger & ignore/blacklist/server-limit gate
    2. Rate limit & reply-chain resolution
    3. Context + attachment + member-facts gathering
    4. Skill execution (`memory`, `webSearch`, `weao`, `discordContext`)
    5. Prompt assembly (`prompts/ai_system_prompt.json` / `raw_system_prompt.json` + guild `knowledgeLines`)
    6. Inference call with timeout (`AI_CALL_TIMEOUT_MS`) + fallback (`AI_FALLBACK_REPLY_TEXT`)
    7. Output sanitizer + locale guard + `graph_stats` & `aiServerLimits` persistence

### Verification
- Integration tests covering trigger gating, rate limits, blacklist expiry, memory skill persistence in SQLite, output sanitization, and fallback replies.
- Run `cargo test` and `cargo clippy --all-targets -- -D warnings`.

---

## Phase 5: Discord Clients, Commands, and Internal HTTP API

**Goal:** Wire `serenity` clients, commands, subsystems, and ops endpoints; remove temporary `#[allow(dead_code)]` attributes added in Phase 1.

### Files to Create / Update
- `src/discord/registry.rs`:
  - Port `dcbot/src/discord/slashRegistry.js` (all slash commands, context menus like Translate, `UserInstall` + `PrivateChannel` contexts)
- `src/discord/mod.rs` & `src/discord/ready.rs`:
  - Main `serenity` client (`DISCORD_TOKEN`), intents, rotating custom status, guild join welcome notice, scheduled daily log flush (`DAILY_LOG_SEND_TIME`)
- `src/discord/admin_bot.rs`:
  - Port `dcbot/src/discord/adminBot.js` (`ADMIN_BOT_TOKEN`), enforcing `creator_whitelist`
- `src/discord/messages.rs`:
  - Port `dcbot/src/discord/messageCreateHandler.js` (prefix lookup, honeypot enforcement, auto-respond, prefix commands, AI chat trigger dispatch)
- `src/discord/interactions.rs`:
  - Port `dcbot/src/discord/interactionCreateHandler.js` (slash commands, context menus, buttons/modals, routing & server inventory panels)
- `src/discord/commands/`:
  - `ai.rs` (`/ai`, `/knowledge`, `/aisettings`, server limits)
  - `moderation.rs` (slash + prefix moderation, honeypot, temp bans)
  - `subsystems.rs` (`mentionReviewSubsystem.js`, `sayDraftSubsystem.js`)
  - `utility.rs` (`/ping`, `/help`, `/guide`, `/version`, `/graph`, `/search`, `/translate`, `/byok`, `/terms`)
  - `admin.rs` (dev-only commands including `!update` executing `UPDATE_HOOK_CMD`, blacklist/whitelist, routing panel, provider keys)
- `src/services/logs.rs`:
  - Port `dcbot/src/services/logService.js` (global AI / mod / error Discord channel dispatch)
- `src/http_api.rs`:
  - Add authenticated `POST /internal/keys` endpoint (protected by bearer token) to ingest `gsk_` / HF keys without needing TTY stdin in Docker

### Verification
- Remove Phase 1 `#[allow(dead_code)]` annotations and confirm zero warnings with `cargo clippy --all-targets -- -D warnings`.
- Run full `cargo test`.

---

## Phase 6: Staging Cutover & Docker Verification

**Goal:** Verify container build, migrate real `dcbot` state, and validate live Discord behavior before retiring Node.

### Checklist
1. Build and start with Docker:
   - `cp .env.example .env` and configure `DISCORD_TOKEN`, `BYOK_ENCRYPTION_KEY`, and provider keys.
   - `docker compose build` and verify `GET http://127.0.0.1:8080/health` returns `200 OK`.
2. Migrate production JSON state:
   - `cargo run -- --import-json /path/to/dcbot/data` (or run inside container against mounted `./data`).
3. Live smoke tests against `TEST_GUILD_ID` / `TEST_CHANNEL_ID`:
   - Slash commands (`/ai`, `/search`, `/graph`, `/translate`, `/help`, `/byok`)
   - Prefix commands + honeypot + moderation
   - Existing encrypted BYOK key decryption
   - `!update` hook execution
   - `ADMIN_BOT_TOKEN` whitelist check
   - `scapi` key-queue polling over `host.docker.internal:3006` (if used)
4. Retire old `dcbot` process after clean staging run.

---

## OS Wipe & Resume Checklist

Before wiping your machine, back up these untracked/external items (they are intentionally `.gitignore`d and **not** in GitHub):
- `dcbot/.env` and `dcbot/config.json` (tokens, API keys, `BYOK_ENCRYPTION_KEY`)
- `dcbot/data/config.json`, `dcbot/data/userMemory.json`, `dcbot/data/graphStats.json`, `dcbot/data/welcomedGuilds.json`
- Your SSH private key (`~/.ssh/id_*`) for `github.com:afkar-gg/goose-to-rust.git` (and `scapi` if needed)

After installing the new OS:
1. Install `git`, Rust (`rustup`), and Docker Engine / Compose.
2. Restore SSH keys and backed-up `dcbot/data/` + `config.json`/`.env`.
3. Clone and verify Phase 1:
   ```bash
   git clone git@github.com:afkar-gg/goose-to-rust.git
   cd goose-to-rust
   cargo test
   ```
4. Resume with **Phase 2** using the existing `dcbot` repo (or a clone of it) as reference.
