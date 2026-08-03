/// Convert an f32 audio sample (range [-1.0, 1.0]) to i16 (range [-32768, 32767]).
pub(crate) fn f32_to_i16(sample: f32) -> i16 {
    (sample * 32768.0).clamp(-32768.0, 32767.0) as i16
}

/// Convert a u16 audio sample (range [0, 65535]) to i16 (range [-32768, 32767]).
///
/// In U16 format, 32768 represents silence (zero).  The conversion subtracts
/// 32768 (via i32 to avoid literal overflow) and casts back to i16.
pub(crate) fn u16_to_i16(sample: u16) -> i16 {
    (sample as i32 - 32768) as i16
}

pub(crate) fn normalize_bpe_text(text: &str) -> String {
    // Step 1: Remove BPE markers
    let text = text.replace('\u{2581}', "");
    // Step 2: Remove spaces between CJK characters, EXCEPT when the
    // space sits between a numeral digit and a unit character.
    // This preserves BPE token boundaries that distinguish:
    //   "九十" (one token → 90)  vs  "九 十" (two tokens → 9 10)
    //   "十六" (one token → 16)  vs  "十 六" (two tokens → 10 6)
    let mut result = String::with_capacity(text.len());
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == ' ' && i > 0 && i + 1 < chars.len() {
            let left = chars[i - 1];
            let right = chars[i + 1];
            if is_cjk(left) && is_cjk(right) {
                i += 1;
                continue;
            }
        }
        result.push(chars[i]);
        i += 1;
    }
    result
}

fn is_cjk(c: char) -> bool {
    matches!(c,
        '\u{4e00}'..='\u{9fff}' | // CJK Unified Ideographs
        '\u{3400}'..='\u{4dbf}' | // CJK Unified Ideographs Extension A
        '\u{3000}'..='\u{303f}' | // CJK Symbols and Punctuation
        '\u{ff00}'..='\u{ffef}'   // Fullwidth Forms
    )
}

/// Check whether `c` is a Chinese or English punctuation character.
fn is_punct(c: char) -> bool {
    matches!(
        c,
        // Chinese fullwidth punctuation
        '\u{3002}' | // 。
        '\u{ff0c}' | // ，
        '\u{ff1f}' | // ？
        '\u{ff01}' | // ！
        '\u{ff1b}' | // ；
        '\u{ff1a}' | // ：
        '\u{3001}' | // 、
        // English ASCII punctuation
        '.' | ',' | '?' | '!' | ';' | ':'
    )
}

/// Check whether `c` is a Chinese full-width punctuation character.
/// Unlike `is_punct()`, this does NOT include ASCII punctuation like `.`, `,`, `?`, `!`.
fn is_chinese_punct(c: char) -> bool {
    matches!(
        c,
        '\u{3002}' | // 。
        '\u{ff0c}' | // ，
        '\u{ff1f}' | // ？
        '\u{ff01}' | // ！
        '\u{ff1b}' | // ；
        '\u{ff1a}' | // ：
        '\u{3001}' // 、
    )
}

/// Remove Chinese full-width punctuation characters from text.
/// Preserves ASCII punctuation (`.` `,` `?` `!` `;` `:`) so English
/// multi-sentence text retains its sentence boundaries.
/// Used before add_punctuation() to prevent double punctuation
/// when the ASR model already outputs some punctuation.
pub(crate) fn strip_punctuation(text: &str) -> String {
    text.chars().filter(|&c| !is_chinese_punct(c)).collect()
}

/// Collapse consecutive identical punctuation characters.
/// e.g. `"，，"` → `"，"`, `"。。"` → `"。"`
pub(crate) fn deduplicate_punctuation(text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    let mut prev: Option<char> = None;
    for c in text.chars() {
        if is_punct(c) && prev == Some(c) {
            continue;
        }
        result.push(c);
        prev = Some(c);
    }
    result
}

use std::fs;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use hound::{WavSpec, WavWriter};

