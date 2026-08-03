//! Unified structured logging facade for moyavox.
//!
//! Uses `log` crate with a custom `MoyavoxLogger` that writes timestamped,
//! PID-prefixed entries to both stderr and a log file.
//!
//! Log file: `{temp_dir}/moyavox/moyavox-free.log`
//! Truncation: 1MB max per file (no rotation archive).

use log::{LevelFilter, Metadata, Record};
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::OnceLock;

static LOGGER: OnceLock<MoyavoxLogger> = OnceLock::new();

/// Custom logger that writes to stderr + file with format:
/// `[timestamp] [PID] [LEVEL module] message\n`
struct MoyavoxLogger {
    level: LevelFilter,
    file: Mutex<File>,
    path: PathBuf,
}

impl log::Log for MoyavoxLogger {
    fn enabled(&self, metadata: &Metadata) -> bool {
        metadata.level() <= self.level
    }

    fn log(&self, record: &Record) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let timestamp = chrono_format();
        let pid = std::process::id();
        let level = record.level();
        let target = record.target();
        let msg = record.args();
        let line = format!("[{timestamp}] [PID {pid}] [{level} {target}] {msg}\n");

        // Write to stderr
        let _ = write!(std::io::stderr().lock(), "{line}");

        // Write to file (best-effort)
        if let Ok(mut file) = self.file.lock() {
            if let Ok(metadata) = file.metadata() {
                if metadata.len() > MAX_LOG_SIZE {
                    *file = reopen_or_append(&self.path);
                }
            }
            let _ = writeln!(file, "{}", line.trim_end());
        }
    }

    fn flush(&self) {
        let _ = std::io::stderr().flush();
        if let Ok(mut file) = self.file.lock() {
            let _ = file.flush();
        }
    }
}

const MAX_LOG_SIZE: u64 = 1_048_576;

fn reopen_or_append(path: &PathBuf) -> File {
    OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(path)
        .unwrap_or_else(|_| {
            OpenOptions::new()
                .create(true)
                .append(true)
                .open(path)
                .expect("Failed to reopen log file")
        })
}

/// 返回系统本地时区相对于 UTC 的偏移秒数。
/// 正值表示本地时间比 UTC 早（东区），负值表示比 UTC 晚（西区）。
fn local_offset_secs() -> i32 {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Time::{
            GetTimeZoneInformation, TIME_ZONE_ID_INVALID, TIME_ZONE_INFORMATION,
        };
        let mut tz_info: TIME_ZONE_INFORMATION = unsafe { std::mem::zeroed() };
        let result = unsafe { GetTimeZoneInformation(&mut tz_info) };
        if result == TIME_ZONE_ID_INVALID {
            return 0;
        }
        let bias = tz_info.Bias;
        const TZ_ID_DAYLIGHT: u32 = 2;
        if result == TZ_ID_DAYLIGHT {
            -(bias as i32 + tz_info.DaylightBias as i32) * 60
        } else {
            -(bias as i32) * 60
        }
    }
    #[cfg(not(windows))]
    {
        0 // 非 Windows 平台暂回退 UTC
    }
}

/// Format the current time as `YYYY-MM-DD HH:MM:SS+HH:MM` using pure Rust
/// with system local timezone offset (no chrono dependency needed).
fn chrono_format() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let utc_secs = now.as_secs();
    let offset = local_offset_secs();

    let local_secs = if offset >= 0 {
        utc_secs + offset as u64
    } else {
        utc_secs - offset.unsigned_abs() as u64
    };

    let days = local_secs / 86_400;
    let remaining = local_secs % 86_400;
    let hours = remaining / 3_600;
    let remaining = remaining % 3_600;
    let minutes = remaining / 60;
    let seconds = remaining % 60;

    let offset_hours = offset / 3600;
    let offset_minutes = (offset.abs() % 3600) / 60;
    let offset_sign = if offset >= 0 { '+' } else { '-' };

    let (year, month, day) = days_to_date(days);
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}{}{:02}:{:02}",
        year,
        month,
        day,
        hours,
        minutes,
        seconds,
        offset_sign,
        offset_hours.abs(),
        offset_minutes
    )
}

// Hinnant algorithm for day-of-epoch to civil date
fn days_to_date(days: u64) -> (u64, u64, u64) {
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z % 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + 3 - if mp >= 10 { 12 } else { 0 };
    let y = if m <= 2 { y + 1 } else { y };
    (y, m, d)
}

