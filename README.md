# aliasc

[English](README.md) | [中文](README.zh-CN.md)

`aliasc` compiles one plain-text alias source file into fast, per-shell startup
artifacts — for bash, zsh, sh/dash, fish, nushell, PowerShell, and cmd.

**The problem it solves.** Aliases multiply across machines and shells, each
shell wants its own syntax (`alias x=...` vs `def x` vs `Set-Alias` vs doskey),
and portable aliases can't say things like "use `bat` if it exists, else `cat`".
aliasc keeps a single source of truth and pays the parsing cost once, at
compile time: your shell startup only sources a generated file of native
definitions — no DSL parser, no subprocess, no candidate probing at startup.

```
~/.config/alias   (one DSL file, all shells)
        │  aliasc init <shell>   (recompiles only when the manifest is stale)
        ▼
~/.cache/aliasc/alias.<shell>            ← what the shell actually loads
~/.cache/aliasc/alias.<shell>.manifest.json  ← freshness metadata
```

## Install

### Homebrew (macOS, Linux x64)

This repository doubles as its own Homebrew tap:

```sh
brew tap dodorz/aliasc https://github.com/dodorz/aliasc
brew install aliasc
```

`aliasc` lands on PATH (the glue lives in `$(brew --prefix)/opt/aliasc/libexec`
next to it, so recompiles never need the network). Add ONE line to your profile —
the compiler keeps the artifact fresh itself:

```sh
# bash
eval "$(aliasc init bash)"
# zsh
eval "$(aliasc init zsh)"
# sh / dash
eval "$(aliasc init posix)"
```

fish: `aliasc init fish | source` · PowerShell ($PROFILE):
`Invoke-Expression (& aliasc init pwsh)`.

nushell resolves `source` at parse time, so it cannot eval generated code or
compile on demand. Run `aliasc init nu` once after installing (this writes
`~/.cache/aliasc/alias.nu`), then put one line in `config.nu`:

```nu
source /path/to/aliasc/alias.nu
```

The dispatcher refreshes the artifact on every startup. Because nushell caches
sourced files while parsing, edits land in the *next* session; `source
~/.cache/aliasc/alias.nu` after `aliasc init nu` refreshes the current one.
The nu artifact is pinned to `~/.cache/aliasc` (`ALIASC_CACHE_DIR` /
`XDG_CACHE_HOME` do not apply to this backend).

### Scoop (Windows)

The repository also carries a Scoop manifest, so no tap is needed:

```powershell
scoop install https://raw.githubusercontent.com/dodorz/aliasc/master/Scoop/aliasc.json
# then, in $PROFILE:
Invoke-Expression (& aliasc init pwsh)
```

`scoop install aliasc` works too once the manifest is added to a bucket. The
manifest tracks `checksums.txt` through `autoupdate`.

### Release bundle (any platform, no package manager)

Each release publishes one `.zip` per platform containing the compiled binary
plus the glue:

```sh
unzip -d aliasc aliasc-x86_64-unknown-linux-gnu.zip
cd aliasc
./alias-install.sh --shell bash --profile ~/.bashrc   # copies glue, writes the activation line
```

```powershell
Expand-Archive aliasc-x86_64-pc-windows-msvc.zip -DestinationPath aliasc
cd aliasc
.\alias-install.ps1 -Shell pwsh -Profile $PROFILE
```

`./alias-install.sh --no-compiler` installs the glue only; the fetcher then
downloads the binary on first shell startup. Bare binaries are also published
beside the zips (used by the bootstrap path and the Scoop manifest).

Every bundle is self-contained: `alias-fetch.sh` finds the compiler beside
itself and never downloads. The fetcher can also bootstrap a glue-only install
from the loose binaries.

### Minimal manual install (no installer)

`alias-install.sh` insists on the whole glue set, but a POSIX-only setup needs
just **three files** in one directory: `aliasc`, `alias.sh`, `alias-fetch.sh`
(add `alias-fallback.sh` for the no-compiler fallback). All the dispatch logic
is inside the binary — `${XDG_DATA_HOME:-~/.local/share}/aliasc` is the one
location every dispatcher finds unaided, because `dash` cannot report its own
path and has no other candidate.

A release zip already bundles the compiler and the glue, so the install is a
single download:

