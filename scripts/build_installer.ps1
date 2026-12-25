param(
    [string]$Version = '',
    [string]$OutputDir = '',
    [switch]$SkipVersionCheck
)

$ErrorActionPreference = 'Stop'
$repoRoot = Split-Path -Parent $PSScriptRoot
Push-Location $repoRoot
try {
    if (-not $Version) {
        $cargoToml = Get-Content 'Cargo.toml' -Raw
        $match = [regex]::Match($cargoToml, '(?m)^version\s*=\s*"([^"]+)"')
        if (-not $match.Success) {
            throw '无法从 Cargo.toml 读取版本号'
        }
        $Version = $match.Groups[1].Value
    }
    if (-not $SkipVersionCheck) {
        & pwsh.exe -NoProfile -File 'scripts/version.ps1' check
        if ($LASTEXITCODE -ne 0) {
            throw '版本一致性检查失败'
        }
    }
    $exePath = Join-Path $repoRoot 'target\release\ddnet-launcher.exe'
    if (-not (Test-Path $exePath)) {
        throw "发布二进制不存在：$exePath，请先运行 make build-release"
    }
    $iscc = @(
        (Get-Command ISCC.exe -ErrorAction SilentlyContinue | Select-Object -ExpandProperty Source -ErrorAction SilentlyContinue),
        "$env:ProgramFiles\Inno Setup 7\ISCC.exe",
        "$env:ProgramFiles\Inno Setup 6\ISCC.exe",
        "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe",
        "$env:LOCALAPPDATA\Programs\Inno Setup 7\ISCC.exe",
        "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe"
    ) | Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1
    if (-not $iscc) {
        throw '未找到 Inno Setup 7 编译器 ISCC.exe，请安装 Inno Setup 7 或加入 PATH'
    }
    if (-not $OutputDir) {
        $OutputDir = Join-Path $repoRoot 'dist'
    } elseif (-not [System.IO.Path]::IsPathRooted($OutputDir)) {
        $OutputDir = Join-Path $repoRoot $OutputDir
    }
    New-Item -ItemType Directory -Force -Path $OutputDir | Out-Null
    $scriptPath = Join-Path $repoRoot 'scripts\installer.iss'
    & $iscc "/DAppVersion=$Version" "/DOutputDir=$OutputDir" $scriptPath
    if ($LASTEXITCODE -ne 0) {
        throw "Inno Setup 编译失败，退出码 $LASTEXITCODE"
    }
    $installer = Join-Path $OutputDir "ddnet-launcher-$Version-windows-x64-setup.exe"
    if (-not (Test-Path $installer)) {
        throw "未生成安装包：$installer"
    }
    $hash = (Get-FileHash -Algorithm SHA256 -Path $installer).Hash.ToLowerInvariant()
    $checksum = "$installer.sha256"
    "$hash  $(Split-Path -Leaf $installer)" | Set-Content $checksum -Encoding ascii
    Write-Host "Installer: $installer"
    Write-Host "SHA256: $hash"
} finally {
    Pop-Location
}
