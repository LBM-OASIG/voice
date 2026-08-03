# moyavox-lite

moyavox-lite (the lightweight edition of "Moya vox") is a **voice input tool** that lets you record and automatically transcribe speech locally, converting speech directly into text.

Built on [sherpa-onnx](https://github.com/k2-fsa/sherpa-onnx) and the offline SenseVoice model, it runs entirely locally and requires no network connection (except for downloading the model).

## How It Works

Two stages:

1. **Recording stage**: Run `moyavox-lite start` to start a background recording process (cpal records the microphone and saves a WAV file).
2. **Transcription stage**: Run `moyavox-lite stop` to stop recording. SenseVoice performs local speech recognition and outputs the recognized text.

## System Requirements

- **Operating system**: Windows 10/11 (other platforms are theoretically supported).
- **Rust toolchain** (required only for compilation): cargo 1.70+
- **Microphone**: An available recording device.
- **Disk space**: Approximately 226 MB (int8) to 900 MB (float32) for model files.

## Build

```powershell
git clone <repo-url>
cd moyavox-lite

cargo build --release
```

After building, the executable is located at `target/release/moyavox-lite.exe`. Add it to PATH:

```powershell
$env:Path += ";$PWD\target\release"
```

> The prebuilt static library (~900 MB) is downloaded to `target/` by default. Because it is not a build artifact, this project configures `SHERPA_ONNX_LIB_DIR` in `.cargo/config.toml` to redirect it to a shared cache in the parent directory of the project repository. This prevents re-downloading after `cargo clean` and lets multiple worktrees share one copy.

### Download the SenseVoice Model

moyavox-lite uses SenseVoice (sherpa-onnx) for speech recognition. The default model directory is `%USERPROFILE%\moyavox\.models\sensevoice\`.

Run the download script:

```powershell
.\docs\download-model.ps1
```

Manual download is also supported: download the model from the [sherpa-onnx release page](https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/sherpa-onnx-sense-voice-zh-en-ja-ko-yue-int8-2024-04-19.tar.bz2), extract it, then place `model.int8.onnx` and `tokens.txt` in `%USERPROFILE%\moyavox\.models\sensevoice\`.

To use a custom path, set the environment variable to the model directory:

```powershell
$env:MOYAVOX_MODELS_FREE_SENSEVOICE = "D:\models\sensevoice"
```

## Usage

```powershell
# Start recording (the temporary directory defaults to %TEMP%\moyavox)
moyavox-lite start

# Specify a temporary directory
moyavox-lite start --temp-dir D:\tmp\moyavox

# Stop recording and transcribe
moyavox-lite stop

# List available models
moyavox-lite list-models
```

## Configuration

Configuration file path search order (by priority):

```
--config <PATH> > MOYAVOX_CONFIG env > ~/.moyavox.toml > {exe_dir}/moyavox.toml > all absent (empty Config)
```

See [`docs/moyavox.toml.example`](docs/moyavox.toml.example).

## Frequently Asked Questions

### Build Fails

Make sure your Rust toolchain is up to date:

```powershell
rustup update
```

SenseVoice/sherpa-onnx dependencies are downloaded automatically during the build; **no additional CMake or C++ build tools are required**.

### No Microphone

moyavox-lite detects the default input device and provides guidance. If no microphone is detected, check the following:

- The microphone is connected.
- System Settings → Privacy & security → Microphone → Microphone access is enabled.
- No other application has exclusive access to the microphone.

### Recording Timeout

Recording can last up to two hours (a safety limit to prevent orphaned processes). When it times out, recording stops automatically and the WAV file is saved. Run `moyavox-lite stop` again to transcribe the saved WAV file.

### Inaccurate Transcription

- Ensure the microphone is of good quality and the environment has low background noise.
- Try the float32 model (larger but more accurate): `.\docs\download-model.ps1 -ModelType float32` (approximately 895 MB).
- Re-download model files from GitHub Releases to avoid corrupted files.

## Project Structure

```
moyavox-lite/
├── Cargo.toml              # Rust project configuration
├── README.md               # This document
├── docs/
│   ├── download-model.ps1  # Model download script
│   └── moyavox.toml.example # Configuration example
└── src/
    ├── bin/moyavox-lite.rs # CLI entry point (clap)
    ├── lib.rs              # Module declarations
    ├── config.rs           # TOML configuration and search chain
    ├── dirs.rs             # Cross-platform directory paths
    ├── logging.rs          # Log initialization
    ├── state.rs            # State management (PID/WAV/signal files)
    ├── recording.rs        # Recording module (cpal + hound)
    ├── chinese_num.rs      # Chinese number formatting
    └── transcription.rs    # Transcription module (sherpa-onnx / SenseVoice)
```

## License

MIT