```sh
VER=0.2.3                      # match the release tag
DIR="${XDG_DATA_HOME:-$HOME/.local/share}/aliasc"
mkdir -p "$DIR"
tmp=$(mktemp)
curl -fL --retry 3 -o "$tmp" \
  "https://github.com/dodorz/aliasc/releases/download/$VER/aliasc-x86_64-unknown-linux-musl.zip"
unzip -o -d "$DIR" "$tmp"       # no unzip? python3 -m zipfile -e "$tmp" "$DIR"
rm -f "$tmp"
chmod +x "$DIR/aliasc" "$DIR/alias-fetch.sh"   # some extractors drop the mode

mkdir -p ~/.config
printf '[Common]\nhi=echo hello @1\n' > ~/.config/alias   # required
```

Then add one line to the profile:

```sh
. "${XDG_DATA_HOME:-$HOME/.local/share}/aliasc/alias.sh"
```

- Those files are the whole POSIX minimum: `alias.fish` / `alias.nu` /
  `alias.ps1` are per-shell dispatchers, `alias-fallback.sh` /
  `alias-fallback.ps1` are the degraded parsers used only when neither a
  compiler nor an artifact exists, and `alias-install.sh` is the installer
  itself.
- fish and nushell need one extra file (`alias.fish` / `alias.nu`); both fall
  back to the same data directory.
- The `-gnu` asset requires glibc ≥ 2.39 (Ubuntu 24.04+, Debian 13+). The
  download path detects older hosts and swaps to musl, but the *bundled* path
  does not, so pick the musl archive when in doubt.
- Glue in another directory still works for bash/zsh (they self-locate);
  `dash` then needs `ALIASC_LIB_DIR` exported. `aliasc` need not be on `PATH`
  (the glue uses the copy beside it), but `aliasc run` does.

## The alias source

`~/.config/alias` (override with `ALIAS_FILE`). Format: `name=body`, grouped
into `[Section]`s selected by target platform, distro, and environment.

```ini
include "shared.alias"          # expanded relative to the including file

[Common]                        # every target
greet=printf "hello ${USER}\n" @1
cat=?(bat, cat)                 # FirstAvailable shorthand: bat if installed, else cat
pip=WithEnv(PIP_REQUIRE_VIRTUALENV=false) pip @*
work=SetEnv(HTTP_PROXY=http://127.0.0.1:7890)
nowork=UnsetEnv(HTTP_PROXY HTTPS_PROXY)
pipe=grep -c @@                 # @@ is a literal @

[UNIX]                          # Linux + macOS
[macOS] [Ubuntu] [Debian] [Fedora] [Arch] [Windows] [WSL] [GitBash] [MSYS2]
```

- **Sections** are platform/distro/environment selectors, not shell selectors:
  `Common`, `UNIX`, `macOS`, `Windows`, `Ubuntu`, `Debian`, `Fedora`, `Arch`,
  `WSL`, `GitBash`, `MSYS2`. Last definition of the same name (case-insensitive)
  wins. `[Bash]`-style shell sections are reserved for future use.
- **Arguments**: `@1`…`@9`, `@*` (all arguments). Bodies without any `@`
  placeholder get `@*` appended automatically.
- **Templates**: `FirstAvailable(a, b, …)` resolves to the first installed
  command at *first invocation* (cached per session); `SetEnv(...)` /
  `UnsetEnv(...)` / `WithEnv(...)` scope environment changes; `\cmd` in a body
  forces the external command instead of recursing into the alias.
- **Multi-line definitions**: entries may span lines while parentheses are
  unbalanced — one `FirstAvailable` candidate per line reads best. Blank lines,
  `#`/`;` comments, and trailing inline `#` comments are ignored inside them.
- `alias.local` beside the main source is appended automatically (machine-local
  overrides); `ShortcutMap.yaml` (see below) is another optional input.
- Names are case-insensitive at resolution; generated entry points cover the
  exact spelling and its all-lowercase form.

## ShortcutMap (optional)

A YAML file (default `$HOME/.config/ShortcutMap.yaml`, else beside the alias
source) expanded at compile time into ordinary definitions — data, not runtime
machinery:

```yaml
Config:
  Foo: ~/.foo            # → EditFooConfig (opens ${EDITOR})

History:
  Bash: ~/.bash_history

Log:
  App: /var/log/app.log  # → ViewAppLog (uses ${LOGVIEWER})

aliases:                  # free-form escape hatch
  Custom: printf custom

Forward:                  # reads Host entries from ~/.ssh/config
  Syncthing: 8384         # → ForwardMacSyncthing = ssh -N -L 8384:... mac
  apps:
    Jellyfin:
      remote_port: 8096
      local_port: 18096
```

Definitions from the main source and `alias.local` override ShortcutMap
entries with the same name. Values are treated as data and quoted before being
inserted into the DSL; Windows-style paths keep their backslashes literally.

