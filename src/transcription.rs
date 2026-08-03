use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::{Duration, Instant};

use crate::chinese_num::print_transcription;
use crate::config;

// Punctuation model directory name (under moyavox/.models/)
const PUNCT_MODEL_DIR: &str = "ct-transformer-zh-en";

// ─── Helper functions ─────────────────────────────────────────────────────────

/// Resolve the SenseVoice model directory.
///
/// Priority (first match wins):
/// 1. `MOYAVOX_MODELS_FREE_SENSEVOICE` environment variable
/// 2. `[models.free]` TOML config override (key: "sensevoice")
/// 3. `data_dir()/models/sensevoice/` (cross-platform default, if exists)
/// 4. `{get_userprofile_dir()}/moyavox/.models/sensevoice/` (final fallback, with moyavox namespace)
pub(crate) fn resolve_model_dir(
    free_models: Option<&std::collections::HashMap<String, String>>,
) -> PathBuf {
    // 1. Env var
    if let Ok(path) = std::env::var("MOYAVOX_MODELS_FREE_SENSEVOICE") {
        let trimmed = path.trim();
        if !trimmed.is_empty() {
            let p = PathBuf::from(trimmed);
            if p.is_dir() {
                return p;
            }
            if p.extension().map_or(false, |ext| ext == "onnx") {
                if let Some(parent) = p.parent() {
                    if !parent.as_os_str().is_empty() {
                        return parent.to_path_buf();
                    }
                }
            }
            return p;
        }
    }

    // 2. TOML [models.free] override (key: "sensevoice")
    if let Some(models) = free_models {
        if let Some(val) = models.get("sensevoice") {
            let trimmed = val.trim();
            if !trimmed.is_empty() {
                return PathBuf::from(trimmed);
            }
        }
    }

    // 3. data_dir()/models/sensevoice/ (cross-platform default, if already exists)
    let data_models = crate::dirs::data_dir().join("models").join("sensevoice");
    if data_models.exists() {
        return data_models;
    }

    // 4. Fallback: {home}/moyavox/.models/sensevoice/ (with moyavox namespace)
    crate::dirs::get_userprofile_dir()
        .join("moyavox")
        .join(".models")
        .join("sensevoice")
}

/// Resolve the path to the punctuation model (model.int8.onnx).
///
/// Priority (first match wins):
/// 1. `MOYAVOX_MODELS_PUNCTUATION_CT_TRANSFORMER_ZH_EN` environment variable
/// 2. `[models.punctuation]` TOML config override (key: "ct-transformer-zh-en")
/// 3. `data_dir()/models/ct-transformer-zh-en/model.int8.onnx` (cross-platform default, if exists)
/// 4. `{get_userprofile_dir()}/moyavox/.models/ct-transformer-zh-en/model.int8.onnx` (final fallback)
pub(crate) fn resolve_punctuation_model_path(
    punctuation_models: Option<&std::collections::HashMap<String, String>>,
) -> PathBuf {
    // 1. Env var
    if let Ok(path) = std::env::var("MOYAVOX_MODELS_PUNCTUATION_CT_TRANSFORMER_ZH_EN") {
        let trimmed = path.trim();
        if !trimmed.is_empty() {
            let p = PathBuf::from(trimmed);
            if p.exists() {
                return p;
            }
        }
    }

    // 2. TOML [models.punctuation] override (key: "ct-transformer-zh-en")
    if let Some(models) = punctuation_models {
        if let Some(val) = models.get("ct-transformer-zh-en") {
            let trimmed = val.trim();
            if !trimmed.is_empty() {
                let p = PathBuf::from(trimmed);
                if p.exists() {
                    return p;
                }
            }
        }
    }

    // 3. data_dir()/models/ct-transformer-zh-en/model.int8.onnx (cross-platform default, if exists)
    let data_model = crate::dirs::data_dir()
        .join("models")
        .join(PUNCT_MODEL_DIR)
        .join("model.int8.onnx");
    if data_model.exists() {
        return data_model;
    }

    // 4. Fallback: {home}/moyavox/.models/ct-transformer-zh-en/model.int8.onnx (with moyavox namespace)
    crate::dirs::get_userprofile_dir()
        .join("moyavox")
        .join(".models")
        .join(PUNCT_MODEL_DIR)
        .join("model.int8.onnx")
}

