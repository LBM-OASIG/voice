//! moyavox-lite — 独立 Lite 版入口（仅 SenseVoice 转录）。
//!
//! 提供 `start` / `stop` / `list-models` 三个 CLI 子命令，
//! 仅包含录音与离线转录功能，无后台常驻进程或图形界面。
//!
//! 编译方式：`cargo build --release`
//! 产物：`moyavox-lite.exe`

use clap::Parser;
use rust_i18n::t;

rust_i18n::i18n!("locales");

/// Custom clap value parser for AsrModel from CLI string.
fn parse_asr_model_option(s: &str) -> Result<moyavox::transcription::AsrModel, String> {
    moyavox::transcription::parse_asr_model(s)
}

#[derive(Parser)]
#[command(name = "moyavox", version)]
struct Cli {
    /// Path to custom config file (overrides default search path).
    #[arg(long, global = true)]
    config: Option<String>,

    #[command(subcommand)]
    command: Command,
}

#[derive(Parser)]
enum Command {
    /// Start a new recording.
    Start {
        /// Temp directory for PID/WAV/signal files. Defaults to system temp dir.
        temp_dir: Option<String>,
        /// ASR model to use (default: sensevoice).
        #[arg(long, value_parser = parse_asr_model_option)]
        model: Option<moyavox::transcription::AsrModel>,
    },
    /// Stop the recording and transcribe the captured audio.
    Stop {
        /// Temp directory for PID/WAV/signal files. Defaults to system temp dir.
        temp_dir: Option<String>,
        /// ASR model to use.
        #[arg(long, value_parser = parse_asr_model_option)]
        model: Option<moyavox::transcription::AsrModel>,
    },
    /// List available ASR models and exit.
    ListModels,
}

fn default_session_dir() -> String {
    moyavox::dirs::session_dir(None)
        .to_string_lossy()
        .to_string()
}

fn main() {
    let cli = Cli::parse();

    // Load config — needed for model fallback and logging settings.
    let config_override = cli.config.as_ref().map(std::path::Path::new);
    let config = moyavox::config::Config::load(config_override);
    config.apply_language();

    // Init logging.
    moyavox::logging::init_logging(None);

    match cli.command {
        Command::Start { temp_dir, model } => {
            let dir = temp_dir.unwrap_or_else(default_session_dir);
            if let Err(e) = moyavox::recording::start_recording(&dir, model) {
                eprintln!("{}", t!("error_with_msg", error = e));
                std::process::exit(1);
            }
        }
        Command::Stop { temp_dir, model } => {
            let dir = temp_dir.unwrap_or_else(default_session_dir);
            if let Err(e) =
                moyavox::transcription::stop_and_transcribe(&dir, config.models.as_ref(), model)
            {
                eprintln!("{}", t!("error_with_msg", error = e));
                std::process::exit(1);
            }
        }
        Command::ListModels => {
            println!("{}", t!("available_models"));
            for name in moyavox::transcription::list_available_models() {
                println!("{}", t!("sensevoice_description", name = name));
            }
        }
    }
}
