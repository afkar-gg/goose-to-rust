use std::collections::HashMap;
use std::fs;
use std::path::Path;

use anyhow::{bail, Context, Result};
use serde_json::{Map, Value};

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct Config {
    pub discord_token: String,
    pub admin_bot_token: String,
    pub database_url: String,
    pub http_bind: String,
    pub update_hook_cmd: String,

    pub groq_api_key: String,
    pub groq_chat_model: String,
    pub groq_vision_model: String,
    pub huggingface_api_key: String,
    pub huggingface_chat_model: String,
    pub huggingface_vision_model: String,
    pub gemini_base_url: String,
    pub gemini_api_key: String,
    pub gemini_api_keys: Vec<String>,
    pub gemini_chat_model: String,
    pub gemini_media_model: String,
    pub ai_call_timeout_ms: u64,

    pub bot_timezone: String,
    pub bot_time_locale: String,

    pub debug_groq_queue: bool,
    pub debug_hf_queue: bool,
    pub groq_key_queue_base_url: String,
    pub groq_key_queue_token: String,
    pub groq_key_queue_poll_ms: u64,
    pub hf_key_queue_base_url: String,
    pub hf_key_queue_token: String,
    pub hf_key_queue_poll_ms: u64,

    pub weao_base_url: String,
    pub weao_user_agent: String,
    pub weao_timeout_ms: u64,
    pub weao_max_matches: usize,

    pub attachment_text_max_bytes: usize,
    pub attachment_text_max_chars: usize,
    pub attachment_text_output_max_chars: usize,
    pub attachment_image_max_bytes: usize,
    pub attachment_image_ocr_max_chars: usize,
    pub attachment_image_analysis_timeout_ms: u64,
    pub attachment_max_count: usize,

    pub web_search_max_results: usize,
    pub web_search_max_pages: usize,
    pub web_search_max_page_chars: usize,
    pub web_url_max_fetches: usize,
    pub web_search_provider: String,
    pub web_search_api_key: String,
    pub web_search_country: String,
    pub web_search_locale: String,

    pub ai_rate_limit_per_minute: u32,
    pub ai_rate_limit_ping_only_per_minute: u32,
    pub ai_reply_chain_max_depth: usize,
    pub ai_random_context_scan: usize,
    pub ai_random_context_min_keep: usize,
    pub ai_random_context_max_keep: usize,
    pub ai_visible_channel_max_names: usize,
    pub ai_reply_tracker_max_ids: usize,
    pub ai_reply_tracker_ttl_ms: u64,
    pub ai_member_facts_cache_ttl_ms: u64,
    pub ai_member_facts_force_refresh_on_intent: bool,
    pub ai_member_facts_always_include_author: bool,
    pub ai_thread_new_participant_signal: bool,
    pub ai_fallback_reply_text: String,
    pub ai_force_visible_reply: bool,
    pub ai_server_limit_default: u64,
    pub ai_server_limit_reset_period_ms: u64,
    pub daily_log_send_time: String,
    pub ai_raw_mode: bool,

    pub monetization_enabled: bool,
    pub byok_encryption_key: String,
    pub test_guild_id: String,
    pub test_channel_id: String,
}

impl Config {
    pub fn load() -> Result<Self> {
        let _ = dotenvy::dotenv();
        let env_map: HashMap<String, String> = std::env::vars().collect();
        let file_map = load_optional_config_json(Path::new("config.json"))?;
        Self::from_sources(&file_map, &env_map)
    }

    pub fn from_sources(
        file_map: &Map<String, Value>,
        env_map: &HashMap<String, String>,
    ) -> Result<Self> {
        let raw = |key: &str| -> Option<Value> {
            match file_map.get(key) {
                Some(v) if !v.is_null() => Some(v.clone()),
                _ => env_map.get(key).map(|s| Value::String(s.clone())),
            }
        };

        let read_str = |key: &str, fallback: &str| -> String {
            raw(key)
                .and_then(|v| value_to_trimmed_string(&v))
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| fallback.to_string())
        };

        let read_u64 = |key: &str, fallback: u64, min: u64| -> u64 {
            raw(key)
                .and_then(|v| value_to_u64(&v))
                .map(|n| n.max(min))
                .unwrap_or(fallback)
        };