/// Resolve the effective log level by priority:
/// 1. `MOYAVOX_LOG` env var (highest)
/// 2. `RUST_LOG` env var
/// 3. TOML config level
/// 4. Built-in default: `info`
fn resolve_level(config_level: Option<&str>) -> LevelFilter {
    // 1. Env (highest) — new naming convention MOYAVOX_{TOML路径全大写}
    if let Ok(val) = std::env::var("MOYAVOX_LOGGING_LEVEL") {
        return val.parse().unwrap_or(LevelFilter::Info);
    }
    // 1b. Old env var (fallback, kept for backward compatibility)
    if let Ok(val) = std::env::var("MOYAVOX_LOG") {
        return val.parse().unwrap_or(LevelFilter::Info);
    }
    if let Ok(val) = std::env::var("RUST_LOG") {
        return val.parse().unwrap_or(LevelFilter::Info);
    }
    // 2. TOML
    if let Some(level) = config_level {
        if let Ok(lf) = level.parse() {
            return lf;
        }
    }
    // 3. Default
    LevelFilter::Info
}

fn log_dir() -> PathBuf {
    std::env::temp_dir().join("moyavox")
}

/// Initialize the global logger.
///
/// Must be called once at process startup, before any `log!` macros.
/// Safe to call multiple times — subsequent calls are no-ops.
pub fn init_logging(config_level: Option<&str>) {
    if LOGGER.get().is_some() {
        return; // Already initialized
    }

    let level = resolve_level(config_level);
    let dir = log_dir();
    let path = dir.join("moyavox-free.log");

    // Ensure the log directory exists
    let _ = fs::create_dir_all(&dir);

    let file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .expect("Failed to open log file");

    let logger = MoyavoxLogger {
        level,
        file: Mutex::new(file),
        path,
    };

    // Leak the logger to get a 'static reference for the log crate.
    let _ = LOGGER.set(logger);
    // Unwrap safety: we just checked is_some() above.
    let logger_ref: &'static MoyavoxLogger = LOGGER.get().unwrap();
    let _ = log::set_logger(logger_ref);
    log::set_max_level(level);
}

// ═══════════════════════════════════════════════════════════════════════
// Tests
// ═══════════════════════════════════════════════════════════════════════
// Tests
// ═══════════════════════════════════════════════════════════════════════

#[cfg(test)]
mod tests {
    use super::*;
    use log::Log;
    use std::sync::Mutex;

    /// Serializes env-var-modifying tests to prevent parallel races.
    static LOG_ENV_LOCK: Mutex<()> = Mutex::new(());

    // ── resolve_level ──────────────────────────────────────────────

    #[test]
    fn test_resolve_level_default_is_info() {
        let _lock = LOG_ENV_LOCK.lock().unwrap();
        // When neither MOYAVOX_LOG nor RUST_LOG is set, should return Info
        let saved_moyavox = std::env::var("MOYAVOX_LOG").ok();
        let saved_rust = std::env::var("RUST_LOG").ok();
        std::env::remove_var("MOYAVOX_LOG");
        std::env::remove_var("RUST_LOG");

        let level = resolve_level(None);

        // Restore before asserting
        if let Some(v) = saved_moyavox {
            std::env::set_var("MOYAVOX_LOG", v);
        }
        if let Some(v) = saved_rust {
            std::env::set_var("RUST_LOG", v);
        }

        assert_eq!(level, LevelFilter::Info);
    }

    #[test]
    fn test_resolve_level_moyavox_log_takes_priority() {
        let _lock = LOG_ENV_LOCK.lock().unwrap();
        // MOYAVOX_LOG should take priority over RUST_LOG
        let saved_moyavox = std::env::var("MOYAVOX_LOG").ok();
        let saved_rust = std::env::var("RUST_LOG").ok();

        std::env::set_var("MOYAVOX_LOG", "debug");
        std::env::set_var("RUST_LOG", "warn");

        let level = resolve_level(None);

        // Restore
        if let Some(v) = saved_moyavox {
            std::env::set_var("MOYAVOX_LOG", v);
        } else {
            std::env::remove_var("MOYAVOX_LOG");
        }
        if let Some(v) = saved_rust {
            std::env::set_var("RUST_LOG", v);
        } else {
            std::env::remove_var("RUST_LOG");
        }

        assert_eq!(level, LevelFilter::Debug);
    }

    #[test]
    fn test_resolve_level_rust_log_fallback() {
        let _lock = LOG_ENV_LOCK.lock().unwrap();
        // When MOYAVOX_LOG is unset but RUST_LOG is set, should use RUST_LOG
        let saved_moyavox = std::env::var("MOYAVOX_LOG").ok();
        let saved_rust = std::env::var("RUST_LOG").ok();

        std::env::remove_var("MOYAVOX_LOG");
        std::env::set_var("RUST_LOG", "trace");

        let level = resolve_level(None);

        // Restore
        if let Some(v) = saved_moyavox {
            std::env::set_var("MOYAVOX_LOG", v);
        }
        if let Some(v) = saved_rust {
            std::env::set_var("RUST_LOG", v);
        } else {
            std::env::remove_var("RUST_LOG");
        }

        assert_eq!(level, LevelFilter::Trace);
    }

