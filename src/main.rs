use aliasc::{backend, compile_model, context::{DistroArg, EnvironmentArg, PlatformArg, Shell}, manifest, CompileOptions, Context};
use clap::{Args, Parser, Subcommand, ValueEnum};
use std::{path::PathBuf, process::ExitCode};

const ABOUT: &str = "Compile one alias source into native startup definitions for every shell";

const LONG_ABOUT: &str = "\
aliasc keeps a single alias source (default: ~/.config/alias) in a small portable
DSL and compiles it into a native artifact for the shell that will load it.
Shell startup only sources generated code: no DSL parser, no subprocess, no
candidate probing. `aliasc init <shell>` recompiles only when the manifest says
that an input, the compiler, or the target context has changed.";

const AFTER_HELP: &str = "\
Activation (one line per shell profile):
  bash/zsh    eval \"$(aliasc init bash)\"          # zsh: aliasc init zsh
  sh/dash     eval \"$(aliasc init posix)\"
  fish        aliasc init fish | source
  nushell     source ~/.cache/aliasc/alias.nu     # after `aliasc init nu`
  PowerShell  Invoke-Expression (& aliasc init pwsh)
  cmd+Clink   aliasc init cmd > \"%LOCALAPPDATA%\\clink\\aliasc.lua\"

Examples:
  aliasc init bash
  aliasc compile --shell fish --output /tmp/alias.fish
  aliasc explain pkg
  sudo aliasc run update-system -- --deep

stdout stays clean: init prints only loadable shell code, and diagnostics always
go to stderr.";

#[derive(Parser)]
#[command(
    name = "aliasc",
    version = env!("ALIASC_VERSION"),
    about = ABOUT,
    long_about = LONG_ABOUT,
    after_help = AFTER_HELP,
    subcommand_required = true,
    arg_required_else_help = true
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Refresh the shell's artifact and print the code that loads it.
    Init {
        /// Target shell to emit definitions for.
        #[arg(value_enum)]
        shell: Shell,
        /// Alias source file [$ALIAS_FILE, then ~/.config/alias].
        #[arg(long)]
        source: Option<PathBuf>,
        /// Directory that holds the artifact and its manifest
        /// [$ALIASC_CACHE_DIR, then ${XDG_CACHE_HOME:-~/.cache}/aliasc].
        #[arg(long = "cache-dir")]
        cache_dir: Option<PathBuf>,
        /// Platform whose sections to activate (auto detects the host).
        #[arg(long, default_value = "auto", value_enum)]
        platform: PlatformArg,
        /// Linux distribution section to activate (auto reads /etc/os-release,
        /// none disables it, anything else names the section).
        #[arg(long, default_value = "auto")]
        distro: DistroArg,
        /// Windows environment section to activate (auto detects MSYS2,
        /// Git Bash or WSL, none disables it, anything else names the section).
        #[arg(long, default_value = "auto")]
        environment: EnvironmentArg,
        /// Recompile even when the manifest is fresh.
        #[arg(long)]
        force: bool,
        /// Print only the artifact path, without the loading code.
        #[arg(long = "print-artifact-path")]
        print_artifact_path: bool,
    },
    /// Compile the source into --output and write its freshness manifest.
    Compile {
        #[command(flatten)]
        input: Input,
        /// Artifact file to write (the manifest goes next to it).
        #[arg(long)]
        output: PathBuf,
    },
    /// Parse the source and report diagnostics without writing anything.
    Validate {
        #[command(flatten)]
        input: Input,
    },
    /// List the definitions that are active for the target context.
    List {
        #[command(flatten)]
        input: Input,
        /// name: one name per line; tsv: name TAB definition.
        #[arg(long, value_enum, default_value = "name")]
        format: ListFormat,
    },
    /// Find active definitions by name; every pattern must match.
    Search {
        #[command(flatten)]
        input: Input,
        /// Case-insensitive substrings matched against the alias name.
        #[arg(required = true)]
        pattern: Vec<String>,
    },
    /// Show where NAME is defined and which emission mode it uses.
    Explain {
        #[command(flatten)]
        input: Input,
        /// Definition name to look up (case-insensitive).
        name: String,
    },
    /// Execute one definition outside the shell, through a fresh `sh`.
    Run {
        #[command(flatten)]
        input: RunInput,
    },
}

