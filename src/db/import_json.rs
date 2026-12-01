use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::Path;

use anyhow::{Context, Result};
use serde_json::{Map, Value};
use sqlx::{Sqlite, Transaction};

use super::{unix_ms_now, Db};

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ImportSummary {
    pub global_settings: usize,
    pub guilds: usize,
    pub provider_keys: usize,
    pub blacklist_entries: usize,
    pub whitelist_entries: usize,
    pub user_memories: usize,
    pub graph_rows: usize,
    pub welcomed_guilds: usize,
}

pub async fn import_from_dir(db: &Db, dir: &Path) -> Result<ImportSummary> {
    let mut summary = ImportSummary::default();
    let now = unix_ms_now();
    let mut tx = db.pool().begin().await?;

    if let Some(Value::Object(cfg)) = read_optional_json(&dir.join("config.json"))? {
        import_config_object(&mut tx, &cfg, now, &mut summary).await?;
    }
    if let Some(Value::Object(mem)) = read_optional_json(&dir.join("userMemory.json"))? {
        import_user_memory(&mut tx, &mem, now, &mut summary).await?;
    }
    if let Some(Value::Object(stats)) = read_optional_json(&dir.join("graphStats.json"))? {
        import_graph_stats(&mut tx, &stats, &mut summary).await?;
    }
    if let Some(welcomed) = read_optional_json(&dir.join("welcomedGuilds.json"))? {
        import_welcomed_guilds(&mut tx, &welcomed, now, &mut summary).await?;
    }

    tx.commit().await?;
    Ok(summary)
}

fn read_optional_json(path: &Path) -> Result<Option<Value>> {
    if !path.exists() {
        return Ok(None);
    }
    let raw = fs::read_to_string(path)
        .with_context(|| format!("Failed to read {}", path.display()))?;
    let val: Value = serde_json::from_str(&raw)
        .with_context(|| format!("Failed to parse {}", path.display()))?;
    Ok(Some(val))
}

async fn import_config_object(
    tx: &mut Transaction<'_, Sqlite>,
    cfg: &Map<String, Value>,
    now: i64,
    summary: &mut ImportSummary,
) -> Result<()> {
    if let Some(Value::Object(guilds)) = cfg.get("guilds") {
        for (guild_id, guild_val) in guilds {
            if let Value::Object(g) = guild_val {
                import_guild(tx, guild_id, g, now, summary).await?;
            }
        }
    }

    import_provider_key_group(
        tx,
        "groq",
        cfg.get("groqApiKeys"),
        cfg.get("groqKeyUsage"),
        now,
        summary,
    )
    .await?;
    import_provider_key_group(
        tx,
        "huggingface",
        cfg.get("hfApiKeys"),
        cfg.get("hfKeyUsage"),
        now,
        summary,
    )
    .await?;
    import_provider_key_group(
        tx,
        "gemini",
        cfg.get("geminiApiKeys"),
        cfg.get("geminiKeyUsage"),
        now,
        summary,
    )
    .await?;

    import_blacklist_container(tx, "global", cfg, summary).await?;

    if let Some(Value::Array(whitelist)) = cfg.get("creatorWhitelistUserIds") {
        for item in whitelist {
            if let Some(uid) = value_to_id(item) {
                sqlx::query("INSERT OR IGNORE INTO creator_whitelist (user_id) VALUES (?)")
                    .bind(&uid)
                    .execute(&mut **tx)
                    .await?;
                summary.whitelist_entries += 1;
            }
        }
    }

    const DEDICATED_KEYS: &[&str] = &[
        "guilds",
        "groqApiKeys",
        "groqKeyUsage",
        "hfApiKeys",
        "hfKeyUsage",
        "geminiApiKeys",
        "geminiKeyUsage",
        "aiBlacklistUserIds",
        "aiBlacklistedUsers",
        "aiBlacklistReasons",
        "aiBlacklistExpiry",
        "creatorWhitelistUserIds",
    ];

    for (key, value) in cfg {
        if DEDICATED_KEYS.contains(&key.as_str()) {
            continue;
        }
        let json = serde_json::to_string(value)?;
        sqlx::query(
            "INSERT INTO global_settings (key, value_json, updated_at)
             VALUES (?, ?, ?)
             ON CONFLICT(key) DO UPDATE SET
               value_json = excluded.value_json,
               updated_at = excluded.updated_at",
        )
        .bind(key)
        .bind(json)
        .bind(now)
        .execute(&mut **tx)
        .await?;
        summary.global_settings += 1;
    }

    Ok(())
}