/// Custom clap value parser for AsrModel.
pub fn parse_asr_model(s: &str) -> Result<AsrModel, String> {
    match s {
        "sensevoice" => Ok(AsrModel::SenseVoice),
        name => {
            let available = list_available_models();
            Err(format!(
                "未知模型: '{}'。可用模型: {}",
                name,
                available.join(", ")
            ))
        }
    }
}

/// List all available model names for CLI help.
pub fn list_available_models() -> Vec<&'static str> {
    vec!["sensevoice"]
}

/// ASR model selection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AsrModel {
    /// SenseVoice multilingual offline model (free version default).
    SenseVoice,
}

impl std::fmt::Display for AsrModel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AsrModel::SenseVoice => write!(f, "sensevoice"),
        }
    }
}

/// Read a WAV file and convert all samples to f32 PCM.
///
/// For integer formats, each sample is divided by `2^(bits_per_sample - 1)`
/// so the integer range `[-2^(bits-1), 2^(bits-1)-1]` maps approximately to
/// `[-1.0, 1.0]`.
///
/// Audio is automatically resampled to 16 kHz when the file uses a different
/// sample rate.
pub fn read_wav_to_f32(path: &Path) -> Result<Vec<f32>, String> {
    if !path.exists() {
        return Err("未找到录音文件".to_string());
    }

    let reader = hound::WavReader::open(path).map_err(|e| format!("无法读取 WAV 文件: {}", e))?;

    let spec = reader.spec();
    let sample_rate = spec.sample_rate;
    let bits_per_sample = spec.bits_per_sample;

    let samples: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Int => {
            let max_val = 2f64.powi((bits_per_sample - 1) as i32);
            reader
                .into_samples::<i32>()
                .filter_map(|s| s.ok())
                .map(|s| (s as f64 / max_val) as f32)
                .collect()
        }
        hound::SampleFormat::Float => reader
            .into_samples::<f32>()
            .filter_map(|s| s.ok())
            .collect(),
    };

    // Resample to 16 kHz if the file uses a different sample rate
    if sample_rate != 16000 {
        Ok(resample_to_16khz(&samples, sample_rate))
    } else {
        Ok(samples)
    }
}

/// Nearest-neighbour resampling to 16 kHz.
pub fn resample_to_16khz(samples: &[f32], orig_sample_rate: u32) -> Vec<f32> {
    if samples.is_empty() || orig_sample_rate == 0 {
        return Vec::new();
    }

    let target_rate: u32 = 16000;
    if orig_sample_rate == target_rate {
        return samples.to_vec();
    }

    let ratio = f64::from(orig_sample_rate) / f64::from(target_rate);
    let out_len = (samples.len() as f64 / ratio).ceil() as usize;
    let mut out = Vec::with_capacity(out_len);

    for i in 0..out_len {
        let src_idx = (i as f64 * ratio).round() as usize;
        let src_idx = src_idx.min(samples.len() - 1);
        out.push(samples[src_idx]);
    }

    out
}

/// Return `true` when every sample is effectively silent (absolute value < 0.001).
fn detect_silence(samples: &[f32]) -> bool {
    samples.iter().all(|&s| s.abs() < 0.001)
}

// ─── Public API ───────────────────────────────────────────────────────────────