/// Arguments for `aliasc run`. Unlike the other subcommands the shell is not
/// configurable: definitions always execute through the POSIX backend in a
/// fresh `sh`, which is what lets them cross process boundaries (sudo, env,
/// cron). `--source` is optional so `sudo aliasc run x` stays short.
#[derive(Args, Clone)]
struct RunInput {
    /// Alias source file [$ALIAS_FILE, then ~/.config/alias].
    #[arg(long)]
    source: Option<PathBuf>,
    /// Platform whose sections to activate (auto detects the host).
    #[arg(long, default_value = "auto", value_enum)]
    platform: PlatformArg,
    /// Linux distribution section to activate (auto reads /etc/os-release).
    #[arg(long, default_value = "auto")]
    distro: DistroArg,
    /// Windows environment section to activate (auto detects MSYS2,
    /// Git Bash or WSL).
    #[arg(long, default_value = "auto")]
    environment: EnvironmentArg,
    /// Ignore alias.local next to the source.
    #[arg(long)]
    no_local: bool,
    /// Read this ShortcutMap YAML instead of the default lookup.
    #[arg(long, conflicts_with = "no_shortcut_map")]
    shortcut_map: Option<PathBuf>,
    /// Do not read a ShortcutMap at all.
    #[arg(long)]
    no_shortcut_map: bool,
    /// Definition to execute.
    name: String,
    /// Arguments forwarded to the definition; everything after NAME is passed through.
    #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
    args: Vec<String>,
}

#[derive(Args, Clone)]
struct Input {
    /// Shell to emit code for.
    #[arg(long, value_enum)]
    shell: Shell,
    /// Platform whose sections to activate (auto detects the host).
    #[arg(long, default_value = "auto", value_enum)]
    platform: PlatformArg,
    /// Linux distribution section to activate (auto reads /etc/os-release,
    /// none disables it, anything else names the section).
    #[arg(long, default_value = "auto")]
    distro: DistroArg,
    /// Windows environment section to activate (auto detects MSYS2,
    /// Git Bash or WSL, none disables it, anything else names the section).
    #[arg(long, default_value = "auto")]
    environment: EnvironmentArg,
    /// Alias source file.
    #[arg(long)]
    source: PathBuf,
    /// Ignore alias.local next to the source.
    #[arg(long)]
    no_local: bool,
    /// Read this ShortcutMap YAML instead of the default lookup.
    #[arg(long, conflicts_with = "no_shortcut_map")]
    shortcut_map: Option<PathBuf>,
    /// Do not read a ShortcutMap at all.
    #[arg(long)]
    no_shortcut_map: bool,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let (input, action) = match cli.command {
        Command::Compile { input, output } => (input, Action::Compile(output)),
        Command::Validate { input } => (input, Action::Validate),
        Command::List { input, format } => (input, Action::List(format)),
        Command::Search { input, pattern } => (input, Action::Search(pattern)),
        Command::Explain { input, name } => (input, Action::Explain(name)),
        Command::Init { shell, source, cache_dir, platform, distro, environment, force, print_artifact_path } => {
            return aliasc::init::run(&aliasc::init::InitOptions { shell, source, cache_dir, platform, distro, environment, force, print_artifact_path });
        }
        Command::Run { input } => return run_definition(&input),
    };
    let context = Context::resolve(input.shell, input.platform, input.distro, input.environment);
    let default_shortcut_map = input.shortcut_map.unwrap_or_else(|| aliasc::default_shortcut_map(&input.source));
    let options = CompileOptions {
        context,
        source: input.source,
        local: !input.no_local,
        shortcut_map: if input.no_shortcut_map { None } else { Some(default_shortcut_map) },
    };
    let model = match compile_model(&options) {
        Ok(x) => x,
        Err(d) => { print_diags(&d); return ExitCode::FAILURE }
    };
    print_diags(&model.diagnostics);
    match action {
        Action::Validate => ExitCode::SUCCESS,
        Action::List(format) => {
            for d in &model.definitions {
                match format {
                    ListFormat::Name => println!("{}", d.name),
                    ListFormat::Tsv => println!("{}\t{}", d.name, escape_tsv(&backend::display_body(&d.body))),
                }
            }
            ExitCode::SUCCESS
        }
        Action::Search(pattern) => {
            let pat = pattern.iter().map(|x| x.to_ascii_lowercase()).collect::<Vec<_>>();
            for d in &model.definitions {
                if pat.iter().all(|p| d.name.to_ascii_lowercase().contains(p)) {
                    println!("{}\t{}", d.name, d.span);
                }
            }
            ExitCode::SUCCESS
        }
        Action::Explain(name) => match model.definitions.iter().find(|d| d.name.eq_ignore_ascii_case(&name)) {
            Some(d) => {
                println!("name: {}\nsource: {}\nmode: {}", d.name, d.span, if d.legacy { "legacy-cmd" } else { "portable" });
                ExitCode::SUCCESS
            }
            None => {
                eprintln!("aliasc: definition `{name}` is not active for this target context");
                ExitCode::FAILURE
            }
        },
        Action::Compile(output) => {
            let generated = match backend::generate(&model.context, &model.definitions) {
                Ok(x) => x,
                Err(d) => { print_diags(&d); return ExitCode::FAILURE }
            };
            match manifest::write_outputs(&output, &model, generated) {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => { eprintln!("aliasc: {}: {e}", output.display()); ExitCode::FAILURE }
            }
        }
    }
}
enum Action { Compile(PathBuf), Validate, List(ListFormat), Search(Vec<String>), Explain(String) }

