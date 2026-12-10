use crate::{
    backend, compile_model,
    context::{DistroArg, EnvironmentArg, PlatformArg, Shell},
    manifest, CompileOptions, Context,
};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{env, fs, path::{Path, PathBuf}, process::ExitCode, time::UNIX_EPOCH};

/// Arguments for `aliasc init`. Everything is optional so that the shell
/// activators can pass only the values they care about; the environment
/// (`ALIAS_FILE`, `ALIASC_CACHE_DIR`, `XDG_*`) provides the defaults, which
/// keeps `eval "$(aliasc init bash)"` short in a profile.
#[derive(Clone, Debug, Default)]
pub struct InitOptions {
    pub shell: Shell,
    pub source: Option<PathBuf>,
    pub cache_dir: Option<PathBuf>,
    pub platform: PlatformArg,
    pub distro: DistroArg,
    pub environment: EnvironmentArg,
    pub force: bool,
    pub print_artifact_path: bool,
}

/// Ensure the artifact for `shell` is fresh and print the shell code that loads
/// it. Nothing is written to stdout on failure: the activators `eval` this
/// output, so a half-printed snippet would execute truncated code.
pub fn run(options: &InitOptions) -> ExitCode {
    let context = Context::resolve(options.shell, options.platform, options.distro.clone(), options.environment.clone());
    let source = options.source.clone()
        .or_else(|| env::var_os("ALIAS_FILE").map(PathBuf::from))
        .unwrap_or_else(|| home_dir().join(".config").join("alias"));
    if !source.is_file() {
        eprintln!("aliasc: alias source is missing: {}", source.display());
        return ExitCode::FAILURE;
    }
    let cache_dir = match &options.cache_dir {
        Some(dir) => dir.clone(),
        None => cache_dir(),
    };
    let artifact = cache_dir.join(artifact_name(options.shell));
    if options.force || is_stale(&artifact, &source, &context) {
        eprintln!("aliasc: compiling {} artifact", shell_key(options.shell));
        if compile(&context, &source, &artifact).is_err() {
            return ExitCode::FAILURE;
        }
    }
    if options.print_artifact_path {
        println!("{}", artifact.display());
        return ExitCode::SUCCESS;
    }
    print!("{}", init_code(options.shell, &artifact));
    ExitCode::SUCCESS
}

/// PowerShell can only dot-source a file it recognises as a script, so the
/// powershell artifacts carry a `.ps1` suffix; every other backend uses
/// `alias.<shell>` (fish and nu already have a natural extension).
fn artifact_name(shell: Shell) -> String {
    match shell {
        Shell::Powershell => "alias.powershell.ps1".to_string(),
        Shell::Pwsh => "alias.pwsh.ps1".to_string(),
        _ => format!("alias.{}", shell_key(shell)),
    }
}

fn shell_key(shell: Shell) -> &'static str {
    match shell {
        Shell::Posix => "posix",
        Shell::Bash => "bash",
        Shell::Zsh => "zsh",
        Shell::Fish => "fish",
        Shell::Nu => "nu",
        Shell::Powershell => "powershell",
        Shell::Pwsh => "pwsh",
        Shell::Cmd => "cmd",
    }
}

fn home_dir() -> PathBuf {
    env::var_os("HOME").map(PathBuf::from)
        .or_else(dirs::home_dir)
        .unwrap_or_else(|| PathBuf::from("."))
}

fn cache_dir() -> PathBuf {
    if let Some(dir) = env::var_os("ALIASC_CACHE_DIR") {
        return PathBuf::from(dir);
    }
    match env::var_os("XDG_CACHE_HOME") {
        Some(dir) => PathBuf::from(dir).join("aliasc"),
        None => home_dir().join(".cache").join("aliasc"),
    }
}

fn manifest_path(artifact: &Path) -> PathBuf {
    let mut path = artifact.as_os_str().to_owned();
    path.push(".manifest.json");
    PathBuf::from(path)
}