/// Start recording audio from the default microphone to a WAV file.
///
/// # Workflow
///
/// 1. Ensures the temporary directory and cleans stale PID.
/// 2. Checks whether another recording is already running (error if so).
/// 3. Opens the default input device via cpal.
/// 4. Creates a hound `WavWriter` (mono, 16‑bit PCM, device sample rate).
/// 5. Builds an input stream – the data callback writes samples into the WAV.
/// 6. Writes the PID file for external stop/status queries.
/// 7. Blocks until a stop‑signal file appears (2 hour timeout as safety net).
/// 8. Drops the stream, finalises the WAV, and removes transient files.
pub fn start_recording(
    temp_dir: &str,
    model: Option<crate::transcription::AsrModel>,
) -> Result<(), String> {
    // 1. Ensure temp dir and clean stale PID
    let temp_dir = crate::state::ensure_temp_dir(temp_dir);
    crate::state::clean_stale_pid(&temp_dir);

    // 2. Check if already recording
    if crate::state::is_recording(&temp_dir) {
        return Err("录音进程已在运行中".to_string());
    }

    // 3. Open microphone
    let host = cpal::default_host();
    let device = host.default_input_device().ok_or_else(|| {
        "未检测到麦克风设备\n\
             请确保麦克风已连接且未被其他应用占用\n\
             检查: 设置 → 隐私和安全性 → 麦克风 中已启用麦克风访问权限"
            .to_string()
    })?;

    let config = device
        .default_input_config()
        .map_err(|e| format!("无法获取默认输入配置: {}", e))?;

    let sample_format = config.sample_format();
    let sample_rate = config.sample_rate().0;
    let num_channels = config.channels() as usize;
    let stream_config: cpal::StreamConfig = config.config();

    // 4. Create WAV writer – mono, actual device sample rate, 16‑bit PCM
    //    Generate a timestamped filename so repeated recordings don't overwrite.
    crate::state::write_wav_info(&temp_dir);
    let wav_path = crate::state::wav_path(&temp_dir);
    let spec = WavSpec {
        channels: 1,
        sample_rate,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let writer =
        WavWriter::create(&wav_path, spec).map_err(|e| format!("无法创建 WAV 文件: {}", e))?;
    let writer = Arc::new(Mutex::new(Some(writer)));

    // 5. Build input stream using the device's native config.
    //    Multi-channel data is mixed down to mono in the callback.
    let writer_clone = writer.clone();
    let err_fn = |err: cpal::StreamError| log::error!("audio stream error: {}", err);

    let stream = match sample_format {
        cpal::SampleFormat::F32 => device
            .build_input_stream::<f32, _, _>(
                &stream_config,
                move |data: &[f32], _: &cpal::InputCallbackInfo| {
                    if let Ok(mut guard) = writer_clone.lock() {
                        if let Some(ref mut w) = *guard {
                            if num_channels <= 1 {
                                for &sample in data {
                                    w.write_sample(f32_to_i16(sample)).ok();
                                }
                            } else {
                                for frame in data.chunks(num_channels) {
                                    let mono: f32 = frame.iter().sum::<f32>() / frame.len() as f32;
                                    w.write_sample(f32_to_i16(mono)).ok();
                                }
                            }
                        }
                    }
                },
                err_fn,
                None,
            )
            .map_err(|e| format!("无法创建音频流: {}", e)),

        cpal::SampleFormat::I16 => device
            .build_input_stream::<i16, _, _>(
                &stream_config,
                move |data: &[i16], _: &cpal::InputCallbackInfo| {
                    if let Ok(mut guard) = writer_clone.lock() {
                        if let Some(ref mut w) = *guard {
                            if num_channels <= 1 {
                                for &sample in data {
                                    w.write_sample(sample).ok();
                                }
                            } else {
                                for frame in data.chunks(num_channels) {
                                    let sum: i32 = frame.iter().map(|&s| s as i32).sum();
                                    let mono = (sum / frame.len() as i32) as i16;
                                    w.write_sample(mono).ok();
                                }
                            }
                        }
                    }
                },
                err_fn,
                None,
            )
            .map_err(|e| format!("无法创建音频流: {}", e)),

        cpal::SampleFormat::U16 => device
            .build_input_stream::<u16, _, _>(
                &stream_config,
                move |data: &[u16], _: &cpal::InputCallbackInfo| {
                    if let Ok(mut guard) = writer_clone.lock() {
                        if let Some(ref mut w) = *guard {
                            if num_channels <= 1 {
                                for &sample in data {
                                    w.write_sample(u16_to_i16(sample)).ok();
                                }
                            } else {
                                for frame in data.chunks(num_channels) {
                                    let sum: i32 = frame.iter().map(|&s| (s as i32) - 32768).sum();
                                    let mono = (sum / frame.len() as i32) as i16;
                                    w.write_sample(mono).ok();
                                }
                            }
                        }
                    }
                },
                err_fn,
                None,
            )
            .map_err(|e| format!("无法创建音频流: {}", e)),

        other => Err(format!("不支持的采样格式: {:?}", other)),
    }?;

    log::info!(
        "recording started (PID: {}). channels: {} → mono. output: {}",
        std::process::id(),
        num_channels,
        crate::state::display_path(&crate::state::wav_path(&temp_dir))
    );
    log::info!(
        "run `moyavox stop \"{}\"` in another terminal to stop recording.",
        crate::state::display_path(&temp_dir)
    );

    // Start the audio stream. In cpal 0.15 the stream is created in a paused
    // state on some platforms (notably Windows WASAPI); without this call the
    // data callback is never invoked and the resulting WAV is silent.
    stream
        .play()
        .map_err(|e| format!("无法启动音频流: {}", e))?;

    // 6. Write PID and model info
    let pid = std::process::id();
    crate::state::write_pid(&temp_dir, pid);
    if let Some(m) = model {
        crate::state::write_model(&temp_dir, &format!("{:?}", m).to_lowercase());
        log::info!("using model: {}", m);
    }

    // 7. Wait for stop signal (up to 2 hours)
    let signal_path = crate::state::signal_path(&temp_dir);
    let start = std::time::Instant::now();
    let timeout = Duration::from_secs(7200);
    let mut stop_received = false;

    while start.elapsed() < timeout {
        if signal_path.exists() {
            fs::remove_file(&signal_path).ok();
            stop_received = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }

    // 8. Cleanup – drop stream first, finalise WAV, remove PID
    drop(stream);

    // Take the writer out of the Option – dropping the WavWriter finalises the file.
    if let Ok(mut guard) = writer.lock() {
        let _ = guard.take();
    }

    // Remove PID file (keep the WAV so the user can inspect it).
    let _ = fs::remove_file(crate::state::pid_path(&temp_dir));

    if !stop_received {
        log::warn!(
            "recording timed out (2 hours), file saved: {}",
            crate::state::display_path(&wav_path)
        );
    }

    Ok(())
}

// ─── Tests ───────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    // -----------------------------------------------------------------
    // f32_to_i16  format conversion
    // -----------------------------------------------------------------

    #[test]
    fn test_f32_to_i16_zero() {
        assert_eq!(f32_to_i16(0.0), 0);
    }

    #[test]
    fn test_f32_to_i16_positive_max() {
        assert_eq!(f32_to_i16(1.0), 32767);
    }

    #[test]
    fn test_f32_to_i16_negative_max() {
        assert_eq!(f32_to_i16(-1.0), -32768);
    }

    #[test]
    fn test_f32_to_i16_positive_half() {
        assert_eq!(f32_to_i16(0.5), 16384);
    }

    #[test]
    fn test_f32_to_i16_negative_half() {
        assert_eq!(f32_to_i16(-0.5), -16384);
    }

    #[test]
    fn test_f32_to_i16_clamps_above_one() {
        assert_eq!(f32_to_i16(1.5), 32767);
    }

    #[test]
    fn test_f32_to_i16_clamps_below_negative_one() {
        assert_eq!(f32_to_i16(-2.0), -32768);
    }

    // -----------------------------------------------------------------
    // u16_to_i16  format conversion
    // -----------------------------------------------------------------

    #[test]
    fn test_u16_to_i16_zero_silence() {
        assert_eq!(u16_to_i16(32768), 0);
    }

    #[test]
    fn test_u16_to_i16_min() {
        assert_eq!(u16_to_i16(0), -32768);
    }

    #[test]
    fn test_u16_to_i16_max() {
        assert_eq!(u16_to_i16(65535), 32767);
    }

    #[test]
    fn test_u16_to_i16_mid() {
        assert_eq!(u16_to_i16(16384), -16384);
    }

    #[test]
    fn test_u16_to_i16_mid_high() {
        assert_eq!(u16_to_i16(49152), 16384);
    }

    // -----------------------------------------------------------------
    // normalize_bpe_text  BPE text normalization
    // -----------------------------------------------------------------

    #[test]
    fn test_normalize_bpe_text_empty() {
        assert_eq!(normalize_bpe_text(""), "");
    }

    #[test]
    fn test_normalize_bpe_text_no_bpe() {
        // English with regular spaces — should be preserved
        assert_eq!(normalize_bpe_text("hello world"), "hello world");
    }

    #[test]
    fn test_normalize_bpe_text_cjk_with_bpe() {
        // Chinese text with BPE ▁ prefixes — should remove ▁ and join chars
        assert_eq!(normalize_bpe_text("▁二▁〇▁二▁六▁年"), "二〇二六年");
    }

    #[test]
    fn test_normalize_bpe_text_english_with_bpe() {
        // English with BPE ▁ prefixes — should remove ▁ but keep word spaces
        assert_eq!(normalize_bpe_text("▁hello ▁world"), "hello world");
    }

    #[test]
    fn test_normalize_bpe_text_mixed() {
        // Mixed CJK + English — BPE markers removed, word boundaries preserved
        assert_eq!(
            normalize_bpe_text("▁今天▁天气▁真▁好 ▁hello ▁world"),
            "今天天气真好 hello world"
        );
    }

    #[test]
    fn test_normalize_bpe_text_only_bpe_chars() {
        // Only BPE markers and spaces — regular space preserved, ▁ removed
        assert_eq!(normalize_bpe_text("▁ ▁▁"), " ");
    }

    // -----------------------------------------------------------------
    // deduplicate_punctuation tests
    // -----------------------------------------------------------------

    #[test]
    fn test_dedup_no_repeat() {
        // No duplicate punctuation — unchanged
        assert_eq!(deduplicate_punctuation("你好，世界。"), "你好，世界。");
    }

    #[test]
    fn test_dedup_double_comma() {
        // Double Chinese comma — collapse
        assert_eq!(
            deduplicate_punctuation("好像不错啊，，你说呢？"),
            "好像不错啊，你说呢？"
        );
    }

    #[test]
    fn test_dedup_double_period() {
        // Double Chinese period — collapse
        assert_eq!(deduplicate_punctuation("真的吗。。"), "真的吗。");
    }

    #[test]
    fn test_dedup_english_double_period() {
        // Double English period — collapse
        assert_eq!(deduplicate_punctuation("Hello world.."), "Hello world.");
    }

    #[test]
    fn test_dedup_triple() {
        // Triple punctuation — collapse to one
        assert_eq!(deduplicate_punctuation("什么！！！"), "什么！");
    }

    #[test]
    fn test_dedup_mixed_punct() {
        // Different adjacent punctuation — kept
        assert_eq!(deduplicate_punctuation("真的吗？！"), "真的吗？！");
    }

    #[test]
    fn test_dedup_no_punct() {
        // No punctuation at all — unchanged
        assert_eq!(deduplicate_punctuation("hello world"), "hello world");
    }

    #[test]
    fn test_dedup_empty() {
        // Empty string — unchanged
        assert_eq!(deduplicate_punctuation(""), "");
    }

    #[test]
    fn test_dedup_separated_dup() {
        // Same punctuation separated by other chars — kept
        assert_eq!(deduplicate_punctuation("a,b,c"), "a,b,c");
    }

    // -----------------------------------------------------------------
    // strip_punctuation tests
    // -----------------------------------------------------------------

    #[test]
    fn test_strip_punctuation_chinese() {
        // Strip Chinese punctuation, keep text
        assert_eq!(
            strip_punctuation("好像还不错啊，你说呢？"),
            "好像还不错啊你说呢"
        );
    }

    #[test]
    fn test_strip_punctuation_english() {
        // ASCII punctuation is preserved — only Chinese fullwidth is stripped
        assert_eq!(strip_punctuation("Hello, world!"), "Hello, world!");
    }

    #[test]
    fn test_strip_punctuation_none() {
        // No punctuation — unchanged
        assert_eq!(strip_punctuation("没有标点"), "没有标点");
    }

    #[test]
    fn test_strip_punctuation_empty() {
        // Empty string — unchanged
        assert_eq!(strip_punctuation(""), "");
    }

    // -----------------------------------------------------------------
    // start_recording  error cases
    // -----------------------------------------------------------------

    #[test]
    fn test_start_recording_returns_error_when_already_recording() {
        let temp_dir = "test_recording_already";
        let dir = crate::state::ensure_temp_dir(temp_dir);

        // Write the current process PID so is_recording() returns true.
        let pid = std::process::id();
        crate::state::write_pid(&dir, pid);

        let result = start_recording(temp_dir, None);
        assert!(
            result.is_err(),
            "Should return error when already recording"
        );
        assert_eq!(
            result.unwrap_err(),
            "录音进程已在运行中",
            "Error message should indicate recording is in progress"
        );

        crate::state::cleanup(&dir);
        fs::remove_dir_all(&dir).ok();
    }
}
