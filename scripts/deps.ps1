[CmdletBinding()]
param(
    [Parameter(Position = 0)]
    [string]$Command,
    [Parameter(Position = 1)]
    [string]$Package,
    [Parameter(Position = 2)]
    [string]$Version,
    [switch]$Offline,
    [switch]$SkipCheck,
    [switch]$DryRun
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$CargoTomlPath = Join-Path $RepoRoot 'Cargo.toml'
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
            $stagePath = Join-Path $TempRoot ("deps-stage-" + [guid]::NewGuid().ToString('N') + '.tmp')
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
                $restorePath = Join-Path $TempRoot ("deps-restore-" + [guid]::NewGuid().ToString('N') + '.tmp')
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

function Restore-FileBytes {
    param(
        [Parameter(Mandatory)][string]$Path,
        [Parameter(Mandatory)][byte[]]$Bytes
    )

    [void][System.IO.Directory]::CreateDirectory($TempRoot)
    $restorePath = Join-Path $TempRoot ("deps-restore-" + [guid]::NewGuid().ToString('N') + '.tmp')
    try {
        [System.IO.File]::WriteAllBytes($restorePath, $Bytes)
        Replace-FileAtomically -Source $restorePath -Destination $Path
    } finally {
        if (Test-Path -LiteralPath $restorePath) {
            Remove-Item -LiteralPath $restorePath -Force -ErrorAction SilentlyContinue
        }
    }
}

function Invoke-Cargo {
    param(
        [Parameter(Mandatory)][string[]]$Arguments,
        [Parameter(Mandatory)][string]$FailureMessage
    )

    $exitCode = 0
    Push-Location -LiteralPath $RepoRoot
    try {
        try {
            & cargo @Arguments
            $exitCode = $LASTEXITCODE
        } catch {
            throw "无法执行 cargo：$($_.Exception.Message)"
        }
    } finally {
        Pop-Location
    }
    if ($exitCode -ne 0) {
        throw "$FailureMessage（退出码 $exitCode）。"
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

function Get-SectionKind {
    param([Parameter(Mandatory)][string]$Section)

    $name = $Section.Trim()
    if ($name -eq 'workspace.dependencies') {
        return 'workspace'
    }
    if ($name -in @('dependencies', 'dev-dependencies', 'build-dependencies')) {
        return 'direct'
    }
    if ($name -match '^target\..+\.(dependencies|dev-dependencies|build-dependencies)$') {
        return 'direct'
    }
    if ($name -match '^patch(?:\.|$)') {
        return 'patch'
    }
    return 'other'
}

function ConvertFrom-DependencyLine {
    param([Parameter(Mandatory)][AllowEmptyString()][string]$Line)

    $trimmed = $Line.Trim()
    if ($trimmed -eq '' -or $trimmed.StartsWith('#')) {
        return $null
    }

    $match = [regex]::Match($Line, '^\s*(?:"(?<qkey>(?:[^"\\]|\\.)*)"|(?<key>[A-Za-z0-9_-]+))\s*=\s*(?<rest>.+?)\s*$')
    if (-not $match.Success) {
        return $null
    }

    $name = if ($match.Groups['qkey'].Success) { $match.Groups['qkey'].Value } else { $match.Groups['key'].Value }
    $rest = $match.Groups['rest'].Value
    $kind = 'unknown'
    $version = $null
    $workspace = $false
    $path = $null
    $git = $null
    $packageName = $name

    $stringMatch = [regex]::Match($rest, '^"((?:[^"\\]|\\.)*)"(?:\s*(?:#.*)?)?$')
    if ($stringMatch.Success) {
        $kind = 'string'
        $version = $stringMatch.Groups[1].Value
    } else {
        $literalMatch = [regex]::Match($rest, "^'([^']*)'(?:\s*(?:#.*)?)?$")
        if ($literalMatch.Success) {
            $kind = 'string'
            $version = $literalMatch.Groups[1].Value
        } elseif ($rest.TrimStart().StartsWith('{')) {
            $kind = 'inline'
            $workspace = [regex]::IsMatch($rest, '(?<![A-Za-z0-9_-])workspace\s*=\s*true(?![A-Za-z0-9_-])')
            $pathMatch = [regex]::Match($rest, '(?<![A-Za-z0-9_-])path\s*=\s*"([^"]*)"')
            if ($pathMatch.Success) {
                $path = $pathMatch.Groups[1].Value
            }
            $gitMatch = [regex]::Match($rest, '(?<![A-Za-z0-9_-])git\s*=\s*"([^"]*)"')
            if ($gitMatch.Success) {
                $git = $gitMatch.Groups[1].Value
            }
            $versionMatch = [regex]::Match($rest, '(?<![A-Za-z0-9_-])(version\s*=\s*")([^"]*)(")')
            if ($versionMatch.Success) {
                $version = $versionMatch.Groups[2].Value
            }
            $packageMatch = [regex]::Match($rest, '(?<![A-Za-z0-9_-])package\s*=\s*"([^"]*)"')
            if ($packageMatch.Success -and -not [string]::IsNullOrWhiteSpace($packageMatch.Groups[1].Value)) {
                $packageName = $packageMatch.Groups[1].Value
            }
        }
    }

    return [pscustomobject]@{
        Name = $name
        Package = $packageName
        Rest = $rest
        Kind = $kind
        Version = $version
        Workspace = $workspace
        Path = $path
        Git = $git
    }
}

function Get-CargoTomlEntries {
    param([Parameter(Mandatory)][string]$Text)

    $lines = Split-Lines -Text $Text
    $entries = [System.Collections.Generic.List[object]]::new()
    $section = ''
    $sectionKind = 'other'

    for ($i = 0; $i -lt $lines.Length; $i++) {
        $line = $lines[$i].Text
        if ($line -match '^\s*\[\[.+\]\]\s*(?:#.*)?$') {
            $section = ''
            $sectionKind = 'other'
            continue
        }
        if ($line -match '^\s*\[([^\[\]]+)\]\s*(?:#.*)?$') {
            $section = $Matches[1].Trim()
            $sectionKind = Get-SectionKind -Section $section
            continue
        }
        if ($sectionKind -eq 'other') {
            continue
        }
        $entry = ConvertFrom-DependencyLine -Line $line
        if ($null -ne $entry) {
            $entries.Add([pscustomobject]@{
                Section = $section
                SectionKind = $sectionKind
                LineIndex = $i
                Entry = $entry
            })
        }
    }

    return ,$entries.ToArray()
}

function Split-VersionRequirement {
    param(
        [Parameter(Mandatory)][string]$Requirement,
        [Parameter(Mandatory)][string]$PackageName
    )

    $requirementText = $Requirement.Trim()
    $prefix = ''
    if ($requirementText.StartsWith('=')) {
        $prefix = '='
        $requirementText = $requirementText.Substring(1).Trim()
    } elseif ($requirementText.StartsWith('^')) {
        $prefix = '^'
        $requirementText = $requirementText.Substring(1).Trim()
    } elseif ($requirementText.StartsWith('~')) {
        $prefix = '~'
        $requirementText = $requirementText.Substring(1).Trim()
    }

    if ($requirementText -notmatch '^\d+(?:\.\d+){0,2}$') {
        throw "依赖 '$PackageName' 的版本约束 '$Requirement' 过于复杂，无法安全更新。"
    }

    return [pscustomobject]@{
        Prefix = $prefix
        Base = $requirementText
    }
}

function Test-NshVendoredPatchGuard {
    param(
        [Parameter(Mandatory)][string]$PackageName,
        [Parameter(Mandatory)][string]$OldBaseVersion,
        [Parameter(Mandatory)][string]$NewVersion,
        [Parameter(Mandatory)][AllowEmptyCollection()][object[]]$Entries
    )

    if (-not $PackageName.StartsWith('nsh-', [System.StringComparison]::Ordinal)) {
        return
    }

    $hasVendoredPatch = $false
    foreach ($item in $Entries) {
        if ($item.SectionKind -eq 'patch' -and $item.Entry.Package.StartsWith('nsh-', [System.StringComparison]::Ordinal) -and ($item.Entry.Path -or $item.Entry.Git)) {
            $hasVendoredPatch = $true
            break
        }
    }
    if (-not $hasVendoredPatch) {
        return
    }

    $oldParts = $OldBaseVersion.Split('.')
    $newParts = $NewVersion.Split('.')
    $oldMajor = [int]$oldParts[0]
    $newMajor = [int]$newParts[0]
    $crossesBreaking = $oldMajor -ne $newMajor
    if (-not $crossesBreaking -and $oldMajor -eq 0) {
        $oldMinor = if ($oldParts.Length -ge 2) { [int]$oldParts[1] } else { 0 }
        $newMinor = [int]$newParts[1]
        $crossesBreaking = $oldMinor -ne $newMinor
    }
    if ($crossesBreaking) {
        throw "依赖 '$PackageName' 属于 nsh-* 且存在 vendored patch；不能自动跨 breaking 版本从 '$OldBaseVersion' 升级到 '$NewVersion'，请手动处理 vendor 补丁。"
    }
}

function Set-DependencyLineVersion {
    param(
        [Parameter(Mandatory)][string]$Line,
        [Parameter(Mandatory)][string]$NewVersionValue
    )

    $entry = ConvertFrom-DependencyLine -Line $Line
    if ($null -eq $entry) {
        throw '无法解析依赖声明行。'
    }

    if ($entry.Kind -eq 'string') {
        $match = [regex]::Match($Line, '^(\s*(?:"(?:[^"\\]|\\.)*"|[A-Za-z0-9_-]+)\s*=\s*")((?:[^"\\]|\\.)*)(")')
        if (-not $match.Success) {
            $match = [regex]::Match($Line, "^(\s*(?:'[^']*'|[A-Za-z0-9_-]+)\s*=\s*')([^']*)(')")
        }
        if (-not $match.Success) {
            throw '无法定位依赖声明的版本字符串。'
        }
        $valueGroup = $match.Groups[2]
        return $Line.Substring(0, $valueGroup.Index) + $NewVersionValue + $Line.Substring($valueGroup.Index + $valueGroup.Length)
    }

    if ($entry.Kind -eq 'inline') {
        $matches = [regex]::Matches($Line, '(?<![A-Za-z0-9_-])(version\s*=\s*")([^"]*)(")')
        if ($matches.Count -ne 1) {
            throw '无法在 inline table 中唯一定位 version 字段。'
        }
        $valueGroup = $matches[0].Groups[2]
        return $Line.Substring(0, $valueGroup.Index) + $NewVersionValue + $Line.Substring($valueGroup.Index + $valueGroup.Length)
    }

    throw '不支持的依赖声明格式。'
}

function Format-DependencySpec {
    param([Parameter(Mandatory)][object]$Entry)

    if ($Entry.Kind -eq 'string') {
        return $Entry.Version
    }
    if ($Entry.Kind -eq 'inline') {
        if ($Entry.Workspace) {
            return 'workspace = true'
        }
        if ($Entry.Path) {
            return "path = $($Entry.Path)"
        }
        if ($Entry.Git) {
            return "git = $($Entry.Git)"
        }
        if ($null -ne $Entry.Version) {
            return $Entry.Version
        }
        return '（无版本声明）'
    }
    return '（无法解析）'
}

function Show-DirectDependencies {
    $cargoFile = Read-TextFile -Path $CargoTomlPath
    $entries = Get-CargoTomlEntries -Text $cargoFile.Text
    $sections = [System.Collections.Generic.List[string]]::new()
    foreach ($item in $entries) {
        if ($item.SectionKind -in @('direct', 'workspace') -and -not $sections.Contains($item.Section)) {
            $sections.Add($item.Section)
        }
    }

    Write-Output '直接依赖声明：'
    if ($sections.Count -eq 0) {
        Write-Output '  （未找到直接依赖声明）'
        return
    }
    foreach ($section in $sections) {
        Write-Output "  [$section]"
        foreach ($item in $entries) {
            if ($item.Section -eq $section -and $item.SectionKind -in @('direct', 'workspace')) {
                Write-Output "    $($item.Entry.Name) = $(Format-DependencySpec -Entry $item.Entry)"
            }
        }
    }
}

function Test-DependencyUpdates {
    Write-Output '检查可用的兼容锁文件更新（cargo update --dry-run）...'
    $arguments = @('update', '--dry-run')
    if ($Offline) {
        $arguments += '--offline'
    }
    Invoke-Cargo -Arguments $arguments -FailureMessage 'cargo update --dry-run 执行失败'

    Write-Output ''
    Show-DirectDependencies
    Write-Output ''
    Write-Output '依赖检查完成（未修改任何文件）。'
}

function Update-Dependencies {
    $lockFile = Read-TextFile -Path $CargoLockPath
    $arguments = @('update')
    if ($Offline) {
        $arguments += '--offline'
    }

    Write-Output '正在升级 Cargo.lock 中 semver 兼容的依赖...'
    $started = $false
    try {
        $started = $true
        Invoke-Cargo -Arguments $arguments -FailureMessage 'cargo update 执行失败'
        Write-Output 'Cargo.lock 已升级到 semver 兼容的最新版本。'

        if (-not $SkipCheck) {
            $checkArguments = @('check', '--workspace', '--all-targets')
            if ($Offline) {
                $checkArguments += '--offline'
            }
            Write-Output '正在运行 cargo check --workspace --all-targets 验证...'
            Invoke-Cargo -Arguments $checkArguments -FailureMessage 'cargo check --workspace --all-targets 验证失败'
            Write-Output '依赖升级验证通过。'
        } else {
            Write-Output '已跳过 cargo check 验证。'
        }
    } catch {
        $message = $_.Exception.Message
        if ($started) {
            try {
                Restore-FileBytes -Path $lockFile.Path -Bytes $lockFile.OriginalBytes
                throw "$message 已回滚 Cargo.lock。"
            } catch {
                if ($_.Exception.Message -like '*已回滚 Cargo.lock*') {
                    throw
                }
                throw "$message 回滚 Cargo.lock 失败：$($_.Exception.Message)"
            }
        }
        throw
    }
}

function Update-PackageVersion {
    if ([string]::IsNullOrWhiteSpace($Package)) {
        throw 'bump-package 需要指定依赖包名，例如：deps.ps1 bump-package tokio 1.55.1'
    }
    $packageName = $Package.Trim()
    if ($packageName -notmatch '^[A-Za-z0-9_-]+$') {
        throw "依赖包名非法：'$Package'。"
    }
    if ([string]::IsNullOrWhiteSpace($Version)) {
        throw 'bump-package 需要指定目标版本，例如：deps.ps1 bump-package tokio 1.55.1'
    }
    $newVersion = Assert-SemVer -Value $Version -Label '-Version'

    $cargoFile = Read-TextFile -Path $CargoTomlPath
    $lockFile = Read-TextFile -Path $CargoLockPath
    $entries = Get-CargoTomlEntries -Text $cargoFile.Text
    $directEntries = @($entries | Where-Object {
            $_.SectionKind -eq 'direct' -and ($_.Entry.Name -eq $packageName -or $_.Entry.Package -eq $packageName)
        })
    $workspaceEntries = @($entries | Where-Object {
            $_.SectionKind -eq 'workspace' -and ($_.Entry.Name -eq $packageName -or $_.Entry.Package -eq $packageName)
        })

    if ($directEntries.Count -eq 0 -and $workspaceEntries.Count -eq 0) {
        throw "依赖 '$packageName' 不是 Cargo.toml 中的直接依赖，拒绝修改。"
    }

    $targets = [System.Collections.Generic.List[object]]::new()
    $needsWorkspaceEntry = $false

    foreach ($item in $directEntries) {
        if ($item.Entry.Path -or $item.Entry.Git) {
            throw "依赖 '$packageName' 是 path/git 依赖，不能通过 bump-package 修改版本。"
        }
        if ($item.Entry.Workspace) {
            if ($null -ne $item.Entry.Version) {
                throw "依赖 '$packageName' 同时声明了 workspace = true 与 version，无法安全更新。"
            }
            $needsWorkspaceEntry = $true
            continue
        }
        if ($null -eq $item.Entry.Version) {
            throw "依赖 '$packageName' 未声明 version，无法安全更新。"
        }
        $targets.Add($item)
    }

    if ($directEntries.Count -eq 0 -or $needsWorkspaceEntry) {
        if ($workspaceEntries.Count -eq 0) {
            throw "依赖 '$packageName' 使用 workspace = true，但 [workspace.dependencies] 中未找到该依赖。"
        }
        foreach ($item in $workspaceEntries) {
            if ($item.Entry.Path -or $item.Entry.Git) {
                throw "依赖 '$packageName' 在 [workspace.dependencies] 中是 path/git 依赖，不能通过 bump-package 修改版本。"
            }
            if ($null -eq $item.Entry.Version) {
                throw "依赖 '$packageName' 在 [workspace.dependencies] 中未声明 version，无法安全更新。"
            }
            $targets.Add($item)
        }
    }

    if ($targets.Count -eq 0) {
        throw "依赖 '$packageName' 没有可更新的版本声明。"
    }

    $cargoPackageNames = @($targets | ForEach-Object { $_.Entry.Package } | Select-Object -Unique)
    if ($cargoPackageNames.Count -ne 1) {
        throw "依赖 '$packageName' 匹配到多个真实包名（$($cargoPackageNames -join '、')），无法确定 cargo update 目标。"
    }
    $cargoPackageName = $cargoPackageNames[0]

    $lines = Split-Lines -Text $cargoFile.Text
    $plan = [System.Collections.Generic.List[object]]::new()
    foreach ($item in $targets) {
        $requirement = Split-VersionRequirement -Requirement $item.Entry.Version -PackageName $packageName
        Test-NshVendoredPatchGuard -PackageName $cargoPackageName -OldBaseVersion $requirement.Base -NewVersion $newVersion -Entries $entries
        $newRequirement = $requirement.Prefix + $newVersion
        $oldLine = $lines[$item.LineIndex].Text
        $newLine = Set-DependencyLineVersion -Line $oldLine -NewVersionValue $newRequirement
        $lines[$item.LineIndex].Text = $newLine
        $plan.Add([pscustomobject]@{
            Section = $item.Section
            Name = $item.Entry.Name
            Package = $item.Entry.Package
            OldRequirement = $item.Entry.Version
            NewRequirement = $newRequirement
        })
    }
    $newCargoText = Join-Lines -Lines $lines

    Write-Output '依赖版本更新计划：'
    foreach ($item in $plan) {
        $displayName = if ($item.Name -eq $item.Package) { $item.Name } else { "$($item.Name)（package = $($item.Package)）" }
        Write-Output "  [$($item.Section)] $displayName：$($item.OldRequirement) -> $($item.NewRequirement)"
    }
    Write-Output "  随后运行：cargo update -p $cargoPackageName --precise $newVersion"
    if (-not $SkipCheck) {
        Write-Output '  随后运行：cargo check --workspace --all-targets'
    } else {
        Write-Output '  已指定跳过 cargo check 验证。'
    }

    if ($DryRun) {
        Write-Output 'DryRun：未修改任何文件，也未运行 cargo 命令。'
        return
    }

    $started = $false
    try {
        Write-TextFilesAtomically -Updates @(
            [pscustomobject]@{ Path = $cargoFile.Path; Text = $newCargoText; HasBom = $cargoFile.HasBom; OriginalBytes = $cargoFile.OriginalBytes }
        )
        $started = $true

        $updateArguments = @('update', '-p', $cargoPackageName, '--precise', $newVersion)
        if ($Offline) {
            $updateArguments += '--offline'
        }
        Invoke-Cargo -Arguments $updateArguments -FailureMessage "cargo update -p $cargoPackageName --precise $newVersion 失败"

        if (-not $SkipCheck) {
            $checkArguments = @('check', '--workspace', '--all-targets')
            if ($Offline) {
                $checkArguments += '--offline'
            }
            Write-Output '正在运行 cargo check --workspace --all-targets 验证...'
            Invoke-Cargo -Arguments $checkArguments -FailureMessage 'cargo check --workspace --all-targets 验证失败'
            Write-Output '依赖版本更新验证通过。'
        } else {
            Write-Output '已跳过 cargo check 验证。'
        }
        Write-Output "依赖 '$packageName' 已更新为 $newVersion。"
    } catch {
        $message = $_.Exception.Message
        if ($started) {
            $rollbackErrors = [System.Collections.Generic.List[string]]::new()
            try {
                Restore-FileBytes -Path $cargoFile.Path -Bytes $cargoFile.OriginalBytes
            } catch {
                $rollbackErrors.Add("Cargo.toml：$($_.Exception.Message)")
            }
            try {
                Restore-FileBytes -Path $lockFile.Path -Bytes $lockFile.OriginalBytes
            } catch {
                $rollbackErrors.Add("Cargo.lock：$($_.Exception.Message)")
            }
            if ($rollbackErrors.Count -gt 0) {
                throw "$message 回滚失败：$($rollbackErrors -join '；')"
            }
            throw "$message 已回滚 Cargo.toml 和 Cargo.lock。"
        }
        throw
    }
}

try {
    $commandName = if ($null -eq $Command) { '' } else { $Command.Trim().ToLowerInvariant() }
    switch ($commandName) {
        'check' { Test-DependencyUpdates }
        'upgrade' { Update-Dependencies }
        'bump-package' { Update-PackageVersion }
        default {
            throw "未知命令 '$Command'。用法：deps.ps1 check [-Offline] | upgrade [-SkipCheck] [-Offline] | bump-package <Package> <Version> [-SkipCheck] [-DryRun] [-Offline]"
        }
    }
} catch {
    [Console]::Error.WriteLine("错误：$($_.Exception.Message)")
    exit 1
}