fn compile(context: &Context, source: &Path, artifact: &Path) -> Result<(), ()> {
    let options = CompileOptions {
        context: context.clone(),
        source: source.to_path_buf(),
        local: true,
        shortcut_map: Some(crate::default_shortcut_map(source)),
    };
    let model = match compile_model(&options) {
        Ok(model) => model,
        Err(diagnostics) => {
            crate::print_diagnostics(&diagnostics);
            return Err(());
        }
    };
    crate::print_diagnostics(&model.diagnostics);
    let generated = match backend::generate(context, &model.definitions) {
        Ok(generated) => generated,
        Err(diagnostics) => {
            crate::print_diagnostics(&diagnostics);
            return Err(());
        }
    };
    manifest::write_outputs(artifact, &model, generated).map_err(|error| {
        eprintln!("aliasc: {}: {error}", artifact.display());
    })
}

/// Decide freshness from the manifest instead of re-parsing the source. The
/// comparison is strict: a compiler upgrade, a different target context, a
/// changed input, a newly appearing optional input, or a damaged output all
/// force a recompile, so a stale artifact can never reach the shell.
fn is_stale(artifact: &Path, source: &Path, context: &Context) -> bool {
    if !artifact.is_file() {
        return true;
    }
    let Ok(text) = fs::read_to_string(manifest_path(artifact)) else {
        return true;
    };
    let Ok(value) = serde_json::from_str::<Value>(&text) else {
        return true;
    };
    if value["compiler"]["version"].as_str() != Some(env!("ALIASC_VERSION")) {
        return true;
    }
    let Ok(target) = serde_json::to_value(context) else {
        return true;
    };
    if value["target"] != target {
        return true;
    }
    let Some(outputs) = value["outputs"].as_array() else {
        return true;
    };
    for output in outputs {
        let (Some(path), Some(expected)) = (output["path"].as_str(), output["content_hash"].as_str()) else {
            return true;
        };
        let Ok(bytes) = fs::read(path) else {
            return true;
        };
        if sha256_hex(&bytes) != expected {
            return true;
        }
    }
    let Some(inputs) = value["inputs"].as_array() else {
        return true;
    };
    for input in inputs {
        let Some(path) = input["path"].as_str() else {
            return true;
        };
        let path = Path::new(path);
        match input["mtime_ns"].as_u64() {
            // Absent at compile time: `exists` is true for optional-but-
            // positional inputs, so only a newly appearing file is stale.
            None => {
                if path.exists() {
                    return true;
                }
            }
            Some(recorded_mtime) => {
                let Ok(metadata) = fs::metadata(path) else {
                    return true;
                };
                let actual_mtime = metadata.modified().ok()
                    .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
                    .map(|duration| duration.as_nanos())
                    .unwrap_or_default();
                if actual_mtime != u128::from(recorded_mtime) {
                    return true;
                }
                if let Some(recorded_size) = input["size"].as_u64() {
                    if metadata.len() != recorded_size {
                        return true;
                    }
                }
            }
        }
    }
    // A local override or a ShortcutMap that appears later becomes a compile
    // input even though an older manifest may not list it yet.
    let extras = [
        source.parent().unwrap_or(Path::new(".")).join("alias.local"),
        crate::default_shortcut_map(source),
    ];
    let tracked = |path: &Path| inputs.iter().any(|input| input["path"].as_str() == Some(&path.to_string_lossy()));
    for extra in extras {
        if extra.is_file() && !tracked(&extra) {
            return true;
        }
    }
    false
}