## CLI

```sh
aliasc compile --shell posix --platform linux --source ~/.config/alias --output out.sh
aliasc validate --shell pwsh --platform windows --source C:\path\to\alias
aliasc list --shell bash --platform linux --source ...        # names (--format tsv: name<TAB>body)
aliasc search --shell bash --platform linux --source ... proxy
aliasc explain --shell bash --platform linux --source ... pkg  # what an alias expands to
aliasc run update -- --deep            # execute a definition outside any shell
aliasc init bash                       # print the profile code (refresh artifact first)
```

`aliasc init <shell>` is the single entry point the profile uses: it resolves
the target context, compares the manifest against the compiler version, tracked
input mtimes and output hashes, recompiles only when something changed, and
prints shell-specific loading code (plus a diagnostic-free stdout — the output
is eval-ed). `--print-artifact-path` prints just the artifact path, `--force`
recompiles unconditionally, and `--source` / `--cache-dir` / `--platform` /
`--distro` / `--environment` override the defaults.

### Running aliases outside the shell

Shell functions do not cross process boundaries, so parents that exec programs
directly never see your aliases: `sudo`, `env`, `xargs`, cron, `ssh host cmd`.
`aliasc run NAME [-- args...]` closes that gap: it resolves the definition for
the current target context (sections, `FirstAvailable` probing, `WithEnv`)
and executes it in a fresh `sh`. Because `aliasc` itself is a real binary on
PATH, `sudo` is happy to run it:

```sh
sudo aliasc run update-system
sudo aliasc run pip -- install -U rich
sudo "$(command -v aliasc)" run backup   # when the brew bin is not in sudo's secure_path
```

`--source` defaults to `$ALIAS_FILE`, then `~/.config/alias`; child exit codes
propagate. `SetEnv`/`UnsetEnv` definitions have no command to execute and are
rejected. (Remote hosts are a deployment concern: they need their own aliasc
or shim copy.)

`--shell` accepts `posix`, `bash`, `zsh`, `fish`, `nu`, `powershell`/`pwsh`,
`cmd`. `powershell`/`pwsh` require a Windows target context; cross-compilation
from any host is supported (`--platform`, `--distro`, `--environment` default
to auto-detection, `--no-local` / `--shortcut-map` / `--no-shortcut-map`
control extra inputs). Every compile writes a manifest recording the resolved
context, tracked inputs (mtimes), and content hashes.

## Shell integration

The profile line is a single `aliasc init <shell>` — except in nushell, whose
parser resolves `source` before running the file. The compiler checks the
manifest (target context, compiler version, tracked input mtimes, output hashes),
recompiles only when something changed, and prints the code that loads the cached
artifact. Startup costs one binary invocation — the old
`sh` + `awk` + `find` pipeline is gone. Definitions from the previous
generation are dropped before the new artifact is sourced.

| Shell | Profile line | Artifact |
| --- | --- | --- |
| bash | `eval "$(aliasc init bash)"` | `alias.bash` |
| zsh | `eval "$(aliasc init zsh)"` | `alias.zsh` |
| sh, dash | `eval "$(aliasc init posix)"` | `alias.posix` |
| fish | `aliasc init fish \| source` | `alias.fish` |
| nushell | `source /path/to/aliasc/alias.nu` (after `aliasc init nu` once) | `~/.cache/aliasc/alias.nu` |
| PowerShell 5.1 / 7+ | `Invoke-Expression (& aliasc init pwsh)` | `alias.pwsh.ps1` |
| cmd.exe + Clink | `aliasc init cmd > "%LOCALAPPDATA%\clink\aliasc.lua"` (once) | `alias.cmd` + `aliasc-runtime.cmd` + `alias.lua` |

`aliasc init` writes nothing to stdout when it fails: the output is eval-ed, so
a half-printed snippet must never execute. Diagnostics and compile notes go to
stderr, which stays connected.

### The glue

Package managers (`brew`, `scoop`, `cargo`) put `aliasc` on PATH and need none
of these for the happy path; they exist for release bundles and bootstrap
installs. Every dispatcher finds the compiler beside itself, then on PATH, then
through the fetcher.

