[CmdletBinding()]
param(
    [Parameter(Position = 0)]
    [string]$Command,
    [string]$Part,
    [string]$Version,
    [string]$Build,
    [switch]$DryRun,
    [string]$Tag
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

if ([string]::IsNullOrWhiteSpace($Tag) -and -not [string]::IsNullOrWhiteSpace($env:TAG)) {
    $Tag = $env:TAG
}

$RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$CargoTomlPath = Join-Path $RepoRoot 'Cargo.toml'
$NshJsonPath = Join-Path $RepoRoot 'nsh.json'
$CargoLockPath = Join-Path $RepoRoot 'Cargo.lock'
$TempRoot = Join-Path $RepoRoot 'tmp'

function Read-TextFile {
    param([Parameter(Mandatory)][string]$Path)

    if (-not (Test-Path -LiteralPath $Path -PathType Leaf)) {
        throw "找不到文件：$Path"
    }

    $bytes = [System.IO.File]::ReadAllBytes($Path)
    $hasBom = $bytes.Length -ge 3 -and $bytes[0] -eq 0xEF -and $bytes[1] -eq 0xBB -and $bytes[2] -eq 0xBF
    $offset = if ($hasBom) { 3 } else { 0 }
    $encoding = [System.Text.UTF8Encoding]::new($false, $true)
    try {
        $text = $encoding.GetString($bytes, $offset, $bytes.Length - $offset)
    } catch {
        throw "文件不是有效的 UTF-8 编码：$Path"
    }

    return [pscustomobject]@{
        Path = $Path
        Text = $text
        HasBom = $hasBom
        OriginalBytes = $bytes
    }
}

function Split-Lines {
    param([Parameter(Mandatory)][AllowEmptyString()][string]$Text)

    $tokens = [regex]::Split($Text, '(\r\n|\n|\r)')
    $lines = [System.Collections.Generic.List[object]]::new()
    for ($i = 0; $i -lt $tokens.Length; $i += 2) {
        $eol = if ($i + 1 -lt $tokens.Length) { $tokens[$i + 1] } else { '' }
        $lines.Add([pscustomobject]@{ Text = $tokens[$i]; Eol = $eol })
    }
    return ,$lines.ToArray()
}

function Join-Lines {
    param([Parameter(Mandatory)][object[]]$Lines)

    $builder = [System.Text.StringBuilder]::new()
    foreach ($line in $Lines) {
        [void]$builder.Append($line.Text)
        [void]$builder.Append($line.Eol)
    }
    return $builder.ToString()
}

function Replace-FileAtomically {
    param(
        [Parameter(Mandatory)][string]$Source,
        [Parameter(Mandatory)][string]$Destination
    )

    [System.IO.File]::Move($Source, $Destination, $true)
}

function Write-TextFilesAtomically {
    param([Parameter(Mandatory)][object[]]$Updates)

    [void][System.IO.Directory]::CreateDirectory($TempRoot)
    $staged = [System.Collections.Generic.List[object]]::new()
    $replaced = [System.Collections.Generic.List[object]]::new()

    try {
        foreach ($update in $Updates) {
            $stagePath = Join-Path $TempRoot ("version-stage-" + [guid]::NewGuid().ToString('N') + '.tmp')
            $staged.Add([pscustomobject]@{ Update = $update; StagePath = $stagePath })
            $encoding = [System.Text.UTF8Encoding]::new([bool]$update.HasBom)
            [System.IO.File]::WriteAllText($stagePath, $update.Text, $encoding)
        }

        foreach ($item in $staged) {
            Replace-FileAtomically -Source $item.StagePath -Destination $item.Update.Path
            $replaced.Add($item)
        }
    } catch {
        foreach ($item in $replaced) {
            try {
                $restorePath = Join-Path $TempRoot ("version-restore-" + [guid]::NewGuid().ToString('N') + '.tmp')
                [System.IO.File]::WriteAllBytes($restorePath, $item.Update.OriginalBytes)
                Replace-FileAtomically -Source $restorePath -Destination $item.Update.Path
            } catch {
                [Console]::Error.WriteLine("警告：回滚文件失败：$($item.Update.Path)")
            }
        }
        throw
    } finally {
        foreach ($item in $staged) {
            if (Test-Path -LiteralPath $item.StagePath) {
                Remove-Item -LiteralPath $item.StagePath -Force -ErrorAction SilentlyContinue
            }
        }
    }
}

function Assert-SemVer {
    param(
        [Parameter(Mandatory)][AllowEmptyString()][string]$Value,
        [string]$Label = '版本号'
    )

    $trimmed = $Value.Trim()
    if ($trimmed -notmatch '^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$') {
        throw "$Label 非法：'$Value'。需要 x.y.z 形式（例如 0.2.0）。"
    }
    return $trimmed
}

function Get-CargoPackageInfo {
    param([Parameter(Mandatory)][string]$Text)

    $lines = Split-Lines -Text $Text
    $inPackage = $false
    $name = $null
    $version = $null
    $versionLineIndex = -1
    $nameCount = 0
    $versionCount = 0

    for ($i = 0; $i -lt $lines.Length; $i++) {
        $line = $lines[$i].Text
        if ($line -match '^\s*\[\[.+\]\]\s*(?:#.*)?$') {
            $inPackage = $false
            continue
        }
        if ($line -match '^\s*\[([^\[\]]+)\]\s*(?:#.*)?$') {
            $inPackage = ($Matches[1].Trim() -eq 'package')
            continue
        }
        if (-not $inPackage) {
            continue
        }
        if ($line -match '^\s*name\s*=\s*"([^"]*)"') {
            $name = $Matches[1]
            $nameCount++
        } elseif ($line -match '^\s*version\s*=\s*"([^"]*)"') {
            $version = $Matches[1]
            $versionLineIndex = $i
            $versionCount++
        }
    }

    if ($nameCount -ne 1 -or [string]::IsNullOrWhiteSpace($name)) {
        throw 'Cargo.toml 中未找到唯一的 [package] name。'
    }
    if ($versionCount -ne 1 -or [string]::IsNullOrWhiteSpace($version)) {
        throw 'Cargo.toml 中未找到唯一的 [package] version。'
    }

    return [pscustomobject]@{
        Name = $name
        Version = $version
        VersionLineIndex = $versionLineIndex
    }
}

function Set-CargoPackageVersion {
    param(
        [Parameter(Mandatory)][string]$Text,
        [Parameter(Mandatory)][string]$NewVersion
    )

    $info = Get-CargoPackageInfo -Text $Text
    $lines = Split-Lines -Text $Text
    $line = $lines[$info.VersionLineIndex].Text
    $match = [regex]::Match($line, '^(\s*version\s*=\s*")([^"]*)(")')
    if (-not $match.Success) {
        throw '无法定位 Cargo.toml 的 [package] version 行。'
    }
    $valueGroup = $match.Groups[2]
    $lines[$info.VersionLineIndex].Text = $line.Substring(0, $valueGroup.Index) + $NewVersion + $line.Substring($valueGroup.Index + $valueGroup.Length)
    return Join-Lines -Lines $lines
}

function Get-CargoLockRootInfo {
    param(
        [Parameter(Mandatory)][string]$Text,
        [Parameter(Mandatory)][string]$PackageName
    )

    $lines = Split-Lines -Text $Text
    $starts = [System.Collections.Generic.List[int]]::new()
    for ($i = 0; $i -lt $lines.Length; $i++) {
        if ($lines[$i].Text -match '^\s*\[\[package\]\]\s*(?:#.*)?$') {
            $starts.Add($i)
        }
    }

    $foundBlocks = [System.Collections.Generic.List[object]]::new()
    for ($s = 0; $s -lt $starts.Count; $s++) {
        $start = $starts[$s]
        $end = if ($s + 1 -lt $starts.Count) { $starts[$s + 1] - 1 } else { $lines.Length - 1 }
        $name = $null
        $version = $null
        $versionLineIndex = -1
        for ($i = $start; $i -le $end; $i++) {
            $line = $lines[$i].Text
            if ($i -gt $start -and $line -match '^\s*\[(?!\[)') {
                break
            }
            if ($line -match '^\s*name\s*=\s*"([^"]*)"') {
                $name = $Matches[1]
            } elseif ($line -match '^\s*version\s*=\s*"([^"]*)"') {
                $version = $Matches[1]
                $versionLineIndex = $i
            }
        }
        if ($name -eq $PackageName) {
            $foundBlocks.Add([pscustomobject]@{
                Name = $name
                Version = $version
                VersionLineIndex = $versionLineIndex
            })
        }
    }

    if ($foundBlocks.Count -eq 0) {
        throw "Cargo.lock 中未找到根包 '$PackageName'。"
    }
    if ($foundBlocks.Count -gt 1) {
        throw "Cargo.lock 中找到多个名为 '$PackageName' 的包，无法确定根包版本。"
    }
    if ([string]::IsNullOrWhiteSpace($foundBlocks[0].Version) -or $foundBlocks[0].VersionLineIndex -lt 0) {
        throw "Cargo.lock 中根包 '$PackageName' 缺少 version。"
    }

    return $foundBlocks[0]
}

function Set-CargoLockRootVersion {
    param(
        [Parameter(Mandatory)][string]$Text,
        [Parameter(Mandatory)][string]$PackageName,
        [Parameter(Mandatory)][string]$NewVersion
    )

    $info = Get-CargoLockRootInfo -Text $Text -PackageName $PackageName
    $lines = Split-Lines -Text $Text
    $line = $lines[$info.VersionLineIndex].Text
    $match = [regex]::Match($line, '^(\s*version\s*=\s*")([^"]*)(")')
    if (-not $match.Success) {
        throw "无法定位 Cargo.lock 中 '$PackageName' 的 version 行。"
    }
    $valueGroup = $match.Groups[2]
    $lines[$info.VersionLineIndex].Text = $line.Substring(0, $valueGroup.Index) + $NewVersion + $line.Substring($valueGroup.Index + $valueGroup.Length)
    return Join-Lines -Lines $lines
}

function Get-NshInfo {
    param([Parameter(Mandatory)][string]$Text)

    try {
        $document = [System.Text.Json.JsonDocument]::Parse($Text)
    } catch {
        throw "nsh.json 不是有效的 JSON：$($_.Exception.Message)"
    }

    try {
        $root = $document.RootElement
        if ($root.ValueKind -ne [System.Text.Json.JsonValueKind]::Object) {
            throw 'nsh.json 顶层必须是 JSON 对象。'
        }
        $properties = @{}
        foreach ($property in $root.EnumerateObject()) {
            $properties[$property.Name] = $property.Value
        }
        if (-not $properties.ContainsKey('version') -or $properties['version'].ValueKind -ne [System.Text.Json.JsonValueKind]::String) {
            throw 'nsh.json 缺少字符串字段 version。'
        }
        if (-not $properties.ContainsKey('build') -or $properties['build'].ValueKind -ne [System.Text.Json.JsonValueKind]::Number) {
            throw 'nsh.json 缺少数字字段 build。'
        }
        $version = $properties['version'].GetString()
        try {
            $buildNumber = $properties['build'].GetInt64()
        } catch {
            throw 'nsh.json 的 build 必须是整数。'
        }
    } finally {
        $document.Dispose()
    }

    $versionMatches = [regex]::Matches($Text, '(?m)^([ \t]*"version"\s*:\s*")([^"\r\n]*)(")')
    if ($versionMatches.Count -ne 1) {
        throw '无法在 nsh.json 中唯一定位顶层 version 字段。'
    }
    $buildMatches = [regex]::Matches($Text, '(?m)^([ \t]*"build"\s*:\s*)(\d+)(\s*,?\s*)$')
    if ($buildMatches.Count -ne 1) {
        throw '无法在 nsh.json 中唯一定位顶层 build 字段。'
    }
    if ($versionMatches[0].Groups[2].Value -ne $version) {
        throw 'nsh.json 的 version 字段格式无法安全编辑。'
    }
    if ([long]$buildMatches[0].Groups[2].Value -ne $buildNumber) {
        throw 'nsh.json 的 build 字段格式无法安全编辑。'
    }

    return [pscustomobject]@{
        Version = $version
        Build = $buildNumber
    }
}

function Set-NshVersion {
    param(
        [Parameter(Mandatory)][string]$Text,
        [Parameter(Mandatory)][string]$NewVersion
    )

    $match = [regex]::Match($Text, '(?m)^([ \t]*"version"\s*:\s*")([^"\r\n]*)(")')
    if (-not $match.Success) {
        throw '无法在 nsh.json 中定位 version 字段。'
    }
    $valueGroup = $match.Groups[2]
    return $Text.Substring(0, $valueGroup.Index) + $NewVersion + $Text.Substring($valueGroup.Index + $valueGroup.Length)
}

function Set-NshBuild {
    param(
        [Parameter(Mandatory)][string]$Text,
        [Parameter(Mandatory)][long]$NewBuild
    )

    $match = [regex]::Match($Text, '(?m)^([ \t]*"build"\s*:\s*)(\d+)(\s*,?\s*)$')
    if (-not $match.Success) {
        throw '无法在 nsh.json 中定位 build 字段。'
    }
    $valueGroup = $match.Groups[2]
    return $Text.Substring(0, $valueGroup.Index) + $NewBuild.ToString([System.Globalization.CultureInfo]::InvariantCulture) + $Text.Substring($valueGroup.Index + $valueGroup.Length)
}

function Show-Versions {
    $cargoFile = Read-TextFile -Path $CargoTomlPath
    $cargo = Get-CargoPackageInfo -Text $cargoFile.Text
    $nshFile = Read-TextFile -Path $NshJsonPath
    $nsh = Get-NshInfo -Text $nshFile.Text
    $lockFile = Read-TextFile -Path $CargoLockPath
    $lock = Get-CargoLockRootInfo -Text $lockFile.Text -PackageName $cargo.Name

    Write-Output "项目包名：$($cargo.Name)"
    Write-Output "Cargo.toml 版本：$($cargo.Version)"
    Write-Output "nsh.json 版本：$($nsh.Version)（build $($nsh.Build)）"
    Write-Output "Cargo.lock 根包版本：$($lock.Version)"
}

function Test-Versions {
    $cargoFile = Read-TextFile -Path $CargoTomlPath
    $cargo = Get-CargoPackageInfo -Text $cargoFile.Text
    $nshFile = Read-TextFile -Path $NshJsonPath
    $nsh = Get-NshInfo -Text $nshFile.Text
    $lockFile = Read-TextFile -Path $CargoLockPath
    $lock = Get-CargoLockRootInfo -Text $lockFile.Text -PackageName $cargo.Name

    $errors = [System.Collections.Generic.List[string]]::new()
    foreach ($entry in @(
            @{ Label = 'Cargo.toml [package] version'; Value = $cargo.Version },
            @{ Label = 'nsh.json version'; Value = $nsh.Version },
            @{ Label = "Cargo.lock 根包 $($cargo.Name) version"; Value = $lock.Version })) {
        try {
            [void](Assert-SemVer -Value $entry.Value -Label $entry.Label)
        } catch {
            $errors.Add($_.Exception.Message)
        }
    }

    if ($cargo.Version -ne $nsh.Version) {
        $errors.Add("Cargo.toml 版本 '$($cargo.Version)' 与 nsh.json 版本 '$($nsh.Version)' 不一致。")
    }
    if ($cargo.Version -ne $lock.Version) {
        $errors.Add("Cargo.toml 版本 '$($cargo.Version)' 与 Cargo.lock 根包版本 '$($lock.Version)' 不一致。")
    }
    if ($nsh.Build -lt 0) {
        $errors.Add("nsh.json build 不能为负数：$($nsh.Build)。")
    }
    if (-not [string]::IsNullOrWhiteSpace($Tag)) {
        $expectedTag = "v$($cargo.Version)"
        if ($Tag -ne $expectedTag) {
            $errors.Add("tag '$Tag' 与版本不匹配，期望 '$expectedTag'。")
        }
    }

    if ($errors.Count -gt 0) {
        foreach ($message in $errors) {
            [Console]::Error.WriteLine("错误：$message")
        }
        exit 1
    }

    $tagMessage = if (-not [string]::IsNullOrWhiteSpace($Tag)) { "，tag $Tag 匹配" } else { '' }
    Write-Output "版本检查通过：Cargo.toml、nsh.json、Cargo.lock 均为 $($cargo.Version)（build $($nsh.Build)）$tagMessage。"
}

function Update-Version {
    $cargoFile = Read-TextFile -Path $CargoTomlPath
    $cargo = Get-CargoPackageInfo -Text $cargoFile.Text
    $nshFile = Read-TextFile -Path $NshJsonPath
    $nsh = Get-NshInfo -Text $nshFile.Text
    $lockFile = Read-TextFile -Path $CargoLockPath
    $lock = Get-CargoLockRootInfo -Text $lockFile.Text -PackageName $cargo.Name

    $currentVersion = Assert-SemVer -Value $cargo.Version -Label 'Cargo.toml 当前版本'
    $hasPart = -not [string]::IsNullOrWhiteSpace($Part)
    $hasVersion = -not [string]::IsNullOrWhiteSpace($Version)
    if ($hasPart -eq $hasVersion) {
        throw 'bump 需要且只能指定 -Part patch|minor|major 或 -Version x.y.z 之一。'
    }

    if ($hasVersion) {
        $newVersion = Assert-SemVer -Value $Version -Label '-Version'
    } else {
        $partName = $Part.Trim().ToLowerInvariant()
        if ($partName -notin @('patch', 'minor', 'major')) {
            throw "未知的 -Part '$Part'。只支持 patch、minor、major。"
        }
        $parts = $currentVersion.Split('.')
        $major = [long]$parts[0]
        $minor = [long]$parts[1]
        $patch = [long]$parts[2]
        switch ($partName) {
            'patch' { $patch++ }
            'minor' { $minor++; $patch = 0 }
            'major' { $major++; $minor = 0; $patch = 0 }
        }
        $newVersion = "$major.$minor.$patch"
    }

    if (-not [string]::IsNullOrWhiteSpace($Build)) {
        $parsedBuild = 0L
        if (-not [long]::TryParse($Build.Trim(), [System.Globalization.NumberStyles]::None, [System.Globalization.CultureInfo]::InvariantCulture, [ref]$parsedBuild) -or $parsedBuild -lt 0) {
            throw "-Build 非法：'$Build'。需要非负整数。"
        }
        $newBuild = $parsedBuild
    } else {
        if ($nsh.Build -lt 0) {
            throw "nsh.json 当前 build 非法：$($nsh.Build)。"
        }
        $newBuild = $nsh.Build + 1
    }

    $newCargoText = Set-CargoPackageVersion -Text $cargoFile.Text -NewVersion $newVersion
    $newNshText = Set-NshVersion -Text $nshFile.Text -NewVersion $newVersion
    $newNshText = Set-NshBuild -Text $newNshText -NewBuild $newBuild
    $newLockText = Set-CargoLockRootVersion -Text $lockFile.Text -PackageName $cargo.Name -NewVersion $newVersion

    Write-Output '版本更新计划：'
    Write-Output "  Cargo.toml：$($cargo.Version) -> $newVersion"
    Write-Output "  nsh.json：$($nsh.Version) -> $newVersion，build $($nsh.Build) -> $newBuild"
    Write-Output "  Cargo.lock（$($cargo.Name)）：$($lock.Version) -> $newVersion"

    if ($DryRun) {
        Write-Output 'DryRun：未写入任何文件。'
        return
    }

    Write-TextFilesAtomically -Updates @(
        [pscustomobject]@{ Path = $cargoFile.Path; Text = $newCargoText; HasBom = $cargoFile.HasBom; OriginalBytes = $cargoFile.OriginalBytes },
        [pscustomobject]@{ Path = $nshFile.Path; Text = $newNshText; HasBom = $nshFile.HasBom; OriginalBytes = $nshFile.OriginalBytes },
        [pscustomobject]@{ Path = $lockFile.Path; Text = $newLockText; HasBom = $lockFile.HasBom; OriginalBytes = $lockFile.OriginalBytes }
    )

    Write-Output "版本已更新为 $newVersion（build $newBuild）。"
}

try {
    $commandName = if ($null -eq $Command) { '' } else { $Command.Trim().ToLowerInvariant() }
    switch ($commandName) {
        'show' { Show-Versions }
        'check' { Test-Versions }
        'bump' { Update-Version }
        default {
            throw "未知命令 '$Command'。用法：version.ps1 show | check [-Tag vX.Y.Z] | bump (-Part patch|minor|major | -Version x.y.z) [-Build N] [-DryRun]"
        }
    }
} catch {
    [Console]::Error.WriteLine("错误：$($_.Exception.Message)")
    exit 1
}
