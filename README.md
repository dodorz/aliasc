# aliasc

[English](README.md) | [中文](README.zh-CN.md)

**One alias file. Native startup code for every shell.**

`aliasc` reads a single plain-text source (`~/.config/alias` by default),
written in a small shell-agnostic DSL, and compiles it into definitions each
shell can load natively: bash, zsh, sh/dash, fish, nushell, PowerShell and
cmd.exe.

Compiling is the point. Otherwise the same alias problem gets solved
differently in every shell:

- **Syntax forks.** `alias x=…`, `function`, `def`, `Set-Alias`, `doskey` — the
  same intent has to be written once per shell, and kept in sync by hand.
- **Portable intent needs runtime logic.** "Use `bat` if installed, else `cat`"
  is easy to say and awkward to write safely in five dialects.
- **Startup work repeats.** Parsing a source file, probing commands, and
  building functions on every new terminal is work whose result rarely changes.

aliasc turns all three into a compile step. You edit one file; the compiler
produces ordinary shell code for each target; the shell startup merely loads
that code.

```
~/.config/alias                      one source, one language
        │
        │  aliasc init <shell>        freshness check + recompile when needed
        ▼
${XDG_CACHE_HOME:-~/.cache}/aliasc/
    alias.<shell>                    the generated, native definitions
    alias.<shell>.manifest.json      what was compiled from what
```

The artifact is plain shell code — you can read it, diff it, or source it by
hand. The manifest is the compiler's memory: it records the target context, the
compiler version, every input's mtime/size, and every output's content hash, so
`init` knows when a recompile is actually necessary.

## Install

### Homebrew (macOS, Linux x64)

This repository is its own tap:

```sh
brew tap dodorz/aliasc https://github.com/dodorz/aliasc
brew install aliasc
```

The compiler is linked into `PATH`; the glue scripts stay in
`$(brew --prefix)/opt/aliasc/libexec`, so recompiling never needs the network.

### Scoop (Windows)

```powershell
scoop install https://raw.githubusercontent.com/dodorz/aliasc/master/Scoop/aliasc.json
```

Once the manifest is in a bucket, `scoop install aliasc` is enough.

### Release bundle (any platform, no package manager)

Every release publishes a `.zip` per platform with the compiler and the glue
for that platform. Install with the bundled installer:

```sh
unzip -d aliasc aliasc-x86_64-unknown-linux-musl.zip
cd aliasc
./alias-install.sh --shell bash --profile ~/.bashrc
```

```powershell
Expand-Archive aliasc-x86_64-pc-windows-msvc.zip -DestinationPath aliasc
cd aliasc
.\alias-install.ps1 -Shell pwsh -Profile $PROFILE
```

`--no-compiler` / `-NoCompiler` installs the glue only; the first shell startup
then downloads the matching compiler. Every bundle is offline-capable: the
fetcher finds the compiler beside itself and never downloads. Releases also
publish bare binaries for the bootstrap path and the Scoop manifest.

### Minimal manual install

A POSIX-only setup needs three files in one directory: `aliasc`, `alias.sh`,
`alias-fetch.sh` (add `alias-fallback.sh` for the no-compiler fallback).
fish and nushell add their own dispatcher (`alias.fish` / `alias.nu`);
PowerShell uses `alias.ps1` + `alias-fallback.ps1`.

```sh
VER=0.4.0                      # match the release tag
DIR="${XDG_DATA_HOME:-$HOME/.local/share}/aliasc"
mkdir -p "$DIR"
tmp=$(mktemp)
curl -fL --retry 3 -o "$tmp" \
  "https://github.com/dodorz/aliasc/releases/download/$VER/aliasc-x86_64-unknown-linux-musl.zip"
unzip -o -d "$DIR" "$tmp"       # no unzip? python3 -m zipfile -e "$tmp" "$DIR"
rm -f "$tmp"
chmod +x "$DIR/aliasc" "$DIR/alias-fetch.sh"

mkdir -p ~/.config
printf '[Common]\nhi=echo hello @1\n' > ~/.config/alias
```

Then add one line to the profile:

```sh
. "${XDG_DATA_HOME:-$HOME/.local/share}/aliasc/alias.sh"
```

The default data directory is the fallback that even `dash` finds unaided,
because `dash` cannot report where it was sourced from. Glue in another
directory still works for bash/zsh (they self-locate); `dash` then needs
`ALIASC_LIB_DIR` exported. `aliasc` does not have to be on `PATH` for activation
(the glue uses the copy beside it), but it does for `aliasc run`.