| File | Role |
| --- | --- |
| `alias.sh` / `alias.fish` / `alias.nu` / `alias.ps1` | Per-shell dispatchers: run `aliasc init <shell>` and source/eval its stdout; fall back to the last good artifact or the degraded parser when no compiler can be reached. |
| `alias-fetch.sh` | Bootstrap downloader only: reports `--print-binary-path`, downloads the platform-matched binary (glibc/musl detection, curl→wget fallback) and caches it under `${XDG_CACHE_HOME:-~/.cache}/aliasc/bin`. |
| `alias-fallback.sh` | POSIX-only degraded parser, used when no compiler *and* no artifact exists. |
| `alias-fallback.ps1` | The PowerShell equivalent for 5.1/7+: sections, `include`, multi-line bodies, `FirstAvailable`, `SetEnv`/`UnsetEnv`/`WithEnv`, single commands, pipelines, `${ENV}`, `@N`/`@*`, `\cmd`. |
| `alias-install.sh` / `alias-install.ps1` | Bundle installers: copy the glue (and bundled compiler) into one directory and write the activation line; `--uninstall` restores the profile byte-for-byte. |

The dispatchers look beside themselves then at
`${XDG_DATA_HOME:-~/.local/share}/aliasc` (`ALIASC_LIB_DIR` wins outright).
Under dash, which cannot report the sourced path, only the data-directory
install works.

### Degraded paths

| Situation | POSIX | fish / nu / PowerShell |
| --- | --- | --- |
| Compiler present, artifact fresh | load artifact | load artifact |
| Compiler present, artifact stale | recompile, then load | recompile, then load |
| Compiler missing, artifact exists | reuse the last good artifact | reuse the last good artifact |
| Compiler missing, no artifact | `alias-fallback.sh` parses the DSL | PowerShell: `alias-fallback.ps1`; fish/nu: error, no aliases |

`cmd.exe` has no `eval`, so `aliasc init cmd` prints a Clink stub that loads the
generated `alias.lua`. The Lua hook rewrites an alias name into
`call "<runtime>" NAME …` before Clink executes the line; plain cmd.exe users
can instead run `doskey /macrofile="<path from --print-artifact-path>"`. The Lua
alias list is baked in at compile time, so re-run the stub after editing the
alias source.

## Bypassing an alias

Every artifact defines a uniform escape hatch:

```sh
raw ls --all      # runs the external ls, ignoring the alias
```

Per-shell native spellings: `command ls` (POSIX shells, fish), `^ls`
(nushell), `ls.exe` or `& (Get-Command ls -CommandType Application).Path`
(PowerShell), `cmd /c ls` (cmd). On POSIX shells `\ls` is *not* a bypass —
aliasc emits functions, and a backslash only affects alias expansion, so it
still runs the alias body.

For process boundaries that functions cannot cross (`sudo`, cron, `xargs`),
use `aliasc run` — see [Running aliases outside the shell](#running-aliases-outside-the-shell).

## Environment variables

| Variable | Meaning |
| --- | --- |
| `ALIAS_FILE` | Alias source path (default `~/.config/alias`) |
| `ALIASDSL_NOLOAD=1` | Activators exit without loading (for one-off tests) |
| `ALIASC_CACHE_DIR` | Artifact cache (default `${XDG_CACHE_HOME:-~/.cache}/aliasc`) |
| `ALIASC_LIB_DIR` | Directory holding the glue (activators normally locate it themselves) |
| `ALIASC_FALLBACK`, `ALIASC_FETCHER` | Explicit paths for the fallback parser and the bootstrap fetcher |
| `ALIASC_BINARY` | Use this existing compiler; skips the PATH/side-by-side/fetcher search |
| `ALIASC_BINARY_CACHE_DIR` | Compiler download cache (default `.../aliasc/bin`) |
| `ALIASC_REPOSITORY`, `ALIASC_RELEASE` | Download source (default `dodorz/aliasc`, `latest`) |
| `ALIASC_PLATFORM` | Platform override for the PowerShell activator |
| `ALIASC_SSH_CONFIG` | SSH config read by the ShortcutMap `Forward` section |

## Build from source

```sh
cargo build --release        # target/release/aliasc
cargo test                   # unit + fixture-driven shell integration tests
```

Rust stable; no runtime dependencies outside the standard library beyond
`clap` and `serde`/`serde_yaml`.

## Releases

GitHub Actions builds Linux x64 (glibc + musl), macOS Intel/Apple Silicon,
Windows x64/x86/ARM64, and Android ARM64 (Termux) on every push; a
`MAJOR.MINOR.PATCH` tag (optionally `v`-prefixed) matching the version in
`Cargo.toml` — the single source of truth — publishes a release with all
binaries, per-platform zip bundles, and `checksums.txt`. `Cargo.lock` must
carry the same version or `--locked` builds fail. Because the Homebrew formula
in this repository's default branch points at release assets, tag and publish
the release first, then commit the formula's version/checksum bump.

## License

MIT
