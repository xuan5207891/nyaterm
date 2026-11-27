<#
.SYNOPSIS
交互式构建 NyaTerm Windows x64 免安装包或可安装包。

.DESCRIPTION
可交互选择包型和版本，也可通过参数指定。四段版本号（例如 2.0.8.1126）会转换为 Cargo 版本格式 2.0.8+1126。
指定的新版本会更新仓库根目录的 Cargo.toml 和 Cargo.lock；打包产物写入 dist 目录。
稳定版安装包会生成安装 EXE 和 MSI；预发布版不生成 MSI。

.PARAMETER PackageType
包型：portable 表示免安装 ZIP；installer 表示可安装包。省略时会交互询问。

.PARAMETER Version
可选版本号。支持 Cargo SemVer，也支持四段式 x.y.z.n；省略时会交互询问，直接回车则保留当前版本。

.EXAMPLE
.\package-windows.ps1
交互选择包型和版本。

.EXAMPLE
.\package-windows.ps1 -PackageType portable -Version 2.0.8.1126
构建 2.0.8.1126 版本的 Windows x64 免安装 ZIP。

.EXAMPLE
.\package-windows.ps1 -PackageType installer -Version 2.0.8.1126
构建 2.0.8.1126 版本的 Windows x64 可安装包。

.NOTES
打包需要项目所需的 Rust、Python 和 Windows 打包工具已安装并可用。脚本本身不会自动还原已更新的版本文件。
#>
[CmdletBinding()]
param(
    [ValidateSet('portable', 'installer')]
    [string]$PackageType,

    [string]$Version
)

$ErrorActionPreference = 'Stop'
$repoRoot = $PSScriptRoot
$bumpScript = Join-Path $repoRoot 'scripts\release\bump_version.py'
$packageScript = Join-Path $repoRoot 'scripts\release\package_native.py'

if (-not (Test-Path -LiteralPath $bumpScript -PathType Leaf) -or
    -not (Test-Path -LiteralPath $packageScript -PathType Leaf)) {
    throw "Packaging scripts were not found under: $repoRoot"
}

if (-not $PackageType) {
    Write-Host ''
    Write-Host 'Choose the Windows x64 package type:'
    Write-Host '  1. Portable (免安装 ZIP)'
    Write-Host '  2. Installer (可安装 EXE; stable versions also produce MSI)'
    while (-not $PackageType) {
        $choice = Read-Host 'Enter 1 or 2'
        switch ($choice.Trim()) {
            '1' { $PackageType = 'portable' }
            '2' { $PackageType = 'installer' }
            default { Write-Warning 'Please enter 1 or 2.' }
        }
    }
}

$cargoToml = Get-Content -LiteralPath (Join-Path $repoRoot 'Cargo.toml') -Raw
$versionMatch = [regex]::Match(
    $cargoToml,
    '(?ms)^\[workspace\.package\][^\[]*?^\s*version\s*=\s*["'']([^"'']+)["'']'
)
if (-not $versionMatch.Success) {
    throw 'Could not read [workspace.package].version from Cargo.toml.'
}
$currentVersion = $versionMatch.Groups[1].Value

if (-not $PSBoundParameters.ContainsKey('Version')) {
    $Version = Read-Host "Version (Enter keeps current $currentVersion; e.g. 2.0.8.1126)"
}

$cargoVersion = $currentVersion
if (-not [string]::IsNullOrWhiteSpace($Version)) {
    $versionInput = $Version.Trim()
    $fourPart = [regex]::Match(
        $versionInput,
        '^[vV]?(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$'
    )
    if ($fourPart.Success) {
        # Windows-style x.y.z.n is represented in Cargo SemVer as x.y.z+n.
        $cargoVersion = '{0}.{1}.{2}+{3}' -f `
            $fourPart.Groups[1].Value, $fourPart.Groups[2].Value,
            $fourPart.Groups[3].Value, $fourPart.Groups[4].Value
    } else {
        $cargoVersion = $versionInput
    }
}

$python = Get-Command 'python' -ErrorAction SilentlyContinue
$pythonPrefix = @()
if (-not $python) {
    $python = Get-Command 'py' -ErrorAction SilentlyContinue
    if ($python) {
        $pythonPrefix = @('-3')
    }
}
if (-not $python) {
    throw 'Python 3 was not found. Install Python 3 and ensure python.exe or py.exe is on PATH.'
}

Push-Location $repoRoot
$originalLocation = $true
$envNames = @('NYATERM_VERSION', 'NYATERM_ARTIFACT_VERSION', 'NYATERM_WINDOWS_PACKAGE')
$oldEnvironment = @{}
foreach ($name in $envNames) {
    $oldEnvironment[$name] = [Environment]::GetEnvironmentVariable($name, 'Process')
}
try {
    Write-Host "==> Selected package: $PackageType"
    Write-Host "==> Cargo release version: $cargoVersion"
    Write-Host 'If this differs from the current version, Cargo.toml and Cargo.lock will be updated.'

    if ($cargoVersion -ne $currentVersion) {
        $bumpArgs = @($pythonPrefix) + @($bumpScript, $cargoVersion)
        & $python.Source @bumpArgs
        if ($LASTEXITCODE -ne 0) {
            throw "Version update failed (exit code $LASTEXITCODE)."
        }
    }

    $env:NYATERM_VERSION = $cargoVersion
    Remove-Item Env:NYATERM_ARTIFACT_VERSION -ErrorAction SilentlyContinue
    $env:NYATERM_WINDOWS_PACKAGE = $PackageType
    $packageArgs = @($pythonPrefix) + @($packageScript, 'x86_64-pc-windows-msvc')
    & $python.Source @packageArgs
    if ($LASTEXITCODE -ne 0) {
        throw "Packaging failed (exit code $LASTEXITCODE). Check the build output above."
    }

    Write-Host ''
    Write-Host "Packaging completed. Artifacts are in: $(Join-Path $repoRoot 'dist')" -ForegroundColor Green
} finally {
    foreach ($name in $envNames) {
        $oldValue = $oldEnvironment[$name]
        if ($null -eq $oldValue) {
            Remove-Item "Env:$name" -ErrorAction SilentlyContinue
        } else {
            [Environment]::SetEnvironmentVariable($name, $oldValue, 'Process')
        }
    }
    if ($originalLocation) {
        Pop-Location
    }
}
