#!/usr/bin/env pwsh
# alias-fallback.ps1 - degraded PowerShell parser, used only when no compiler and
# no artifact are available.
#
# Parses the alias DSL directly into PowerShell functions so that a broken
# download or an offline machine never leaves a PowerShell session without
# aliases. It is intentionally partial and slower than the compiler: it exists as
# a safety net, not as an alternative implementation. Supported subset:
#
#   sections            [Common]/[Windows]/[UNIX]/[macOS]/distro/[MSYS2]/[GitBash]/[WSL]
#   include "path"      resolved relative to the including file
#   multi-line bodies   parentheses spanning lines
#   FirstAvailable(..)  resolved once per session and cached
#   SetEnv(..)/UnsetEnv(..)/WithEnv(vars) cmd
#   one command         literals, ${ENV} refs, @N / @* arguments, `|` pipelines,
#                       `$(...)` substitution, and a leading `\` bypass
#
# Not supported: `;`/`&&`/`||` sequences, redirections, and async `&`. Those are
# reported on stderr instead of being silently mis-emitted.
#
# This file is PowerShell-only ON PURPOSE and is not shared with the POSIX
# fallback: POSIX bodies need `export`/`unset`/`"$@"`, PowerShell needs
# `$env:X`/`@AliasArgs`. Sourced by alias.ps1; provides Invoke-AliascFallbackLoad.

function __AliascFallbackStripComment([string]$Text) {
    $out = [System.Text.StringBuilder]::new()
    $quote = [char]0
    foreach ($character in $Text.ToCharArray()) {
        if ($quote -ne [char]0) {
            if ($character -eq $quote) { $quote = [char]0 }
            [void]$out.Append($character)
            continue
        }
        if ($character -eq "'" -or $character -eq '"') { $quote = $character; [void]$out.Append($character); continue }
        if ($character -eq '#') { break }
        [void]$out.Append($character)
    }
    $out.ToString()
}

# Parenthesis depth change of one line, ignoring parentheses inside quotes.
function __AliascFallbackParenDelta([string]$Line) {
    $delta = 0
    $quote = [char]0
    foreach ($character in $Line.ToCharArray()) {
        if ($quote -ne [char]0) {
            if ($character -eq $quote) { $quote = [char]0 }
            continue
        }
        if ($character -eq "'" -or $character -eq '"') { $quote = $character; continue }
        if ($character -eq '(') { $delta++ }
        elseif ($character -eq ')') { $delta-- }
    }
    $delta
}

# Split "A=1 \"B=two three\"" into assignment pairs, honoring quotes.
function __AliascFallbackAssignments([string]$Text) {
    $assignments = @()
    foreach ($token in (__AliascFallbackTokens $Text)) {
        if ($token -notmatch '=') { continue }
        $name, $value = $token -split '=', 2
        $name = $name.Trim()
        if ($name -notmatch '^[A-Za-z_][A-Za-z0-9_]*$') { continue }
        $assignments += , @($name, (__AliascFallbackUnquote $value))
    }
    , $assignments
}

# Split text on top-level separators (the separator is not included).
function __AliascFallbackSplit([string]$Text, [string]$Separator) {
    $parts = @()
    $current = ''
    $quote = [char]0
    $depth = 0
    for ($index = 0; $index -lt $Text.Length; $index++) {
        $character = $Text[$index]
        if ($quote -ne [char]0) {
            $current += $character
            if ($character -eq $quote) { $quote = [char]0 }
            continue
        }
        if ($character -eq "'" -or $character -eq '"') { $quote = $character; $current += $character; continue }
        if ($character -eq '(') { $depth++; $current += $character; continue }
        if ($character -eq ')') { $depth--; $current += $character; continue }
        if ($depth -eq 0 -and $character -eq $Separator) { $parts += $current; $current = ''; continue }
        $current += $character
    }
    $parts += $current
    , $parts
}