/// Stop recording and transcribe the captured audio.
///
/// # Workflow
///
/// 1. Send stop signal to the recording process.
/// 2. Wait for the recording process to exit (poll PID file gone, max 10 s).
/// 3. Read the WAV file from the temp directory.
/// 4. Load the SenseVoice model (sherpa-onnx OfflineRecognizer).
/// 5. Run inference.
/// 6. Output transcribed text to stdout.
/// 7. Clean up temp files.
pub fn stop_and_transcribe(
    temp_dir: &str,
    models: Option<&config::ModelsConfig>,
    model: Option<AsrModel>,
) -> Result<(), String> {
    // 1. Ensure temp directory exists
    let temp_dir_path = crate::state::ensure_temp_dir(temp_dir);

    // Resolve model name (string) with priority: .model file > --model arg > "sensevoice"
    let model_name: String = crate::state::read_model(&temp_dir_path)
        .or_else(|| model.as_ref().map(|m| m.to_string()))
        .unwrap_or_else(|| "sensevoice".to_string());

    log::info!("using model: {}", model_name);

    let pid_exists = crate::state::pid_path(&temp_dir_path).exists();
    let wav_path = crate::state::wav_path(&temp_dir_path);

    if !pid_exists {
        // 2a. PID file is missing – try to signal any orphaned process anyway,
        //     then check whether a WAV exists to decide if there was a recording.
        crate::state::create_stop_signal(&temp_dir_path);
        sleep(Duration::from_millis(500));

        if !wav_path.exists() || wav_path.metadata().map(|m| m.len() <= 44).unwrap_or(true) {
            let _ = std::fs::remove_file(crate::state::signal_path(&temp_dir_path));
            return Err("没有正在进行的录音".to_string());
        }

        log::info!(
            "recording stopped. audio file: {}",
            crate::state::display_path(&wav_path)
        );

        // Proceed to read/transcribe existing WAV.
        let result = (|| -> Result<(), String> {
            let samples = read_wav_to_f32(&wav_path)?;
            if samples.is_empty() || detect_silence(&samples) {
                return Ok(());
            }
            run_transcription(&samples, models, model_name.as_str())?;
            Ok(())
        })();

        // Clean up signal file only (no PID file to remove).
        let _ = std::fs::remove_file(crate::state::signal_path(&temp_dir_path));
        return result;
    }

    // 2b. Send stop signal to running process
    crate::state::create_stop_signal(&temp_dir_path);

    // 3. Wait for the recording process to exit (poll PID file gone, max 10 s)
    let start = Instant::now();
    let timeout = Duration::from_secs(10);
    while start.elapsed() < timeout {
        if !crate::state::pid_path(&temp_dir_path).exists() {
            break;
        }
        sleep(Duration::from_millis(200));
    }

    if crate::state::pid_path(&temp_dir_path).exists() {
        return Err("录音进程未能在超时时间内退出".to_string());
    }

    // Always report the WAV path so users know where to find saved audio.
    log::info!(
        "recording stopped. audio file: {}",
        crate::state::display_path(&wav_path)
    );

    // 4–8. Fallible work wrapped so cleanup always runs afterward.
    //       Without this, a stale signal file would cause the next
    //       recording to immediately stop (silent data loss).
    let result = (|| -> Result<(), String> {
        let samples = read_wav_to_f32(&wav_path)?;

        // 5. Empty / silent audio → nothing to transcribe
        if samples.is_empty() || detect_silence(&samples) {
            return Ok(());
        }

        // 6–8. Run transcription (model load, inference, output)
        run_transcription(&samples, models, model_name.as_str())?;
        Ok(())
    })();

    // 9. Remove control files, but keep the WAV so the user can inspect it.
    let _ = std::fs::remove_file(crate::state::pid_path(&temp_dir_path));
    let _ = std::fs::remove_file(crate::state::signal_path(&temp_dir_path));

    result
}

/// Normalize audio peak to target level (0.8) to ensure consistent ASR input volume.
///
/// Skips silent audio (peak < 0.01). Leaves audio with peak >= 0.8 unchanged.
/// All operations are in-place on the f32 sample buffer.
pub(crate) fn normalize_audio(samples: &mut [f32]) {
    let peak = samples.iter().map(|&s| s.abs()).fold(0.0f32, f32::max);

    if peak <= 0.01 || peak >= 0.8 {
        return;
    }

    let gain = 0.8 / peak;

    for s in samples.iter_mut() {
        *s *= gain;
    }

    log::debug!(
        "Gain applied: {:.2}x | Peak: {:.4} → {:.4}",
        gain,
        peak,
        peak * gain,
    );
}

// ─── SenseVoice-dependent transcription ──────────────────────────────────────

/// Run SenseVoice model inference on pre-loaded audio samples.
///
/// Uses sherpa-onnx `OfflineRecognizer` with SenseVoice model.
fn run_transcription(
    samples: &[f32],
    models: Option<&config::ModelsConfig>,
    model_name: &str,
) -> Result<(), String> {
    match model_name {
        "sensevoice" => run_sensevoice(samples, models),
        other => Err(format!("未知模型: {}", other)),
    }
}

