#!/usr/bin/env fish
# alias.fish - fish activator.
#
# Loads the compiled definitions into the current fish session. `aliasc init
# fish` refreshes the artifact when its manifest is stale and prints the line
# that sources it, so this file only finds the compiler and evals that output.
#
# Compiler search order: beside this file, `aliasc` on PATH, then the bundled
# fetcher as a bootstrap. fish has no degraded parser (the POSIX fallback emits
# `export`/`"$@"` bodies that fish cannot eval), so without an artifact the
# session starts without aliases and says why.
#
# Activate with:  copy or symlink this file into ~/.config/fish/conf.d/

if set -q ALIASDSL_NOLOAD; and test "$ALIASDSL_NOLOAD" = 1
    return 0
end

# These scripts are installed by hand, so look next to this file first instead
# of assuming a fixed install prefix.
if not set -q ALIASC_LIB_DIR
    set -l self (status filename)
    set -l self_dir (dirname $self)
    # Follow symlinks: the siblings live at the target, not next to the link.
    set -l resolved (readlink -f $self 2>/dev/null)
    if test -n "$resolved"
        set self_dir (dirname $resolved)
    end
    set -g ALIASC_LIB_DIR $self_dir
end

if not set -q ALIASC_CACHE_DIR
    set -l cache_root (if set -q XDG_CACHE_HOME; echo $XDG_CACHE_HOME; else; echo $HOME/.cache; end)
    set -g ALIASC_CACHE_DIR $cache_root/aliasc
end
if not set -q ALIAS_FILE
    set -g ALIAS_FILE $HOME/.config/alias
end

set -l aliasc_bin $ALIASC_BINARY
if test -z "$aliasc_bin"; or not test -x "$aliasc_bin"
    set aliasc_bin ''
end
if test -z "$aliasc_bin"
    for candidate in $ALIASC_LIB_DIR/aliasc $ALIASC_LIB_DIR/aliasc.exe
        if test -x $candidate
            set aliasc_bin $candidate
            break
        end
    end
end
if test -z "$aliasc_bin"
    set -l on_path (command -v aliasc 2>/dev/null)
    if test -n "$on_path"
        set aliasc_bin $on_path
    end
end
if test -z "$aliasc_bin"
    set -l fetcher $ALIASC_LIB_DIR/alias-fetch.sh
    if test -f $fetcher
        # Bootstrap: download the compiler through the bundled fetcher.
        sh $fetcher >/dev/null 2>&1
        set aliasc_bin (sh $fetcher --print-binary-path 2>/dev/null | string collect)
    end
end

if test -n "$aliasc_bin"; and test -x "$aliasc_bin"
    # stderr stays visible: compile notes and DSL diagnostics belong there.
    set -l init ("$aliasc_bin" init fish --source $ALIAS_FILE --cache-dir $ALIASC_CACHE_DIR)
    if test $status -eq 0; and test (count $init) -gt 0
        eval (string join \n -- $init | string collect)
        return 0
    end
end

# Degraded mode: reuse the last good artifact before giving up.
set -l artifact $ALIASC_CACHE_DIR/alias.fish
if test -r $artifact
    echo "aliasc: refresh failed; sourcing the last good artifact: $artifact" >&2
    source $artifact
    return 0
end

echo 'aliasc: no compiler and no artifact; aliases are not loaded (fish has no degraded parser)' >&2
