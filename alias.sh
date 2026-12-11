#!/bin/sh
# alias.sh - POSIX activator (bash, zsh, dash, sh).
#
# Loads the compiled definitions into the current shell. The compiler does the
# work: `aliasc init <shell>` refreshes the artifact when its manifest is stale
# and prints the code that loads it, so this file only finds the compiler and
# evals that output.
#
# Compiler search order: beside this file (release bundle), then `aliasc` on
# PATH (brew, scoop, cargo), then the bundled fetcher as a bootstrap. If none of
# them can produce an artifact, the last good artifact is reused; without one,
# alias-fallback.sh parses the DSL in POSIX shell.
#
# Activate with:  . /path/to/alias.sh

if [ "${ALIASDSL_NOLOAD-}" = 1 ]; then
    return 0 2>/dev/null || exit 0
fi

: "${ALIASC_CACHE_DIR:=${XDG_CACHE_HOME:-$HOME/.cache}/aliasc}"
: "${ALIAS_FILE:=$HOME/.config/alias}"

# Locate the rest of the glue. These scripts are installed by hand, so find the
# directory this file was sourced from instead of assuming a fixed prefix.
__aliasc_self=
if [ -n "${BASH_SOURCE-}" ]; then
    __aliasc_self=${BASH_SOURCE}
elif [ -n "${ZSH_VERSION-}" ]; then
    eval '__aliasc_self=${(%):-%x}'
elif [ -n "${KSH_VERSION-}" ]; then
    __aliasc_self=${.sh.file}
fi
__aliasc_self_dir=
if [ -n "$__aliasc_self" ]; then
    __aliasc_self_dir=${__aliasc_self%/*}
    [ "$__aliasc_self_dir" = "$__aliasc_self" ] && __aliasc_self_dir=.
    # Follow symlinks: when this file is linked into a profile directory the
    # siblings live at the target, not next to the link.
    __aliasc_resolved=$(readlink -f "$__aliasc_self" 2>/dev/null) || __aliasc_resolved=
    [ -n "$__aliasc_resolved" ] && __aliasc_self_dir=${__aliasc_resolved%/*}
fi

: "${ALIASC_LIB_DIR:=${__aliasc_self_dir:-${XDG_DATA_HOME:-$HOME/.local/share}/aliasc}}"
: "${ALIASC_FETCHER:=${ALIASC_LIB_DIR}/alias-fetch.sh}"
: "${ALIASC_FALLBACK:=${ALIASC_LIB_DIR}/alias-fallback.sh}"
unset __aliasc_self __aliasc_self_dir __aliasc_resolved

# The backing shell decides which backend the compiler emits. `posix` remains
# the fallback because dash cannot report where it was sourced from.
__aliasc_shell=posix
if [ -n "${BASH_VERSION-}" ]; then
    __aliasc_shell=bash
elif [ -n "${ZSH_VERSION-}" ]; then
    __aliasc_shell=zsh
fi

# --- compiler -------------------------------------------------------------

__aliasc_bin=${ALIASC_BINARY-}
if [ -n "$__aliasc_bin" ] && [ ! -x "$__aliasc_bin" ]; then
    __aliasc_bin=
fi
if [ -z "$__aliasc_bin" ]; then
    for __aliasc_candidate in "${ALIASC_LIB_DIR}/aliasc" "${ALIASC_LIB_DIR}/aliasc.exe"; do
        [ -f "$__aliasc_candidate" ] && [ -x "$__aliasc_candidate" ] && __aliasc_bin=$__aliasc_candidate
        [ -n "$__aliasc_bin" ] && break
    done
fi
if [ -z "$__aliasc_bin" ]; then
    __aliasc_bin=$(command -v aliasc 2>/dev/null) || __aliasc_bin=
fi
if [ -z "$__aliasc_bin" ] && [ -x "$ALIASC_FETCHER" ]; then
    # Bootstrap: the fetcher downloads the platform-matched compiler and caches
    # it, then reports the path.
    __aliasc_bin=$(sh "$ALIASC_FETCHER" --print-binary-path 2>/dev/null) || __aliasc_bin=
    if [ -z "$__aliasc_bin" ] || [ ! -x "$__aliasc_bin" ]; then
        sh "$ALIASC_FETCHER" >/dev/null 2>&1 || :
        __aliasc_bin=$(sh "$ALIASC_FETCHER" --print-binary-path 2>/dev/null) || __aliasc_bin=
    fi
fi

__aliasc_loaded=0
if [ -n "$__aliasc_bin" ] && [ -x "$__aliasc_bin" ]; then
    # stderr stays connected on purpose: compile notes and DSL diagnostics must
    # be visible, while stdout is eval-ed verbatim.
    __aliasc_init=$("$__aliasc_bin" init "$__aliasc_shell" \
        --source "$ALIAS_FILE" --cache-dir "$ALIASC_CACHE_DIR")
    if [ $? -eq 0 ] && [ -n "$__aliasc_init" ]; then
        eval "$__aliasc_init"
        __aliasc_loaded=1
    fi
fi

# Degraded mode: without a compiler the previous artifact is still the best
# available definition set, which is exactly what the old shell core reused on
# a failed download.
if [ "$__aliasc_loaded" -eq 0 ] && [ -r "$ALIASC_CACHE_DIR/alias.$__aliasc_shell" ]; then
    __aliasc_artifact=$ALIASC_CACHE_DIR/alias.$__aliasc_shell
    printf 'aliasc: refresh failed; loading the last good artifact: %s\n' "$__aliasc_artifact" >&2
    __aliasc_names=${__aliasc_artifact%/*}/.functions.$$
    command sed -n 's/^\([A-Za-z_][A-Za-z0-9_]*\)()[[:space:]]*{$/\1/p' "$__aliasc_artifact" >"$__aliasc_names"
    while IFS= read -r __aliasc_name; do
        unalias "$__aliasc_name" 2>/dev/null || :
    done <"$__aliasc_names"
    rm -f "$__aliasc_names"
    . "$__aliasc_artifact"
    __aliasc_loaded=1
fi

if [ "$__aliasc_loaded" -eq 0 ]; then
    if [ -f "$ALIASC_FALLBACK" ]; then
        printf '%s\n' 'aliasc: no compiler and no artifact; using the degraded POSIX parser (alias-fallback.sh)' >&2
        . "$ALIASC_FALLBACK"
        __aliasc_fallback_load
    else
        printf '%s\n' 'aliasc: no compiler, no artifact, and no fallback; aliases are not loaded' >&2
        return 1 2>/dev/null || exit 1
    fi
fi

unset __aliasc_bin __aliasc_candidate __aliasc_init __aliasc_loaded __aliasc_shell __aliasc_artifact __aliasc_names __aliasc_name