Release assets: pick the **musl** archive when in doubt. The `-gnu` build needs
a recent glibc; the fetcher prefers musl on old glibc and retries with musl when
the gnu binary cannot execute, while the bundle installer does not.

## Activate

One line per shell, then restart the shell (or source the profile):

| Shell | Line for the profile | Artifact |
| --- | --- | --- |
| bash | `eval "$(aliasc init bash)"` | `alias.bash` |
| zsh | `eval "$(aliasc init zsh)"` | `alias.zsh` |
| sh, dash | `eval "$(aliasc init posix)"` | `alias.posix` |
| fish | `aliasc init fish \| source` | `alias.fish` |
| nushell | `source ~/.cache/aliasc/alias.nu` (after `aliasc init nu` once) | `~/.cache/aliasc/alias.nu` |
| PowerShell 5.1 / 7+ | `Invoke-Expression (& aliasc init pwsh)` | `alias.pwsh.ps1` or `alias.powershell.ps1` |
| cmd.exe + Clink | `aliasc init cmd > "%LOCALAPPDATA%\clink\aliasc.lua"` (once) | `alias.cmd` + `aliasc-runtime.cmd` + `alias.lua` |

`aliasc init` is the whole contract: refresh the artifact, then print only the
code that loads it. Freshness is decided from the manifest; stdout stays clean
because the profile evals it, while compile notes and diagnostics go to stderr.
A failed `init` prints nothing at all, so a truncated snippet can never execute.

Two shell-specific caveats:

- **nushell** resolves `source` at parse time and caches the file, so it cannot
  eval generated code and the artifact path must already exist. Run
  `aliasc init nu` once, then keep the literal `source ~/.cache/aliasc/alias.nu`
  in `config.nu`. Edits land in the next session; `aliasc init nu` followed by
  `source ~/.cache/aliasc/alias.nu` refreshes the current one. (With a custom
  `--cache-dir`, keep the path that `init` prints instead.)
- **PowerShell** definitions are emitted for a Windows target only; `pwsh` on
  Linux/macOS is refused. The artifact is a `.ps1` file because PowerShell can
  only dot-source a recognised script.

Reloading a profile mid-session starts clean where the shell allows it: POSIX
activation `unalias`es the names it is about to source, and PowerShell removes
the functions of the previous generation, so a deleted definition does not
linger there. On POSIX shells an already-defined function is simply overwritten;
a definition removed from the source stays visible until you start a new shell.

## The alias source

The default path is `~/.config/alias` (`ALIAS_FILE` overrides it). A minimal
file:

```ini
[Common]
hi=echo hello @1
cat=?(bat, cat)
```

The format is `name=body` entries grouped into `[Section]`s. Section headers and
definitions are line-oriented; blank lines and comment lines are ignored.

### Sections select the target, never the shell

| Section | Active when |
| --- | --- |
| `[Common]` | always |
| `[UNIX]` | Linux or macOS |
| `[macOS]` | macOS |
| `[Ubuntu]` `[Debian]` `[Fedora]` `[Arch]` | Linux with that distribution |
| `[Windows]` | Windows (legacy cmd bodies &mdash; see below) |
| `[WSL]` `[GitBash]` `[MSYS2]` | Windows target with that environment |

The platform comes from `--platform` (default: auto-detect the host). On Linux,
`--distro auto` reads `/etc/os-release` (`ID`/`ID_LIKE`); on Windows,
`--environment auto` detects MSYS2 or Git Bash from the environment.

One consequence worth knowing: auto-detection only happens when the platform is
*also* `auto`. When cross-compiling, pass the distribution/environment explicitly
(`--platform linux --distro ubuntu`, `--platform windows --environment gitbash`).
Under WSL the Linux binary reports platform Linux, so `[UNIX]` and the distro
sections apply; `[WSL]` is for Windows-targeted builds, where the environment can
be named `wsl`.

Unknown section names are reported as warnings and stay inactive. Shell-named
sections (`[Bash]`, `[Zsh]`, …) are reserved: they warn and are never emitted —
an alias is either portable or it belongs in `[Windows]` legacy form. The
`Shell:<dialect>[...]` template form is rejected outright.

### Argument placeholders

Inside a body:

| Placeholder | Meaning |
| --- | --- |
| `@1` … `@9` | the Nth argument |
| `@*` | all arguments (must be an unquoted standalone word) |
| `@@` | a literal `@` |

A body without any placeholder gets all arguments appended automatically:
`ll=ls -l` behaves like `ll=ls -l @*`. A body that mentions placeholders is
emitted exactly as written.

Arguments are forwarded per shell (`"$@"`, `$argv`, `@AliasArgs`, `%1…%9`), so
quoting and re-splitting happen once, in the shell's own idiom.

### Expressions

**`FirstAvailable(a, b, …)`** (shorthand `?(a, b)`) picks the first candidate
whose command is an *external* executable on `PATH`. It is probed once per
session and cached; if nothing matches, the alias fails with status 127. Each
candidate is a full command, so arguments are allowed:

```ini
cat=FirstAvailable(
  bat --style=plain     # preferred
  cat                   # fallback
)
```

**Environment changes** are explicit statements, not inline prefixes
(`FOO=bar cmd` is rejected as non-portable):

```ini
work   = SetEnv(HTTPS_PROXY=http://127.0.0.1:7890)
nowork = UnsetEnv(HTTPS_PROXY HTTPS_PROXY)
proxied=WithEnv(HTTPS_PROXY=http://127.0.0.1:7890) curl @*
```

`SetEnv`/`UnsetEnv` change the current session when the alias is invoked; `WithEnv`
scopes the variables to one command (a subshell on POSIX shells). A `WithEnv`
without a body applies the environment to the command you pass in:
`run=WithEnv(MODE=prod)` makes `run cmd` execute `cmd` under `MODE=prod`.

**`Seq(...)`** groups several commands into one definition, separated by commas
or newlines; prefix a command with `&` to run it asynchronously:

```ini
init=Seq(
  mkdir -p ~/.cache/app
  &app --warmup
  app @*
)
```

**Commands** support pipelines (`|`), input redirection (`<`), output
redirection (`>`, `>>`, and numbered forms such as `2>`), and file-descriptor
duplication (`2>&1`). `${NAME}` reads an environment variable, `$(...)` inserts
a command substitution, `'…'` and `"…"` quote literals, and nested aliases are
resolved recursively.

Forbidden in portable bodies: `;`, `&&`, `||`, backticks, and a `$NAME` without
braces. Use `Seq` for sequencing, `${NAME}` for environment reads.

### Comments and multi-line entries

`#` starts a comment outside quotes; a line whose first non-space character is
`;` is also a comment. Definitions may span several lines while parentheses are
unbalanced, which is what makes `FirstAvailable` and `Seq` readable. Continuation
lines are trimmed.

```ini
[Common]
pkg=?(apt-get, brew) @*    # one line, one comment

tools=FirstAvailable(
  fd
  find                    # comments are allowed inside
)
```

### Names

Names are case-insensitive. The database keeps the last active definition with
a given name, so a later section, a later include, or `alias.local` overrides an
earlier entry. POSIX-like shells, fish and nushell get both the spelling from the
source and an all-lowercase variant; PowerShell and cmd resolve names
case-insensitively.

Emitted names must start with an ASCII letter or `_` and may contain
alphanumerics, `_` and `-`. The names `raw`, `alias-show` and `alias-search` are
reserved for the built-in helpers. POSIX reserved words (`if`, `time`, `export`,
…) are rejected for POSIX-like targets. These checks run before anything is
written, so a name that cannot be emitted fails the compile instead of
producing broken startup code.

### Includes and local overrides

```ini
include "shared.alias"     # path relative to the including file
```

`include` is allowed only at top level (before the first section), may be
nested, and is tracked by the manifest. A missing include is a warning, not an
error; a cycle is an error.

`alias.local` next to the source is appended automatically. It may define names
without a section and is the intended place for machine-specific overrides —
it is not meant to be committed:

```ini
# ~/.config/alias.local
pkg=apt-get @*
```

Precedence, lowest to highest: the ShortcutMap, the main source and its
includes, `alias.local`. `--no-local` ignores `alias.local`.

### Legacy `[Windows]` bodies

Definitions under `[Windows]` whose body does *not* start with
`SetEnv(`/`UnsetEnv(`/`WithEnv(` are passed through as cmd.exe command text
instead of being parsed as portable DSL. On the cmd backend they run through the
generated runtime, which forwards arguments (`@*` becomes `%1…%9`, and arguments
are appended when the body mentions none); every other shell wraps the literal
body as `cmd.exe /d /c "<body>"`.

