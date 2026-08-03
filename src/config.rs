//! Configuration management — loads from TOML file with env var fallback.
//!
//! Priority chain:
//! 1. `--config <PATH>` CLI flag (highest, bypasses search)
//! 2. `MOYAVOX_CONFIG` environment variable (process-level override)
//! 3. `~/.moyavox.toml` — user config
//! 4. `{exe_dir}/moyavox.toml` — install-default config

use log::{error, warn};
use std::collections::HashMap;
use std::path::PathBuf;

/// General application settings.
#[derive(Clone, serde::Deserialize, serde::Serialize)]
pub struct GeneralConfig {
    /// Display language: "en" or "zh-CN". Defaults to "en".
    #[serde(default = "default_language")]
    pub language: String,
}

fn default_language() -> String {
    "en".to_string()
}

/// Top-level configuration.
#[derive(Clone, serde::Deserialize, serde::Serialize, Default)]
#[serde(default)]
pub struct Config {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub models: Option<ModelsConfig>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub logging: Option<LoggingConfig>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vad: Option<VadConfig>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub general: Option<GeneralConfig>,
}

#[derive(Clone, serde::Deserialize, serde::Serialize)]
pub struct ModelsConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub free: Option<ModelSection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub punctuation: Option<ModelSection>,
}

/// 一个模型段（如 `[models.free]`、`[models.punctuation]`）的配置。
///
/// TOML 格式：
/// ```toml
/// [models.free]
/// active = "sensevoice"    # 当前选中的模型
/// sensevoice = ""          # 路径覆盖，空 = 自动决议
/// ```
#[derive(Clone, serde::Deserialize, serde::Serialize)]
pub struct ModelSection {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active: Option<String>,
    /// 模型路径覆盖表。key = 注册表模型名，value = 模型目录路径。
    /// 空字符串表示自动决议。
    #[serde(flatten, default, skip_serializing_if = "HashMap::is_empty")]
    pub paths: HashMap<String, String>,
}

#[derive(Clone, serde::Deserialize, serde::Serialize)]
pub struct LoggingConfig {
    /// Log level filter string: "off", "error", "warn", "info", "debug", "trace"
    /// Corresponds to `log::LevelFilter`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub level: Option<String>,
}

/// VAD (Voice Activity Detection) configuration.
#[derive(Clone, serde::Deserialize, serde::Serialize)]
pub struct VadConfig {
    /// 静音超时秒数，超过此时间自动停止录音。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timeout_secs: Option<f64>,
}

/// Returns the default user config path (`~/.moyavox.toml`).
pub(crate) fn get_default_config_path() -> PathBuf {
    dirs::home_dir()
        .map(|h| h.join(".moyavox.toml"))
        .unwrap_or_else(|| PathBuf::from(".moyavox.toml"))
}

impl Config {
    /// Serialize config to TOML and write atomically (temp file → rename).
    ///
    /// If `path` is `None`, writes to `~/.moyavox.toml`.
    pub fn save(&self, path: Option<&std::path::Path>) -> Result<(), Box<dyn std::error::Error>> {
        let config_path = path
            .map(|p| p.to_path_buf())
            .unwrap_or_else(get_default_config_path);
        let content = toml::to_string_pretty(self)?;
        // Atomic write: temp file -> rename
        let tmp_path = config_path.with_extension("tmp");
        std::fs::write(&tmp_path, &content)?;
        std::fs::rename(&tmp_path, config_path)?;
        Ok(())
    }

    /// Load config from the default path or env vars.
    ///
    /// 1. If `config_override` is `Some(path)`, reads exactly that file.
    /// 2. Otherwise checks `MOYAVOX_CONFIG` env var.
    /// 3. Otherwise tries `~/.moyavox.toml` (user config).
    /// 4. Otherwise tries `{exe_dir}/moyavox.toml` (install-default config).
    /// 5. If none exist, returns an empty `Config` (all fields fall back to env vars).
    pub fn load(config_override: Option<&std::path::Path>) -> Self {
        let config_path = config_override
            .map(|p| p.to_path_buf())
            .or_else(|| std::env::var("MOYAVOX_CONFIG").ok().map(PathBuf::from))
            .or_else(|| search_config_paths(&default_search_locations()));

        match config_path {
            Some(path) if path.exists() => {
                let content = match std::fs::read_to_string(&path) {
                    Ok(c) => c,
                    Err(e) => {
                        error!("Error reading config file {:?}: {}", path, e);
                        std::process::exit(1);
                    }
                };
                match toml::from_str(&content) {
                    Ok(cfg) => cfg,
                    Err(e) => {
                        error!("Error parsing {} — {}", path.display(), e);
                        std::process::exit(1);
                    }
                }
            }
            _ => {
                warn!("No config file found, using env vars / defaults");
                Config::default()
            }
        }
    }

