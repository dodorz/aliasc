#!/usr/bin/env pwsh
# alias.ps1 - PowerShell 5.1 / 7+ activator.
#
# Loads the compiled definitions into the current PowerShell session. All the
# work lives in the compiler: `aliasc init pwsh` refreshes the artifact when its
# manifest is stale and prints the code that loads it, so this file only finds
# the compiler and Invoke-Expressions that output.
#
# Compiler search order: ALIASC_BINARY, `aliasc` on PATH (scoop, cargo), the copy
# beside this file (release bundle), then the bundled fetcher through `sh`
# (Git for Windows and WSL provide it). Without a compiler the last good artifact
# is reused; with neither, alias-fallback.ps1 parses the DSL.
#
# PowerShell definitions are a Windows target only (ALIASC_PLATFORM selects it);
# the compiler refuses to emit pwsh code for a Linux or macOS target.
#
# Activate from $PROFILE:
#   . /path/to/aliasc/alias.ps1

if ($env:ALIASDSL_NOLOAD -eq '1') { return }

$libDir = $env:ALIASC_LIB_DIR
if (-not $libDir) {
    # Follow symlinks: the siblings live at the target, not next to the link.
    $selfDir = $PSScriptRoot
    if ($PSCommandPath) {
        $resolved = (Resolve-Path -LiteralPath $PSCommandPath -ErrorAction SilentlyContinue).Path
        if ($resolved) { $selfDir = Split-Path -Parent $resolved }
    }
    $dataDir = if ($env:XDG_DATA_HOME) { Join-Path $env:XDG_DATA_HOME 'aliasc' } else { Join-Path $HOME '.local/share/aliasc' }
    $candidates = @($selfDir, $dataDir) | Where-Object { $_ }
    $libDir = $candidates | Where-Object { Test-Path -LiteralPath (Join-Path $_ 'alias-fallback.ps1') -PathType Leaf } | Select-Object -First 1
    if (-not $libDir) { $libDir = $dataDir }
}
$fetcher = if ($env:ALIASC_FETCHER) { $env:ALIASC_FETCHER } else { Join-Path $libDir 'alias-fetch.sh' }
$cacheDir = if ($env:ALIASC_CACHE_DIR) { $env:ALIASC_CACHE_DIR }
            elseif ($env:XDG_CACHE_HOME) { Join-Path $env:XDG_CACHE_HOME 'aliasc' }
            else { Join-Path $HOME '.cache/aliasc' }
$sourceFile = if ($env:ALIAS_FILE) { $env:ALIAS_FILE } else { Join-Path $HOME '.config/alias' }
$shellName = if ($PSVersionTable.PSEdition -eq 'Desktop') { 'powershell' } else { 'pwsh' }

# The compiler refuses to emit powershell/pwsh for a non-Windows target, so the
# platform must be explicit rather than 'auto' (which would resolve to the host).
$platformName =
    if ($env:ALIASC_PLATFORM) { $env:ALIASC_PLATFORM }
    elseif ($PSVersionTable.PSEdition -eq 'Desktop') { 'windows' }
    elseif ($IsWindows) { 'windows' }
    elseif ($IsMacOS) { 'macos' }
    else { 'linux' }

function Write-AliascError([string]$Message) {
    [Console]::Error.WriteLine("aliasc: $Message")
}

# --- compiler -------------------------------------------------------------

$binary = $env:ALIASC_BINARY
if ($binary -and -not (Test-Path -LiteralPath $binary -PathType Leaf)) { $binary = $null }
if (-not $binary) {
    $command = Get-Command aliasc -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($command) { $binary = $command.Source }
}
if (-not $binary) {
    foreach ($name in @('aliasc.exe', 'aliasc')) {
        $candidate = Join-Path $libDir $name
        if (Test-Path -LiteralPath $candidate -PathType Leaf) { $binary = $candidate; break }
    }
}
if (-not $binary) {
    $sh = Get-Command sh -CommandType Application -ErrorAction SilentlyContinue
    if ($sh -and (Test-Path -LiteralPath $fetcher -PathType Leaf)) {
        $binary = (& $sh.Source $fetcher --print-binary-path 2>$null | Select-Object -First 1)
        if (-not $binary -or -not (Test-Path -LiteralPath $binary -PathType Leaf)) {
            Write-AliascError 'compiler is not cached; fetching it now'
            & $sh.Source $fetcher > $null 2>&1
            $binary = (& $sh.Source $fetcher --print-binary-path 2>$null | Select-Object -First 1)
        }
    }
}

# --- load -----------------------------------------------------------------

$loaded = $false
if ($binary -and (Test-Path -LiteralPath $binary -PathType Leaf)) {
    if ($platformName -ne 'windows') {
        # Not something to work around: the backend genuinely has no non-Windows
        # powershell target (see backend::generate).
        Write-AliascError 'powershell/pwsh definitions need a Windows target; set ALIASC_PLATFORM=windows or skip this activator'
    } else {
        # stderr stays visible: compile notes and DSL diagnostics belong there.
        $output = & $binary init $shellName --platform $platformName --source $sourceFile --cache-dir $cacheDir | Out-String
        if ($LASTEXITCODE -eq 0 -and -not [string]::IsNullOrWhiteSpace($output)) {
            Invoke-Expression $output
            $loaded = $true
        }
    }
}

if (-not $loaded) {
    # Degraded mode: reuse the last good artifact before parsing the DSL.
    $artifact = Join-Path $cacheDir "alias.$shellName.ps1"
    if (Test-Path -LiteralPath $artifact -PathType Leaf) {
        Write-AliascError "refresh failed; dot-sourcing the last good artifact: $artifact"
        . $artifact
        $loaded = $true
    }
}

if (-not $loaded) {
    $fallback = Join-Path $libDir 'alias-fallback.ps1'
    if (Test-Path -LiteralPath $fallback -PathType Leaf) {
        Write-AliascError 'no compiler and no artifact; using the degraded PowerShell parser (alias-fallback.ps1)'
        . $fallback
        Invoke-AliascFallbackLoad
    } else {
        Write-AliascError 'no compiler, no artifact, and no fallback; aliases are not loaded'
    }
}
