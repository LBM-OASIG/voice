use std::env;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// Returns the platform-appropriate data directory.
///
/// Priority:
/// 1. `MOYAVOX_PATHS_DATA_DIR` environment variable (new naming convention, highest)
/// 2. `MOYAVOX_DATA_DIR` environment variable (fallback, backward compatible)
/// 3. Platform default: `%LOCALAPPDATA%/moyavox` (Windows),
///    `$XDG_DATA_HOME/moyavox` or `~/.local/share/moyavox` (Linux),
///    `~/Library/Application Support/moyavox` (macOS)
///
/// Creates the directory if it does not exist.
pub fn data_dir() -> PathBuf {
    // 1. Environment variable — new naming convention (highest)
    if let Ok(val) = env::var("MOYAVOX_PATHS_DATA_DIR") {
        let p = PathBuf::from(val.trim());
        ensure_dir_exists(&p).ok();
        return p;
    }
    // 1b. Old env var (fallback, backward compatible)
    if let Ok(val) = env::var("MOYAVOX_DATA_DIR") {
        let p = PathBuf::from(val.trim());
        ensure_dir_exists(&p).ok();
        return p;
    }
    // 2. Platform default
    let base = platform_data_dir();
    let path = base.join("moyavox");
    ensure_dir_exists(&path).ok();
    path
}

/// Platform-appropriate base data directory (no "moyavox" suffix).
fn platform_data_dir() -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        env::var("LOCALAPPDATA")
            .map(PathBuf::from)
            .expect("LOCALAPPDATA should be set on Windows")
    }
    #[cfg(target_os = "macos")]
    {
        env::var("HOME")
            .map(|h| PathBuf::from(h).join("Library").join("Application Support"))
            .expect("HOME should be set on macOS")
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        // Linux / Unix — XDG_DATA_HOME or ~/.local/share
        env::var("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|_| env::var("HOME").map(|h| PathBuf::from(h).join(".local").join("share")))
            .expect("HOME or XDG_DATA_HOME should be set on Unix")
    }
}

/// Returns the session (temporary) directory.
///
/// If `override_path` is `Some`, uses that path instead of the default.
/// Default: `<std::env::temp_dir()>/moyavox`
///
/// Creates the directory if it does not exist.
pub fn session_dir(override_path: Option<&Path>) -> PathBuf {
    let path = match override_path {
        Some(custom) => custom.to_path_buf(),
        None => env::temp_dir().join("moyavox"),
    };
    ensure_dir_exists(&path).ok();
    path
}

