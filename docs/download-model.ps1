# moyavox-lite 模型下载脚本
#
# 将模型下载到 `{USERPROFILE}/moyavox/.models/` 下，短名目录，自动解压。
#
# 用法:
#   .\docs\download-model.ps1                        # 下载 SenseVoice int8 + 标点模型
#   .\docs\download-model.ps1 -ModelType float32     # 下载 float32 SenseVoice（质量更高但更大）
#   .\docs\download-model.ps1 -SkipPunctuation       # 跳过标点模型
#   .\docs\download-model.ps1 -Force                 # 强制覆盖已存在的文件

param(
    [Parameter(Mandatory = $false)]
    [string]$ModelDir = "$env:USERPROFILE\moyavox\.models",

    [Parameter(Mandatory = $false)]
    [ValidateSet("int8", "float32")]
    [string]$ModelType = "int8",

    [Parameter(Mandatory = $false)]
    [switch]$Force,

    [Parameter(Mandatory = $false)]
    [switch]$SkipPunctuation
)

function Invoke-TarExtract {
    param([string]$Archive, [string]$DestDir, [string]$Name)
    New-Item -ItemType Directory -Path $DestDir -Force | Out-Null
    Remove-Item -Path "$DestDir\*" -Recurse -Force -ErrorAction SilentlyContinue
    $systemTar = "$env:SystemRoot\System32\tar.exe"
    if (Test-Path $systemTar) {
        & $systemTar -xf $Archive -C $DestDir --strip-components 1 2>&1
    } else {
        tar -xf $Archive -C $DestDir --strip-components 1 2>&1
    }
    if ($LASTEXITCODE -ne 0) {
        Write-Warning "解压失败: $Name"
    }
}

# ─── SenseVoice 模型 ────────────────────────────────────────────────
$modelInfo = @{
    "int8" = @{
        Url     = "https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/sherpa-onnx-sense-voice-zh-en-ja-ko-yue-int8-2025-09-09.tar.bz2"
        SizeMB  = 226
    }
    "float32" = @{
        Url     = "https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/sherpa-onnx-sense-voice-zh-en-ja-ko-yue-2025-09-09.tar.bz2"
        SizeMB  = 895
    }
}

$info = $modelInfo[$ModelType]
$sensevoiceDir = Join-Path $ModelDir "sensevoice"
$modelFileName = if ($ModelType -eq "float32") { "model.onnx" } else { "model.int8.onnx" }
$sensevoiceFile = Join-Path $sensevoiceDir $modelFileName

if ((Test-Path $sensevoiceFile) -and -not $Force) {
    Write-Host "SenseVoice 模型已存在: $sensevoiceFile"
} else {
    $archivePath = Join-Path $env:TEMP "sensevoice_$ModelType.tar.bz2"
    Remove-Item -Path $archivePath -ErrorAction SilentlyContinue

    Write-Host "下载 SenseVoice ($ModelType, ~$($info.SizeMB) MB)..."
    Write-Host "  源: $($info.Url)"
    $progressPreference = 'Continue'
    Invoke-WebRequest -Uri $info.Url -OutFile $archivePath

    Write-Host "解压到: $sensevoiceDir"
    Invoke-TarExtract -Archive $archivePath -DestDir $sensevoiceDir -Name "SenseVoice"
    Remove-Item -Path $archivePath -Force

    if (Test-Path $sensevoiceFile) {
        $actualSize = [math]::Round((Get-Item $sensevoiceFile).Length / 1MB, 1)
        Write-Host "  ✓ SenseVoice 完成 ($actualSize MB)"
    } else {
        Write-Warning "  ✗ SenseVoice 模型文件未找到: $sensevoiceFile"
    }
}

# ─── 标点模型 ────────────────────────────────────────────────────────
if (-not $SkipPunctuation) {
    $punctDir = Join-Path $ModelDir "ct-transformer-zh-en"
    $punctFile = Join-Path $punctDir "model.int8.onnx"
    $punctUrl = "https://github.com/k2-fsa/sherpa-onnx/releases/download/punctuation-models/sherpa-onnx-punct-ct-transformer-zh-en-vocab272727-2024-04-12-int8.tar.bz2"

    if ((Test-Path $punctFile) -and -not $Force) {
        Write-Host "标点模型已存在: $punctFile"
    } else {
        $archivePath = Join-Path $env:TEMP "punct_model.tar.bz2"
        Remove-Item -Path $archivePath -ErrorAction SilentlyContinue

        Write-Host "下载标点模型 (~75 MB)..."
        Write-Host "  源: $punctUrl"
        $progressPreference = 'Continue'
        Invoke-WebRequest -Uri $punctUrl -OutFile $archivePath

        Write-Host "解压到: $punctDir"
        Invoke-TarExtract -Archive $archivePath -DestDir $punctDir -Name "标点模型"
        Remove-Item -Path $archivePath -Force

        if (Test-Path $punctFile) {
            $actualSize = [math]::Round((Get-Item $punctFile).Length / 1MB, 1)
            Write-Host "  ✓ 标点模型完成 ($actualSize MB)"
        } else {
            Write-Warning "  ✗ 标点模型文件未找到: $punctFile"
        }
    }
}

Write-Host ""
Write-Host "所有操作完成。模型目录: $ModelDir"