This is a compatibility hatch for cmd-only definitions, not a portable form. If
you want the same behaviour everywhere, write the portable version instead.

## Bypassing an alias

Every artifact provides a uniform escape hatch:

```sh
raw ls -la                    # run the external command, not the alias
```

Native spellings also work: `command ls` (POSIX shells, fish), `^ls` (nushell),
`ls.exe` or `& (Get-Command ls -CommandType Application).Path` (PowerShell),
`cmd /c ls` (cmd). On POSIX shells `\ls` is *not* a bypass — aliasc emits
functions, and a backslash only affects alias expansion.

A definition whose first command word is its own name is automatically marked
external, so this works without an escape:

```ini
ls=ls --color=auto
```

Two inspection helpers exist in every shell:

```sh
alias-show                 # list the loaded alias names
alias-search pkg           # name:, section:, definition: for one alias
```

## ShortcutMap (optional)

A YAML file (`~/.config/ShortcutMap.yaml`, else beside the source) is expanded
at compile time into ordinary definitions. It is data, not runtime machinery.

```yaml
Config:
  Foo: ~/.foo                  # → EditFooConfig  (${EDITOR} path)

History:
  Bash: ~/.bash_history        # → EditBashHistory (${EDITOR} path)

Log:
  App: /var/log/app.log        # → ViewAppLog     (${LOGVIEWER} path)

aliases:                       # free-form DSL escape hatch
  Custom: printf custom

Forward:                       # reads Host entries from ~/.ssh/config
  host:
    whitelist: [mac, "*.lan"]  # default: every concrete Host; * and ? allowed
    blacklist: ["*.corp"]
    blacklist_users: [git]
  port:
    Jellyfin:
      remote_port: 8096
      local_port: 18096
    VNC: 5900                  # a bare number is the shorthand form
```

Details:

- `Config`/`History` use `$EDITOR`; `Log` uses `$LOGVIEWER`. Values are treated
  as data and quoted before entering the DSL, so Windows paths keep their
  backslashes.
- `aliases` values are DSL bodies, not quoted data.
- `Forward` generates `ssh -N -o ExitOnForwardFailure=yes -L … <host>` for each
  selected SSH host. By default every concrete `Host` from `~/.ssh/config` is
  selected (`*`, `?`, `!` entries are skipped). `host.whitelist` starts the
  candidate set from the names or glob patterns (`*`, `?`) it contains;
  `host.blacklist` then removes matching hosts, and `host.blacklist_users`
  removes hosts whose SSH `User` matches a pattern. Whitelist and host
  blacklist entries match against both the SSH name and the alias fragment, and
  the final set is `whitelist - blacklist` (or `all hosts - blacklist` when
  `whitelist` is omitted). `whitelist`, `blacklist`, and `blacklist_users` also
  accept a single bare pattern instead of a list, and the earlier key names
  `exclude_hosts`/`exclude_users` are still read as `blacklist`/
  `blacklist_users`.
- `host.whitelist` also accepts an `ssh-name: name-fragment` mapping. That is
  an exact-name override for the generated alias prefix: `mac.lan: Mac` makes
  `ForwardMacSyncthing` instead of the default `ForwardMacLanSyncthing`. Mapping
  keys must be exact names, not wildcards.
- `port` maps each software name to a port, or to an object with
  `port`/`remote_port`, `local_port`, `bind`, `remote_host`. A bare mapping
  (`Forward: {Syncthing: 8384}`) is shorthand for every host with no filters.
  Generated names are `Forward<HostFragment><App>` (`github.com` → `GithubCom`).
  A `Forward` value that matches neither shape is reported against the field
  that failed, not as an untyped enum mismatch.
- A definition with the same name in the source or `alias.local` wins.
- The file and the SSH config files it reads are tracked inputs, so changes
  trigger a recompile. `--shortcut-map PATH` overrides the lookup,
  `--no-shortcut-map` disables it.

## CLI

```
aliasc init     <shell> [--source] [--cache-dir] [--platform] [--distro] [--environment] [--force] [--print-artifact-path]
aliasc compile  --shell S --source FILE --output FILE [context flags]
aliasc validate --shell S --source FILE [context flags]
aliasc list     --shell S --source FILE [--format name|tsv] [context flags]
aliasc search   --shell S --source FILE PATTERN... [context flags]
aliasc explain  --shell S --source FILE NAME [context flags]
aliasc run      [--source FILE] [context flags] NAME [ARGS...]
```