        let read_usize = |key: &str, fallback: usize, min: usize| -> usize {
            raw(key)
                .and_then(|v| value_to_u64(&v))
                .map(|n| (n as usize).max(min))
                .unwrap_or(fallback)
        };

        let read_bool = |key: &str, fallback: bool| -> bool {
            raw(key)
                .and_then(|v| value_to_bool(&v))
                .unwrap_or(fallback)
        };

        let read_str_list = |key: &str| -> Vec<String> {
            match raw(key) {
                Some(Value::Array(arr)) => arr
                    .iter()
                    .filter_map(value_to_trimmed_string)
                    .filter(|s| !s.is_empty())
                    .collect(),
                Some(Value::String(s)) => s
                    .split(',')
                    .map(|p| p.trim().to_string())
                    .filter(|p| !p.is_empty())
                    .collect(),
                _ => Vec::new(),
            }
        };

        let gemini_base_fallback = read_str("BYESU_BASE_URL", "");
        let gemini_key_fallback = read_str("BYESU_CHAT_API_KEY", "");
        let gemini_model_fallback = read_str("BYESU_CHAT_MODEL", "c/gemini-3.6-flash");

        let groq_queue_url = trim_trailing_slashes(&read_str(
            "GROQ_KEY_QUEUE_BASE_URL",
            "http://127.0.0.1:3006",
        ));
        let groq_queue_token = read_str("GROQ_KEY_QUEUE_TOKEN", "");
        let groq_queue_poll = read_u64("GROQ_KEY_QUEUE_POLL_MS", 10_000, 5_000);