function __AliascFallbackTokens([string]$Text) {
    $tokens = @()
    $current = ''
    $quote = [char]0
    $depth = 0
    foreach ($character in $Text.ToCharArray()) {
        if ($quote -ne [char]0) {
            $current += $character
            if ($character -eq $quote) { $quote = [char]0 }
            continue
        }
        if ($character -eq "'" -or $character -eq '"') { $quote = $character; $current += $character; continue }
        if ($character -eq '(') { $depth++; $current += $character; continue }
        if ($character -eq ')') { $depth--; $current += $character; continue }
        if ($depth -eq 0 -and [char]::IsWhiteSpace($character)) {
            if ($current -ne '') { $tokens += $current; $current = '' }
            continue
        }
        $current += $character
    }
    if ($current -ne '') { $tokens += $current }
    , $tokens
}

function __AliascFallbackUnquote([string]$Token) {
    if ($Token.Length -ge 2 -and $Token.StartsWith("'") -and $Token.EndsWith("'")) { return $Token.Substring(1, $Token.Length - 2) }
    if ($Token.Length -ge 2 -and $Token.StartsWith('"') -and $Token.EndsWith('"')) { return $Token.Substring(1, $Token.Length - 2) }
    $Token
}

function __AliascFallbackQuote([string]$Value) {
    "'" + $Value.Replace("'", "''") + "'"
}

# Rewrite one DSL argument token into a PowerShell expression.
function __AliascFallbackApplication([string]$Name) {
    $command = Get-Command $Name -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($command) { return $command.Source }
    return $null
}

# Rewrite one DSL argument token into a PowerShell expression. `${ENV}` refs
# become `$env:ENV` through a concatenation, so the surrounding literals never
# have to be re-escaped for PowerShell interpolation.
function __AliascFallbackArgument([string]$Token, [ref]$UsesArguments) {
    if ($Token -eq '@*') { $UsesArguments.Value = $true; return '@AliasArgs' }
    if ($Token -match '^@([1-9])$') {
        $UsesArguments.Value = $true
        return ('$AliasArgs[' + ([int]$Matches[1] - 1) + ']')
    }
    if ($Token.StartsWith("'") -and $Token.EndsWith("'")) {
        return __AliascFallbackQuote (__AliascFallbackUnquote $Token)
    }
    $inner = __AliascFallbackUnquote $Token
    if ($inner.StartsWith('$(')) { return $inner }
    if ($inner -match '^\$[A-Za-z_]') { return $inner }
    $reference = [regex]'\$\{([A-Za-z_][A-Za-z0-9_]*)\}'
    $pieces = @()
    $last = 0
    foreach ($match in $reference.Matches($inner)) {
        if ($match.Index -gt $last) { $pieces += (__AliascFallbackQuote $inner.Substring($last, $match.Index - $last)) }
        $pieces += ('$env:' + $match.Groups[1].Value)
        $last = $match.Index + $match.Length
    }
    if ($last -lt $inner.Length) { $pieces += (__AliascFallbackQuote $inner.Substring($last)) }
    if ($pieces.Count -eq 0) { return __AliascFallbackQuote $inner }
    return ('(' + ($pieces -join ' + ') + ')')
}