fn sha256_hex(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn sh_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

fn fish_quote(value: &str) -> String {
    format!("'{}'", value.replace('\\', "\\\\").replace('\'', "\\'"))
}

fn ps_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

fn init_code(shell: Shell, artifact: &Path) -> String {
    let artifact = artifact.display().to_string();
    match shell {
        Shell::Posix | Shell::Bash | Shell::Zsh => {
            let quoted = sh_quote(&artifact);
            format!(
                "# aliasc: activation for {shell}; generated, do not edit.\n\
                 __aliasc_artifact={quoted}\n\
                 if [ -r \"$__aliasc_artifact\" ]; then\n  \
                 # The names go through a file because zsh does not split an\n  \
                 # unquoted $(...) into words the way POSIX shells do.\n  \
                 __aliasc_names=${{__aliasc_artifact%/*}}/.functions.$$\n  \
                 command sed -n 's/^\\([A-Za-z_][A-Za-z0-9_]*\\)()[[:space:]]*{{$/\\1/p' \"$__aliasc_artifact\" > \"$__aliasc_names\"\n  \
                 while IFS= read -r __aliasc_name; do\n    \
                 unalias \"$__aliasc_name\" 2>/dev/null || :\n  \
                 done < \"$__aliasc_names\"\n  \
                 rm -f \"$__aliasc_names\"\n  \
                 . \"$__aliasc_artifact\"\n\
                 fi\n\
                 unset __aliasc_artifact __aliasc_names __aliasc_name\n",
                shell = shell_key(shell),
            )
        }
        Shell::Fish => {
            let quoted = fish_quote(&artifact);
            format!(
                "# aliasc: activation for fish; generated, do not edit.\n\
                 if test -r {quoted}\n    source {quoted}\nend\n"
            )
        }
        Shell::Nu => {
            let quoted = ps_quote(&artifact);
            format!(
                "# aliasc: activation for nushell; generated, do not edit.\n\
                 source {quoted}\n"
            )
        }
        Shell::Powershell | Shell::Pwsh => {
            let quoted = ps_quote(&artifact);
            // Redefining functions is not enough: a definition removed from the
            // source would linger, so the previous generation is dropped first.
            format!(
                "# aliasc: activation for {shell}; generated, do not edit.\n\
                 $__aliasc_artifact = {quoted}\n\
                 if (Test-Path -LiteralPath $__aliasc_artifact) {{\n  \
                 if (Get-Variable -Name AliascLoadedFunctions -Scope Script -ErrorAction SilentlyContinue) {{\n    \
                 foreach ($__aliasc_name in $script:AliascLoadedFunctions) {{\n      \
                 Remove-Item -Path \"Function:$__aliasc_name\" -ErrorAction SilentlyContinue\n      \
                 Remove-Item -Path \"Alias:$__aliasc_name\" -ErrorAction SilentlyContinue\n    }}\n  }}\n  \
                 $script:AliascLoadedFunctions = @(Select-String -LiteralPath $__aliasc_artifact -Pattern '^function\\s+([A-Za-z_][A-Za-z0-9_-]*)' | ForEach-Object {{ $_.Matches[0].Groups[1].Value }})\n  \
                 . $__aliasc_artifact\n}}\n\
                 Remove-Variable __aliasc_artifact, __aliasc_name -ErrorAction SilentlyContinue\n",
                shell = shell_key(shell),
            )
        }
        Shell::Cmd => {
            // cmd.exe has no eval, and Clink loads Lua instead. The stub is
            // installed once and does not need regenerating when aliases
            // change, but it does need re-running to refresh the alias list.
            let lua_path = Path::new(&artifact).parent().unwrap_or(Path::new(".")).join("alias.lua").display().to_string();
            let macro_file = artifact.replace('"', "\"");
            format!(
                "-- aliasc: activation for cmd.exe through Clink; generated, do not edit.\n\
                 -- Install once (re-run after editing the alias source):\n\
                 --   aliasc init cmd > \"%LOCALAPPDATA%\\clink\\aliasc.lua\"\n\
                 -- Plain cmd.exe without Clink: doskey /macrofile=\"{macro_file}\"\n\
                 local ok, err = pcall(dofile, [=[{lua_path}]=])\n\
                 if not ok then io.stderr:write('aliasc: cannot load ' .. [=[{lua_path}]=] .. ': ' .. tostring(err) .. '\\n') end\n"
            )
        }
    }
}
