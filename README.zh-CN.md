# moyavox-lite

moyavox-lite（"摩崖 vox" 轻量版）是一个 **语音输入工具**，允许你进行语音录制和自动转录，将语音直接转化为文本。

基于 [sherpa-onnx](https://github.com/k2-fsa/sherpa-onnx) + SenseVoice 离线模型，全部在本地完成，无需网络连接（模型下载除外）。

## 工作原理

两个阶段：

1. **录音阶段**：运行 `moyavox-lite start` 启动后台录音进程（cpal 录制麦克风，保存为 WAV 文件）
2. **转录阶段**：运行 `moyavox-lite stop` 停止录音，使用 SenseVoice 进行本地语音识别，输出识别文本

## 系统要求

- **操作系统**：Windows 10/11（其他平台理论上支持）
- **Rust 工具链**（仅编译时需要）：cargo 1.70+
- **麦克风**：可用录音设备
- **磁盘空间**：模型文件约 226MB（int8）~ 900MB（float32）

## 编译

```powershell
git clone <repo-url>
cd moyavox-lite

cargo build --release
```

编译后，可执行文件位于 `target/release/moyavox-lite.exe`。将其添加到 PATH 中：

```powershell
$env:Path += ";$PWD\target\release"
```

> 预编译静态库（~900MB）默认下载到 `target/` 目录，但因其并非编译产物，本项目通过 `.cargo/config.toml` 配置 `SHERPA_ONNX_LIB_DIR` 将其重定向到项目仓库父目录的共享缓存位置，避免 `cargo clean` 后重下，且多个 worktree 之间共用一份。

### SenseVoice 模型下载

moyavox-lite 使用 SenseVoice（sherpa-onnx）进行语音识别。默认模型目录为 `%USERPROFILE%\moyavox\.models\sensevoice\`。

运行下载脚本：

```powershell
.\docs\download-model.ps1
```

也支持手动下载：前往 [sherpa-onnx 发布页](https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/sherpa-onnx-sense-voice-zh-en-ja-ko-yue-int8-2024-04-19.tar.bz2) 下载模型，解压后将 `model.int8.onnx` 与 `tokens.txt` 放到 `%USERPROFILE%\moyavox\.models\sensevoice\` 目录。

如果希望使用自定义路径，设置环境变量指向模型目录：

```powershell
$env:MOYAVOX_MODELS_FREE_SENSEVOICE = "D:\models\sensevoice"
```

## 使用说明

```powershell
# 开始录音（临时目录默认为 %TEMP%\moyavox）
moyavox-lite start

# 指定临时目录
moyavox-lite start --temp-dir D:\tmp\moyavox

# 停止录音并转录
moyavox-lite stop

# 列出可用模型
moyavox-lite list-models
```

## 配置

配置文件路径搜索链（按优先级）：

```
--config <PATH> > MOYAVOX_CONFIG env > ~/.moyavox.toml > {exe_dir}/moyavox.toml > 全部缺省（空 Config）
```

参考 [`docs/moyavox.toml.example`](docs/moyavox.toml.example)。

## 常见问题

### 编译失败

请确保 Rust 工具链更新到最新：

```powershell
rustup update
```

SenseVoice/sherpa-onnx 的依赖库在构建时自动下载，**无需额外安装 CMake 或 C++ 编译工具**。

### 没有麦克风

moyavox-lite 会检测默认输入设备并给出操作提示。如果未检测到麦克风，请检查：

- 麦克风是否已连接
- 系统设置 → 隐私和安全性 → 麦克风 → 麦克风访问权限已开启
- 没有其他应用独占麦克风

### 录音超时

录音最长持续 2 小时（安全上限，防止进程残留）。超时后录音自动停止并保存 WAV 文件；此时再次执行 `moyavox-lite stop` 即可转录已保存的 WAV。

### 转录不准确

- 确保麦克风质量良好，环境噪音低
- 尝试使用 float32 模型（更大但更准确）：`.\docs\download-model.ps1 -ModelType float32`（约 895MB）
- 模型文件可以从 GitHub Releases 重新下载，避免文件损坏

## 项目结构

```
moyavox-lite/
├── Cargo.toml              # Rust 项目配置
├── README.md               # 英文文档
├── README.zh-CN.md         # 本文档
├── docs/
│   ├── download-model.ps1  # 模型下载脚本
│   └── moyavox.toml.example # 配置示例
└── src/
    ├── bin/moyavox-lite.rs # CLI 入口（clap）
    ├── lib.rs              # 模块声明
    ├── config.rs           # TOML 配置 + 搜索链
    ├── dirs.rs             # 跨平台目录路径
    ├── logging.rs          # 日志初始化
    ├── state.rs            # 状态管理（PID/WAV/信号文件）
    ├── recording.rs        # 录音模块（cpal + hound）
    ├── chinese_num.rs      # 中文数字格式化
    └── transcription.rs    # 转录模块（sherpa-onnx / SenseVoice）
```

## 许可

MIT
