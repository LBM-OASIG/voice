use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Strip the Windows `\\?\` extended-length path prefix for cleaner display.
///
/// On Windows, `std::fs::canonicalize` adds `\\?\` to paths. While this is
/// sometimes necessary for long paths, it is distracting in user-facing output.
pub fn display_path(path: &Path) -> String {
    let s = path.to_string_lossy();
    s.strip_prefix(r"\\?\").unwrap_or(&s).to_string()
}

/// Create the temporary directory if it doesn't exist, and return its
/// canonical (absolute) path.
pub fn ensure_temp_dir(temp_dir: &str) -> PathBuf {
    let path = PathBuf::from(temp_dir);
    fs::create_dir_all(&path).expect("failed to create temp directory");
    fs::canonicalize(&path).unwrap_or(path)
}

/// Return the path to the PID file within the temporary directory.
pub fn pid_path(temp_dir: &Path) -> PathBuf {
    temp_dir.join("moyavox.pid")
}

/// Return the path to the WAV file within the temporary directory.
///
/// If a `moyavox.wavpath` metadata file exists (written by `write_wav_info`),
/// the stored filename is used so `start` and `stop` agree on the path.
/// Otherwise falls back to `moyavox.wav` for backward compatibility.
pub fn wav_path(temp_dir: &Path) -> PathBuf {
    let info = wav_info_path(temp_dir);
    if let Ok(name) = fs::read_to_string(&info) {
        let name = name.trim();
        if !name.is_empty() {
            return temp_dir.join(name);
        }
    }
    temp_dir.join("moyavox.wav")
}

/// Return the path to the stop-signal file within the temporary directory.
pub fn signal_path(temp_dir: &Path) -> PathBuf {
    temp_dir.join("moyavox.signal")
}

/// Return the path to the model-info file within the temporary directory.
///
/// This file stores the ASR model name written by `start_recording` so that
/// `stop_and_transcribe` can route to the correct model across processes.
pub fn model_path(temp_dir: &Path) -> PathBuf {
    temp_dir.join(".model")
}

/// Write the ASR model name into `{temp_dir}/.model`.
///
/// The model name is written as a plain text string (e.g. `"sensevoice"`).
pub fn write_model(temp_dir: &Path, model_name: &str) {
    let _ = std::fs::write(model_path(temp_dir), model_name);
}

/// Read the ASR model name from `{temp_dir}/.model`.
///
/// Returns `None` when the file is missing or empty.
pub fn read_model(temp_dir: &Path) -> Option<String> {
    let path = model_path(temp_dir);
    if !path.exists() {
        return None;
    }
    let content = std::fs::read_to_string(&path).ok()?;
    let trimmed = content.trim().to_string();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed)
    }
}

/// Write the given PID into `<temp_dir>/moyavox.pid`.
pub fn write_pid(temp_dir: &Path, pid: u32) {
    let path = pid_path(temp_dir);
    fs::write(&path, pid.to_string()).expect("failed to write PID file");
}

/// Read the PID from `<temp_dir>/moyavox.pid`.
///
/// Returns `None` when the file is missing or its content is not a valid u32.
pub fn read_pid(temp_dir: &Path) -> Option<u32> {
    let path = pid_path(temp_dir);
    if !path.exists() {
        return None;
    }
    let content = fs::read_to_string(&path).ok()?;
    content.trim().parse::<u32>().ok()
}

/// Return `true` when a process with the stored PID is currently running.
///
/// On Windows this uses `tasklist`; on other platforms it uses `ps`.
pub fn is_recording(temp_dir: &Path) -> bool {
    let pid = match read_pid(temp_dir) {
        Some(pid) => pid,
        None => return false,
    };

    #[cfg(target_os = "windows")]
    {
        let output = std::process::Command::new("tasklist")
            .args(["/FI", &format!("PID eq {}", pid), "/NH"])
            .output();
        match output {
            Ok(o) => {
                let stdout = String::from_utf8_lossy(&o.stdout);
                stdout.contains(&pid.to_string())
            }
            Err(_) => false,
        }
    }

    #[cfg(not(target_os = "windows"))]
    {
        let output = std::process::Command::new("ps")
            .args(["-p", &pid.to_string(), "-o", "pid="])
            .output();
        match output {
            Ok(o) => {
                let stdout = String::from_utf8_lossy(&o.stdout);
                stdout.trim() == pid.to_string()
            }
            Err(_) => false,
        }
    }
}

/// Remove the PID file when the owning process is no longer alive.
pub fn clean_stale_pid(temp_dir: &Path) {
    let path = pid_path(temp_dir);
    if path.exists() && !is_recording(temp_dir) {
        fs::remove_file(&path).ok();
    }
}

/// Create the stop-signal file so that a waiting recording process will stop.
pub fn create_stop_signal(temp_dir: &Path) {
    let path = signal_path(temp_dir);
    fs::write(&path, b"stop").expect("failed to write stop signal");
}

/// Block until the stop-signal file appears, then remove it.
pub fn wait_for_stop_signal(temp_dir: &Path) {
    let path = signal_path(temp_dir);
    while !path.exists() {
        std::thread::sleep(Duration::from_millis(100));
    }
    // Signal received — clean up the file.
    fs::remove_file(&path).ok();
}

/// Return the path to the WAV-info metadata file within the temporary directory.
///
/// This file stores the actual WAV filename used by the current recording
/// session (e.g. `moyavox-1745500000.wav`), so that both `start_recording`
/// and `stop_and_transcribe` can agree on the path without hardcoding.
fn wav_info_path(temp_dir: &Path) -> PathBuf {
    temp_dir.join("moyavox.wavpath")
}

/// Write the WAV filename so `wav_path()` can find it across processes.
pub fn write_wav_info(temp_dir: &Path) {
    let wav_name = format!(
        "moyavox-{}.wav",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs()
    );
    let _ = fs::write(wav_info_path(temp_dir), &wav_name);
}

/// Remove all transient files (PID, WAV, signal, wavpath info, model info) from the temp dir.
pub fn cleanup(temp_dir: &Path) {
    let _ = fs::remove_file(pid_path(temp_dir));
    let _ = fs::remove_file(wav_path(temp_dir));
    let _ = fs::remove_file(signal_path(temp_dir));
    let _ = fs::remove_file(wav_info_path(temp_dir));
    let _ = fs::remove_file(model_path(temp_dir));
}

// ─── Tests ─────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn test_ensure_temp_dir_creates_directory() {
        let temp_dir = "test_moyavox_ensure_dir";
        let path = ensure_temp_dir(temp_dir);
        assert!(path.exists(), "Directory should exist");
        assert!(path.is_dir(), "Path should be a directory");
        fs::remove_dir_all(&path).ok();
    }

    #[test]
    fn test_pid_path_format() {
        let temp_dir = Path::new("test_dir");
        let path = pid_path(temp_dir);
        assert_eq!(path, temp_dir.join("moyavox.pid"));
    }

    #[test]
    fn test_wav_path_format() {
        let temp_dir = Path::new("test_dir");
        let path = wav_path(temp_dir);
        assert_eq!(path, temp_dir.join("moyavox.wav"));
    }

    #[test]
    fn test_signal_path_format() {
        let temp_dir = Path::new("test_dir");
        let path = signal_path(temp_dir);
        assert_eq!(path, temp_dir.join("moyavox.signal"));
    }

    #[test]
    fn test_write_and_read_pid() {
        let temp_dir = ensure_temp_dir("test_pid_rw");
        let pid: u32 = 12345;
        write_pid(&temp_dir, pid);
        let result = read_pid(&temp_dir);
        assert_eq!(result, Some(pid), "Should read back the written PID");
        fs::remove_dir_all(&temp_dir).ok();
    }

    #[test]
    fn test_read_pid_file_not_found() {
        let temp_dir = Path::new("nonexistent_dir_for_pid_test");
        let result = read_pid(temp_dir);
        assert_eq!(result, None, "Should return None when no PID file");
    }

    #[test]
    fn test_clean_stale_pid_removes_file() {
        let temp_dir = ensure_temp_dir("test_clean_stale");
        // PID that is extremely unlikely to be running on any system.
        write_pid(&temp_dir, 999_999_999);
        assert!(pid_path(&temp_dir).exists(), "PID file should exist");
        clean_stale_pid(&temp_dir);
        assert!(!pid_path(&temp_dir).exists(), "PID file should be removed");
        fs::remove_dir_all(&temp_dir).ok();
    }

    #[test]
    fn test_create_stop_signal_creates_file() {
        let temp_dir = ensure_temp_dir("test_signal_create");
        create_stop_signal(&temp_dir);
        let sig_path = signal_path(&temp_dir);
        assert!(sig_path.exists(), "Signal file should exist");
        fs::remove_dir_all(&temp_dir).ok();
    }

    #[test]
    fn test_wait_for_stop_signal_waits_and_cleans() {
        let temp_dir = ensure_temp_dir("test_signal_wait");
        let sig_path = signal_path(&temp_dir);

        let d = temp_dir.to_path_buf();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(100));
            create_stop_signal(&d);
        });

        wait_for_stop_signal(&temp_dir);
        assert!(
            !sig_path.exists(),
            "Signal file should be cleaned up after wait"
        );
        fs::remove_dir_all(&temp_dir).ok();
    }

    #[test]
    fn test_cleanup_removes_all() {
        let temp_dir = ensure_temp_dir("test_cleanup_all");
        write_pid(&temp_dir, 12345);
        create_stop_signal(&temp_dir);
        cleanup(&temp_dir);
        assert!(!pid_path(&temp_dir).exists(), "PID file should be removed");
        assert!(
            !signal_path(&temp_dir).exists(),
            "Signal file should be removed"
        );
        fs::remove_dir_all(&temp_dir).ok();
    }

    #[test]
    fn test_is_recording_no_pid_returns_false() {
        let temp_dir = ensure_temp_dir("test_is_recording");
        assert!(!is_recording(&temp_dir), "Should be false without PID file");
        fs::remove_dir_all(&temp_dir).ok();
    }

    // ── Model file (.model) ───────────────────────────────────────────

    #[test]
    fn test_model_path_format() {
        let temp_dir = Path::new("test_dir");
        let path = model_path(temp_dir);
        assert_eq!(path, temp_dir.join(".model"));
    }

    #[test]
    fn test_write_and_read_model() {
        let temp_dir = ensure_temp_dir("test_model_rw");
        write_model(&temp_dir, "sensevoice");
        let result = read_model(&temp_dir);
        assert_eq!(result, Some("sensevoice".to_string()));
        fs::remove_dir_all(&temp_dir).ok();
    }

    #[test]
    fn test_read_model_not_found() {
        let temp_dir = Path::new("nonexistent_dir_for_model_test");
        let result = read_model(temp_dir);
        assert_eq!(result, None, "Should return None when no .model file");
    }

    #[test]
    fn test_cleanup_removes_model_file() {
        let temp_dir = ensure_temp_dir("test_cleanup_model");
        write_model(&temp_dir, "sensevoice");
        assert!(model_path(&temp_dir).exists(), ".model file should exist");
        cleanup(&temp_dir);
        assert!(
            !model_path(&temp_dir).exists(),
            ".model file should be removed by cleanup"
        );
        fs::remove_dir_all(&temp_dir).ok();
    }
}