        Ok(Self {
            discord_token: read_str("DISCORD_TOKEN", ""),
            admin_bot_token: read_str("ADMIN_BOT_TOKEN", ""),
            database_url: read_str("DATABASE_URL", "sqlite://data/goose.db?mode=rwc"),
            http_bind: read_str("HTTP_BIND", "127.0.0.1:8080"),
            update_hook_cmd: read_str("UPDATE_HOOK_CMD", ""),

            groq_api_key: read_str("GROQ_API_KEY", ""),
            groq_chat_model: read_str("GROQ_CHAT_MODEL", ""),
            groq_vision_model: read_str("GROQ_VISION_MODEL", ""),
            huggingface_api_key: read_str("HUGGINGFACE_API_KEY", ""),
            huggingface_chat_model: read_str("HUGGINGFACE_CHAT_MODEL", ""),
            huggingface_vision_model: read_str("HUGGINGFACE_VISION_MODEL", ""),
            gemini_base_url: trim_trailing_slashes(&read_str(
                "GEMINI_BASE_URL",
                &gemini_base_fallback,
            )),
            gemini_api_key: read_str("GEMINI_API_KEY", &gemini_key_fallback),
            gemini_api_keys: read_str_list("GEMINI_API_KEYS"),
            gemini_chat_model: read_str("GEMINI_CHAT_MODEL", &gemini_model_fallback),
            gemini_media_model: read_str("GEMINI_MEDIA_MODEL", "gemini-3.6-flash"),
            ai_call_timeout_ms: read_u64("AI_CALL_TIMEOUT_MS", 25_000, 1_000),

            bot_timezone: read_str("BOT_TIMEZONE", "Asia/Jakarta"),
            bot_time_locale: read_str("BOT_TIME_LOCALE", "en-US"),

            debug_groq_queue: read_bool("DEBUG_GROQ_QUEUE", false),
            debug_hf_queue: read_bool("DEBUG_HF_QUEUE", false),
            groq_key_queue_base_url: groq_queue_url.clone(),
            groq_key_queue_token: groq_queue_token.clone(),
            groq_key_queue_poll_ms: groq_queue_poll,
            hf_key_queue_base_url: trim_trailing_slashes(&read_str(
                "HF_KEY_QUEUE_BASE_URL",
                &groq_queue_url,
            )),
            hf_key_queue_token: read_str("HF_KEY_QUEUE_TOKEN", &groq_queue_token),
            hf_key_queue_poll_ms: read_u64("HF_KEY_QUEUE_POLL_MS", groq_queue_poll, 5_000),

            weao_base_url: trim_trailing_slashes(&read_str("WEAO_BASE_URL", "https://weao.xyz")),
            weao_user_agent: read_str("WEAO_USER_AGENT", "WEAO-3PService"),
            weao_timeout_ms: read_u64("WEAO_TIMEOUT_MS", 8_000, 1_500),
            weao_max_matches: read_usize("WEAO_MAX_MATCHES", 8, 1),

            attachment_text_max_bytes: read_usize("ATTACHMENT_TEXT_MAX_BYTES", 40_000, 1_000),
            attachment_text_max_chars: read_usize("ATTACHMENT_TEXT_MAX_CHARS", 4_000, 100),
            attachment_text_output_max_chars: read_usize(
                "ATTACHMENT_TEXT_OUTPUT_MAX_CHARS",
                8_000,
                200,
            ),
            attachment_image_max_bytes: read_usize("ATTACHMENT_IMAGE_MAX_BYTES", 4_000_000, 10_000),
            attachment_image_ocr_max_chars: read_usize("ATTACHMENT_IMAGE_OCR_MAX_CHARS", 1_000, 50),
            attachment_image_analysis_timeout_ms: read_u64(
                "ATTACHMENT_IMAGE_ANALYSIS_TIMEOUT_MS",
                45_000,
                5_000,
            ),
            attachment_max_count: read_usize("ATTACHMENT_MAX_COUNT", 3, 1),

            web_search_max_results: read_usize("WEB_SEARCH_MAX_RESULTS", 3, 1),
            web_search_max_pages: read_usize("WEB_SEARCH_MAX_PAGES", 2, 1),
            web_search_max_page_chars: read_usize("WEB_SEARCH_MAX_PAGE_CHARS", 2_200, 200),
            web_url_max_fetches: read_usize("WEB_URL_MAX_FETCHES", 2, 1),
            web_search_provider: read_str("WEB_SEARCH_PROVIDER", "serper"),
            web_search_api_key: read_str("WEB_SEARCH_API_KEY", ""),
            web_search_country: read_str("WEB_SEARCH_COUNTRY", ""),
            web_search_locale: read_str("WEB_SEARCH_LOCALE", ""),

            ai_rate_limit_per_minute: read_u64("AI_RATE_LIMIT_PER_MINUTE", 30, 1) as u32,
            ai_rate_limit_ping_only_per_minute: read_u64(
                "AI_RATE_LIMIT_PING_ONLY_PER_MINUTE",
                6,
                1,
            ) as u32,
            ai_reply_chain_max_depth: read_usize("AI_REPLY_CHAIN_MAX_DEPTH", 15, 1),
            ai_random_context_scan: read_usize("AI_RANDOM_CONTEXT_SCAN", 20, 1),
            ai_random_context_min_keep: read_usize("AI_RANDOM_CONTEXT_MIN_KEEP", 10, 1),
            ai_random_context_max_keep: read_usize("AI_RANDOM_CONTEXT_MAX_KEEP", 20, 1),
            ai_visible_channel_max_names: read_usize("AI_VISIBLE_CHANNEL_MAX_NAMES", 80, 1),
            ai_reply_tracker_max_ids: read_usize("AI_REPLY_TRACKER_MAX_IDS", 5_000, 100),
            ai_reply_tracker_ttl_ms: read_u64("AI_REPLY_TRACKER_TTL_MS", 21_600_000, 60_000),
            ai_member_facts_cache_ttl_ms: read_u64(
                "AI_MEMBER_FACTS_CACHE_TTL_MS",
                120_000,
                5_000,
            ),
            ai_member_facts_force_refresh_on_intent: read_bool(
                "AI_MEMBER_FACTS_FORCE_REFRESH_ON_INTENT",
                true,
            ),
            ai_member_facts_always_include_author: read_bool(
                "AI_MEMBER_FACTS_ALWAYS_INCLUDE_AUTHOR",
                true,
            ),
            ai_thread_new_participant_signal: read_bool("AI_THREAD_NEW_PARTICIPANT_SIGNAL", true),
            ai_fallback_reply_text: read_str(
                "AI_FALLBACK_REPLY_TEXT",
                "i glitched lol reply again",
            ),
            ai_force_visible_reply: read_bool("AI_FORCE_VISIBLE_REPLY", true),
            ai_server_limit_default: read_u64("AI_SERVER_LIMIT_DEFAULT", 500, 1),
            ai_server_limit_reset_period_ms: read_u64(
                "AI_SERVER_LIMIT_RESET_PERIOD_MS",
                86_400_000,
                60_000,
            ),
            daily_log_send_time: read_str("DAILY_LOG_SEND_TIME", "23:59"),
            ai_raw_mode: read_bool("AI_RAW_MODE", false),

            monetization_enabled: read_bool("MONETIZATION_ENABLED", false),
            byok_encryption_key: read_str("BYOK_ENCRYPTION_KEY", ""),
            test_guild_id: read_str("TEST_GUILD_ID", ""),
            test_channel_id: read_str("TEST_CHANNEL_ID", ""),
        })
    }

    pub fn validate_for_bot(&self) -> Result<()> {
        if self.discord_token.trim().is_empty() {
            bail!("DISCORD_TOKEN is required to start the bot");
        }
        Ok(())
    }
}

