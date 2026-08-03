use moyavox::transcription::resample_to_16khz;

/// 48000 Hz 的音频重采样到 16000 Hz 后，长度约为原来的 1/3
#[test]
fn resample_48khz_to_16khz_reduces_length() {
    // 480 samples at 48 kHz = 10 ms of audio
    let input: Vec<f32> = (0..480).map(|i| (i as f32 / 480.0) * 0.5).collect();
    let output = resample_to_16khz(&input, 48_000);

    // 480 / 3 = 160 (approximately)
    let expected_len = (480.0_f64 / 3.0).ceil() as usize;
    assert_eq!(
        output.len(),
        expected_len,
        "48000 Hz -> 16000 Hz should reduce length from {} to ~{}",
        input.len(),
        expected_len
    );
}

/// 全静音输入（全零）应产生全零输出
#[test]
fn resample_silence_preserved() {
    let input = vec![0.0_f32; 1000];
    let output = resample_to_16khz(&input, 48_000);

    assert!(!output.is_empty(), "resampled output should not be empty");
    assert!(
        output.iter().all(|&s| s == 0.0),
        "all zeros in should produce all zeros out"
    );
}

/// 16000 Hz 输入应保持长度不变（无操作）
#[test]
fn resample_16khz_is_noop() {
    let input: Vec<f32> = (0..160).map(|i| (i as f32 / 160.0) * 0.3).collect();
    let output = resample_to_16khz(&input, 16_000);

    assert_eq!(
        output.len(),
        input.len(),
        "16000 Hz input should preserve length unchanged"
    );
    assert_eq!(
        output, input,
        "16000 Hz input should produce identical samples"
    );
}
