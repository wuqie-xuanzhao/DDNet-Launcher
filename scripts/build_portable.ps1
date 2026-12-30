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
    if (-not $OutputDir) {
        $OutputDir = Join-Path $repoRoot 'dist'
    } elseif (-not [System.IO.Path]::IsPathRooted($OutputDir)) {
        $OutputDir = Join-Path $repoRoot $OutputDir
    }
    New-Item -ItemType Directory -Force -Path $OutputDir | Out-Null
    $zipPath = Join-Path $OutputDir "ddnet-launcher-$Version-windows-x64-portable.zip"
    if (Test-Path $zipPath) {
        Remove-Item -Force $zipPath
    }

    Add-Type -AssemblyName System.IO.Compression
    $zipStream = [System.IO.File]::Open($zipPath, [System.IO.FileMode]::CreateNew)
    try {
        $archive = [System.IO.Compression.ZipArchive]::new($zipStream, [System.IO.Compression.ZipArchiveMode]::Create, $false)
        try {
            $exeEntry = $archive.CreateEntry('ddnet-launcher.exe', [System.IO.Compression.CompressionLevel]::Optimal)
            $entryStream = $exeEntry.Open()
            $exeStream = [System.IO.File]::OpenRead($exePath)
            try {
                $exeStream.CopyTo($entryStream)
            } finally {
                $exeStream.Dispose()
                $entryStream.Dispose()
            }
            # 显式创建隐藏点文件条目，确保 .portable 以零字节写入 ZIP。
            [void]$archive.CreateEntry('.portable', [System.IO.Compression.CompressionLevel]::NoCompression)
        } finally {
            $archive.Dispose()
        }
    } finally {
        $zipStream.Dispose()
    }

    $verifyStream = [System.IO.File]::OpenRead($zipPath)
    try {
        $verifyArchive = [System.IO.Compression.ZipArchive]::new($verifyStream, [System.IO.Compression.ZipArchiveMode]::Read)
        try {
            $exeEntry = $verifyArchive.GetEntry('ddnet-launcher.exe')
            $markerEntry = $verifyArchive.GetEntry('.portable')
            if (-not $exeEntry) {
                throw '便携版 ZIP 缺少 ddnet-launcher.exe'
            }
            if (-not $markerEntry -or $markerEntry.Length -ne 0) {
                throw '便携版 ZIP 缺少零字节 .portable 标记文件'
            }
        } finally {
            $verifyArchive.Dispose()
        }
    } finally {
        $verifyStream.Dispose()
    }

    $hash = (Get-FileHash -Algorithm SHA256 -Path $zipPath).Hash.ToLowerInvariant()
    $checksum = "$zipPath.sha256"
    "$hash  $(Split-Path -Leaf $zipPath)" | Set-Content $checksum -Encoding ascii
    Write-Host "Portable: $zipPath"
    Write-Host "SHA256: $hash"
} finally {
    Pop-Location
}