async fn import_guild(
    tx: &mut Transaction<'_, Sqlite>,
    guild_id: &str,
    g: &Map<String, Value>,
    now: i64,
    summary: &mut ImportSummary,
) -> Result<()> {
    import_blacklist_container(tx, guild_id, g, summary).await?;

    let prefix = g
        .get("prefix")
        .and_then(|v| v.as_str())
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .unwrap_or("s.");
    let tier = g
        .get("tier")
        .and_then(|v| v.as_str())
        .filter(|s| matches!(*s, "free" | "voter" | "premium"))
        .unwrap_or("free");
    let voter_expires_at = g
        .get("voterExpiresAt")
        .and_then(|v| v.as_i64())
        .unwrap_or(0);

    let (byok_provider, byok_api_key_enc, byok_updated_at) = match g.get("byok") {
        Some(Value::Object(byok)) => (
            byok.get("provider").and_then(|v| v.as_str()).map(str::to_string),
            byok.get("apiKey").and_then(|v| v.as_str()).map(str::to_string),
            byok.get("updatedAt").and_then(|v| v.as_i64()).unwrap_or(0),
        ),
        _ => (None, None, 0),
    };

    const EXTRACTED_GUILD_KEYS: &[&str] = &[
        "prefix",
        "tier",
        "voterExpiresAt",
        "byok",
        "aiBlacklistUserIds",
        "aiBlacklistedUsers",
        "aiBlacklistReasons",
        "aiBlacklistExpiry",
    ];
    let mut settings = Map::new();
    for (k, v) in g {
        if !EXTRACTED_GUILD_KEYS.contains(&k.as_str()) {
            settings.insert(k.clone(), v.clone());
        }
    }
    let settings_json = serde_json::to_string(&Value::Object(settings))?;

    sqlx::query(
        "INSERT INTO guilds (
            guild_id, prefix, tier, voter_expires_at,
            byok_provider, byok_api_key_enc, byok_updated_at,
            settings_json, updated_at
         ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT(guild_id) DO UPDATE SET
            prefix = excluded.prefix,
            tier = excluded.tier,
            voter_expires_at = excluded.voter_expires_at,
            byok_provider = excluded.byok_provider,
            byok_api_key_enc = excluded.byok_api_key_enc,
            byok_updated_at = excluded.byok_updated_at,
            settings_json = excluded.settings_json,
            updated_at = excluded.updated_at",
    )
    .bind(guild_id)
    .bind(prefix)
    .bind(tier)
    .bind(voter_expires_at)
    .bind(byok_provider)
    .bind(byok_api_key_enc)
    .bind(byok_updated_at)
    .bind(settings_json)
    .bind(now)
    .execute(&mut **tx)
    .await?;

    summary.guilds += 1;
    Ok(())
}

async fn import_provider_key_group(
    tx: &mut Transaction<'_, Sqlite>,
    provider: &str,
    keys_val: Option<&Value>,
    usage_val: Option<&Value>,
    now: i64,
    summary: &mut ImportSummary,
) -> Result<()> {
    let usage_map = usage_val.and_then(|v| v.as_object());
    let mut seen = HashSet::new();

    if let Some(Value::Array(keys)) = keys_val {
        for item in keys {
            let Some(key) = item.as_str().map(str::trim).filter(|s| !s.is_empty()) else {
                continue;
            };
            if !seen.insert(key.to_string()) {
                continue;
            }
            let usage = usage_map
                .and_then(|m| m.get(key))
                .cloned()
                .unwrap_or_else(|| Value::Object(Map::new()));
            let usage_json = serde_json::to_string(&usage)?;
            sqlx::query(
                "INSERT INTO provider_keys (provider, api_key, usage_json, added_at)
                 VALUES (?, ?, ?, ?)
                 ON CONFLICT(provider, api_key) DO UPDATE SET usage_json = excluded.usage_json",
            )
            .bind(provider)
            .bind(key)
            .bind(usage_json)
            .bind(now)
            .execute(&mut **tx)
            .await?;
            summary.provider_keys += 1;
        }
    }
    Ok(())
}

