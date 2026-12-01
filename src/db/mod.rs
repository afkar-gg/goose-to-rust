pub mod import_json;

use std::path::Path;
use std::str::FromStr;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use serde_json::Value;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions};
use sqlx::{FromRow, SqlitePool};

#[derive(Debug, Clone)]
pub struct Db {
    pool: SqlitePool,
}

#[allow(dead_code)]
#[derive(Debug, Clone, FromRow)]
pub struct GuildRow {
    pub guild_id: String,
    pub prefix: String,
    pub tier: String,
    pub voter_expires_at: i64,
    pub byok_provider: Option<String>,
    pub byok_api_key_enc: Option<String>,
    pub byok_updated_at: i64,
    pub settings_json: String,
    pub updated_at: i64,
}

#[allow(dead_code)]
#[derive(Debug, Clone, FromRow)]
pub struct ProviderKeyRow {
    pub provider: String,
    pub api_key: String,
    pub usage_json: String,
    pub added_at: i64,
}

#[allow(dead_code)]
#[derive(Debug, Clone, FromRow)]
pub struct BlacklistRow {
    pub scope: String,
    pub user_id: String,
    pub reason: Option<String>,
    pub expires_at: Option<i64>,
}

pub fn unix_ms_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[allow(dead_code)]
impl Db {
    pub async fn connect(database_url: &str) -> Result<Self> {
        ensure_sqlite_parent_dir(database_url)?;

        let options = SqliteConnectOptions::from_str(database_url)
            .with_context(|| format!("Invalid DATABASE_URL: {database_url}"))?
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal)
            .foreign_keys(true);

        let pool = SqlitePoolOptions::new()
            .max_connections(5)
            .connect_with(options)
            .await
            .with_context(|| format!("Failed to connect SQLite at {database_url}"))?;

        sqlx::migrate!("./migrations")
            .run(&pool)
            .await
            .context("Failed to run SQLite migrations")?;

