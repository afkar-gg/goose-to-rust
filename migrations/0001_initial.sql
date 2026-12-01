CREATE TABLE IF NOT EXISTS global_settings (
    key TEXT PRIMARY KEY,
    value_json TEXT NOT NULL,
    updated_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS guilds (
    guild_id TEXT PRIMARY KEY,
    prefix TEXT NOT NULL DEFAULT 's.',
    tier TEXT NOT NULL DEFAULT 'free',
    voter_expires_at INTEGER NOT NULL DEFAULT 0,
    byok_provider TEXT,
    byok_api_key_enc TEXT,
    byok_updated_at INTEGER NOT NULL DEFAULT 0,
    settings_json TEXT NOT NULL DEFAULT '{}',
    updated_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS provider_keys (
    provider TEXT NOT NULL,
    api_key TEXT NOT NULL,
    usage_json TEXT NOT NULL DEFAULT '{}',
    added_at INTEGER NOT NULL,
    PRIMARY KEY (provider, api_key)
);

CREATE TABLE IF NOT EXISTS ai_blacklist (
    scope TEXT NOT NULL,
    user_id TEXT NOT NULL,
    reason TEXT,
    expires_at INTEGER,
    PRIMARY KEY (scope, user_id)
);

CREATE TABLE IF NOT EXISTS creator_whitelist (
    user_id TEXT PRIMARY KEY
);

CREATE TABLE IF NOT EXISTS user_memory (
    scope_key TEXT PRIMARY KEY,
    data_json TEXT NOT NULL,
    updated_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS graph_stats (
    kind TEXT NOT NULL,
    day TEXT NOT NULL,
    count INTEGER NOT NULL,
    PRIMARY KEY (kind, day)
);

CREATE TABLE IF NOT EXISTS welcomed_guilds (
    guild_id TEXT PRIMARY KEY,
    welcomed_at INTEGER NOT NULL
);