async fn import_blacklist_container(
    tx: &mut Transaction<'_, Sqlite>,
    scope: &str,
    container: &Map<String, Value>,
    summary: &mut ImportSummary,
) -> Result<()> {
    let reasons_map = container.get("aiBlacklistReasons").and_then(|v| v.as_object());
    let expiry_map = container.get("aiBlacklistExpiry").and_then(|v| v.as_object());

    // BTreeMap keeps order deterministic while merging legacy + current formats.
    let mut entries: BTreeMap<String, (Option<String>, Option<i64>)> = BTreeMap::new();

    for field in ["aiBlacklistedUsers", "aiBlacklistUserIds"] {
        let Some(Value::Array(arr)) = container.get(field) else {
            continue;
        };
        for item in arr {
            let (Some(uid), item_reason, item_expiry) = parse_blacklist_item(item) else {
                continue;
            };
            let entry = entries.entry(uid).or_insert((None, None));
            if entry.0.is_none() {
                entry.0 = item_reason;
            }
            if entry.1.is_none() {
                entry.1 = item_expiry;
            }
        }
    }

    for (uid, (reason, expires_at)) in entries {
        let final_reason = reason.or_else(|| {
            reasons_map
                .and_then(|m| m.get(&uid))
                .and_then(|v| v.as_str())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        });
        let final_expiry = expires_at.or_else(|| {
            expiry_map
                .and_then(|m| m.get(&uid))
                .and_then(|v| v.as_i64())
                .filter(|n| *n > 0)
        });

        sqlx::query(
            "INSERT INTO ai_blacklist (scope, user_id, reason, expires_at)
             VALUES (?, ?, ?, ?)
             ON CONFLICT(scope, user_id) DO UPDATE SET
               reason = excluded.reason,
               expires_at = excluded.expires_at",
        )
        .bind(scope)
        .bind(&uid)
        .bind(final_reason)
        .bind(final_expiry)
        .execute(&mut **tx)
        .await?;
        summary.blacklist_entries += 1;
    }

    Ok(())
}

fn parse_blacklist_item(item: &Value) -> (Option<String>, Option<String>, Option<i64>) {
    match item {
        Value::Object(obj) => {
            let uid = obj
                .get("id")
                .or_else(|| obj.get("userId"))
                .and_then(value_to_id);
            let reason = obj
                .get("reason")
                .and_then(|v| v.as_str())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());
            let expiry = obj
                .get("expiry")
                .or_else(|| obj.get("expiresAt"))
                .and_then(|v| v.as_i64())
                .filter(|n| *n > 0);
            (uid, reason, expiry)
        }
        other => (value_to_id(other), None, None),
    }
}

fn value_to_id(v: &Value) -> Option<String> {
    let raw = match v {
        Value::String(s) => s.trim().to_string(),
        Value::Number(n) => n.to_string(),
        _ => return None,
    };
    if (6..=21).contains(&raw.len()) && raw.bytes().all(|b| b.is_ascii_digit()) {
        Some(raw)
    } else {
        None
    }
}

async fn import_user_memory(
    tx: &mut Transaction<'_, Sqlite>,
    mem: &Map<String, Value>,
    now: i64,
    summary: &mut ImportSummary,
) -> Result<()> {
    for (scope_key, val) in mem {
        let updated_at = val
            .get("updatedAt")
            .and_then(|v| v.as_i64())
            .unwrap_or(now);
        let data_json = serde_json::to_string(val)?;
        sqlx::query(
            "INSERT INTO user_memory (scope_key, data_json, updated_at)
             VALUES (?, ?, ?)
             ON CONFLICT(scope_key) DO UPDATE SET
               data_json = excluded.data_json,
               updated_at = excluded.updated_at",
        )
        .bind(scope_key)
        .bind(data_json)
        .bind(updated_at)
        .execute(&mut **tx)
        .await?;
        summary.user_memories += 1;
    }
    Ok(())
}

async fn import_graph_stats(
    tx: &mut Transaction<'_, Sqlite>,
    stats: &Map<String, Value>,
    summary: &mut ImportSummary,
) -> Result<()> {
    for kind in ["joins", "replies"] {
        let Some(Value::Object(days)) = stats.get(kind) else {
            continue;
        };
        for (day, count_val) in days {
            let count = count_val.as_i64().unwrap_or(0);
            sqlx::query(
                "INSERT INTO graph_stats (kind, day, count)
                 VALUES (?, ?, ?)
                 ON CONFLICT(kind, day) DO UPDATE SET count = excluded.count",
            )
            .bind(kind)
            .bind(day)
            .bind(count)
            .execute(&mut **tx)
            .await?;
            summary.graph_rows += 1;
        }
    }
    Ok(())
}