/// Returns the user's home / profile directory.
///
/// Priority:
/// 1. `USERPROFILE` (Windows convention)
/// 2. `HOME` (Unix convention)
/// 3. Current directory (last resort)
pub fn get_userprofile_dir() -> PathBuf {
    env::var("USERPROFILE")
        .or_else(|_| env::var("HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("."))
}

/// Creates a directory (and all parent directories) if it does not exist.
pub fn ensure_dir_exists(path: &Path) -> io::Result<()> {
    fs::create_dir_all(path)
}

// ─── Tests ─────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// Serializes env-var-modifying tests to prevent parallel races.
    static DIR_ENV_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn data_dir_respects_env_override() {
        let _lock = DIR_ENV_LOCK.lock().unwrap();
        let custom = env::temp_dir().join("moyavox-test-data-dir");
        unsafe {
            env::set_var("MOYAVOX_DATA_DIR", &custom);
        }
        let result = data_dir();
        unsafe {
            env::remove_var("MOYAVOX_DATA_DIR");
        }
        assert_eq!(result, custom);
        let _ = fs::remove_dir_all(&custom);
    }

    #[test]
    fn data_dir_new_name_takes_priority() {
        let _lock = DIR_ENV_LOCK.lock().unwrap();
        let custom_new = env::temp_dir().join("moyavox-test-data-dir-new");
        let custom_old = env::temp_dir().join("moyavox-test-data-dir-old");
        unsafe {
            env::set_var("MOYAVOX_PATHS_DATA_DIR", &custom_new);
        }
        unsafe {
            env::set_var("MOYAVOX_DATA_DIR", &custom_old);
        }
        let result = data_dir();
        unsafe {
            env::remove_var("MOYAVOX_PATHS_DATA_DIR");
        }
        unsafe {
            env::remove_var("MOYAVOX_DATA_DIR");
        }
        assert_eq!(
            result, custom_new,
            "MOYAVOX_PATHS_DATA_DIR should win over MOYAVOX_DATA_DIR"
        );
        let _ = fs::remove_dir_all(&custom_new);
        let _ = fs::remove_dir_all(&custom_old);
    }

    #[test]
    fn data_dir_old_name_fallback() {
        let _lock = DIR_ENV_LOCK.lock().unwrap();
        let custom_old = env::temp_dir().join("moyavox-test-data-dir-old-fb");
        std::env::remove_var("MOYAVOX_PATHS_DATA_DIR");
        std::env::set_var("MOYAVOX_DATA_DIR", &custom_old);
        let result = data_dir();
        std::env::remove_var("MOYAVOX_DATA_DIR");
        assert_eq!(
            result, custom_old,
            "MOYAVOX_DATA_DIR should be used when MOYAVOX_PATHS_DATA_DIR is absent"
        );
        let _ = fs::remove_dir_all(&custom_old);
    }

    #[test]
    fn session_dir_defaults_to_temp() {
        let result = session_dir(None);
        assert!(
            result.to_string_lossy().contains("moyavox"),
            "Default session dir should contain 'moyavox', got: {}",
            result.display()
        );
    }

    #[test]
    fn session_dir_accepts_custom_override() {
        let custom = env::temp_dir().join("moyavox-session-custom");
        let result = session_dir(Some(&custom));
        assert_eq!(result, custom);
        let _ = fs::remove_dir_all(&custom);
    }

    #[test]
    fn ensure_dir_exists_creates_dirs() {
        let tmp = env::temp_dir().join("moyavox-test-ensure-dir");
        let _ = fs::remove_dir_all(&tmp);
        assert!(!tmp.exists());
        ensure_dir_exists(&tmp).unwrap();
        assert!(tmp.exists(), "Directory should be created");
        assert!(tmp.is_dir(), "Path should be a directory");
        fs::remove_dir_all(&tmp).ok();
    }

    // ── get_userprofile_dir ─────────────────────────────────────────

    #[test]
    fn get_userprofile_uses_userprofile_first() {
        let _lock = DIR_ENV_LOCK.lock().unwrap();
        let saved = env::var("USERPROFILE").ok();
        let saved_home = env::var("HOME").ok();

        let tmp = env::temp_dir().join("moyavox-test-up-userprofile");
        unsafe {
            env::set_var("USERPROFILE", &tmp);
        }
        unsafe {
            env::remove_var("HOME");
        }

        assert_eq!(get_userprofile_dir(), tmp);

        // Restore
        match saved {
            Some(v) => unsafe {
                env::set_var("USERPROFILE", &v);
            },
            None => unsafe {
                env::remove_var("USERPROFILE");
            },
        }
        match saved_home {
            Some(v) => unsafe {
                env::set_var("HOME", &v);
            },
            None => unsafe {
                env::remove_var("HOME");
            },
        }
    }

    #[test]
    fn get_userprofile_falls_back_to_home() {
        let _lock = DIR_ENV_LOCK.lock().unwrap();
        let saved = env::var("USERPROFILE").ok();
        let saved_home = env::var("HOME").ok();

        unsafe {
            env::remove_var("USERPROFILE");
        }
        let tmp = env::temp_dir().join("moyavox-test-up-home");
        unsafe {
            env::set_var("HOME", &tmp);
        }

        assert_eq!(get_userprofile_dir(), tmp);

        // Restore
        match saved {
            Some(v) => unsafe {
                env::set_var("USERPROFILE", &v);
            },
            None => unsafe {
                env::remove_var("USERPROFILE");
            },
        }
        match saved_home {
            Some(v) => unsafe {
                env::set_var("HOME", &v);
            },
            None => unsafe {
                env::remove_var("HOME");
            },
        }
    }

    #[test]
    fn get_userprofile_returns_dot_when_neither_set() {
        let _lock = DIR_ENV_LOCK.lock().unwrap();
        let saved = env::var("USERPROFILE").ok();
        let saved_home = env::var("HOME").ok();

        unsafe {
            env::remove_var("USERPROFILE");
        }
        unsafe {
            env::remove_var("HOME");
        }

        assert_eq!(get_userprofile_dir(), PathBuf::from("."));

        // Restore
        match saved {
            Some(v) => unsafe {
                env::set_var("USERPROFILE", &v);
            },
            None => unsafe {
                env::remove_var("USERPROFILE");
            },
        }
        match saved_home {
            Some(v) => unsafe {
                env::set_var("HOME", &v);
            },
            None => unsafe {
                env::remove_var("HOME");
            },
        }
    }
}