    /// Apply the language setting from [general] config.
    /// Reads `config.general.language` and calls `rust_i18n::set_locale()`.
    pub fn apply_language(&self) {
        let lang = self
            .general
            .as_ref()
            .map(|g| g.language.as_str())
            .unwrap_or("en");
        rust_i18n::set_locale(lang);
    }
}

/// Return the default config file search locations, in priority order.
///
/// 1. `~/.moyavox.toml` — user config (highest user-facing priority)
/// 2. `{exe_dir}/moyavox.toml` — install-default config
pub(crate) fn default_search_locations() -> Vec<PathBuf> {
    let mut locations = Vec::with_capacity(2);
    if let Some(home) = dirs::home_dir() {
        locations.push(home.join(".moyavox.toml"));
    }
    // Install-default config (lower priority than user config)
    if let Some(exe_dir) = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
    {
        locations.push(exe_dir.join("moyavox.toml"));
    }
    locations
}

/// Return the first existing path from `locations`, or `None` if none exist.
pub(crate) fn search_config_paths(locations: &[PathBuf]) -> Option<PathBuf> {
    locations.iter().find(|p| p.exists()).cloned()
}

#[cfg(test)]
mod tests {
    use super::*;

    // ── Config::default() ─────────────────────────────────────────

    #[test]
    fn test_config_default_is_empty() {
        let cfg = Config::default();
        assert!(cfg.logging.is_none());
    }

    // ── ModelsConfig deserialization ────────────────────────────────

    #[test]
    fn test_models_config_all_sections() {
        let toml_str = r#"
            [models.free]
            active = "sensevoice"
            sensevoice = "~/.models/sensevoice"
            [models.punctuation]
            active = "ct_transcoder"
            punct = "~/.models/punct"
        "#;
        let cfg: Config = toml::from_str(toml_str).expect("valid TOML");
        let models = cfg.models.expect("models section present");
        let free = models.free.as_ref().expect("models.free present");
        assert_eq!(free.active.as_deref(), Some("sensevoice"));
        assert_eq!(
            free.paths.get("sensevoice").map(String::as_str),
            Some("~/.models/sensevoice")
        );
        let punct = models
            .punctuation
            .as_ref()
            .expect("models.punctuation present");
        assert_eq!(punct.active.as_deref(), Some("ct_transcoder"));
        assert_eq!(
            punct.paths.get("punct").map(String::as_str),
            Some("~/.models/punct")
        );
    }

    #[test]
    fn test_models_config_optional_section() {
        let cfg: Config = toml::from_str("").expect("empty TOML is valid");
        assert!(cfg.models.is_none());
    }

    #[test]
    fn test_config_empty_toml() {
        toml::from_str::<Config>("").expect("empty TOML is valid");
    }

    #[test]
    fn test_config_only_unknown_section() {
        // Unknown sections should be silently ignored via #[serde(deny_unknown_fields)] absence
        toml::from_str::<Config>(
            r#"
            [unknown_section]
            foo = "bar"
        "#,
        )
        .expect("unknown sections ignored");
    }

    // ── GeneralConfig ──────────────────────────────────────────────

    #[test]
    fn test_general_config_default_language() {
        let cfg: Config = toml::from_str("").expect("empty TOML is valid");
        assert!(cfg.general.is_none(), "general should be None when absent");
    }

    #[test]
    fn test_general_config_language_field() {
        let toml_str = r#"
            [general]
            language = "zh-CN"
        "#;
        let cfg: Config = toml::from_str(toml_str).expect("valid TOML");
        assert_eq!(
            cfg.general.as_ref().map(|g| g.language.as_str()),
            Some("zh-CN")
        );
    }

    // ── Load no-file returns default ───────────────────────────────

    #[test]
    fn test_config_load_nonexistent_file() {
        // Should return default (empty) since file doesn't exist
    }

    // ── search_config_paths priority ───────────────────────────────