async fn import_welcomed_guilds(
    tx: &mut Transaction<'_, Sqlite>,
    val: &Value,
    now: i64,
    summary: &mut ImportSummary,
) -> Result<()> {
    let arr = match val {
        Value::Object(obj) => obj.get("guildIds").and_then(|v| v.as_array()),
        Value::Array(arr) => Some(arr),
        _ => None,
    };
    if let Some(ids) = arr {
        for item in ids {
            if let Some(gid) = item.as_str().map(str::trim).filter(|s| !s.is_empty()) {
                sqlx::query(
                    "INSERT OR IGNORE INTO welcomed_guilds (guild_id, welcomed_at) VALUES (?, ?)",
                )
                .bind(gid)
                .bind(now)
                .execute(&mut **tx)
                .await?;
                summary.welcomed_guilds += 1;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use tempfile::tempdir;

    #[tokio::test]
    async fn imports_dcbot_json_fixture_idempotently() {
        let dir = tempdir().unwrap();
        fs::write(
            dir.path().join("config.json"),
            serde_json::to_string_pretty(&json!({
                "guilds": {
                    "111111111111111111": {
                        "prefix": "g.",
                        "tier": "premium",
                        "weaoEnabled": true,
                        "byok": {
                            "provider": "groq",
                            "apiKey": "enc:aa:bb:cc",
                            "updatedAt": 1700000000000_i64
                        },
                        "aiBlacklistUserIds": ["222222222222222222"],
                        "aiBlacklistReasons": { "222222222222222222": "spam" }
                    }
                },
                "groqApiKeys": ["gsk_test_1", "gsk_test_2"],
                "groqKeyUsage": { "gsk_test_1": { "requests": 4 } },
                "aiBlacklistedUsers": [{ "id": "333333333333333333", "reason": "abuse", "expiry": 9999999999999_i64 }],
                "creatorWhitelistUserIds": ["444444444444444444"],
                "maintenanceEnabled": false,
                "aiInferenceProviders": ["groq", "huggingface"]
            }))
            .unwrap(),
        )
        .unwrap();

        fs::write(
            dir.path().join("userMemory.json"),
            serde_json::to_string_pretty(&json!({
                "111111111111111111:222222222222222222": {
                    "favoriteFood": "momo",
                    "updatedAt": 1794751232914_i64
                }
            }))
            .unwrap(),
        )
        .unwrap();

        fs::write(
            dir.path().join("graphStats.json"),
            serde_json::to_string_pretty(&json!({
                "joins": { "2026-11-09": 1 },
                "replies": { "2026-11-09": 3, "2026-11-15": 6 }
            }))
            .unwrap(),
        )
        .unwrap();

        fs::write(
            dir.path().join("welcomedGuilds.json"),
            serde_json::to_string_pretty(&json!({
                "guildIds": ["111111111111111111"]
            }))
            .unwrap(),
        )
        .unwrap();

        let db = Db::connect("sqlite::memory:").await.unwrap();
        let summary = import_from_dir(&db, dir.path()).await.unwrap();
        assert_eq!(summary.guilds, 1);
        assert_eq!(summary.provider_keys, 2);
        assert_eq!(summary.blacklist_entries, 2);
        assert_eq!(summary.whitelist_entries, 1);
        assert_eq!(summary.user_memories, 1);
        assert_eq!(summary.graph_rows, 3);
        assert_eq!(summary.welcomed_guilds, 1);
        assert_eq!(summary.global_settings, 2);

        // Re-running import must stay idempotent.
        let second = import_from_dir(&db, dir.path()).await.unwrap();
        assert_eq!(second, summary);

        let guild = db.get_guild("111111111111111111").await.unwrap().unwrap();
        assert_eq!(guild.prefix, "g.");
        assert_eq!(guild.tier, "premium");
        assert_eq!(guild.byok_provider.as_deref(), Some("groq"));
        assert_eq!(guild.byok_api_key_enc.as_deref(), Some("enc:aa:bb:cc"));
        assert!(db.is_whitelisted("444444444444444444").await.unwrap());
        assert_eq!(db.list_provider_keys("groq").await.unwrap().len(), 2);
        assert_eq!(db.list_blacklist("global").await.unwrap()[0].reason.as_deref(), Some("abuse"));
    }
}