fn load_optional_config_json(path: &Path) -> Result<Map<String, Value>> {
    if !path.exists() {
        return Ok(Map::new());
    }
    let raw = fs::read_to_string(path)
        .with_context(|| format!("Failed to read {}", path.display()))?;
    let parsed: Value = serde_json::from_str(&raw)
        .with_context(|| format!("Failed to parse {}", path.display()))?;
    match parsed {
        Value::Object(map) => Ok(map),
        _ => bail!("{} must contain a JSON object", path.display()),
    }
}

fn trim_trailing_slashes(s: &str) -> String {
    s.trim_end_matches('/').to_string()
}

fn value_to_trimmed_string(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.trim().to_string()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

fn value_to_u64(v: &Value) -> Option<u64> {
    match v {
        Value::Number(n) => n.as_u64().or_else(|| {
            n.as_f64()
                .filter(|f| f.is_finite() && *f >= 0.0)
                .map(|f| f as u64)
        }),
        Value::String(s) => s.trim().parse::<f64>().ok().and_then(|f| {
            if f.is_finite() && f >= 0.0 {
                Some(f as u64)
            } else {
                None
            }
        }),
        _ => None,
    }
}

fn value_to_bool(v: &Value) -> Option<bool> {
    match v {
        Value::Bool(b) => Some(*b),
        Value::Number(n) => n.as_f64().map(|f| f != 0.0),
        Value::String(s) => match s.trim().to_ascii_lowercase().as_str() {
            "1" | "true" | "yes" | "on" => Some(true),
            "0" | "false" | "no" | "off" => Some(false),
            _ => None,
        },
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn config_json_overrides_env_and_applies_bounds() {
        let mut env = HashMap::new();
        env.insert("DISCORD_TOKEN".into(), "env_token".into());
        env.insert("AI_CALL_TIMEOUT_MS".into(), "200".into());
        env.insert("BYESU_BASE_URL".into(), "https://legacy.example/".into());
        env.insert("MONETIZATION_ENABLED".into(), "yes".into());

        let mut file = Map::new();
        file.insert("DISCORD_TOKEN".into(), json!("  file_token  "));
        file.insert(
            "GROQ_KEY_QUEUE_BASE_URL".into(),
            json!("http://127.0.0.1:3006/"),
        );

        let cfg = Config::from_sources(&file, &env).expect("config should load");
        assert_eq!(cfg.discord_token, "file_token");
        assert_eq!(cfg.ai_call_timeout_ms, 1_000);
        assert_eq!(cfg.gemini_base_url, "https://legacy.example");
        assert!(cfg.monetization_enabled);
        assert_eq!(cfg.groq_key_queue_base_url, "http://127.0.0.1:3006");
        assert_eq!(cfg.hf_key_queue_base_url, "http://127.0.0.1:3006");
        assert!(cfg.validate_for_bot().is_ok());
    }

    #[test]
    fn validate_for_bot_rejects_empty_token() {
        let cfg = Config::from_sources(&Map::new(), &HashMap::new()).unwrap();
        assert!(cfg.validate_for_bot().is_err());
    }
}