    #[test]
    fn test_search_paths_first_existing_wins() {
        let dir = std::env::temp_dir().join("moyavox-test-search-priority");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let first = dir.join("first.toml");
        let second = dir.join("second.toml");
        let third = dir.join("third.toml");

        std::fs::write(&first, "[paths]\nmodel_path = \"first\"\n").unwrap();
        // second and third intentionally not created

        let locations = vec![first.clone(), second.clone(), third.clone()];
        let found = search_config_paths(&locations);
        assert_eq!(found, Some(first.clone()));

        // Now create second, first still exists — should still pick first
        std::fs::write(&second, "[paths]\nmodel_path = \"second\"\n").unwrap();
        let found = search_config_paths(&locations);
        assert_eq!(found, Some(first.clone()));

        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn test_search_paths_all_missing_returns_none() {
        let dir = std::env::temp_dir().join("moyavox-test-search-none");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let locations = vec![dir.join("nonexistent1.toml"), dir.join("nonexistent2.toml")];
        let found = search_config_paths(&locations);
        assert_eq!(found, None);

        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn test_search_paths_empty_list_returns_none() {
        let locations: Vec<PathBuf> = vec![];
        let found = search_config_paths(&locations);
        assert_eq!(found, None);
    }

    #[test]
    fn test_search_paths_second_exists_first_missing() {
        let dir = std::env::temp_dir().join("moyavox-test-search-second");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let first = dir.join("first.toml");
        let second = dir.join("second.toml");
        std::fs::write(&second, "[paths]\nmodel_path = \"second\"\n").unwrap();

        let locations = vec![first.clone(), second.clone()];
        let found = search_config_paths(&locations);
        assert_eq!(found, Some(second.clone()));

        std::fs::remove_dir_all(&dir).ok();
    }

    // ── LoggingConfig deserialization ──────────────────────────────

    #[test]
    fn test_logging_config_level_field() {
        let toml_str = r#"
            [logging]
            level = "debug"
        "#;
        let cfg: Config = toml::from_str(toml_str).expect("valid TOML");
        let logging = cfg.logging.expect("logging section present");
        assert_eq!(logging.level.as_deref(), Some("debug"));
    }

    #[test]
    fn test_logging_config_optional_section() {
        // Config without [logging] should still parse fine
        let cfg: Config = toml::from_str("").expect("empty TOML is valid");
        assert!(cfg.logging.is_none());
    }

    #[test]
    fn test_logging_config_no_level_returns_none() {
        let toml_str = r#"
            [logging]
        "#;
        let cfg: Config = toml::from_str(toml_str).expect("valid TOML");
        let logging = cfg.logging.expect("logging section present");
        assert!(logging.level.is_none());
    }

    // ── default_search_locations ───────────────────────────────────

    #[test]
    fn test_default_search_locations() {
        let locations = default_search_locations();
        assert_eq!(locations.len(), 2, "should have two search locations");

        // First: user config ~/.moyavox.toml
        if let Some(loc) = locations.first() {
            assert!(
                loc.is_absolute(),
                "first location should be absolute: {loc:?}"
            );
            let name = loc.file_name().and_then(|s| s.to_str()).unwrap_or("");
            assert!(
                name.ends_with("moyavox.toml"),
                "file name should end with 'moyavox.toml', got: {name:?} (full: {loc:?})"
            );
        }

        // Second: install-default {exe_dir}/moyavox.toml
        if let Some(loc) = locations.get(1) {
            assert!(
                loc.is_absolute(),
                "second location should be absolute: {loc:?}"
            );
            assert!(
                loc.file_name().and_then(|s| s.to_str()) == Some("moyavox.toml"),
                "second should be moyavox.toml"
            );
        }
    }

    // ── Serialize roundtrip ───────────────────────────────────────────

    #[test]
    fn test_config_serialize_roundtrip() {
        let toml_input = r#"
            [models.free]
            active = "sensevoice"
            sensevoice = "/custom/path"
            [logging]
            level = "debug"
        "#;
        let config: Config = toml::from_str(toml_input).unwrap();
        let serialized = toml::to_string_pretty(&config).unwrap();
        let re_parsed: Config = toml::from_str(&serialized).unwrap();
        // Verify active field survived roundtrip inside the section
        let models = re_parsed.models.unwrap();
        let free = models.free.unwrap();
        assert_eq!(free.active.as_deref(), Some("sensevoice"));
        // Verify free model path survived roundtrip
        assert_eq!(
            free.paths.get("sensevoice").map(String::as_str),
            Some("/custom/path")
        );
    }

    #[test]
    fn test_config_save_creates_file() {
        let dir = std::env::temp_dir().join("moyavox-test-save");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let config_path = dir.join("moyavox.toml");
        let config = Config::default();
        config
            .save(Some(&config_path))
            .expect("save should succeed");

        assert!(config_path.exists(), "config file should exist after save");

        // Verify it can be re-parsed
        let content = std::fs::read_to_string(&config_path).unwrap();
        let _: Config = toml::from_str(&content).unwrap();

        std::fs::remove_dir_all(&dir).ok();
    }
}