        Ok(Self { pool })
    }

    pub fn pool(&self) -> &SqlitePool {
        &self.pool
    }

    pub async fn health_check(&self) -> Result<()> {
        sqlx::query("SELECT 1").execute(&self.pool).await?;
        Ok(())
    }

    pub async fn set_global_setting(&self, key: &str, value: &Value) -> Result<()> {
        let json = serde_json::to_string(value)?;
        let now = unix_ms_now();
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
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn get_global_setting(&self, key: &str) -> Result<Option<Value>> {
        let row: Option<(String,)> =
            sqlx::query_as("SELECT value_json FROM global_settings WHERE key = ?")
                .bind(key)
                .fetch_optional(&self.pool)
                .await?;
        match row {
            Some((raw,)) => Ok(Some(serde_json::from_str(&raw)?)),
            None => Ok(None),
        }
    }

    pub async fn get_guild(&self, guild_id: &str) -> Result<Option<GuildRow>> {
        let row = sqlx::query_as::<_, GuildRow>(
            "SELECT guild_id, prefix, tier, voter_expires_at, byok_provider, byok_api_key_enc,
                    byok_updated_at, settings_json, updated_at
             FROM guilds WHERE guild_id = ?",
        )
        .bind(guild_id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row)
    }

    pub async fn upsert_guild(&self, row: &GuildRow) -> Result<()> {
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
        .bind(&row.guild_id)
        .bind(&row.prefix)
        .bind(&row.tier)
        .bind(row.voter_expires_at)
        .bind(&row.byok_provider)
        .bind(&row.byok_api_key_enc)
        .bind(row.byok_updated_at)
        .bind(&row.settings_json)
        .bind(row.updated_at)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn list_provider_keys(&self, provider: &str) -> Result<Vec<ProviderKeyRow>> {
        let rows = sqlx::query_as::<_, ProviderKeyRow>(
            "SELECT provider, api_key, usage_json, added_at
             FROM provider_keys WHERE provider = ? ORDER BY added_at ASC",
        )
        .bind(provider)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows)
    }

    pub async fn upsert_provider_key(
        &self,
        provider: &str,
        api_key: &str,
        usage: &Value,
    ) -> Result<()> {
        let usage_json = serde_json::to_string(usage)?;
        let now = unix_ms_now();
        sqlx::query(
            "INSERT INTO provider_keys (provider, api_key, usage_json, added_at)
             VALUES (?, ?, ?, ?)
             ON CONFLICT(provider, api_key) DO UPDATE SET usage_json = excluded.usage_json",
        )
        .bind(provider)
        .bind(api_key)
        .bind(usage_json)
        .bind(now)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn list_blacklist(&self, scope: &str) -> Result<Vec<BlacklistRow>> {
        let rows = sqlx::query_as::<_, BlacklistRow>(
            "SELECT scope, user_id, reason, expires_at FROM ai_blacklist WHERE scope = ?",
        )
        .bind(scope)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows)
    }

    pub async fn is_whitelisted(&self, user_id: &str) -> Result<bool> {
        let row: Option<(String,)> =
            sqlx::query_as("SELECT user_id FROM creator_whitelist WHERE user_id = ?")
                .bind(user_id)
                .fetch_optional(&self.pool)
                .await?;
        Ok(row.is_some())
    }

    pub async fn get_user_memory(&self, scope_key: &str) -> Result<Option<Value>> {
        let row: Option<(String,)> =
            sqlx::query_as("SELECT data_json FROM user_memory WHERE scope_key = ?")
                .bind(scope_key)
                .fetch_optional(&self.pool)
                .await?;
        match row {
            Some((raw,)) => Ok(Some(serde_json::from_str(&raw)?)),
            None => Ok(None),
        }
    }

    pub async fn set_user_memory(&self, scope_key: &str, data: &Value) -> Result<()> {
        let json = serde_json::to_string(data)?;
        let now = unix_ms_now();
        sqlx::query(
            "INSERT INTO user_memory (scope_key, data_json, updated_at)
             VALUES (?, ?, ?)
             ON CONFLICT(scope_key) DO UPDATE SET
               data_json = excluded.data_json,
               updated_at = excluded.updated_at",
        )
        .bind(scope_key)
        .bind(json)
        .bind(now)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn increment_graph_stat(&self, kind: &str, day: &str, delta: i64) -> Result<()> {
        sqlx::query(
            "INSERT INTO graph_stats (kind, day, count)
             VALUES (?, ?, ?)
             ON CONFLICT(kind, day) DO UPDATE SET count = count + excluded.count",
        )
        .bind(kind)
        .bind(day)
        .bind(delta)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn mark_guild_welcomed(&self, guild_id: &str) -> Result<()> {
        sqlx::query(
            "INSERT OR IGNORE INTO welcomed_guilds (guild_id, welcomed_at) VALUES (?, ?)",
        )
        .bind(guild_id)
        .bind(unix_ms_now())
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn is_guild_welcomed(&self, guild_id: &str) -> Result<bool> {
        let row: Option<(String,)> =
            sqlx::query_as("SELECT guild_id FROM welcomed_guilds WHERE guild_id = ?")
                .bind(guild_id)
                .fetch_optional(&self.pool)
                .await?;
        Ok(row.is_some())
    }
}

fn ensure_sqlite_parent_dir(database_url: &str) -> Result<()> {
    let Some(rest) = database_url.strip_prefix("sqlite://") else {
        return Ok(());
    };
    let path_part = rest.split('?').next().unwrap_or(rest);
    if path_part.is_empty() || path_part == ":memory:" {
        return Ok(());
    }
    if let Some(parent) = Path::new(path_part).parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("Failed to create SQLite directory {}", parent.display()))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[tokio::test]
    async fn migrations_and_crud_work_in_memory() {
        let db = Db::connect("sqlite::memory:").await.unwrap();
        db.health_check().await.unwrap();

        db.set_global_setting("maintenanceEnabled", &json!(false))
            .await
            .unwrap();
        assert_eq!(
            db.get_global_setting("maintenanceEnabled").await.unwrap(),
            Some(json!(false))
        );

        db.upsert_guild(&GuildRow {
            guild_id: "1234567890".into(),
            prefix: "!".into(),
            tier: "free".into(),
            voter_expires_at: 0,
            byok_provider: None,
            byok_api_key_enc: None,
            byok_updated_at: 0,
            settings_json: "{}".into(),
            updated_at: unix_ms_now(),
        })
        .await
        .unwrap();
        assert_eq!(db.get_guild("1234567890").await.unwrap().unwrap().prefix, "!");

        db.set_user_memory("g1:u1", &json!({"favoriteFood": "momo"}))
            .await
            .unwrap();
        assert_eq!(
            db.get_user_memory("g1:u1").await.unwrap(),
            Some(json!({"favoriteFood": "momo"}))
        );

        db.increment_graph_stat("replies", "2026-12-01", 2)
            .await
            .unwrap();
        db.mark_guild_welcomed("1234567890").await.unwrap();
        assert!(db.is_guild_welcomed("1234567890").await.unwrap());
    }
}