/// Run SenseVoice model inference on pre-loaded audio samples.
///
/// Uses sherpa-onnx `OfflineRecognizer` with SenseVoice model.
fn run_sensevoice(samples: &[f32], models: Option<&config::ModelsConfig>) -> Result<(), String> {
    use sherpa_onnx::{OfflineRecognizer, OfflineRecognizerConfig, OfflineSenseVoiceModelConfig};

    // Normalize audio level before ASR to handle low-volume recordings
    let mut samples = samples.to_vec();
    normalize_audio(&mut samples);

    let free_models = models.and_then(|m| m.free.as_ref().map(|s| &s.paths));
    let punct_models = models.and_then(|m| m.punctuation.as_ref().map(|s| &s.paths));
    let model_dir = resolve_model_dir(free_models);
    // Prefer the int8 quantized model; fall back to float32 (model.onnx) if present.
    let int8_path = model_dir.join("model.int8.onnx");
    let float32_path = model_dir.join("model.onnx");
    let model_path = if int8_path.exists() {
        int8_path
    } else {
        float32_path
    };
    let tokens_path = model_dir.join("tokens.txt");

    if !model_path.exists() {
        return Err(format!(
            "未找到 SenseVoice 模型文件: {}\n\
             请下载模型并放置到: {}\n\
             下载地址: https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/sherpa-onnx-sense-voice-zh-en-ja-ko-yue-int8-2025-09-09.tar.bz2",
            model_path.display(),
            model_dir.display(),
        ));
    }

    if !tokens_path.exists() {
        return Err(format!("未找到 tokens 文件: {}", tokens_path.display(),));
    }

    let model_path_str = model_path
        .to_str()
        .ok_or_else(|| "模型路径包含无效字符".to_string())?;
    let tokens_path_str = tokens_path
        .to_str()
        .ok_or_else(|| "tokens 路径包含无效字符".to_string())?;

    let mut recognizer_config = OfflineRecognizerConfig::default();

    recognizer_config.model_config.sense_voice = OfflineSenseVoiceModelConfig {
        model: Some(model_path_str.to_string()),
        language: Some("auto".to_string()),
        use_itn: true,
    };
    recognizer_config.model_config.tokens = Some(tokens_path_str.to_string());
    recognizer_config.model_config.provider = Some("cpu".to_string());
    recognizer_config.model_config.num_threads = 8;

    let recognizer = OfflineRecognizer::create(&recognizer_config)
        .ok_or_else(|| "无法加载 SenseVoice 模型".to_string())?;

    let stream = recognizer.create_stream();
    stream.accept_waveform(16000, &samples);
    recognizer.decode(&stream);

    if let Some(result) = stream.get_result() {
        let text = result.text.trim().to_string();
        if !text.is_empty() {
            // Optionally add punctuation via dedicated punctuation model
            let punct_path = resolve_punctuation_model_path(punct_models);
            if punct_path.exists() {
                let punct_path_str = punct_path.to_str().unwrap_or_default().to_string();
                let punct = sherpa_onnx::OfflinePunctuation::create(
                    &sherpa_onnx::OfflinePunctuationConfig {
                        model: sherpa_onnx::OfflinePunctuationModelConfig {
                            ct_transformer: Some(punct_path_str),
                            num_threads: 4,
                            debug: false,
                            provider: Some("cpu".to_string()),
                        },
                    },
                );
                if let Some(punctuator) = punct {
                    let stripped = crate::recording::strip_punctuation(&text);
                    if let Some(punct_text) = punctuator.add_punctuation(&stripped) {
                        print_transcription(&punct_text);
                    } else {
                        print_transcription(&text);
                    }
                } else {
                    print_transcription(&text);
                }
            } else {
                print_transcription(&text);
            }
        }
    }

    Ok(())
}

