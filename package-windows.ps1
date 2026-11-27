<#
.SYNOPSIS
交互式选择并构建 NyaTerm Windows x64 免安装包、可安装包或全部产物。

.DESCRIPTION
可交互选择包型和版本，也可通过参数指定。四段版本号（例如 2.0.8.1126）会转换为 Cargo 版本格式 2.0.8+1126。
指定的新版本会更新仓库根目录的 Cargo.toml 和 Cargo.lock；打包产物写入 dist 目录。
稳定版安装包会生成安装 EXE 和 MSI；预发布版不生成 MSI。

.PARAMETER PackageType
包型：portable 表示免安装 ZIP；installer 表示可安装包；all 表示两者。省略时可交互选择多个产物。

.PARAMETER Version
可选版本号。支持 Cargo SemVer，也支持四段式 x.y.z.n；省略时会交互询问，直接回车则保留当前版本。

.EXAMPLE
.\package-windows.ps1
交互选择一个或多个包型和版本。

.EXAMPLE
.\package-windows.ps1 -PackageType portable -Version 2.0.8.1126
构建 2.0.8.1126 版本的 Windows x64 免安装 ZIP。

.EXAMPLE
.\package-windows.ps1 -PackageType installer -Version 2.0.8.1126
构建 2.0.8.1126 版本的 Windows x64 可安装包。

.EXAMPLE
.\package-windows.ps1 -PackageType all -Version 2.0.8.1126
构建 2.0.8.1126 版本的 Windows x64 免安装包和可安装包。

.NOTES
打包需要项目所需的 Rust、Python 和 Windows 打包工具已安装并可用。脚本本身不会自动还原已更新的版本文件。
#>
[CmdletBinding()]
param(
    [ValidateSet('portable', 'installer', 'all')]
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

$selectedPackageTypes = @()
if ($PackageType) {
    if ($PackageType -eq 'all') {
        $selectedPackageTypes = @('portable', 'installer')
    } else {
        $selectedPackageTypes = @($PackageType)
    }
} else {
    Write-Host ''
    Write-Host '请选择要打包的 Windows x64 产物（可输入多个数字，以逗号分隔）：'
    Write-Host '  1. 免安装包（Portable ZIP）'
    Write-Host '  2. 可安装包（Setup EXE；稳定版同时生成 MSI）'
    Write-Host '  3. 全部产物（1 + 2）'
    while ($selectedPackageTypes.Count -eq 0) {
        $selection = Read-Host '请输入选项，例如 1 或 1,2'
        $choices = @($selection -split '[,，]' | ForEach-Object { $_.Trim() })
        $invalidChoices = @($choices | Where-Object { $_ -notin @('1', '2', '3') })
        if ($choices.Count -eq 0 -or $choices -contains '' -or $invalidChoices.Count -gt 0) {
            Write-Warning '输入无效，请使用 1、2、3，并用逗号分隔多个选项。'
            continue
        }

        if ($choices -contains '3' -or ($choices -contains '1' -and $choices -contains '2')) {
            $selectedPackageTypes = @('portable', 'installer')
        } elseif ($choices -contains '1') {
            $selectedPackageTypes = @('portable')
        } else {
            $selectedPackageTypes = @('installer')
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
    $Version = Read-Host "请输入版本号（直接回车保留当前版本 $currentVersion，例如 2.0.8.1126）"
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
    Write-Host "==> Selected packages: $($selectedPackageTypes -join ', ')"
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
    $packageArgs = @($pythonPrefix) + @($packageScript, 'x86_64-pc-windows-msvc')
    foreach ($selectedType in $selectedPackageTypes) {
        $env:NYATERM_WINDOWS_PACKAGE = $selectedType
        Write-Host ''
        Write-Host "==> Building $selectedType package(s)..."
        & $python.Source @packageArgs
        if ($LASTEXITCODE -ne 0) {
            throw "Packaging $selectedType failed (exit code $LASTEXITCODE). Check the build output above."
        }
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