# Render one command template. When $External is set the first word is invoked
# through its application path so a generated function of the same name cannot
# recurse into itself.
function __AliascFallbackCommand([string]$Body, [string]$Name, [bool]$External = $false, [string]$ExternalCommand = '') {
    $segments = __AliascFallbackSplit $Body '|'
    $rendered = @()
    $uses_arguments = $false
    foreach ($segment in $segments) {
        $tokens = __AliascFallbackTokens $segment.Trim()
        if ($tokens.Count -eq 0) { continue }
        if ($External -and $rendered.Count -eq 0) {
            $parts = @('& (__AliascFallbackApplication ' + (__AliascFallbackQuote $ExternalCommand) + ')')
            for ($index = 1; $index -lt $tokens.Count; $index++) { $parts += (__AliascFallbackArgument $tokens[$index] ([ref]$uses_arguments)) }
            $rendered += ($parts -join ' ')
            continue
        }
        $parts = @()
        $first = $tokens[0]
        if ($first.StartsWith('\')) {
            $parts += '& (__AliascFallbackApplication ' + (__AliascFallbackQuote $first.Substring(1)) + ')'
        } else {
            $parts += '& ' + (__AliascFallbackArgument $first ([ref]$uses_arguments))
        }
        for ($index = 1; $index -lt $tokens.Count; $index++) { $parts += (__AliascFallbackArgument $tokens[$index] ([ref]$uses_arguments)) }
        $rendered += ($parts -join ' ')
    }
    if ($rendered.Count -eq 0) { return '& $AliasArgs' }
    if ($uses_arguments) { return ($rendered -join ' | ') }
    return (($rendered -join ' | ') + ' @AliasArgs')
}

# FirstAvailable candidates may be comma-separated or one per line.
function __AliascFallbackCandidates([string]$Payload) {
    $candidates = @()
    foreach ($line in ($Payload -split "`n")) {
        foreach ($piece in ($line -split ',')) {
            $trimmed = $piece.Trim()
            if ($trimmed -ne '') { $candidates += $trimmed }
        }
    }
    , $candidates
}

function __AliascFallbackFirstAvailable([string]$Name, [string]$Payload) {
    $candidates = __AliascFallbackCandidates $Payload
    $key = ($Name -replace '[^A-Za-z0-9]', '_')
    $variable = "__aliasc_first_$key"
    if ($candidates.Count -eq 0) {
        return "[Console]::Error.WriteLine('aliasc: no FirstAvailable candidate found'); `$global:LASTEXITCODE = 127"
    }
    $lines = @()
    $lines += "if ((-not (Get-Variable -Name '$variable' -Scope Script -ErrorAction SilentlyContinue) -or (`$script:$variable -eq 'none'))) {"
    for ($index = 0; $index -lt $candidates.Count; $index++) {
        $first = (__AliascFallbackTokens $candidates[$index])[0]
        $command = __AliascFallbackQuote (__AliascFallbackUnquote $first).TrimStart('\')
        $keyword = if ($index -eq 0) { 'if' } else { 'elseif' }
        $lines += "  $keyword (__AliascFallbackApplication $command) { `$script:$variable = $($index + 1) }"
    }
    $lines += "  else { `$script:$variable = 'none' }"
    $lines += '}'
    $lines += "switch (`$script:$variable) {"
    for ($index = 0; $index -lt $candidates.Count; $index++) {
        $first = (__AliascFallbackTokens $candidates[$index])[0]
        $command = (__AliascFallbackUnquote $first).TrimStart('\')
        $call = __AliascFallbackCommand $candidates[$index] $Name $true $command
        $lines += "  $($index + 1) { $call; `$global:LASTEXITCODE = `$LASTEXITCODE }"
    }
    $lines += "  default { [Console]::Error.WriteLine('aliasc: no FirstAvailable candidate found'); `$global:LASTEXITCODE = 127 }"
    $lines += '}'
    $lines -join "`n"
}

function __AliascFallbackDefine([string]$Name, [string]$Body) {
    if ($Name -notmatch '^[A-Za-z_][A-Za-z0-9_-]*$') {
        [Console]::Error.WriteLine("aliasc: fallback cannot define '$Name' (unsupported name)")
        return
    }
    $Body = (__AliascFallbackStripComment $Body).Trim()
    if ($Body -like '?(*') { $Body = 'FirstAvailable' + $Body.Substring(1) }
    Remove-Item -Path "Alias:$Name" -ErrorAction SilentlyContinue

    $code = ''
    if ($Body -like 'FirstAvailable*') {
        $payload = $Body.Substring('FirstAvailable'.Length).Trim()
        if ($payload.StartsWith('(') -and $payload.EndsWith(')')) { $payload = $payload.Substring(1, $payload.Length - 2) }
        $code = __AliascFallbackFirstAvailable $Name $payload
    }
    elseif ($Body -like 'SetEnv*' -or $Body -like 'UnsetEnv*') {
        $is_set = $Body -like 'SetEnv*'
        $payload = $Body.Substring($(if ($is_set) { 'SetEnv'.Length } else { 'UnsetEnv'.Length })).Trim()
        if ($payload.StartsWith('(') -and $payload.EndsWith(')')) { $payload = $payload.Substring(1, $payload.Length - 2) }
        $pairs = __AliascFallbackAssignments ($payload -replace "`n", ' ')
        if ($is_set) {
            $lines = @()
            foreach ($pair in $pairs) { $lines += '$env:' + $pair[0] + ' = ' + (__AliascFallbackQuote $pair[1]) }
            $code = $lines -join "`n"
        } else {
            $lines = @()
            foreach ($token in (__AliascFallbackTokens ($payload -replace "`n", ' '))) {
                $env_name = (__AliascFallbackUnquote $token).Trim()
                if ($env_name -match '^[A-Za-z_][A-Za-z0-9_]*$') {
                    $lines += 'Remove-Item -Path "Env:' + $env_name + '" -ErrorAction SilentlyContinue'
                }
            }
            $code = $lines -join "`n"
        }
    }
    elseif ($Body -like 'WithEnv*') {
        $payload = $Body.Substring('WithEnv'.Length).Trim()
        if ($payload.StartsWith('(')) { $payload = $payload.Substring(1) }
        $split = __AliascFallbackSplitWithEnv $payload
        $assignments = __AliascFallbackAssignments $split[0]
        $inner = $split[1].Trim()
        $lines = @()
        foreach ($pair in $assignments) {
            $lines += '$__aliasc_old_' + $pair[0] + " = [Environment]::GetEnvironmentVariable('" + $pair[0] + "', 'Process')"
            $lines += '$env:' + $pair[0] + ' = ' + (__AliascFallbackQuote $pair[1])
        }
        $command = if ($inner -ne '') { __AliascFallbackCommand $inner $Name } else { '& $AliasArgs' }
        $lines += 'try {'
        $lines += '  ' + $command
        $lines += '} finally {'
        foreach ($pair in $assignments) {
            $lines += '  if ($null -eq $__aliasc_old_' + $pair[0] + ') { Remove-Item -Path "Env:' + $pair[0] + '" -ErrorAction SilentlyContinue } else { $env:' + $pair[0] + ' = $__aliasc_old_' + $pair[0] + ' }'
        }
        $lines += '}'
        $code = $lines -join "`n"
    }
    elseif ($script:__aliasc_fallback_section -ieq 'Windows') {
        # Legacy [Windows] definitions are cmd one-liners, exactly like the
        # compiler's LegacyCmdTemplate backend.
        $code = 'cmd.exe /d /c ' + (__AliascFallbackQuote $Body)
    }
    else {
        if ($Body -like '*;*' -or $Body -like '*&&*' -or $Body -like '*||*') {
            [Console]::Error.WriteLine("aliasc: fallback cannot expand '$Name' (command sequences need the compiler)")
            return
        }
        $code = __AliascFallbackCommand $Body $Name
    }

    $definition = "function global:$Name {`n  param([Parameter(ValueFromRemainingArguments=`$true)][string[]]`$AliasArgs)`n" +
        (($code -split "`n" | ForEach-Object { if ($_ -ne '') { "  $_" } else { '' } }) -join "`n") +
        "`n}"
    try {
        Invoke-Expression $definition
    } catch {
        [Console]::Error.WriteLine("aliasc: fallback cannot define '$Name': $($_.Exception.Message)")
    }
}

function __AliascFallbackSplitWithEnv([string]$Text) {
    $depth = 1
    $quote = [char]0
    for ($index = 0; $index -lt $Text.Length; $index++) {
        $character = $Text[$index]
        if ($quote -ne [char]0) {
            if ($character -eq $quote) { $quote = [char]0 }
            continue
        }
        if ($character -eq "'" -or $character -eq '"') { $quote = $character; continue }
        if ($character -eq '(') { $depth++ }
        elseif ($character -eq ')') {
            $depth--
            if ($depth -eq 0) { return , @($Text.Substring(0, $index), $Text.Substring($index + 1)) }
        }
    }
    , @($Text, '')
}

function __AliascFallbackSectionActive([string]$Section) {
    $name = $Section.Trim()
    if ($name -eq '' -or $name -ieq 'Common') { return $true }
    if ($name -ieq 'Windows') { return $true }
    if ($name -ieq 'Unix' -or $name -ieq 'MacOS') { return $false }
    if ($name -ieq 'msys2') { return [bool]$env:MSYSTEM }
    if ($name -ieq 'gitbash') { return [bool]$env:GIT_INSTALL_ROOT }
    if ($name -ieq 'wsl') { return [bool]$env:WSL_DISTRO_NAME }
    # Distro sections are inactive without a matching Linux context.
    return $false
}

function __AliascFallbackParseFile([string]$Path) {
    if (-not (Test-Path -LiteralPath $Path -PathType Leaf)) { return }
    $section = ''
    $in_multiline = $false
    $multiline_name = ''
    $multiline_body = ''
    $multiline_depth = 0
    $parent = Split-Path -Parent $Path
    foreach ($raw in (Get-Content -LiteralPath $Path)) {
        $line = $raw.Trim()
        if ($in_multiline) {
            if ($line -eq '' -or $line.StartsWith('#') -or $line.StartsWith(';')) { continue }
            $line = (__AliascFallbackStripComment $line).Trim()
            if ($line -eq '') { continue }
            $multiline_body = $multiline_body + "`n" + $line
            $multiline_depth += (__AliascFallbackParenDelta $line)
            if ($multiline_depth -le 0) {
                $in_multiline = $false
                $script:__aliasc_fallback_section = $section
                __AliascFallbackDefine $multiline_name $multiline_body
            }
            continue
        }
        if ($line -eq '' -or $line.StartsWith('#') -or $line.StartsWith(';')) { continue }
        if ($line -match '^[[](.*)[]]$') { $section = $Matches[1].Trim(); continue }
        if ($line -like 'include *') {
            if ($line -match '^include\s+"([^"]+)"') {
                $target = Join-Path $parent $Matches[1]
                __AliascFallbackParseFile $target
            }
            continue
        }
        if ($line -notmatch '=') { continue }
        $name, $body = $line -split '=', 2
        $name = $name.Trim()
        $body = (__AliascFallbackStripComment $body).Trim()
        if ($name -eq '') { continue }
        if (-not (__AliascFallbackSectionActive $section)) { continue }
        $script:__aliasc_fallback_section = $section
        $delta = __AliascFallbackParenDelta $body
        if ($delta -gt 0) {
            $in_multiline = $true
            $multiline_name = $name
            $multiline_body = $body
            $multiline_depth = $delta
        } else {
            __AliascFallbackDefine $name $body
        }
    }
    if ($in_multiline) {
        [Console]::Error.WriteLine("aliasc: unclosed '(' in multi-line definition: $multiline_name")
    }
}

function Invoke-AliascFallbackLoad {
    $source = if ($env:ALIAS_FILE) { $env:ALIAS_FILE } else { Join-Path $HOME '.config/alias' }
    $local = if ($env:ALIASC_LOCAL_FILE) { $env:ALIASC_LOCAL_FILE } else { Join-Path (Split-Path -Parent $source) 'alias.local' }
    if (-not (Test-Path -LiteralPath $source -PathType Leaf)) {
        [Console]::Error.WriteLine("aliasc: alias source is missing: $source")
        return
    }
    $script:__aliasc_fallback_section = ''
    __AliascFallbackParseFile $source
    $script:__aliasc_fallback_section = ''
    __AliascFallbackParseFile $local

    Remove-Item -Path 'Alias:raw' -ErrorAction SilentlyContinue
    function global:raw {
        param([Parameter(ValueFromRemainingArguments = $true)][string[]]$RawArgs)
        if ($RawArgs.Count -lt 1) { [Console]::Error.WriteLine('aliasc: raw requires a command name'); return 2 }
        $command = Get-Command $RawArgs[0] -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
        if (-not $command) { [Console]::Error.WriteLine("aliasc: raw: command not found: $($RawArgs[0])"); return 127 }
        & $command.Path @($RawArgs | Select-Object -Skip 1)
    }
}