// ─── Tests ────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;
    use std::sync::Mutex;

    /// Serializes tests that mutate global env vars.
    static ENV_LOCK: Mutex<()> = Mutex::new(());

    // -----------------------------------------------------------------
    // stop_and_transcribe error cases
    // -----------------------------------------------------------------

    #[test]
    fn test_stop_and_transcribe_no_recording() {
        let temp_dir = "test_transcribe_no_recording";
        let dir = crate::state::ensure_temp_dir(temp_dir);

        // No PID file → should error
        let result = stop_and_transcribe(temp_dir, None, None);
        assert!(result.is_err(), "Should error when no recording is active");
        assert_eq!(
            result.unwrap_err(),
            "没有正在进行的录音",
            "Error message should match expected"
        );

        fs::remove_dir_all(&dir).ok();
    }

    // -----------------------------------------------------------------
    // resolve_model_dir
    // -----------------------------------------------------------------

    #[test]
    fn test_resolve_model_dir_default() {
        let _lock = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let path = resolve_model_dir(None);
        let path_str = path.to_string_lossy();
        assert!(
            path_str.contains("sensevoice"),
            "Default path should contain 'sensevoice', got: {}",
            path_str
        );
    }

    #[test]
    fn test_resolve_model_dir_env_override_dir() {
        let _lock = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let original = std::env::var("MOYAVOX_MODELS_FREE_SENSEVOICE").ok();

        std::env::set_var("MOYAVOX_MODELS_FREE_SENSEVOICE", "C:\\custom\\model_dir");
        let path = resolve_model_dir(None);
        assert_eq!(
            path,
            PathBuf::from("C:\\custom\\model_dir"),
            "Should return the directory path from env var"
        );

        // Restore original
        match original {
            Some(v) => std::env::set_var("MOYAVOX_MODELS_FREE_SENSEVOICE", v),
            None => std::env::remove_var("MOYAVOX_MODELS_FREE_SENSEVOICE"),
        }
    }

    #[test]
    fn test_resolve_model_dir_env_override_file() {
        let _lock = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let original = std::env::var("MOYAVOX_MODELS_FREE_SENSEVOICE").ok();

        std::env::set_var(
            "MOYAVOX_MODELS_FREE_SENSEVOICE",
            "C:\\custom\\model_dir\\model.int8.onnx",
        );
        let path = resolve_model_dir(None);
        assert_eq!(
            path,
            PathBuf::from("C:\\custom\\model_dir"),
            "When env var points to a file, should return its parent directory"
        );

        // Restore original
        match original {
            Some(v) => std::env::set_var("MOYAVOX_MODELS_FREE_SENSEVOICE", v),
            None => std::env::remove_var("MOYAVOX_MODELS_FREE_SENSEVOICE"),
        }
    }

    // -----------------------------------------------------------------
    // resolve_model_dir — env var override
    // -----------------------------------------------------------------

    #[test]
    fn test_resolve_model_dir_new_env_takes_priority() {
        let _lock = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let saved = std::env::var("MOYAVOX_MODELS_FREE_SENSEVOICE").ok();

        std::env::set_var(
            "MOYAVOX_MODELS_FREE_SENSEVOICE",
            "C:\\custom\\priority\\model",
        );

        let path = resolve_model_dir(None);

        // Restore
        match saved {
            Some(v) => std::env::set_var("MOYAVOX_MODELS_FREE_SENSEVOICE", v),
            None => std::env::remove_var("MOYAVOX_MODELS_FREE_SENSEVOICE"),
        }

        assert_eq!(
            path,
            PathBuf::from("C:\\custom\\priority\\model"),
            "env var MOYAVOX_MODELS_FREE_SENSEVOICE should be used"
        );
    }

    // -----------------------------------------------------------------
    // resolve_punctuation_model_path — env var override
    // -----------------------------------------------------------------

    #[test]
    fn test_resolve_punctuation_model_path_env_takes_priority() {
        let _lock = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let saved = std::env::var("MOYAVOX_MODELS_PUNCTUATION_CT_TRANSFORMER_ZH_EN").ok();

        // Create a temp file so it passes the p.exists() check
        let dir = std::env::temp_dir().join("moyavox-test-punct-env");
        let file_path = dir.join("model.int8.onnx");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&file_path, b"dummy").unwrap();

        std::env::set_var(
            "MOYAVOX_MODELS_PUNCTUATION_CT_TRANSFORMER_ZH_EN",
            &file_path,
        );

        let path = resolve_punctuation_model_path(None);

        // Restore
        match saved {
            Some(v) => std::env::set_var("MOYAVOX_MODELS_PUNCTUATION_CT_TRANSFORMER_ZH_EN", v),
            None => std::env::remove_var("MOYAVOX_MODELS_PUNCTUATION_CT_TRANSFORMER_ZH_EN"),
        }

        assert_eq!(
            path, file_path,
            "env var MOYAVOX_MODELS_PUNCTUATION_CT_TRANSFORMER_ZH_EN should be used"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    // -----------------------------------------------------------------
    // read_wav_to_f32
    // -----------------------------------------------------------------

    #[test]
    fn test_read_wav_to_f32_nonexistent() {
        let result = read_wav_to_f32(&PathBuf::from("nonexistent_audio_file.wav"));
        assert!(result.is_err(), "Should error on nonexistent file");
        let err = result.unwrap_err();
        assert!(
            err.contains("未找到录音文件"),
            "Error should indicate file not found, got: {}",
            err
        );
    }

    #[test]
    fn test_read_wav_to_f32_empty_wav() {
        let dir = std::env::temp_dir().join("test_transcribe_empty_wav");
        fs::create_dir_all(&dir).ok();
        let wav_path = dir.join("empty.wav");

        // Minimal valid WAV header (1 ch, 16 kHz, 16-bit PCM, 0 samples)
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: 16000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let writer = hound::WavWriter::create(&wav_path, spec).unwrap();
        writer.finalize().unwrap();

        let result = read_wav_to_f32(&wav_path);
        assert!(result.is_ok(), "Should succeed on empty WAV file");
        let samples = result.unwrap();
        assert!(
            samples.is_empty(),
            "Empty WAV should produce empty sample vector"
        );

        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn test_read_wav_to_f32_int16() {
        let dir = std::env::temp_dir().join("test_transcribe_int16");
        fs::create_dir_all(&dir).ok();
        let wav_path = dir.join("test.wav");

        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: 16000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut writer = hound::WavWriter::create(&wav_path, spec).unwrap();
        writer.write_sample(0i16).unwrap(); // silence   → 0.0
        writer.write_sample(16384i16).unwrap(); // +0.5
        writer.write_sample(-16384i16).unwrap(); // -0.5
        writer.write_sample(32767i16).unwrap(); // +max     → ~1.0
        writer.write_sample(-32768i16).unwrap(); // -min     → -1.0
        writer.finalize().unwrap();

        let result = read_wav_to_f32(&wav_path);
        assert!(result.is_ok(), "Should succeed on valid WAV");
        let samples = result.unwrap();
        assert_eq!(samples.len(), 5, "Should have 5 samples");

        let tolerance = 0.001;
        assert!(
            (samples[0] - 0.0).abs() < tolerance,
            "sample[0] should be ~0.0, got {}",
            samples[0]
        );
        assert!(
            (samples[1] - 0.5).abs() < tolerance,
            "sample[1] should be ~0.5, got {}",
            samples[1]
        );
        assert!(
            (samples[2] - (-0.5)).abs() < tolerance,
            "sample[2] should be ~ -0.5, got {}",
            samples[2]
        );
        assert!(
            (samples[3] - 1.0).abs() < tolerance,
            "sample[3] should be ~1.0, got {}",
            samples[3]
        );
        assert!(
            (samples[4] - (-1.0)).abs() < tolerance,
            "sample[4] should be ~ -1.0, got {}",
            samples[4]
        );

        fs::remove_dir_all(&dir).ok();
    }

    // -----------------------------------------------------------------
    // detect_silence
    // -----------------------------------------------------------------

    #[test]
    fn test_detect_silence_empty() {
        assert!(
            detect_silence(&[]),
            "Empty slice should be considered silent"
        );
    }

    #[test]
    fn test_detect_silence_all_zero() {
        assert!(
            detect_silence(&[0.0, 0.0, 0.0]),
            "All zeros should be silent"
        );
    }

    #[test]
    fn test_detect_silence_near_zero() {
        assert!(
            detect_silence(&[0.0005, -0.0005, 0.0]),
            "Samples near zero should be silent"
        );
    }

    #[test]
    fn test_detect_silence_loud() {
        assert!(
            !detect_silence(&[0.5, 0.0, -0.3]),
            "Samples above threshold should not be silent"
        );
    }

    // -----------------------------------------------------------------
    // normalize_audio
    // -----------------------------------------------------------------

    #[test]
    fn test_normalize_audio_normal_volume() {
        // Peak >= 0.8 — should remain unchanged
        let mut samples = vec![0.5, 0.9, -0.3, -0.9, 0.0];
        let original = samples.clone();
        normalize_audio(&mut samples);
        assert_eq!(samples, original, "Peak >= 0.8 should not modify samples");
    }

    #[test]
    fn test_normalize_audio_low_volume() {
        // Peak ~0.06 (whisper-level) — should normalize to ~0.8
        let mut samples = vec![0.03, -0.06, 0.02, 0.0, -0.04];
        normalize_audio(&mut samples);
        let new_peak = samples.iter().map(|&s| s.abs()).fold(0.0f32, f32::max);
        let tolerance = 0.001;
        assert!(
            (new_peak - 0.8).abs() < tolerance,
            "Low-volume audio should be normalized to ~{}, got {}",
            0.8,
            new_peak
        );
    }

    #[test]
    fn test_normalize_audio_silent() {
        // Peak < 0.01 — should remain unchanged
        let mut samples = vec![0.005, -0.003, 0.001, 0.0, -0.002];
        let original = samples.clone();
        normalize_audio(&mut samples);
        assert_eq!(
            samples, original,
            "Silent audio (peak < 0.01) should not be modified"
        );
    }

    #[test]
    fn test_normalize_audio_mixed() {
        // Peak 0.5 — should normalize to 0.8, preserving relative ratios
        let mut samples = vec![0.1, -0.5, 0.01, 0.3, -0.05];
        let ratio_before = samples[1] / samples[3];
        normalize_audio(&mut samples);
        let new_peak = samples.iter().map(|&s| s.abs()).fold(0.0f32, f32::max);
        let tolerance = 0.001;
        assert!(
            (new_peak - 0.8).abs() < tolerance,
            "Mixed audio should be normalized to ~0.8, got {}",
            new_peak
        );
        let ratio_after = samples[1] / samples[3];
        assert!(
            (ratio_after - ratio_before).abs() < 0.01,
            "Linear gain should preserve relative sample ratios"
        );
    }

    // -----------------------------------------------------------------
    // sherpa-onnx model load test (only with sensevoice feature)
    // -----------------------------------------------------------------

    #[test]
    fn test_sherpa_model_load_and_decode_silence() {
        use sherpa_onnx::{
            OfflineRecognizer, OfflineRecognizerConfig, OfflineSenseVoiceModelConfig,
        };

        let model_dir = resolve_model_dir(None);
        let int8_path = model_dir.join("model.int8.onnx");
        let float32_path = model_dir.join("model.onnx");
        let model_path = if int8_path.exists() {
            int8_path
        } else {
            float32_path
        };
        let tokens_path = model_dir.join("tokens.txt");

        if !model_path.exists() || !tokens_path.exists() {
            eprintln!("[test] SenseVoice model not found, skipping");
            return;
        }

        let model_path_str = model_path.to_str().unwrap();
        let tokens_path_str = tokens_path.to_str().unwrap();

        let mut config = OfflineRecognizerConfig::default();
        config.model_config.sense_voice = OfflineSenseVoiceModelConfig {
            model: Some(model_path_str.to_string()),
            language: Some("auto".to_string()),
            use_itn: true,
        };
        config.model_config.tokens = Some(tokens_path_str.to_string());
        config.model_config.provider = Some("cpu".to_string());
        config.model_config.num_threads = 4;

        let recognizer =
            OfflineRecognizer::create(&config).expect("Failed to create OfflineRecognizer");

        let stream = recognizer.create_stream();
        // Feed 0.5s of silence at 16kHz
        let samples = vec![0.0f32; 8000];
        stream.accept_waveform(16000, &samples);
        recognizer.decode(&stream);

        // Silence should produce empty or no result
        let result = stream.get_result();
        eprintln!(
            "Silence decode result: '{:?}'",
            result.as_ref().map(|r| &r.text)
        );
    }
}