    #[test]
    fn test_resolve_level_invalid_env_falls_back_to_info() {
        let _lock = LOG_ENV_LOCK.lock().unwrap();
        // When env var has invalid value, should default to Info
        let saved_moyavox = std::env::var("MOYAVOX_LOG").ok();

        std::env::set_var("MOYAVOX_LOG", "not-a-valid-level");

        let level = resolve_level(None);

        if let Some(v) = saved_moyavox {
            std::env::set_var("MOYAVOX_LOG", v);
        } else {
            std::env::remove_var("MOYAVOX_LOG");
        }

        assert_eq!(level, LevelFilter::Info);
    }

    #[test]
    fn test_resolve_level_toml_over_default() {
        let _lock = LOG_ENV_LOCK.lock().unwrap();
        let saved_moyavox = std::env::var("MOYAVOX_LOG").ok();
        let saved_rust = std::env::var("RUST_LOG").ok();
        std::env::remove_var("MOYAVOX_LOG");
        std::env::remove_var("RUST_LOG");
        let level = resolve_level(Some("warn"));
        if let Some(v) = saved_moyavox {
            std::env::set_var("MOYAVOX_LOG", v);
        }
        if let Some(v) = saved_rust {
            std::env::set_var("RUST_LOG", v);
        }
        assert_eq!(level, LevelFilter::Warn);
    }

    #[test]
    fn test_resolve_level_env_over_toml() {
        let _lock = LOG_ENV_LOCK.lock().unwrap();
        let saved = std::env::var("MOYAVOX_LOG").ok();
        std::env::set_var("MOYAVOX_LOG", "error");
        let level = resolve_level(Some("debug"));
        if let Some(v) = saved {
            std::env::set_var("MOYAVOX_LOG", v);
        } else {
            std::env::remove_var("MOYAVOX_LOG");
        }
        assert_eq!(level, LevelFilter::Error);
    }

    // ── Dual-read (MOYAVOX_LOGGING_LEVEL + MOYAVOX_LOG fallback) ──

    #[test]
    fn test_resolve_level_new_name_takes_priority() {
        let _lock = LOG_ENV_LOCK.lock().unwrap();
        // MOYAVOX_LOGGING_LEVEL (new) should be checked before MOYAVOX_LOG (old)
        let saved_new = std::env::var("MOYAVOX_LOGGING_LEVEL").ok();
        let saved_old = std::env::var("MOYAVOX_LOG").ok();
        let saved_rust = std::env::var("RUST_LOG").ok();

        std::env::set_var("MOYAVOX_LOGGING_LEVEL", "debug");
        std::env::set_var("MOYAVOX_LOG", "warn");
        std::env::remove_var("RUST_LOG");

        let level = resolve_level(None);

        // Restore
        if let Some(v) = saved_new {
            std::env::set_var("MOYAVOX_LOGGING_LEVEL", v);
        } else {
            std::env::remove_var("MOYAVOX_LOGGING_LEVEL");
        }
        if let Some(v) = saved_old {
            std::env::set_var("MOYAVOX_LOG", v);
        } else {
            std::env::remove_var("MOYAVOX_LOG");
        }
        if let Some(v) = saved_rust {
            std::env::set_var("RUST_LOG", v);
        } else {
            std::env::remove_var("RUST_LOG");
        }

        assert_eq!(level, LevelFilter::Debug);
    }

    #[test]
    fn test_resolve_level_old_name_fallback() {
        let _lock = LOG_ENV_LOCK.lock().unwrap();
        // When MOYAVOX_LOGGING_LEVEL is absent, MOYAVOX_LOG should still work
        let saved_new = std::env::var("MOYAVOX_LOGGING_LEVEL").ok();
        let saved_old = std::env::var("MOYAVOX_LOG").ok();
        let saved_rust = std::env::var("RUST_LOG").ok();

        std::env::remove_var("MOYAVOX_LOGGING_LEVEL");
        std::env::set_var("MOYAVOX_LOG", "trace");
        std::env::remove_var("RUST_LOG");

        let level = resolve_level(None);

        // Restore
        if let Some(v) = saved_new {
            std::env::set_var("MOYAVOX_LOGGING_LEVEL", v);
        } else {
            std::env::remove_var("MOYAVOX_LOGGING_LEVEL");
        }
        if let Some(v) = saved_old {
            std::env::set_var("MOYAVOX_LOG", v);
        } else {
            std::env::remove_var("MOYAVOX_LOG");
        }
        if let Some(v) = saved_rust {
            std::env::set_var("RUST_LOG", v);
        } else {
            std::env::remove_var("RUST_LOG");
        }

        assert_eq!(level, LevelFilter::Trace);
    }