Context flags are `--platform`, `--distro`, `--environment`, `--no-local`,
`--shortcut-map PATH` and `--no-shortcut-map`. `--source` is required for the
inspection commands and optional for `init`/`run`, where it defaults to
`$ALIAS_FILE` then `~/.config/alias`.

| Command | What it does |
| --- | --- |
| `init` | Refresh `<shell>`'s artifact and print the code that loads it. `--print-artifact-path` prints only the path; `--force` recompiles unconditionally. |
| `compile` | Write the artifact to `--output` plus `<output>.manifest.json`. For cmd this also writes `aliasc-runtime.cmd` and `alias.lua` beside it. |
| `validate` | Parse the source and print the diagnostics, writing nothing. |
| `list` | Print the names active for the target; `--format tsv` prints `name<TAB>definition` (flattened, control characters escaped). |
| `search` | Print `name<TAB>source` for aliases whose name contains every pattern, case-insensitively. |
| `explain` | Print `name`, `source`, and `mode` (`portable` or `legacy-cmd`) for one alias. |
| `run` | Execute one definition outside the shell (see below). |

Diagnostics have the form `file:line:col: error|warning: message` followed by the
offending line and a caret; includes add their stack. A definition that fails to
parse is reported and skipped, while the rest of the source still compiles — the
useful behaviour for `init`, which would otherwise take every valid alias down
with one typo.

Artifact names: `alias.posix`, `alias.bash`, `alias.zsh`, `alias.fish`,
`alias.nu`, `alias.pwsh.ps1`, `alias.powershell.ps1`, and for cmd the trio
`alias.cmd`, `aliasc-runtime.cmd`, `alias.lua`. The cache directory is
`$ALIASC_CACHE_DIR`, else `${XDG_CACHE_HOME:-~/.cache}/aliasc`.

## Running aliases outside the shell

Shell functions do not cross process boundaries, so parents that execute
programs directly never see them: `sudo`, `env`, `xargs`, cron, `ssh host cmd`.
`aliasc run` closes that gap by resolving the definition for the current target
context (sections, `FirstAvailable` probing, `WithEnv`), then running it in a
fresh `sh`.

```sh
sudo aliasc run update-system
sudo aliasc run pip -- install -U rich
sudo "$(command -v aliasc)" run backup   # when the brew bin is not in sudo's secure_path
```

Arguments after the name are forwarded to the alias; `--` is accepted but not
required. The child's exit status becomes aliasc's. `SetEnv`/`UnsetEnv`
definitions have no command to execute and are rejected with an explanation.
This requires a POSIX `sh` on `PATH` (on Windows, Git for Windows provides one).
Remote hosts are a deployment concern: they need their own aliasc or a shim.

## Glue, and what happens when the compiler is missing

Package managers put `aliasc` on `PATH` and need none of this. The glue exists
for release bundles and hand installs. Every dispatcher accepts `ALIASC_BINARY`;
otherwise it finds the compiler beside itself, on `PATH`, or through the fetcher.

| File | Role |
| --- | --- |
| `alias.sh` / `alias.fish` / `alias.nu` / `alias.ps1` | Per-shell activators: run `aliasc init <shell>` and load its stdout; fall back to the last good artifact, then (POSIX/PowerShell only) to the degraded parser. |
| `alias-fetch.sh` | Bootstrap downloader: prints `--print-binary-path`, downloads the platform-matched binary (curl → wget, glibc/musl detection) into the binary cache. |
| `alias-fallback.sh` | Degraded POSIX parser, used only when there is neither a compiler nor an artifact. |
| `alias-fallback.ps1` | The PowerShell equivalent for 5.1/7+: sections, `include`, multi-line bodies, `FirstAvailable`, `SetEnv`/`UnsetEnv`/`WithEnv`, pipelines, `${ENV}`, `@N`/`@*`, `\cmd`. |
| `alias-install.sh` / `alias-install.ps1` | Bundle installers: copy the glue (and compiler) into one directory, write the activation line, and reverse both with `--uninstall`. |

Degraded behaviour by situation:

| Situation | POSIX | fish / nushell / PowerShell |
| --- | --- | --- |
| compiler present, manifest fresh | load artifact | load artifact |
| compiler present, manifest stale | recompile, then load | recompile, then load |
| compiler missing, artifact exists | reuse last good artifact | reuse last good artifact |
| compiler missing, no artifact | parse with `alias-fallback.sh` | PowerShell: `alias-fallback.ps1`; fish/nushell: no aliases, with a message |

`cmd.exe` has no `eval`, so `aliasc init cmd` prints a Clink Lua stub that loads
the generated `alias.lua`. The stub rewrites an alias name into
`call "<runtime>" NAME …` before Clink executes the line. Plain cmd.exe users can
instead use `doskey /macrofile="<path from --print-artifact-path>"`. The alias
list is baked into the compiled Lua, so re-run the redirect after editing the
source (`aliasc init cmd > "%LOCALAPPDATA%\clink\aliasc.lua"`).

## Environment variables

| Variable | Used by | Meaning |
| --- | --- | --- |
| `ALIAS_FILE` | binary, glue | Alias source path (default `~/.config/alias`) |
| `ALIASC_CACHE_DIR` | binary, glue | Artifact cache (default `${XDG_CACHE_HOME:-~/.cache}/aliasc`) |
| `ALIASC_LIB_DIR` | glue | Directory holding the glue; normally self-located |
| `ALIASC_BINARY` | glue | Use this compiler; skips the PATH/side-by-side/fetcher search |
| `ALIASC_FETCHER`, `ALIASC_FALLBACK` | glue | Explicit paths for the bootstrap fetcher and the fallback parser |
| `ALIASC_BINARY_CACHE_DIR` | fetcher | Compiler download cache (default `…/aliasc/bin`) |
| `ALIASC_REPOSITORY`, `ALIASC_RELEASE` | fetcher | Download source (default `dodorz/aliasc`, `latest`) |
| `ALIASC_PLATFORM` | PowerShell activator | Platform to compile for (PowerShell requires `windows`) |
| `ALIASC_SSH_CONFIG` | compiler | SSH config read by the ShortcutMap `Forward` section |
| `ALIASDSL_NOLOAD=1` | glue | Activate nothing (for one-off tests) |
| `XDG_CACHE_HOME` | binary, glue | Base for the artifact cache |
| `XDG_DATA_HOME` | glue | Base for the default install/data directory |

## Troubleshooting

- **Nothing loaded, no error.** Run `aliasc init <shell>` by hand. A missing
  source is the usual cause; `init` reports it on stderr and exits non-zero.
- **Edits do not show up.** The manifest compares mtimes and sizes; a same-size,
  same-timestamp rewrite can be missed — run `init --force`. In nushell, edits
  apply to the next session; in cmd, re-run the Clink redirect.
- **`cannot be emitted` / reserved name.** The target shell cannot express that
  definition (invalid character, or a POSIX reserved word). Rename it or move it
  to the appropriate target.
- **PowerShell refuses to compile.** `powershell`/`pwsh` artifacts require a
  Windows target; use `--platform windows` when cross-compiling.
- **Bootstrap download fails.** `alias-fetch.sh` needs `curl` or `wget` and
  network access; a release bundle avoids both by shipping the compiler.
- **`dash` cannot find the glue.** It cannot report its own path; keep the glue
  in the data directory or export `ALIASC_LIB_DIR`.
- **Where is the artifact?** `aliasc init <shell> --print-artifact-path`.
- **`aliasc run` fails.** It executes through `sh`; on Windows that means Git for
  Windows (or another POSIX sh) must be on `PATH`.

## Build and release

```sh
cargo build --release        # target/release/aliasc
cargo test                   # unit tests + fixture-driven integration tests
```

Rust stable. Integration tests that need bash, zsh, fish, nushell or pwsh skip
themselves when the shell is unavailable.

The version has one source of truth: `Cargo.toml` (and `Cargo.lock`, which must
agree). `build.rs` embeds it as `ALIASC_VERSION` and rejects anything that is not
`MAJOR.MINOR.PATCH`. Every push builds all targets; a matching `MAJOR.MINOR.PATCH`
(or `v`-prefixed) tag publishes the bare binaries, per-platform `.zip` bundles
and `checksums.txt`. Targets: Linux x64 (gnu + musl), macOS Intel/Apple Silicon,
Windows x64/x86/ARM64, and Android ARM64 (Termux).

Because the Homebrew formula points at release assets, publish the release
first, then commit the formula's version/checksum bump. The same applies to the
Scoop manifest.

## License

MIT
