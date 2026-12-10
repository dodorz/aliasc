#!/usr/bin/env nu
# alias.nu - nushell activator.
#
# Responsibility: refresh the nushell artifact and source it into the CURRENT
# session.
#
# Unlike the other shells this file cannot eval generated code: nushell resolves
# `source` at *parse* time and caches the file, so the path must be a literal
# and the file must already exist. The nu artifact is therefore pinned to
# `~/.cache/aliasc/alias.nu` (ALIASC_CACHE_DIR / XDG_CACHE_HOME do not apply to
# the nu backend, which does not matter because init can always write there).
# Because the file is read at parse time, definitions refreshed here take effect
# in the NEXT session; run `aliasc init nu` then `source ~/.cache/aliasc/alias.nu`
# to refresh the current one.
#
# Find order: ALIASC_BINARY, compiler beside this file, `aliasc` on PATH, then
# the bundled fetcher as a bootstrap. There is no nushell fallback parser.
#
# Install it yourself from config.nu:  source /path/to/aliasc/alias.nu

if (($env.ALIASDSL_NOLOAD? | default '') == '1') {
    return
}

# Parse-time literal for `source`; must match what init writes below.
const artifact = "~/.cache/aliasc/alias.nu"
let cache_dir = ($env.HOME | path join '.cache' 'aliasc')

# These scripts are installed by hand, so look next to this file first instead
# of assuming a fixed install prefix.
let data_dir = (if ('XDG_DATA_HOME' in $env) { $env.XDG_DATA_HOME | path join aliasc } else { $env.HOME | path join .local/share/aliasc })

# Follow symlinks: the siblings live at the target, not next to the link.
let self_file = ($env.CURRENT_FILE? | default '')
let self_dir = (
    if $self_file == '' { '' } else {
        let resolved = (try { ^readlink -f $self_file | str trim } catch { '' })
        if $resolved == '' { $self_file | path dirname } else { $resolved | path dirname }
    }
)

let found = ([$self_dir $data_dir]
    | where {|d| $d != '' and (($d | path join alias-fetch.sh) | path exists) }
    | first | default '')
let lib_dir = ($env.ALIASC_LIB_DIR? | default (if $found == '' { $data_dir } else { $found }))
let source_file = ($env.ALIAS_FILE? | default ($env.HOME | path join .config/alias))
let fetcher = ($env.ALIASC_FETCHER? | default ($lib_dir | path join alias-fetch.sh))

# Compiler: ALIASC_BINARY, beside the glue, PATH, then the bootstrap fetcher.
let bundled = ([($lib_dir | path join aliasc) ($lib_dir | path join aliasc.exe)]
    | where {|p| $p | path exists }
    | first | default '')
let on_path = (try { which aliasc | get path | first } catch { '' } | default '')
let fetched = (
    if $bundled == '' and $on_path == '' and ($fetcher | path exists) {
        ^sh $fetcher | complete | ignore
        (^sh $fetcher --print-binary-path | complete | get stdout | str trim)
    } else { '' }
)
let from_env = ($env.ALIASC_BINARY? | default '')
let compiler = (if $from_env != '' { $from_env } else if $bundled != '' { $bundled } else if $on_path != '' { $on_path } else { $fetched })

if $compiler != '' and ($compiler | path exists) {
    let run = (^$compiler init nu --source $source_file --cache-dir $cache_dir | complete)
    if $run.exit_code != 0 {
        print --stderr ($run.stderr | str trim)
    }
} else {
    print --stderr 'aliasc: init failed; using the previous artifact'
}

# Fails at parse time when no artifact exists yet: run `aliasc init nu` once.
source $artifact