    // ── Integration: init_logging with env var ─────────────────────

    #[test]
    fn test_log_level_warn_filters_info() {
        let _lock = LOG_ENV_LOCK.lock().unwrap();
        // Verify that when MOYAVOX_LOG=warn, the logger is set up with Warn
        let saved_moyavox = std::env::var("MOYAVOX_LOG").ok();
        let saved_rust = std::env::var("RUST_LOG").ok();

        std::env::set_var("MOYAVOX_LOG", "warn");
        std::env::remove_var("RUST_LOG");

        let level = resolve_level(None);
        assert_eq!(level, LevelFilter::Warn);

        // Check log::max_level is set correctly after init
        // (can only init once due to OnceLock, so just check resolve_level)

        // Verify enabled() works
        let logger = MoyavoxLogger {
            level: LevelFilter::Warn,
            file: Mutex::new(
                std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(std::env::temp_dir().join("_test_moyavox_warn.log"))
                    .unwrap(),
            ),
            path: std::env::temp_dir().join("_test_moyavox_warn.log"),
        };
        assert!(!logger.enabled(
            &log::Record::builder()
                .args(format_args!("test"))
                .level(log::Level::Info)
                .target("test")
                .build()
                .metadata()
        ));
        assert!(logger.enabled(
            &log::Record::builder()
                .args(format_args!("test"))
                .level(log::Level::Warn)
                .target("test")
                .build()
                .metadata()
        ));
        assert!(logger.enabled(
            &log::Record::builder()
                .args(format_args!("test"))
                .level(log::Level::Error)
                .target("test")
                .build()
                .metadata()
        ));

        // Cleanup test log
        let _ = std::fs::remove_file(std::env::temp_dir().join("_test_moyavox_warn.log"));

        // Restore
        if let Some(v) = saved_moyavox {
            std::env::set_var("MOYAVOX_LOG", v);
        }
        if let Some(v) = saved_rust {
            std::env::set_var("RUST_LOG", v);
        }
    }

    #[test]
    fn test_log_level_default_info_passes_info() {
        let logger = MoyavoxLogger {
            level: LevelFilter::Info,
            file: Mutex::new(
                std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(std::env::temp_dir().join("_test_moyavox_info.log"))
                    .unwrap(),
            ),
            path: std::env::temp_dir().join("_test_moyavox_info.log"),
        };
        assert!(logger.enabled(
            &log::Record::builder()
                .args(format_args!("test"))
                .level(log::Level::Info)
                .target("test")
                .build()
                .metadata()
        ));
        assert!(!logger.enabled(
            &log::Record::builder()
                .args(format_args!("test"))
                .level(log::Level::Debug)
                .target("test")
                .build()
                .metadata()
        ));

        let _ = std::fs::remove_file(std::env::temp_dir().join("_test_moyavox_info.log"));
    }

    // ── local_offset_secs ────────────────────────────────────────

    #[test]
    fn test_local_offset_secs_in_range() {
        let offset = local_offset_secs();
        assert!(
            offset >= -86_399 && offset <= 86_399,
            "offset {} out of valid range",
            offset
        );
    }

    #[test]
    fn test_local_offset_secs_divisible_by_60() {
        let offset = local_offset_secs();
        assert!(
            offset % 60 == 0,
            "offset {} not divisible by 60 (whole minutes)",
            offset
        );
    }

    // ── chrono_format ────────────────────────────────────────────

    #[test]
    fn test_chrono_format_contains_offset() {
        let output = chrono_format();
        assert!(
            output.len() >= 25,
            "chrono_format() output '{}' too short for local time with offset",
            output
        );
        let sign = output.as_bytes()[19] as char;
        assert!(
            sign == '+' || sign == '-',
            "chrono_format() output '{}': expected + or - at position 19 for offset, got '{}'",
            output,
            sign
        );
    }

    #[test]
    fn test_chrono_format_starts_with_date() {
        let output = chrono_format();
        assert_eq!(
            output.len(),
            25,
            "chrono_format() output len: expected 25 (YYYY-MM-DD HH:MM:SS+HH:MM)"
        );
        assert!(
            output.starts_with("2"),
            "should start with year 2xxx, got: {}",
            output
        );
        assert_eq!(&output[4..5], "-", "position 4 should be '-' after year");
        assert_eq!(
            &output[10..11],
            " ",
            "position 10 should be space after date"
        );
        assert_eq!(
            &output[13..14],
            ":",
            "position 13 should be ':' after hours"
        );
        assert_eq!(
            &output[16..17],
            ":",
            "position 16 should be ':' after minutes"
        );
    }
}