/// Execute one definition outside the current shell. The definition is
/// compiled through the POSIX backend and run in a fresh `sh` as a real
/// function call, so parents that exec programs directly (`sudo`, `env`,
/// `xargs`, cron) see exactly what the interactive alias would do.
fn run_definition(input: &RunInput) -> ExitCode {
    let source = input.source.clone()
        .or_else(|| std::env::var("ALIAS_FILE").ok().map(PathBuf::from))
        .unwrap_or_else(|| std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default().join(".config").join("alias"));
    if !source.is_file() {
        eprintln!("aliasc: alias source is missing: {}", source.display());
        return ExitCode::FAILURE;
    }
    // The target context decides which sections are active; the shell is
    // always posix because that is the backend `run` executes through.
    let context = Context::resolve(Shell::Posix, input.platform, input.distro.clone(), input.environment.clone());
    let default_shortcut_map = input.shortcut_map.clone().unwrap_or_else(|| aliasc::default_shortcut_map(&source));
    let options = CompileOptions {
        context,
        source,
        local: !input.no_local,
        shortcut_map: if input.no_shortcut_map { None } else { Some(default_shortcut_map) },
    };
    let model = match compile_model(&options) {
        Ok(x) => x,
        Err(d) => { print_diags(&d); return ExitCode::FAILURE }
    };
    print_diags(&model.diagnostics);
    let Some(def) = model.definitions.iter().find(|d| d.name.eq_ignore_ascii_case(&input.name)) else {
        eprintln!("aliasc: definition `{}` is not active for this target context", input.name);
        return ExitCode::FAILURE;
    };
    match def.template {
        aliasc::dsl::Template::SetEnv(_) | aliasc::dsl::Template::UnsetEnv(_) => {
            eprintln!("aliasc: `{}` manages environment variables and has no command to run; source it inside a shell instead", input.name);
            return ExitCode::FAILURE;
        }
        _ => {}
    }
    let generated = match backend::generate(&model.context, std::slice::from_ref(def)) {
        Ok(x) => x,
        Err(d) => { print_diags(&d); return ExitCode::FAILURE }
    };
    let script = format!("{}\n{} \"$@\"\n", generated.primary, def.name);
    match std::process::Command::new("sh").arg("-c").arg(&script).arg(&def.name).args(&input.args).status() {
        Ok(status) => ExitCode::from(status.code().unwrap_or(1) as u8),
        Err(e) => { eprintln!("aliasc: cannot execute sh: {e}"); ExitCode::FAILURE }
    }
}
#[derive(Clone, Copy, ValueEnum)] enum ListFormat { Name, Tsv }
fn escape_tsv(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            _ => out.push(c),
        }
    }
    out
}
fn print_diags(diags: &[aliasc::Diagnostic]) { aliasc::print_diagnostics(diags) }

#[cfg(test)]
mod tests {
    use super::escape_tsv;

    #[test]
    fn tsv_escapes_backslashes_and_control_characters() {
        assert_eq!(escape_tsv("a\tb\nc\\d\re"), "a\\tb\\nc\\\\d\\re");
    }
}
