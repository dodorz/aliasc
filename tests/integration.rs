use aliasc::{backend, compile_model, context::{Distro, Environment, Platform, Shell}, dsl::{parse_template, ArgumentSegment, SourceSpan, Template}, manifest, CompileOptions, Context};
use std::{fs, path::PathBuf};
use tempfile::tempdir;

fn context(platform: Platform) -> Context { Context { shell: Shell::Posix, platform, distro: Distro::None, environment: Environment::None } }
fn options(source: PathBuf, platform: Platform) -> CompileOptions { CompileOptions { context: context(platform), source, local: true, shortcut_map: None } }

#[test]
fn definition_names_are_case_insensitive_and_last_definition_wins() {
    let d=tempdir().unwrap(); let source=d.path().join("alias");
    fs::write(&source,"[Common]\nPiWeb=printf first\npiweb=printf second\n").unwrap();
    let model=compile_model(&options(source,Platform::Linux)).unwrap();
    assert_eq!(model.definitions.len(),1);
    assert_eq!(model.definitions[0].name,"piweb");
    let generated=backend::generate(&model.context,&model.definitions).unwrap();
    assert!(generated.primary.contains("piweb() {"));
    assert!(!generated.primary.contains("Piweb() {"));
    assert!(!generated.primary.contains("PIWEB() {"));
    assert!(generated.primary.contains("'second'"));
}

#[cfg(unix)]
#[test]
fn posix_alias_name_and_lowercase_variant_execute_the_same_definition() {
    use std::process::Command;
    let d=tempdir().unwrap(); let root=d.path(); let source=root.join("alias"); let output=root.join("aliases.sh");
    fs::write(&source,"[Common]\nPiWeb=printf '%s\\n' ok\n").unwrap();
    let model=compile_model(&options(source,Platform::Linux)).unwrap(); let generated=backend::generate(&model.context,&model.definitions).unwrap();
    assert!(generated.primary.contains("PiWeb() {"));
    assert!(generated.primary.contains("piweb() {"));
    assert!(!generated.primary.contains("Piweb() {"));
    assert!(!generated.primary.contains("PIWEB() {"));
    fs::write(&output,&generated.primary).unwrap();
    let result=Command::new("bash").arg("-c").arg(". \"$1\"; PiWeb; piweb").arg("bash").arg(&output).output().unwrap();
    assert!(result.status.success(),"{}",String::from_utf8_lossy(&result.stderr));
    assert_eq!(String::from_utf8_lossy(&result.stdout),"ok\nok\n");
}
#[cfg(unix)]
#[test]
fn run_executes_definitions_across_the_shell_boundary() {
    use std::process::Command;
    let d=tempdir().unwrap(); let source=d.path().join("alias");
    fs::write(&source,"[Common]\ncat=?(no-such-aliasc-candidate, echo)\nfly=WithEnv(HELLO=world) printenv HELLO\nsetv=SetEnv(HELLO=one)\ncode3=exit 3\n").unwrap();
    let bin=env!("CARGO_BIN_EXE_aliasc");
    let run=|extra:&[&str]| {
        let mut c=Command::new(bin); c.arg("run").arg("--source").arg(&source);
        for x in extra { c.arg(x); }
        c.output().unwrap()
    };
    // FirstAvailable resolves the installed candidate and passes arguments through.
    let out=run(&["cat","hello","world"]);
    assert!(out.status.success(),"{}",String::from_utf8_lossy(&out.stderr));
    assert_eq!(String::from_utf8_lossy(&out.stdout),"hello world\n");
    // WithEnv scopes environment variables for the executed command.
    let out=run(&["fly"]);
    assert!(out.status.success(),"{}",String::from_utf8_lossy(&out.stderr));
    assert_eq!(String::from_utf8_lossy(&out.stdout),"world\n");
    // SetEnv definitions have no command to execute.
    let out=run(&["setv"]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("has no command to run"));
    // Child exit codes propagate.
    let out=run(&["code3"]);
    assert_eq!(out.status.code(),Some(3));
    // Arguments after `--` may contain hyphen-leading values.
    let out=run(&["cat","--","--flag"]);
    assert!(out.status.success(),"{}",String::from_utf8_lossy(&out.stderr));
    assert_eq!(String::from_utf8_lossy(&out.stdout),"--flag\n");
}

#[cfg(unix)]
#[test]
fn posix_fallback_supports_multiline_definitions() {
    use std::{os::unix::fs::PermissionsExt, process::{Command,Stdio}};
    let d=tempdir().unwrap(); let root=d.path();
    // A fetcher that always fails is what drives the activator into its
    // fallback parser, so point ALIASC_FETCHER at it explicitly: alias.sh
    // otherwise prefers the real fetcher sitting next to itself.
    let fetcher=root.join("alias-fetch.sh");
    fs::write(&fetcher,"#!/bin/sh\nexit 1\n").unwrap();
    fs::set_permissions(&fetcher,fs::Permissions::from_mode(0o755)).unwrap();
    let source=root.join("alias");
    fs::write(&source,"[Common]\ncat=FirstAvailable(\nno-such-aliasc-candidate\necho\n)\nfly=WithEnv(\nHTTPS_PROXY=http://127.0.0.1:7890\nHTTP_PROXY=http://127.0.0.1:7890\n) printf '%s %s\\n' ${HTTPS_PROXY} ${HTTP_PROXY}\nsetv=SetEnv(\nALPHA=one\nBETA=\"two three\"\n)\nclean=UnsetEnv(\nALPHA\nBETA\n)\n").unwrap();
    let repo=PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let activator=repo.join("alias.sh");
    let script=format!(". '{}'\ncat hello\nfly\nsetv\nprintf '[%s][%s]\\n' \"${{ALPHA-}}\" \"${{BETA-}}\"\nclean\nprintf '[%s][%s]\\n' \"${{ALPHA-}}\" \"${{BETA-}}\"\n",activator.display());
    let result=Command::new("sh").arg("-c").arg(&script).env("HOME",root).env("ALIAS_FILE",&source).env("ALIASC_LIB_DIR",&repo).env("ALIASC_FETCHER",&fetcher)
        // Hermetic cache: never reuse an artifact from the developer's HOME.
        .env("ALIASC_CACHE_DIR",root.join("cache"))
        // Keep an `aliasc` installed on the developer's machine out of the test:
        // the activator must take the fallback path, not find a compiler.
        .env("PATH","/usr/bin:/bin").stdin(Stdio::null()).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&result.stdout),"hello\nhttp://127.0.0.1:7890 http://127.0.0.1:7890\n[one][two three]\n[][]\n","{}",String::from_utf8_lossy(&result.stderr));
    assert!(result.status.success());
}

#[cfg(unix)]
#[test]
fn fetcher_prefers_a_beside_the_script_compiler() {
    use std::{os::unix::fs::PermissionsExt, process::Command};
    let d=tempdir().unwrap(); let root=d.path();
    let bundle=root.join("bundle"); fs::create_dir_all(&bundle).unwrap();
    let script=bundle.join("alias-fetch.sh");
    fs::copy(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("alias-fetch.sh"),&script).unwrap();
    // A stand-in compiler: any executable that prints a version.
    let compiler=bundle.join("aliasc");
    fs::write(&compiler,"#!/bin/sh\necho 'aliasc 0.0.0-bundled'\n").unwrap();
    fs::set_permissions(&compiler,fs::Permissions::from_mode(0o755)).unwrap();
    // A dead cache dir proves no download is attempted.
    let result=Command::new("sh").arg(&script).arg("--version")
        .env("ALIASC_BINARY_CACHE_DIR",root.join("dead-cache"))
        .output().unwrap();
    assert!(result.status.success(),"{}",String::from_utf8_lossy(&result.stderr));
    assert_eq!(String::from_utf8_lossy(&result.stdout).trim(),"aliasc 0.0.0-bundled");
    assert!(!root.join("dead-cache").exists());
}

#[cfg(unix)]
#[test]
fn bundle_zip_records_the_executable_bit() {
    use std::{os::unix::fs::PermissionsExt, process::Command};
    let d=tempdir().unwrap(); let root=d.path();
    let stage=root.join("stage"); fs::create_dir_all(&stage).unwrap();
    let exe=stage.join("aliasc");
    fs::write(&exe,"#!/bin/sh\nexit 0\n").unwrap();
    fs::set_permissions(&exe,fs::Permissions::from_mode(0o755)).unwrap();
    let plain=stage.join("alias-fallback.sh");
    fs::write(&plain,"#!/bin/sh\n").unwrap();
    fs::set_permissions(&plain,fs::Permissions::from_mode(0o644)).unwrap();
    let zip=root.join("bundle.zip");
    let script=PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tools/zip-bundle.py");
    let python=if Command::new("python3").arg("--version").output().is_ok(){"python3"}else{"python"};
    let result=Command::new(python).arg(&script).arg(&stage).arg(&zip).output().unwrap();
    assert!(result.status.success(),"{}",String::from_utf8_lossy(&result.stderr));
    let unzip=Command::new("unzip").arg("-q").arg(&zip).arg("-d").arg(root.join("out")).output().unwrap();
    assert!(unzip.status.success(),"{}",String::from_utf8_lossy(&unzip.stderr));
    let out=root.join("out");
    let mode=|name:&str| fs::metadata(out.join(name)).unwrap().permissions().mode() & 0o111 != 0;
    assert!(mode("aliasc"),"aliasc lost its executable bit");
    assert!(!mode("alias-fallback.sh"),"alias-fallback.sh must stay non-executable");
}

#[cfg(unix)]
#[test]
fn installer_copies_glue_and_restores_the_profile_on_uninstall() {
    use std::{os::unix::fs::PermissionsExt, process::Command};
    let d=tempdir().unwrap(); let root=d.path();
    let repo=PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let bundle=root.join("bundle"); fs::create_dir_all(&bundle).unwrap();
    for f in ["alias.sh","alias.fish","alias.nu","alias.ps1","alias-fetch.sh","alias-fallback.sh","alias-fallback.ps1","alias-install.sh"] {
        fs::copy(repo.join(f),bundle.join(f)).unwrap();
    }
    let compiler=bundle.join("aliasc");
    fs::write(&compiler,"#!/bin/sh\nexit 0\n").unwrap();
    fs::set_permissions(&compiler,fs::Permissions::from_mode(0o755)).unwrap();
    let target=root.join("data/aliasc");
    let profile=root.join("profile.sh");
    fs::write(&profile,"export KEEP=1\n").unwrap();
    let installer=bundle.join("alias-install.sh");
    let status=Command::new("sh").arg(&installer)
        .args(["--shell","bash","--dir"]).arg(&target)
        .arg("--profile").arg(&profile)
        .env("HOME",root).output().unwrap();
    assert!(status.status.success(),"{}",String::from_utf8_lossy(&status.stderr));
    assert!(target.join("alias.sh").is_file());
    assert!(target.join("alias-fallback.sh").is_file());
    assert!(target.join("aliasc").is_file());
    let written=fs::read_to_string(&profile).unwrap();
    assert!(written.contains("export KEEP=1"),"{written}");
    assert!(written.contains("# aliasc (bash)"),"{written}");
    assert!(written.contains(target.join("alias.sh").to_string_lossy().as_ref()),"{written}");
    let removed=Command::new("sh").arg(&installer)
        .args(["--shell","bash","--dir"]).arg(&target)
        .arg("--profile").arg(&profile).arg("--uninstall")
        .env("HOME",root).output().unwrap();
    assert!(removed.status.success(),"{}",String::from_utf8_lossy(&removed.stderr));
    assert!(!target.exists());
    assert_eq!(fs::read_to_string(&profile).unwrap(),"export KEEP=1\n");
}

#[cfg(unix)]
#[test]
fn unix_fetcher_falls_back_from_curl_to_wget() {
    use std::{os::unix::fs::PermissionsExt, process::Command};
    let d=tempdir().unwrap(); let root=d.path();
    let tools=root.join("bin"); fs::create_dir_all(&tools).unwrap();
    let log=root.join("tools.log");
    fs::write(tools.join("curl"),format!("#!/bin/sh\nprintf 'curl\\n' >> '{}'\nexit 28\n",log.display())).unwrap();
    fs::write(tools.join("wget"),format!("#!/bin/sh\nout=\nurl=\nwhile [ \"$#\" -gt 0 ]; do case \"$1\" in -O) out=$2; shift 2 ;; -*) shift ;; *) url=$1; shift ;; esac; done\nprintf 'wget %s\\n' \"$url\" >> '{}'\nprintf '#!/bin/sh\\n' > \"$out\"\n",log.display())).unwrap();
    for tool in ["curl","wget"] { fs::set_permissions(tools.join(tool),fs::Permissions::from_mode(0o755)).unwrap(); }
    let cache=root.join("cache");
    let script=PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("alias-fetch.sh");
    let path=format!("{}:{}",tools.display(),std::env::var("PATH").unwrap_or_default());
    let result=Command::new("sh").arg(&script).args(["--platform","linux-x86_64-musl","--print-binary-path"]).env("PATH",path).env("ALIASC_BINARY_CACHE_DIR",&cache).output().unwrap();
    assert!(result.status.success(),"{}",String::from_utf8_lossy(&result.stderr));
    assert_eq!(String::from_utf8_lossy(&result.stdout).trim(),cache.join("aliasc-x86_64-unknown-linux-musl").display().to_string());
    let log=fs::read_to_string(&log).unwrap();
    assert!(log.contains("curl"),"{log}");
    assert!(log.contains("wget https://github.com/dodorz/aliasc/releases/latest/download/aliasc-x86_64-unknown-linux-musl"),"{log}");
}

#[test]
fn first_available_same_named_candidate_is_case_insensitive() {
    let d=tempdir().unwrap(); let source=d.path().join("alias");
    fs::write(&source,"[Common]\nPiWeb=FirstAvailable(piweb, fallback)\n").unwrap();
    let model=compile_model(&options(source,Platform::Linux)).unwrap();
    let definition=&model.definitions[0];
    let Template::FirstAvailable(candidates)=&definition.template else { panic!("expected FirstAvailable") };
    assert!(candidates[0].bypass_shell_function);
}
#[test]
fn local_binary_version_uses_the_package_version_fallback() {
    let output=std::process::Command::new(env!("CARGO_BIN_EXE_aliasc"))
        .arg("--version")
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(),format!("aliasc {}",env!("CARGO_PKG_VERSION")));
}
#[test]
fn same_named_command_substitution_is_bypassed_at_both_levels() {
    let d=tempdir().unwrap(); let source=d.path().join("alias");
    fs::write(&source,"[Common]\nfoo=foo \"$(foo --list)\"\n").unwrap();
    let model=compile_model(&options(source,Platform::Linux)).unwrap(); let generated=backend::generate(&model.context,&model.definitions).unwrap();
    assert!(generated.primary.contains("foo() {\n  command 'foo' \"$(command 'foo' '--list' \"$@\")\" \"$@\""));
}

#[test]
fn recursive_same_named_commands_are_marked_in_commands_pipelines_and_redirections() {
    let d=tempdir().unwrap(); let source=d.path().join("alias");
    fs::write(&source,"[Common]\nfoo=foo --flag\nnested=nested \"$(nested --list)\"\ndeep=printf \"$(deep $(deep --list))\"\npiped=printf value | piped --tail\nredirect=cat < \"$(redirect --input)\" > \"$(redirect --output)\"\n").unwrap();
    let model=compile_model(&options(source,Platform::Linux)).unwrap();
    let foo=model.definitions.iter().find(|definition|definition.name=="foo").unwrap();
    let Template::Command(command)=&foo.template else { panic!("expected command template") };
    assert!(command.bypass_shell_function);
    assert!(command.pipeline.commands[0].bypass_shell_function);

    let nested=model.definitions.iter().find(|definition|definition.name=="nested").unwrap();
    let Template::Command(command)=&nested.template else { panic!("expected command template") };
    assert!(command.pipeline.commands[0].bypass_shell_function);
    let ArgumentSegment::CommandSubstitution(inner)=&command.pipeline.commands[0].arguments[1].segments[0] else { panic!("expected command substitution") };
    assert!(inner.pipeline.commands[0].bypass_shell_function);

    let deep=model.definitions.iter().find(|definition|definition.name=="deep").unwrap();
    let Template::Command(command)=&deep.template else { panic!("expected command template") };
    let ArgumentSegment::CommandSubstitution(inner)=&command.pipeline.commands[0].arguments[1].segments[0] else { panic!("expected command substitution") };
    assert!(inner.pipeline.commands[0].bypass_shell_function);
    let ArgumentSegment::CommandSubstitution(nested_inner)=&inner.pipeline.commands[0].arguments[1].segments[0] else { panic!("expected nested command substitution") };
    assert!(nested_inner.pipeline.commands[0].bypass_shell_function);

    let piped=model.definitions.iter().find(|definition|definition.name=="piped").unwrap();
    let Template::Command(command)=&piped.template else { panic!("expected command template") };
    assert!(!command.pipeline.commands[0].bypass_shell_function);
    assert!(command.pipeline.commands[1].bypass_shell_function);

    let redirect=model.definitions.iter().find(|definition|definition.name=="redirect").unwrap();
    let Template::Command(command)=&redirect.template else { panic!("expected command template") };
    let ArgumentSegment::CommandSubstitution(input)=redirect_command_input(command) else { panic!("expected input substitution") };
    assert!(input.pipeline.commands[0].bypass_shell_function);
    let ArgumentSegment::CommandSubstitution(output)=redirect_command_output(command) else { panic!("expected output substitution") };
    assert!(output.pipeline.commands[0].bypass_shell_function);
}

fn redirect_command_input(command:&aliasc::dsl::CommandTemplate)->&aliasc::dsl::ArgumentSegment {
    &command.pipeline.commands[0].input.as_ref().unwrap().segments[0]
}

fn redirect_command_output(command:&aliasc::dsl::CommandTemplate)->&aliasc::dsl::ArgumentSegment {
    &command.pipeline.commands[0].output[0].0.segments[0]
}

#[test]
fn recursive_same_named_commands_render_external_calls() {
    let d=tempdir().unwrap(); let source=d.path().join("alias");
    fs::write(&source,"[Common]\nfoo=foo --flag\nnested=nested \"$(nested --list)\"\npiped=printf value | piped --tail\n").unwrap();
    let model=compile_model(&options(source,Platform::Linux)).unwrap(); let generated=backend::generate(&model.context,&model.definitions).unwrap();
    assert!(generated.primary.contains("foo() {\n  command 'foo' '--flag' \"$@\""));
    assert!(generated.primary.contains("nested() {\n  command 'nested' \"$(command 'nested' '--list' \"$@\")\" \"$@\""));
    assert!(generated.primary.contains("'printf' 'value' | command 'piped' '--tail' \"$@\""));
}

#[cfg(unix)]
#[test]
fn zsh_executes_nested_same_named_commands_without_recursion() {
    use std::{os::unix::fs::PermissionsExt, process::Command};
    if Command::new("zsh").arg("--version").output().is_err() { return; }
    let d=tempdir().unwrap(); let root=d.path(); let source=root.join("alias"); let output=root.join("aliases.zsh");
    fs::write(root.join("aichat"),"#!/bin/sh\nif [ \"$1\" = \"--list-models\" ]; then printf 'model\\n'; else printf 'outer %s\\n' \"$*\"; fi\n").unwrap();
    fs::write(root.join("fzf"),"#!/bin/sh\ncat\n").unwrap();
    fs::set_permissions(root.join("aichat"),fs::Permissions::from_mode(0o755)).unwrap();
    fs::set_permissions(root.join("fzf"),fs::Permissions::from_mode(0o755)).unwrap();
    fs::write(&source,"[Common]\naichat=aichat -m \"$(aichat --list-models | fzf)\"\n").unwrap();
    let mut context=options(source,Platform::Linux); context.context.shell=Shell::Zsh;
    let model=compile_model(&context).unwrap(); let generated=backend::generate(&model.context,&model.definitions).unwrap(); fs::write(&output,&generated.primary).unwrap();
    let path=std::env::var("PATH").unwrap_or_default();
    let result=Command::new("zsh").arg("-f").arg("-c").arg("source \"$1\"; aichat").arg("zsh").arg(&output).env("PATH",format!("{}:{}",root.display(),path)).output().unwrap();
    assert!(result.status.success(),"{}",String::from_utf8_lossy(&result.stderr));
    assert_eq!(String::from_utf8_lossy(&result.stdout),"outer -m model\n");
    assert!(!String::from_utf8_lossy(&result.stderr).contains("maximum nested function level reached"));
}

/// `command XXX` is the documented POSIX bypass: it skips shell functions, so it reaches the
/// external command even though the generated artifact defines `foo` as a function.
/// `\xxx` is deliberately NOT a bypass there and is pinned below so that a future switch to real
/// aliases fails loudly instead of silently changing what users get.
#[cfg(unix)]
#[test]
fn command_builtin_bypasses_generated_alias_body_on_posix_bash_and_zsh() {
    use std::{os::unix::fs::PermissionsExt, process::Command};
    let d=tempdir().unwrap(); let root=d.path(); let source=root.join("alias");
    fs::write(root.join("foo"),"#!/bin/sh\nprintf '%s\\n' external-foo\n").unwrap();
    fs::set_permissions(root.join("foo"),fs::Permissions::from_mode(0o755)).unwrap();
    fs::write(&source,"[Common]\nfoo=printf '%s\\n' aliasc-foo\n").unwrap();
    let path=format!("{}:{}",root.display(),std::env::var("PATH").unwrap_or_default());
    for (shell,binary,zsh) in [(Shell::Posix,"dash",false),(Shell::Bash,"bash",false),(Shell::Zsh,"zsh",true)] {
        if Command::new(binary).arg("--version").output().is_err() { continue; }
        let mut options=options(source.clone(),Platform::Linux); options.context.shell=shell;
        let model=compile_model(&options).unwrap();
        let generated=backend::generate(&model.context,&model.definitions).unwrap();
        let output=root.join(format!("aliases-{binary}.sh")); fs::write(&output,&generated.primary).unwrap();
        let mut command=Command::new(binary);
        if zsh { command.arg("-f"); }
        let result=command.arg("-c").arg(". \"$1\"; foo; command foo; \\foo").arg("test").arg(&output).env("PATH",&path).output().unwrap();
        assert!(result.status.success(),"{binary}: {}",String::from_utf8_lossy(&result.stderr));
        assert_eq!(String::from_utf8_lossy(&result.stdout),"aliasc-foo\nexternal-foo\naliasc-foo\n","{binary}");
    }
}

#[cfg(unix)]
#[test]
fn command_builtin_bypasses_generated_alias_body_on_fish() {
    use std::{os::unix::fs::PermissionsExt, process::Command};
    if Command::new("fish").arg("--version").output().is_err() { return; }
    let d=tempdir().unwrap(); let root=d.path(); let source=root.join("alias");
    fs::write(root.join("foo"),"#!/bin/sh\nprintf '%s\\n' external-foo\n").unwrap();
    fs::set_permissions(root.join("foo"),fs::Permissions::from_mode(0o755)).unwrap();
    fs::write(&source,"[Common]\nfoo=printf '%s\\n' aliasc-foo\n").unwrap();
    let mut options=options(source,Platform::Linux); options.context.shell=Shell::Fish;
    let model=compile_model(&options).unwrap();
    let generated=backend::generate(&model.context,&model.definitions).unwrap();
    let output=root.join("aliases.fish"); fs::write(&output,&generated.primary).unwrap();
    let path=format!("{}:{}",root.display(),std::env::var("PATH").unwrap_or_default());
    // Embed the path instead of passing it through $argv: fish 4 numbers the
    // extra arguments from 1, so `$argv[1]` is not portable across versions.
    let script=format!("source '{}'; foo; command foo",output.display().to_string().replace('\'',"\\'"));
    let result=Command::new("fish").arg("-c").arg(&script).env("PATH",path).output().unwrap();
    assert!(result.status.success(),"{}",String::from_utf8_lossy(&result.stderr));
    assert_eq!(String::from_utf8_lossy(&result.stdout),"aliasc-foo\nexternal-foo\n");
}

/// `raw XXX` is the uniform escape hatch: it must reach the external command instead of the
/// generated alias body on every supported shell.
#[test]
fn raw_escape_hatch_is_emitted_for_all_shells() {
    let d=tempdir().unwrap(); let source=d.path().join("alias");
    fs::write(&source,"[Common]\nfoo=printf foo\n").unwrap();
    for (shell,platform) in [(Shell::Posix,Platform::Linux),(Shell::Bash,Platform::Linux),(Shell::Zsh,Platform::Linux),(Shell::Fish,Platform::Linux),(Shell::Nu,Platform::Linux),(Shell::Powershell,Platform::Windows),(Shell::Pwsh,Platform::Windows),(Shell::Cmd,Platform::Windows)] {
        let mut o=options(source.clone(),platform); o.context.shell=shell;
        let model=compile_model(&o).unwrap(); let generated=backend::generate(&model.context,&model.definitions).unwrap();
        let text=generated.all_text();
        match shell {
            Shell::Posix|Shell::Bash|Shell::Zsh => assert!(text.contains("raw() {\n  command \"$@\"\n}"),"{shell:?} missing raw escape hatch"),
            Shell::Fish => assert!(text.contains("function raw\n    command $argv\nend"),"{shell:?} missing raw escape hatch"),
            Shell::Nu => assert!(text.contains("def --wrapped raw [...alias_args] {\n  run-external ...$alias_args\n}"),"{shell:?} missing raw escape hatch"),
            Shell::Powershell|Shell::Pwsh => assert!(text.contains("function raw {")&&text.contains("-CommandType Application"),"{shell:?} missing raw escape hatch"),
            Shell::Cmd => {
                assert!(text.contains("raw=call \"%~dp0aliasc-runtime.cmd\" raw $*"),"{shell:?} missing raw macro");
                assert!(text.contains(":raw\nshift /1\n"),"{shell:?} missing raw runtime label");
                assert!(text.contains("call :__aliasc_find_external \"%~1\" __aliasc_raw_exec"),"{shell:?} missing raw external lookup");
            }
        }
    }
}

#[cfg(unix)]
#[test]
fn raw_escape_hatch_bypasses_generated_alias_body_on_posix() {
    use std::{os::unix::fs::PermissionsExt, process::Command};
    let d=tempdir().unwrap(); let root=d.path(); let source=root.join("alias");
    fs::write(root.join("foo"),"#!/bin/sh\nprintf 'external-foo %s\\n' \"$*\"\n").unwrap();
    fs::set_permissions(root.join("foo"),fs::Permissions::from_mode(0o755)).unwrap();
    fs::write(&source,"[Common]\nfoo=printf '%s\\n' aliasc-foo\n").unwrap();
    let path=format!("{}:{}",root.display(),std::env::var("PATH").unwrap_or_default());
    for (shell,binary,zsh) in [(Shell::Posix,"dash",false),(Shell::Bash,"bash",false),(Shell::Zsh,"zsh",true)] {
        if Command::new(binary).arg("--version").output().is_err() { continue; }
        let mut options=options(source.clone(),Platform::Linux); options.context.shell=shell;
        let model=compile_model(&options).unwrap();
        let generated=backend::generate(&model.context,&model.definitions).unwrap();
        let output=root.join(format!("raw-{binary}.sh")); fs::write(&output,&generated.primary).unwrap();
        let mut command=Command::new(binary);
        if zsh { command.arg("-f"); }
        let result=command.arg("-c").arg(". \"$1\"; foo; raw foo arg1 arg2").arg("test").arg(&output).env("PATH",&path).output().unwrap();
        assert!(result.status.success(),"{binary}: {}",String::from_utf8_lossy(&result.stderr));
        assert_eq!(String::from_utf8_lossy(&result.stdout),"aliasc-foo\nexternal-foo arg1 arg2\n","{binary}");
    }
}

#[cfg(unix)]
#[test]
fn raw_escape_hatch_bypasses_generated_alias_body_on_fish() {
    use std::{os::unix::fs::PermissionsExt, process::Command};
    if Command::new("fish").arg("--version").output().is_err() { return; }
    let d=tempdir().unwrap(); let root=d.path(); let source=root.join("alias");
    fs::write(root.join("foo"),"#!/bin/sh\nprintf 'external-foo %s\\n' \"$*\"\n").unwrap();
    fs::set_permissions(root.join("foo"),fs::Permissions::from_mode(0o755)).unwrap();
    fs::write(&source,"[Common]\nfoo=printf '%s\\n' aliasc-foo\n").unwrap();
    let mut options=options(source,Platform::Linux); options.context.shell=Shell::Fish;
    let model=compile_model(&options).unwrap();
    let generated=backend::generate(&model.context,&model.definitions).unwrap();
    let output=root.join("aliases.fish"); fs::write(&output,&generated.primary).unwrap();
    let path=format!("{}:{}",root.display(),std::env::var("PATH").unwrap_or_default());
    let script=format!("source '{}'; foo; raw foo arg1 arg2",output.display().to_string().replace('\'',"\\'"));
    let result=Command::new("fish").arg("-c").arg(&script).env("PATH",path).output().unwrap();
    assert!(result.status.success(),"{}",String::from_utf8_lossy(&result.stderr));
    assert_eq!(String::from_utf8_lossy(&result.stdout),"aliasc-foo\nexternal-foo arg1 arg2\n");
}

/// PowerShell has no backslash escape, so the documented bypass there is naming the executable
/// explicitly (`hello.bat` on this fixture), which no longer matches the generated function.
#[cfg(windows)]
#[test]
fn exe_suffix_bypasses_generated_alias_body_on_powershell() {
    use std::process::Command;
    if Command::new("pwsh").arg("--version").output().is_err() { return; }
    let d=tempdir().unwrap(); let root=d.path(); let source=root.join("alias");
    fs::write(root.join("foo.bat"),"@echo off\r\necho external-foo\r\n").unwrap();
    fs::write(&source,"[Common]\nfoo=Write-Output aliasc-foo\n").unwrap();
    let mut options=options(source,Platform::Windows); options.context.shell=Shell::Pwsh;
    let model=compile_model(&options).unwrap();
    let generated=backend::generate(&model.context,&model.definitions).unwrap();
    let output=root.join("aliases.ps1"); fs::write(&output,&generated.primary).unwrap();
    let path=format!("{};{}",root.display(),std::env::var("PATH").unwrap_or_default());
    let script=format!(". '{}'; foo; foo.bat",output.display());
    let result=Command::new("pwsh").arg("-NoProfile").arg("-Command").arg(script).env("PATH",path).output().unwrap();
    assert!(result.status.success(),"{}",String::from_utf8_lossy(&result.stderr));
    // PowerShell writes CRLF on Windows; compare line content, not line endings.
    let stdout=String::from_utf8_lossy(&result.stdout).replace("\r\n","\n");
    assert_eq!(stdout,"aliasc-foo\nexternal-foo\n");
}

#[test]
fn resolver_expands_relative_duplicate_includes_and_local_override() {
    let d=tempdir().unwrap(); let root=d.path();
    fs::write(root.join("child"), "[Common]\nfrom_child=printf child\n").unwrap();
    fs::write(root.join("alias"), "include \"child\"\ninclude \"child\"\n[Common]\nvalue=printf main\n").unwrap();
    fs::write(root.join("alias.local"), "value=printf local\n").unwrap();
    let result=compile_model(&options(root.join("alias"),Platform::Linux)).unwrap();
    assert_eq!(result.includes.len(),2);
    assert_eq!(result.definitions.iter().map(|x|x.name.as_str()).collect::<Vec<_>>(),vec!["from_child","value"]);
    let generated=backend::generate(&result.context,&result.definitions).unwrap();
    assert!(generated.primary.contains("'local'"));
}

#[test]
fn sections_are_selected_by_platform_not_shell() {
    let d=tempdir().unwrap(); let source=d.path().join("alias");
    fs::write(&source,"[Common]\nvalue=printf common\n[UNIX]\nvalue=printf unix\n[Windows]\nvalue=dir /w\nnative=SetEnv(TEST_VALUE=one)\n[Bash]\nignored=printf no\n").unwrap();
    let linux=compile_model(&options(source.clone(),Platform::Linux)).unwrap();
    assert_eq!(linux.definitions.len(),1);
    let windows=compile_model(&options(source,Platform::Windows)).unwrap();
    assert!(windows.definitions.iter().any(|d|d.name == "value" && d.legacy));
    assert!(windows.definitions.iter().any(|d|d.name == "native" && !d.legacy));
    assert!(windows.diagnostics.iter().any(|x|x.message.contains("shell section")));
}

#[test]
fn portable_parser_rejects_unsafe_syntax_and_bad_all_arguments() {
    let span=SourceSpan{file:PathBuf::from("fixture"),line:1,column:1};
    assert!(parse_template("Shell:cmd[echo hi]",&span,&[]).is_err());
    assert!(parse_template("echo \"@*\"",&span,&[]).is_err());
    assert!(parse_template("A=one echo",&span,&[]).is_err());
    assert!(parse_template("echo $HOME",&span,&[]).is_err());
    let parsed=parse_template("\\foo",&span,&[]).unwrap();
    let Template::Command(command)=parsed else { panic!("expected command template") };
    assert!(command.pipeline.commands[0].bypass_shell_function);
    assert!(matches!(&command.pipeline.commands[0].arguments[0].segments[..], [aliasc::dsl::ArgumentSegment::Literal(value)] if value=="foo"));
}

#[test]
fn scoped_package_versions_are_not_split_at_at_signs() {
    let span=SourceSpan{file:PathBuf::from("fixture"),line:1,column:1};
    let parsed=parse_template("pnpm dlx @openai/codex@latest --flag", &span, &[]).unwrap();
    let Template::Command(command)=parsed else { panic!("expected command template") };
    let arguments=&command.pipeline.commands[0].arguments;
    assert_eq!(arguments.len(),4);
    assert!(matches!(&arguments[2].segments[..],[ArgumentSegment::Literal(value)] if value=="@openai/codex@latest"));

    let d=tempdir().unwrap(); let source=d.path().join("alias");
    fs::write(&source,"[Common]\nCodex=FirstAvailable(codex, pnpm dlx @openai/codex@latest --flag)\n").unwrap();
    let mut o=options(source,Platform::Windows); o.context.shell=Shell::Cmd;
    let model=compile_model(&o).unwrap(); let generated=backend::generate(&model.context,&model.definitions).unwrap();
    let runtime=generated.runtime().unwrap();
    assert!(runtime.contains("\"@openai/codex@latest\""));
    assert!(!runtime.contains("\"@openai/codex\"\"@latest\""));
}

#[test]
fn double_quoted_windows_paths_keep_backslashes() {
    let span=SourceSpan{file:PathBuf::from("fixture"),line:1,column:1};
    let parsed=parse_template("edt \"%USERPROFILE%\\Tools\\Script\\manisync.cfg\"", &span, &[]).unwrap();
    let Template::Command(command)=parsed else { panic!("expected command template") };
    let arguments=&command.pipeline.commands[0].arguments;
    assert!(matches!(&arguments[1].segments[..],[ArgumentSegment::Literal(value)] if value=="%USERPROFILE%\\Tools\\Script\\manisync.cfg"));
}

#[test]
fn missing_include_is_warning_and_cycle_is_error() {
    let d=tempdir().unwrap(); let source=d.path().join("alias");
    fs::write(&source,"include \"missing\"\n[Common]\nok=printf ok\n").unwrap();
    let result=compile_model(&options(source.clone(),Platform::Linux)).unwrap();
    assert!(result.diagnostics.iter().any(|x|x.message.contains("does not exist")));
    fs::write(&source,"include \"other\"\n[Common]\nok=printf ok\n").unwrap();
    fs::write(d.path().join("other"),"include \"alias\"\n").unwrap();
    let result=compile_model(&options(source,Platform::Linux)).unwrap();
    assert!(result.diagnostics.iter().any(|x|x.message.contains("include cycle detected")));
}

#[test]
fn cmd_runtime_discards_the_macro_name_before_forwarding_arguments() {
    let d=tempdir().unwrap(); let source=d.path().join("alias");
    fs::write(&source,"[Common]\ncat=FirstAvailable(bat, cat)\n[Windows]\npkg=scoop\nrfg=rg @*\n").unwrap();
    let mut o=options(source,Platform::Windows); o.context.shell=Shell::Cmd;
    let model=compile_model(&o).unwrap(); let generated=backend::generate(&model.context,&model.definitions).unwrap();
    assert!(!generated.primary.starts_with("::"));
    let runtime=generated.runtime().unwrap();
    assert!(runtime.contains(":cat\nshift /1\n"));
    assert!(runtime.contains("call :__aliasc_find_external \"bat\" __aliasc_exec_cat"));
    assert!(runtime.contains("call \"%__aliasc_exec_cat%\" %1 %2 %3 %4 %5 %6 %7 %8 %9"));
    assert!(runtime.contains(":pkg\nshift /1\nscoop %1 %2 %3 %4 %5 %6 %7 %8 %9"));
    assert!(runtime.contains(":rfg\nshift /1\nrg %1 %2 %3 %4 %5 %6 %7 %8 %9"));
    assert!(!runtime.contains("\"bat\" %*"));
}

#[test]
fn cmd_runtime_renders_command_substitution_as_a_single_argument() {
    let d=tempdir().unwrap(); let source=d.path().join("alias");
    fs::write(&source,"[Common]\nchoose=outer $(inner first | filter second)\n").unwrap();
    let mut o=options(source,Platform::Windows); o.context.shell=Shell::Cmd;
    let model=compile_model(&o).unwrap(); let generated=backend::generate(&model.context,&model.definitions).unwrap();
    let runtime=generated.runtime().unwrap();
    assert!(runtime.contains("for /f \"delims=\" %%S in ('call \"inner\" \"first\" ^| call \"filter\" \"second\""));
    assert!(runtime.contains("call \"outer\" \"%__aliasc_sub_0%\""));
}

#[test]
fn powershell_omits_empty_forwarded_arguments() {
    let d=tempdir().unwrap(); let source=d.path().join("alias");
    fs::write(&source,"[Common]\nimplicit=echo hello\nexplicit=echo hello @*\n").unwrap();
    let mut o=options(source,Platform::Windows); o.context.shell=Shell::Powershell;
    let model=compile_model(&o).unwrap(); let generated=backend::generate(&model.context,&model.definitions).unwrap();
    assert!(generated.primary.contains("if ($AliasArgs.Count -gt 0) { & (__aliasc_path 'echo') (__aliasc_path 'hello') @AliasArgs } else { & (__aliasc_path 'echo') (__aliasc_path 'hello') }"));
}


#[test]
fn unix_backend_bypasses_same_named_first_available_command_only() {
    let d=tempdir().unwrap(); let source=d.path().join("alias");
    fs::write(&source,"[Common]\nls=FirstAvailable(ls, dir /w)\ndir=dir --color=auto\n").unwrap();
    let model=compile_model(&options(source,Platform::Linux)).unwrap();
    let generated=backend::generate(&model.context,&model.definitions).unwrap();
    assert!(generated.primary.contains("if __aliasc_is_external 'ls'; then __aliasc_first_ls=0"));
    assert!(generated.primary.contains("0) command 'ls' \"$@\""));
    assert!(generated.primary.contains("dir() {\n  command 'dir' '--color=auto' \"$@\""));
    assert!(!generated.primary.contains("dir() {\n  'dir' '--color=auto' \"$@\""));
}
#[test]
fn ordinary_aliases_and_first_available_candidates_keep_normal_rendering() {
    let d=tempdir().unwrap(); let source=d.path().join("alias");
    fs::write(&source,"[Common]\nplain=echo hello\nchooser=FirstAvailable(foo-helper, bar)\n").unwrap();
    let model=compile_model(&options(source,Platform::Linux)).unwrap(); let generated=backend::generate(&model.context,&model.definitions).unwrap();
    assert!(generated.primary.contains("plain() {\n  'echo' 'hello' \"$@\""));
    assert!(generated.primary.contains("if __aliasc_is_external 'foo-helper'; then __aliasc_first_chooser=0"));
    assert!(generated.primary.contains("0) 'foo-helper' \"$@\""));
    assert!(!generated.primary.contains("0) command 'foo-helper'"));
}

#[test]
fn first_available_marks_only_an_exact_same_named_command() {
    let d=tempdir().unwrap(); let source=d.path().join("alias");
    fs::write(&source,"[Common]\nfoo=FirstAvailable(foo, foo-helper, env MODE=1 foo, /path/to/foo, bar)\nother=FirstAvailable(foo, bar)\n").unwrap();
    let model=compile_model(&options(source,Platform::Linux)).unwrap();
    let foo=model.definitions.iter().find(|x|x.name=="foo").unwrap();
    let Template::FirstAvailable(candidates)=&foo.template else { panic!("expected FirstAvailable") };
    assert_eq!(candidates.iter().map(|x|x.bypass_shell_function).collect::<Vec<_>>(),vec![true,false,false,false,false]);
    let other=model.definitions.iter().find(|x|x.name=="other").unwrap();
    let Template::FirstAvailable(candidates)=&other.template else { panic!("expected FirstAvailable") };
    assert!(!candidates[0].bypass_shell_function);
}

#[test]
fn first_available_uses_native_external_invocation_for_each_shell() {
    let d=tempdir().unwrap(); let source=d.path().join("alias");
    fs::write(&source,"[Common]\nfoo=FirstAvailable(foo --flag, bar)\n").unwrap();
    for (shell,platform) in [(Shell::Posix,Platform::Linux),(Shell::Bash,Platform::Linux),(Shell::Zsh,Platform::Linux),(Shell::Fish,Platform::Linux),(Shell::Nu,Platform::Linux),(Shell::Powershell,Platform::Windows),(Shell::Pwsh,Platform::Windows),(Shell::Cmd,Platform::Windows)] {
        let mut o=options(source.clone(),platform); o.context.shell=shell;
        let model=compile_model(&o).unwrap(); let generated=backend::generate(&model.context,&model.definitions).unwrap();
        let text=generated.all_text();
        match shell {
            Shell::Posix|Shell::Bash|Shell::Zsh => { assert!(text.contains("if __aliasc_is_external 'foo'; then")); assert!(text.contains("command 'foo' '--flag' \"$@\"")); assert!(!text.contains("command 'bar'")); }
            Shell::Fish => { assert!(text.contains("if command -sq 'foo'")); assert!(text.contains("command 'foo' '--flag' $argv")); assert!(!text.contains("command 'bar'")); }
            Shell::Nu => { assert!(text.contains("which 'foo' | where type == external")); assert!(text.contains("^foo '--flag' ...$alias_args")); assert!(text.contains("def --env foo")); }
            Shell::Powershell|Shell::Pwsh => { assert!(text.contains("Get-Command (__aliasc_path 'foo') -CommandType Application")); assert!(text.contains("& ((Get-Command (__aliasc_path 'foo') -CommandType Application -ErrorAction Stop).Path)")); assert!(!text.contains("Get-Command (__aliasc_path 'bar') -CommandType Application -ErrorAction Stop")); }
            Shell::Cmd => { assert!(text.contains("call :__aliasc_find_external \"foo\" __aliasc_exec_foo")); assert!(text.contains("call \"%__aliasc_exec_foo%\" \"--flag\" %1 %2 %3 %4 %5 %6 %7 %8 %9")); }
        }
    }
}

#[test]
fn first_available_keeps_selection_cached_and_falls_back_when_same_named_command_is_missing() {
    let d=tempdir().unwrap(); let source=d.path().join("alias");
    fs::write(&source,"[Common]\nfoo=FirstAvailable(foo, bar)\n").unwrap();
    let model=compile_model(&options(source,Platform::Linux)).unwrap(); let generated=backend::generate(&model.context,&model.definitions).unwrap();
    assert!(generated.primary.contains("if [ \"${__aliasc_first_foo+x}\" != x ] || [ \"${__aliasc_first_foo-}\" = none ]; then"));
    assert!(generated.primary.contains("elif __aliasc_is_external 'bar'; then __aliasc_first_foo=1"));
    assert!(generated.primary.contains("0) command 'foo' \"$@\""));
    assert!(generated.primary.contains("1) 'bar' \"$@\""));
    assert!(!generated.primary.contains("0) 'foo' \"$@\""));
}

#[cfg(unix)]
#[test]
fn posix_first_available_executes_external_same_named_command_without_recursion() {
    use std::{os::unix::fs::PermissionsExt, process::Command};
    let d=tempdir().unwrap(); let root=d.path(); let source=root.join("alias"); let output=root.join("aliases.sh");
    fs::write(root.join("foo"),"#!/bin/sh\nprintf 'external foo %s\\n' \"$1\"\n").unwrap();
    fs::set_permissions(root.join("foo"),fs::Permissions::from_mode(0o755)).unwrap();
    fs::write(&source,"[Common]\nfoo=FirstAvailable(foo, bar)\n").unwrap();
    let model=compile_model(&options(source,Platform::Linux)).unwrap(); let generated=backend::generate(&model.context,&model.definitions).unwrap(); fs::write(&output,&generated.primary).unwrap();
    let old_path=std::env::var("PATH").unwrap_or_default(); let result=Command::new("bash").arg("-c").arg(". \"$1\"; foo --flag").arg("bash").arg(&output).env("PATH",format!("{}:{}",root.display(),old_path)).output().unwrap();
    assert!(result.status.success(),"{}",String::from_utf8_lossy(&result.stderr));
    assert_eq!(String::from_utf8_lossy(&result.stdout),"external foo --flag\n");
    fs::remove_file(root.join("foo")).unwrap();
    fs::write(root.join("bar"),"#!/bin/sh\nprintf 'fallback bar %s\\n' \"$1\"\n").unwrap();
    fs::set_permissions(root.join("bar"),fs::Permissions::from_mode(0o755)).unwrap();
    let result=Command::new("bash").arg("-c").arg(". \"$1\"; foo --flag").arg("bash").arg(&output).env("PATH",format!("{}:{}",root.display(),old_path)).output().unwrap();
    assert!(result.status.success(),"{}",String::from_utf8_lossy(&result.stderr));
    assert_eq!(String::from_utf8_lossy(&result.stdout),"fallback bar --flag\n");
}
#[cfg(unix)]
#[test]
fn posix_ordinary_same_named_command_does_not_recurse() {
    use std::{os::unix::fs::PermissionsExt, process::Command};
    let d=tempdir().unwrap(); let root=d.path(); let source=root.join("alias"); let output=root.join("aliases.sh");
    fs::write(root.join("dir"),"#!/bin/sh\nprintf 'external dir %s\\n' \"$1\"\n").unwrap();
    fs::set_permissions(root.join("dir"),fs::Permissions::from_mode(0o755)).unwrap();
    fs::write(&source,"[Common]\ndir=dir --color=auto\n").unwrap();
    let model=compile_model(&options(source,Platform::Linux)).unwrap(); let generated=backend::generate(&model.context,&model.definitions).unwrap(); fs::write(&output,&generated.primary).unwrap();
    let old_path=std::env::var("PATH").unwrap_or_default(); let result=Command::new("bash").arg("-c").arg(". \"$1\"; dir --flag").arg("bash").arg(&output).env("PATH",format!("{}:{}",root.display(),old_path)).output().unwrap();
    assert!(result.status.success(),"{}",String::from_utf8_lossy(&result.stderr));
    assert_eq!(String::from_utf8_lossy(&result.stdout),"external dir --color=auto\n");
}

#[test]
fn cmd_outputs_use_crlf_line_endings() {
    let d=tempdir().unwrap(); let source=d.path().join("alias");
    fs::write(&source,"[Common]\nls=FirstAvailable(lsd, ls)\n").unwrap();
    let mut o=options(source.clone(),Platform::Windows); o.context.shell=Shell::Cmd;
    let output=d.path().join("alias.doskey");
    let model=compile_model(&o).unwrap(); let generated=backend::generate(&model.context,&model.definitions).unwrap();
    manifest::write_outputs(&output,&model,generated).unwrap();
    let runtime=fs::read(d.path().join("aliasc-runtime.cmd")).unwrap();
    assert!(runtime.windows(2).any(|w|w==b"\r\n"));
    assert!(!runtime.iter().enumerate().any(|(i,&b)|b==b'\n'&&(i==0||runtime[i-1]!=b'\r')));
    let primary=fs::read(&output).unwrap();
    assert!(!primary.iter().enumerate().any(|(i,&b)|b==b'\n'&&(i==0||primary[i-1]!=b'\r')));

    let mut p=options(source,Platform::Linux); p.context.shell=Shell::Posix;
    let pout=d.path().join("aliases.sh");
    let pmodel=compile_model(&p).unwrap(); let pgenerated=backend::generate(&pmodel.context,&pmodel.definitions).unwrap();
    manifest::write_outputs(&pout,&pmodel,pgenerated).unwrap();
    let ptext=fs::read(&pout).unwrap();
    assert!(ptext.contains(&b'\n'));
    assert!(!ptext.windows(2).any(|w|w==b"\r\n"));
}

#[test]
fn shortcut_map_expands_path_verbs_and_generic_aliases() {
    let d=tempdir().unwrap(); let source=d.path().join("alias"); let shortcut=d.path().join("ShortcutMap.yaml");
    fs::write(&source,"[Common]\nplain=printf plain\n").unwrap();
    fs::write(&shortcut,"Config:\n  Foo: /tmp/foo\nHistory:\n  Bash: /tmp/history\nLog:\n  App: /tmp/app.log\naliases:\n  Custom: printf custom\n").unwrap();
    let shortcut_path=shortcut.clone();
    let mut o=options(source,Platform::Linux); o.shortcut_map=Some(shortcut);
    let model=compile_model(&o).unwrap();
    assert!(model.tracked_inputs.iter().any(|input|input.path==shortcut_path));
    let names=model.definitions.iter().map(|definition|definition.name.as_str()).collect::<Vec<_>>();
    assert!(names.contains(&"EditFooConfig"));
    assert!(names.contains(&"EditBashHistory"));
    assert!(names.contains(&"ViewAppLog"));
    assert!(names.contains(&"Custom"));
    let edit=model.definitions.iter().find(|definition|definition.name=="EditFooConfig").unwrap();
    assert_eq!(edit.body,"${EDITOR} \"/tmp/foo\"");
    let custom=model.definitions.iter().find(|definition|definition.name=="Custom").unwrap();
    assert_eq!(custom.body,"printf custom");
    assert!(model.diagnostics.is_empty());
}

#[test]
fn alias_source_overrides_shortcut_map_definitions() {
    let d=tempdir().unwrap(); let source=d.path().join("alias"); let shortcut=d.path().join("ShortcutMap.yaml");
    fs::write(&source,"[Common]\nEditFooConfig=printf override\n").unwrap();
    fs::write(&shortcut,"Config:\n  Foo: /tmp/foo\n").unwrap();
    let mut o=options(source,Platform::Linux); o.shortcut_map=Some(shortcut);
    let model=compile_model(&o).unwrap();
    let edit=model.definitions.iter().find(|definition|definition.name=="EditFooConfig").unwrap();
    assert_eq!(edit.body,"printf override");
}

#[test]
fn shortcut_map_reports_invalid_entries_and_unknown_sections() {
    let d=tempdir().unwrap(); let source=d.path().join("alias"); let shortcut=d.path().join("ShortcutMap.yaml");
    fs::write(&source,"[Common]\nplain=printf plain\n").unwrap();
    fs::write(&shortcut,"Config:\n  Foo: 42\nUnknown:\n  Bar: baz\n").unwrap();
    let mut o=options(source,Platform::Linux); o.shortcut_map=Some(shortcut);
    let model=compile_model(&o).unwrap();
    assert!(model.diagnostics.iter().any(|diagnostic|diagnostic.message.contains("ShortcutMap Config entries must be strings")));
    assert!(model.diagnostics.iter().any(|diagnostic|diagnostic.message.contains("unknown ShortcutMap section `Unknown`")));
}

#[test]
fn forward_compiles_ssh_config_hosts_and_tracks_dependencies() {
    let d=tempdir().unwrap(); let source=d.path().join("alias"); let shortcut=d.path().join("ShortcutMap.yaml"); let ssh=d.path().join("ssh_config"); let output=d.path().join("aliases.sh");
    fs::write(&source,"[Common]\nplain=printf plain\n").unwrap();
    fs::write(&shortcut,"Forward:\n  host:\n    blacklist_users: [git]\n  port:\n    Syncthing: 8384\n").unwrap();
    fs::write(&ssh,"Host *\nHost mac\nHost ecs\nHost github.com\n    User git\n").unwrap();
    let result=std::process::Command::new(env!("CARGO_BIN_EXE_aliasc"))
        .args(["compile","--shell","posix","--platform","linux","--source"])
        .arg(&source)
        .arg("--shortcut-map").arg(&shortcut)
        .arg("--no-local")
        .arg("--output").arg(&output)
        .env("ALIASC_SSH_CONFIG",&ssh)
        .output()
        .unwrap();
    assert!(result.status.success(),"{}",String::from_utf8_lossy(&result.stderr));
    let generated=fs::read_to_string(&output).unwrap();
    assert!(generated.contains("ForwardMacSyncthing() {"));
    assert!(generated.contains("'ExitOnForwardFailure=yes' '-L' '8384:127.0.0.1:8384' 'mac'"));
    assert!(generated.contains("ForwardEcsSyncthing() {"));
    assert!(generated.contains("'ExitOnForwardFailure=yes' '-L' '8384:127.0.0.1:8384' 'ecs'"));
    assert!(!generated.contains("ForwardGithubComSyncthing"));
    let manifest=fs::read_to_string(format!("{}.manifest.json",output.display())).unwrap();
    let manifest: serde_json::Value=serde_json::from_str(&manifest).unwrap();
    // The tracked input stores the canonical path, which carries a Windows
    // verbatim prefix and resolves symlinks, so compare canonical forms.
    let expected=fs::canonicalize(&ssh).unwrap_or_else(|_|ssh.clone());
    let tracked=manifest["inputs"].as_array().expect("manifest inputs");
    assert!(tracked.iter().any(|input|input["path"].as_str().and_then(|path|fs::canonicalize(path).ok()).is_some_and(|path|path==expected)),"{}",manifest);
}

#[test]
fn forward_host_filters_and_port_section_drive_generated_aliases() {
    let d=tempdir().unwrap(); let source=d.path().join("alias"); let shortcut=d.path().join("ShortcutMap.yaml"); let ssh=d.path().join("ssh_config"); let output=d.path().join("aliases.sh");
    fs::write(&source,"[Common]\nplain=printf plain\n").unwrap();
    fs::write(&shortcut,"Forward:\n  host:\n    whitelist: [mac, ecs]\n    blacklist: [\"e*\"]\n  port:\n    Syncthing:\n      port: 8384\n      local_port: 18384\n    VNC: 5900\n").unwrap();
    fs::write(&ssh,"Host *\nHost mac\nHost ecs\nHost github.com\n").unwrap();
    let result=std::process::Command::new(env!("CARGO_BIN_EXE_aliasc"))
        .args(["compile","--shell","posix","--platform","linux","--source"])
        .arg(&source)
        .arg("--shortcut-map").arg(&shortcut)
        .arg("--no-local")
        .arg("--output").arg(&output)
        .env("ALIASC_SSH_CONFIG",&ssh)
        .output()
        .unwrap();
    assert!(result.status.success(),"{}",String::from_utf8_lossy(&result.stderr));
    let generated=fs::read_to_string(&output).unwrap();
    // whitelist selects mac and ecs, then blacklist drops ecs.
    assert!(generated.contains("ForwardMacSyncthing() {"));
    assert!(generated.contains("'18384:127.0.0.1:8384' 'mac'"));
    assert!(generated.contains("ForwardMacVNC() {"));
    assert!(generated.contains("'5900:127.0.0.1:5900' 'mac'"));
    assert!(!generated.contains("ForwardEcsSyncthing"));
    assert!(!generated.contains("ForwardGithubComSyncthing"));
}

#[test]
fn manifest_tracks_missing_optional_inputs_and_all_outputs() {
    let d=tempdir().unwrap(); let source=d.path().join("alias"); let output=d.path().join("aliases.mac");
    fs::write(&source,"[Common]\nx=printf x\n").unwrap();
    let mut o=options(source,Platform::Windows);o.context.shell=Shell::Cmd;o.shortcut_map=Some(d.path().join("ShortcutMap.yaml"));
    let model=compile_model(&o).unwrap(); let generated=backend::generate(&model.context,&model.definitions).unwrap();
    manifest::write_outputs(&output,&model,generated).unwrap();
    let text=fs::read_to_string(format!("{}.manifest.json",output.display())).unwrap();
    assert!(text.contains("ShortcutMap.yaml"));
    assert!(text.contains("aliasc-runtime.cmd"));
    assert!(output.exists());
}

fn first_argument_literal(command:&aliasc::dsl::CommandTemplate)->String{match &command.pipeline.commands[0].arguments[0].segments[..]{[ArgumentSegment::Literal(value)]=>value.clone(),_=>panic!("expected literal first argument")}}

#[test]
fn multiline_first_available_matches_single_line_form() {
    let d=tempdir().unwrap(); let source=d.path().join("alias");
    fs::write(&source,"[Common]\ncat=FirstAvailable(\n  batcat\n  bat\n  ccat\n  cat\n)\n").unwrap();
    let model=compile_model(&options(source.clone(),Platform::Linux)).unwrap();
    let definition=model.definitions.iter().find(|d|d.name=="cat").unwrap();
    let Template::FirstAvailable(candidates)=&definition.template else { panic!("expected FirstAvailable") };
    assert_eq!(candidates.iter().map(first_argument_literal).collect::<Vec<_>>(),vec!["batcat","bat","ccat","cat"]);
    let multiline=backend::generate(&model.context,&model.definitions).unwrap().primary;
    assert!(multiline.contains("definition: FirstAvailable(batcat, bat, ccat, cat)"));
    fs::write(&source,"[Common]\ncat=FirstAvailable(batcat, bat, ccat, cat)\n").unwrap();
    let single=compile_model(&options(source,Platform::Linux)).unwrap();
    let single_definition=single.definitions.iter().find(|d|d.name=="cat").unwrap();
    assert_eq!(format!("{:?}",definition.template),format!("{:?}",single_definition.template));
}

#[test]
fn output_redirections_render_fd_and_stream_duplication() {
    let d=tempdir().unwrap(); let source=d.path().join("alias");
    fs::write(&source,"[Common]\nboth=build > out.log 2>&1\nerr=build 2>> err.log\n").unwrap();
    let model=compile_model(&options(source,Platform::Linux)).unwrap();
    let generated=backend::generate(&model.context,&model.definitions).unwrap();
    assert!(generated.primary.contains("> 'out.log' 2>&1"));
    assert!(generated.primary.contains("2>> 'err.log'"));
}

#[test]
fn question_mark_shorthand_is_first_available_and_literal_questions_survive() {
    let span=SourceSpan{file:PathBuf::from("fixture"),line:1,column:1};
    let short=parse_template("?(bat, cat)", &span, &[]).unwrap();
    let full=parse_template("FirstAvailable(bat, cat)", &span, &[]).unwrap();
    assert_eq!(format!("{short:?}"),format!("{full:?}"));
    let literal=parse_template("echo ?", &span, &[]).unwrap();
    let Template::Command(command)=literal else { panic!("expected command template") };
    assert!(matches!(&command.pipeline.commands[0].arguments[1].segments[..],[ArgumentSegment::Literal(value)] if value=="?"));

    let d=tempdir().unwrap(); let source=d.path().join("alias");
    fs::write(&source,"[Common]\ncat=?(batcat\nbat, ccat\n)\n").unwrap();
    let model=compile_model(&options(source,Platform::Linux)).unwrap();
    let definition=model.definitions.iter().find(|d|d.name=="cat").unwrap();
    let Template::FirstAvailable(candidates)=&definition.template else { panic!("expected FirstAvailable") };
    assert_eq!(candidates.iter().map(first_argument_literal).collect::<Vec<_>>(),vec!["batcat","bat","ccat"]);
}

#[test]
fn windows_section_withenv_is_portable_and_cmd_runtime_sets_variables() {
    let d=tempdir().unwrap(); let source=d.path().join("alias");
    fs::write(&source,"[Windows]\nlangcli=WithEnv(\nCLAUDE_CODE_GIT_BASH_PATH=C:\\bash.exe\nCLAUDE_CODE_USE_POWERSHELL_TOOL=1\n) pnpm dlx langcli-com\nforward=WithEnv(\nA=1\n)\n").unwrap();
    let mut o=options(source,Platform::Windows); o.context.shell=Shell::Cmd;
    let model=compile_model(&o).unwrap();
    let langcli=model.definitions.iter().find(|d|d.name=="langcli").unwrap();
    assert!(!langcli.legacy);
    let forward=model.definitions.iter().find(|d|d.name=="forward").unwrap();
    assert!(!forward.legacy);
    let generated=backend::generate(&model.context,&model.definitions).unwrap();
    let runtime=generated.runtime().unwrap();
    assert!(runtime.contains("setlocal\nset \"CLAUDE_CODE_GIT_BASH_PATH=C:\\bash.exe\"\nset \"CLAUDE_CODE_USE_POWERSHELL_TOOL=1\"\ncall \"pnpm\" \"dlx\" \"langcli-com\" %1 %2 %3 %4 %5 %6 %7 %8 %9\nendlocal"));
    assert!(runtime.contains("setlocal\nset \"A=1\"\n%1 %2 %3 %4 %5 %6 %7 %8 %9\nendlocal"));
}

#[test]
fn multiline_definitions_allow_comments_blank_lines_and_mixed_separators() {
    let d=tempdir().unwrap(); let source=d.path().join("alias");
    fs::write(&source,"[Common]\ncat=FirstAvailable(\n# prefer batcat\nbatcat\n\nbat, ccat\n)\nls=FirstAvailable(\nlsd\nls --color=auto\n)\n").unwrap();
    let model=compile_model(&options(source,Platform::Linux)).unwrap();
    let cat=model.definitions.iter().find(|d|d.name=="cat").unwrap();
    let Template::FirstAvailable(candidates)=&cat.template else { panic!("expected FirstAvailable") };
    assert_eq!(candidates.iter().map(first_argument_literal).collect::<Vec<_>>(),vec!["batcat","bat","ccat"]);
    let ls=model.definitions.iter().find(|d|d.name=="ls").unwrap();
    let Template::FirstAvailable(candidates)=&ls.template else { panic!("expected FirstAvailable") };
    assert_eq!(candidates.iter().map(first_argument_literal).collect::<Vec<_>>(),vec!["lsd","ls"]);
}

#[test]
fn inline_comments_are_stripped_from_definitions() {
    let d=tempdir().unwrap(); let source=d.path().join("alias");
    fs::write(&source,"[Common]\necho=echo hello # this is a comment\nprintf=printf '%s\\n' ok # trailing comment\n").unwrap();
    let model=compile_model(&options(source,Platform::Linux)).unwrap();
    let echo=model.definitions.iter().find(|d|d.name=="echo").unwrap();
    let Template::Command(cmd)=&echo.template else { panic!("expected command") };
    assert_eq!(cmd.pipeline.commands[0].arguments.len(),2);
    let generated=backend::generate(&model.context,&model.definitions).unwrap();
    assert!(generated.primary.contains("'echo' 'hello'"));
    assert!(!generated.primary.contains("comment"));
}

#[test]
fn inline_comments_inside_quoted_strings_are_preserved() {
    let d=tempdir().unwrap(); let source=d.path().join("alias");
    fs::write(&source,"[Common]\necho=echo \"hello # world\" # real comment\n").unwrap();
    let model=compile_model(&options(source,Platform::Linux)).unwrap();
    let echo=model.definitions.iter().find(|d|d.name=="echo").unwrap();
    let Template::Command(_cmd)=&echo.template else { panic!("expected command") };
    let generated=backend::generate(&model.context,&model.definitions).unwrap();
    assert!(generated.primary.contains("\"hello # world\""));
    assert!(!generated.primary.contains("real comment"));
}

#[test]
fn inline_comments_in_first_available_candidates() {
    let d=tempdir().unwrap(); let source=d.path().join("alias");
    fs::write(&source,"[Common]\ncat=FirstAvailable(bat # preferred, cat # fallback)\n").unwrap();
    let model=compile_model(&options(source,Platform::Linux)).unwrap();
    let cat=model.definitions.iter().find(|d|d.name=="cat").unwrap();
    let Template::FirstAvailable(candidates)=&cat.template else { panic!("expected FirstAvailable") };
    assert_eq!(candidates.iter().map(first_argument_literal).collect::<Vec<_>>(),vec!["bat","cat"]);
}

#[test]
fn multiline_setenv_unsetenv_and_withenv_parse() {
    let d=tempdir().unwrap(); let source=d.path().join("alias");
    fs::write(&source,"[Common]\nenv=SetEnv(\n  HELLO=\"one two\"\n  WORLD=temporary\n)\nclean=UnsetEnv(\n  HELLO\n  WORLD\n)\nrun=WithEnv(\n  HELLO=temporary\n) printf ${HELLO}\n").unwrap();
    let model=compile_model(&options(source,Platform::Linux)).unwrap();
    let env=model.definitions.iter().find(|d|d.name=="env").unwrap();
    let Template::SetEnv(vars)=&env.template else { panic!("expected SetEnv") };
    assert_eq!(vars,&vec![("HELLO".to_string(),"one two".to_string()),("WORLD".to_string(),"temporary".to_string())]);
    let clean=model.definitions.iter().find(|d|d.name=="clean").unwrap();
    let Template::UnsetEnv(names)=&clean.template else { panic!("expected UnsetEnv") };
    assert_eq!(names,&vec!["HELLO".to_string(),"WORLD".to_string()]);
    let run=model.definitions.iter().find(|d|d.name=="run").unwrap();
    let Template::WithEnv{vars,body}=&run.template else { panic!("expected WithEnv") };
    assert_eq!(vars,&vec![("HELLO".to_string(),"temporary".to_string())]);
    assert!(body.is_some());
}

#[test]
fn multiline_definitions_ignore_comments_on_the_opening_line() {
    let d=tempdir().unwrap(); let source=d.path().join("alias");
    fs::write(&source,"[Common]\ncat=FirstAvailable( # preferred first\nbatcat\nbat # also fine\n)\nrun=WithEnv( # temporary vars\nHELLO=world\n) printf ${HELLO}\n").unwrap();
    let model=compile_model(&options(source,Platform::Linux)).unwrap();
    assert!(model.diagnostics.is_empty(),"{:?}",model.diagnostics);
    let cat=model.definitions.iter().find(|d|d.name=="cat").unwrap();
    let Template::FirstAvailable(candidates)=&cat.template else { panic!("expected FirstAvailable") };
    assert_eq!(candidates.iter().map(first_argument_literal).collect::<Vec<_>>(),vec!["batcat","bat"]);
    let run=model.definitions.iter().find(|d|d.name=="run").unwrap();
    let Template::WithEnv{vars,body}=&run.template else { panic!("expected WithEnv") };
    assert_eq!(vars,&vec![("HELLO".to_string(),"world".to_string())]);
    assert!(body.is_some());
}

#[test]
fn unclosed_multiline_definition_is_an_error() {
    let d=tempdir().unwrap(); let source=d.path().join("alias");
    fs::write(&source,"[Common]\ncat=FirstAvailable(\nbat\n").unwrap();
    let result=compile_model(&options(source,Platform::Linux)).unwrap();
    assert!(result.diagnostics.iter().any(|x|x.message.contains("unclosed `(`")));
}

#[test]
fn cmd_alias_search_renders_multiline_definition_on_one_line() {
    let d=tempdir().unwrap(); let source=d.path().join("alias");
    fs::write(&source,"[Common]\ncat=FirstAvailable(\n  batcat\n  bat\n)\n").unwrap();
    let mut o=options(source,Platform::Windows); o.context.shell=Shell::Cmd;
    let model=compile_model(&o).unwrap(); let generated=backend::generate(&model.context,&model.definitions).unwrap();
    let runtime=generated.runtime().unwrap();
    assert!(runtime.contains("echo definition: FirstAvailable^(batcat, bat^)"));
    assert!(!runtime.contains("definition: FirstAvailable(\n"));
}

#[test]
fn cmd_alias_search_escapes_parens_and_ampersands_in_definition_text() {
    let d=tempdir().unwrap(); let source=d.path().join("alias");
    fs::write(&source,"[Common]\npi=FirstAvailable(pi, fallback)\nproxy=WithEnv(HTTPS_PROXY=localhost) antigravity-cli\npipe=a | b\n").unwrap();
    let mut o=options(source,Platform::Windows); o.context.shell=Shell::Cmd;
    let model=compile_model(&o).unwrap(); let generated=backend::generate(&model.context,&model.definitions).unwrap();
    let runtime=generated.runtime().unwrap();
    // Parentheses from FirstAvailable( ... ) must be caret-escaped so cmd.exe
    // does not treat them as if-block boundaries.
    assert!(runtime.contains("echo definition: FirstAvailable^(pi, fallback^)"));
    assert!(!runtime.contains("echo definition: FirstAvailable(pi, fallback)"));
    // Parentheses from WithEnv( ... ) must also be escaped.
    assert!(runtime.contains("echo definition: WithEnv^(HTTPS_PROXY=localhost^) antigravity-cli"));
    // Pipe characters must be escaped too.
    assert!(runtime.contains("echo definition: a ^| b"));
}

#[test]
fn cmd_alias_search_escapes_the_implicit_local_section() {
    let d=tempdir().unwrap(); let source=d.path().join("alias");
    fs::write(&source,"[Common]\nls=ls --color\n").unwrap();
    fs::write(d.path().join("alias.local"),"WispDecode=powershell -NoProfile -File x.ps1\n").unwrap();
    let mut o=options(source,Platform::Windows); o.context.shell=Shell::Cmd;
    let model=compile_model(&o).unwrap(); let generated=backend::generate(&model.context,&model.definitions).unwrap();
    let runtime=generated.runtime().unwrap();
    // `<local>` came from the fallback label for definitions in alias.local.
    // Left unescaped, cmd.exe treats `<local>` as an input redirection and
    // prints "The system cannot find the file specified." instead of the section.
    assert!(runtime.contains("echo section: [^<local^>]"));
    assert!(!runtime.contains("echo section: [<local>]"));
}

#[test]
fn backslash_command_prefix_bypasses_shell_function() {
    let d=tempdir().unwrap(); let source=d.path().join("alias");
    fs::write(&source,"[Common]\nrun=\\cat /etc/hostname\n").unwrap();
    let model=compile_model(&options(source,Platform::Linux)).unwrap();
    let run=model.definitions.iter().find(|d|d.name=="run").unwrap();
    let Template::Command(command)=&run.template else { panic!("expected command template") };
    assert!(command.bypass_shell_function);
    assert!(command.pipeline.commands[0].bypass_shell_function);
    let generated=backend::generate(&model.context,&model.definitions).unwrap();
    assert!(generated.primary.contains("command 'cat' '/etc/hostname' \"$@\""));
}

#[test]
fn backslash_command_in_first_available_candidate() {
    let d=tempdir().unwrap(); let source=d.path().join("alias");
    fs::write(&source,"[Common]\nview=FirstAvailable(\\less, less)\n").unwrap();
    let model=compile_model(&options(source,Platform::Linux)).unwrap();
    let view=model.definitions.iter().find(|d|d.name=="view").unwrap();
    let Template::FirstAvailable(candidates)=&view.template else { panic!("expected FirstAvailable") };
    assert!(candidates[0].bypass_shell_function);
    let generated=backend::generate(&model.context,&model.definitions).unwrap();
    assert!(generated.primary.contains("command 'less' \"$@\""));
}

#[test]
fn backslash_command_in_withenv() {
    let d=tempdir().unwrap(); let source=d.path().join("alias");
    fs::write(&source,"[Common]\nrun=WithEnv(MODE=prod) \\cat /etc/hostname\n").unwrap();
    let model=compile_model(&options(source,Platform::Linux)).unwrap();
    let generated=backend::generate(&model.context,&model.definitions).unwrap();
    assert!(generated.primary.contains("command 'cat' '/etc/hostname'"));
}

#[test]
fn error_in_one_definition_does_not_prevent_backslash_command() {
    let d=tempdir().unwrap(); let source=d.path().join("alias");
    fs::write(&source,"[Common]\nbad=echo $HOME\nok=\\cat /etc/hostname\n").unwrap();
    let model=compile_model(&options(source,Platform::Linux)).unwrap();
    assert!(model.diagnostics.iter().any(|x|x.severity==aliasc::Severity::Error));
    let ok=model.definitions.iter().find(|d|d.name=="ok").unwrap();
    let Template::Command(command)=&ok.template else { panic!("expected command template") };
    assert!(command.bypass_shell_function);
    let generated=backend::generate(&model.context,&model.definitions).unwrap();
    assert!(generated.primary.contains("command 'cat' '/etc/hostname' \"$@\""));
}

#[test]
fn backslash_command_renders_native_for_all_shells() {
    let d=tempdir().unwrap(); let source=d.path().join("alias");
    fs::write(&source,"[Common]\nrun=\\cat /etc/hostname\n").unwrap();
    for (shell,platform) in [(Shell::Posix,Platform::Linux),(Shell::Bash,Platform::Linux),(Shell::Zsh,Platform::Linux),(Shell::Fish,Platform::Linux),(Shell::Nu,Platform::Linux),(Shell::Powershell,Platform::Windows),(Shell::Cmd,Platform::Windows)] {
        let mut o=options(source.clone(),platform); o.context.shell=shell;
        let model=compile_model(&o).unwrap(); let generated=backend::generate(&model.context,&model.definitions).unwrap();
        let text=generated.all_text();
        match shell {
            Shell::Posix|Shell::Bash|Shell::Zsh => assert!(text.contains("command 'cat' '/etc/hostname' \"$@\"")),
            Shell::Fish => assert!(text.contains("command 'cat' '/etc/hostname' $argv")),
            Shell::Nu => assert!(text.contains("^cat '/etc/hostname' ...$alias_args")),
            Shell::Powershell|Shell::Pwsh => assert!(text.contains("Get-Command")),
            Shell::Cmd => assert!(text.contains(":__aliasc_find_external")),
        }
    }
}

#[test]
fn seq_parses_basic() {
    let span=SourceSpan{file:PathBuf::from("fixture"),line:1,column:1};
    let parsed=parse_template("Seq(cmd1,cmd2,cmd3)",&span,&[]).unwrap();
    let Template::Seq(commands)=&parsed else { panic!("expected Seq") };
    assert_eq!(commands.len(),3);
    assert!(!commands[0].is_async);
    assert!(!commands[1].is_async);
    assert!(!commands[2].is_async);
}

#[test]
fn seq_parses_multiline() {
    let d=tempdir().unwrap(); let source=d.path().join("alias");
    fs::write(&source,"[Common]\nrun=Seq(\n  printf first\n  printf second\n)\n").unwrap();
    let model=compile_model(&options(source,Platform::Linux)).unwrap();
    let run=model.definitions.iter().find(|d|d.name=="run").unwrap();
    let Template::Seq(commands)=&run.template else { panic!("expected Seq") };
    assert_eq!(commands.len(),2);
}

#[test]
fn seq_async_prefix() {
    let span=SourceSpan{file:PathBuf::from("fixture"),line:1,column:1};
    let parsed=parse_template("Seq(cmd1, &cmd2, cmd3)",&span,&[]).unwrap();
    let Template::Seq(commands)=&parsed else { panic!("expected Seq") };
    assert_eq!(commands.len(),3);
    assert!(!commands[0].is_async);
    assert!(commands[1].is_async);
    assert!(!commands[2].is_async);
}

#[test]
fn seq_rejects_just_ampersand() {
    let span=SourceSpan{file:PathBuf::from("fixture"),line:1,column:1};
    assert!(parse_template("Seq(&)",&span,&[]).is_err());
}

#[test]
fn seq_rejects_forbidden_syntax() {
    let span=SourceSpan{file:PathBuf::from("fixture"),line:1,column:1};
    assert!(parse_template("Seq(cmd1;cmd2)",&span,&[]).is_err());
}

#[test]
fn seq_backend_renders_blocking_commands() {
    let d=tempdir().unwrap(); let source=d.path().join("alias");
    fs::write(&source,"[Common]\nrun=Seq(printf first, printf second)\n").unwrap();
    for (shell,platform) in [(Shell::Posix,Platform::Linux),(Shell::Bash,Platform::Linux),(Shell::Fish,Platform::Linux),(Shell::Nu,Platform::Linux)] {
        let mut o=options(source.clone(),platform); o.context.shell=shell;
        let model=compile_model(&o).unwrap(); let generated=backend::generate(&model.context,&model.definitions).unwrap();
        assert!(generated.primary.contains("'first'"),"{shell:?} primary missing 'first'");
        assert!(generated.primary.contains("'second'"),"{shell:?} primary missing 'second'");
    }
}

#[test]
fn seq_backend_renders_async_command() {
    let d=tempdir().unwrap(); let source=d.path().join("alias");
    fs::write(&source,"[Common]\nrun=Seq(printf first, &printf second)\n").unwrap();
    let model=compile_model(&options(source,Platform::Linux)).unwrap();
    let generated=backend::generate(&model.context,&model.definitions).unwrap();
    eprintln!("ASYNC PRIMARY:\n{}", generated.primary);
    assert!(generated.primary.contains("'second'"),"missing 'second'");
    assert!(generated.primary.contains("&"),"missing &");
}

#[test]
fn seq_backend_renders_ps_background() {
    let d=tempdir().unwrap(); let source=d.path().join("alias");
    fs::write(&source,"[Common]\nrun=Seq(printf first, &printf second)\n").unwrap();
    let mut o=options(source,Platform::Windows); o.context.shell=Shell::Powershell;
    let model=compile_model(&o).unwrap(); let generated=backend::generate(&model.context,&model.definitions).unwrap();
    assert!(generated.primary.contains("Start-Job"));
}

#[test]
fn seq_backend_renders_cmd_background() {
    let d=tempdir().unwrap(); let source=d.path().join("alias");
    fs::write(&source,"[Common]\nrun=Seq(printf first, &printf second)\n").unwrap();
    let mut o=options(source,Platform::Windows); o.context.shell=Shell::Cmd;
    let model=compile_model(&o).unwrap(); let generated=backend::generate(&model.context,&model.definitions).unwrap();
    let sibling_text=generated.runtime().unwrap_or("");
    assert!(sibling_text.contains("start /b"),"cmd sibling missing start /b: {sibling_text}");
}

#[test]
fn seq_multiline_matches_single_line_form() {
    let d=tempdir().unwrap(); let source=d.path().join("alias");
    fs::write(&source,"[Common]\nrun=Seq(\n  printf first\n  printf second\n)\n").unwrap();
    let model=compile_model(&options(source.clone(),Platform::Linux)).unwrap();
    let multiline_def=model.definitions.iter().find(|d|d.name=="run").unwrap();
    let Template::Seq(commands)=&multiline_def.template else { panic!("expected Seq") };
    assert_eq!(commands.len(),2);
    fs::write(&source,"[Common]\nrun=Seq(printf first, printf second)\n").unwrap();
    let single=compile_model(&options(source,Platform::Linux)).unwrap();
    let single_def=single.definitions.iter().find(|d|d.name=="run").unwrap();
    assert_eq!(format!("{:?}",multiline_def.template),format!("{:?}",single_def.template));
}

#[cfg(unix)]
#[test]
fn init_prints_loadable_code_and_reuses_a_fresh_artifact() {
    use std::process::Command;
    let d=tempdir().unwrap(); let source=d.path().join("alias"); let cache=d.path().join("cache");
    fs::write(&source,"[Common]\nhello=echo hello\n").unwrap();
    let bin=env!("CARGO_BIN_EXE_aliasc");
    let run=|| Command::new(bin).arg("init").arg("bash").arg("--source").arg(&source).arg("--cache-dir").arg(&cache).output().unwrap();
    let first=run();
    assert!(first.status.success(),"{}",String::from_utf8_lossy(&first.stderr));
    let stdout=String::from_utf8_lossy(&first.stdout).to_string();
    assert!(stdout.contains(&format!("__aliasc_artifact='{}'",cache.join("alias.bash").display())),"{stdout}");
    assert!(cache.join("alias.bash").is_file());
    assert!(cache.join("alias.bash.manifest.json").is_file());
    assert!(String::from_utf8_lossy(&first.stderr).contains("compiling"));
    // A fresh artifact must not be recompiled on the next startup.
    let second=run();
    assert!(second.status.success(),"{}",String::from_utf8_lossy(&second.stderr));
    assert!(!String::from_utf8_lossy(&second.stderr).contains("compiling"));
    // The emitted code really loads the artifact.
    let script=format!("{}\nhello\n",stdout);
    let sh=Command::new("sh").arg("-c").arg(&script).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&sh.stdout),"hello\n","{}",String::from_utf8_lossy(&sh.stderr));
}

#[test]
fn init_recompiles_after_a_source_change_and_after_artifact_damage() {
    use std::process::Command;
    let d=tempdir().unwrap(); let source=d.path().join("alias"); let cache=d.path().join("cache");
    fs::write(&source,"[Common]\nfirst=echo one\n").unwrap();
    let bin=env!("CARGO_BIN_EXE_aliasc");
    let run=|| Command::new(bin).arg("init").arg("bash").arg("--source").arg(&source).arg("--cache-dir").arg(&cache).output().unwrap();
    assert!(run().status.success());
    // A changed input invalidates the manifest.
    fs::write(&source,"[Common]\nsecond=echo two\n").unwrap();
    let output=run();
    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("compiling"));
    assert!(fs::read_to_string(cache.join("alias.bash")).unwrap().contains("second()"));
    // A damaged artifact is detected through the recorded content hash.
    fs::write(cache.join("alias.bash"),"garbage").unwrap();
    let output=run();
    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("compiling"));
    assert!(fs::read_to_string(cache.join("alias.bash")).unwrap().contains("second()"));
}

#[test]
fn init_keeps_stdout_empty_when_it_cannot_produce_an_artifact() {
    use std::process::Command;
    let d=tempdir().unwrap(); let cache=d.path().join("cache");
    let bin=env!("CARGO_BIN_EXE_aliasc");
    // Missing source.
    let output=Command::new(bin).arg("init").arg("bash")
        .arg("--source").arg(d.path().join("missing")).arg("--cache-dir").arg(&cache).output().unwrap();
    assert!(!output.status.success());
    assert!(output.stdout.is_empty(),"stdout must stay eval-able");
    assert!(String::from_utf8_lossy(&output.stderr).contains("alias source is missing"));
    // A source that does not compile.
    let source=d.path().join("alias");
    fs::write(&source,"[Common]\nok=echo ok\nreturn=echo reserved\n").unwrap();
    let output=Command::new(bin).arg("init").arg("bash")
        .arg("--source").arg(&source).arg("--cache-dir").arg(&cache).output().unwrap();
    assert!(!output.status.success());
    assert!(output.stdout.is_empty(),"stdout must stay eval-able");
    assert!(String::from_utf8_lossy(&output.stderr).contains("cannot be emitted"),"{}",String::from_utf8_lossy(&output.stderr));
}

#[test]
fn init_print_artifact_path_reports_the_cache_location() {
    use std::process::Command;
    let d=tempdir().unwrap(); let source=d.path().join("alias"); let cache=d.path().join("cache");
    fs::write(&source,"[Common]\nhello=echo hello\n").unwrap();
    let output=Command::new(env!("CARGO_BIN_EXE_aliasc")).arg("init").arg("fish")
        .arg("--source").arg(&source).arg("--cache-dir").arg(&cache).arg("--print-artifact-path").output().unwrap();
    assert!(output.status.success(),"{}",String::from_utf8_lossy(&output.stderr));
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(),cache.join("alias.fish").display().to_string());
}

#[test]
fn cmd_backend_emits_a_clink_lua_hook() {
    let d=tempdir().unwrap(); let source=d.path().join("alias");
    fs::write(&source,"[Common]\nhello=echo hello\nPkg=scoop list\n[Windows]\nlegacy=scoop\n").unwrap();
    let mut o=options(source,Platform::Windows); o.context.shell=Shell::Cmd;
    let model=compile_model(&o).unwrap(); let generated=backend::generate(&model.context,&model.definitions).unwrap();
    let output=d.path().join("alias.cmd");
    manifest::write_outputs(&output,&model,generated).unwrap();
    let lua=d.path().join("alias.lua");
    assert!(lua.is_file(),"cmd backend must emit alias.lua for Clink");
    let text=fs::read_to_string(&lua).unwrap();
    assert!(text.contains("clink.onfilterinput"),"{text}");
    assert!(text.contains("['hello'] = true"),"{text}");
    assert!(text.contains("['pkg'] = true"),"cmd names are matched case-insensitively: {text}");
    let runtime=d.path().join("aliasc-runtime.cmd").display().to_string();
    assert!(text.contains(&format!("[[{runtime}]]")),"lua must embed the absolute runtime path: {text}");
    let manifest_text=fs::read_to_string(d.path().join("alias.cmd.manifest.json")).unwrap();
    assert!(manifest_text.contains("alias.lua"));
    assert!(manifest_text.contains("aliasc-runtime.cmd"));
}

/// PowerShell is an external dependency on Unix test runners (it ships with
/// the macOS image but is not part of the Rust toolchain). It occasionally
/// exits non-zero before running the script, with nothing on stderr. Retry
/// once so a runner hiccup does not fail the whole matrix; if the retry also
/// fails, the assertion prints both attempts' output.
#[cfg(unix)]
fn run_pwsh_with_retry(build: impl Fn() -> std::process::Command) -> std::process::Output {
    let first = build().output().unwrap();
    if first.status.success() {
        return first;
    }
    eprintln!(
        "pwsh attempt 1 exited with {:?}\nstdout:\n{}\nstderr:\n{}",
        first.status,
        String::from_utf8_lossy(&first.stdout),
        String::from_utf8_lossy(&first.stderr)
    );
    build().output().unwrap()
}

#[cfg(unix)]
#[test]
fn powershell_fallback_parses_sections_first_available_and_env() {
    use std::process::Command;
    // Skip when PowerShell is not available (it is not part of the Rust toolchain).
    if Command::new("pwsh").arg("--version").output().map(|o|!o.status.success()).unwrap_or(true) { return; }
    let d=tempdir().unwrap(); let root=d.path();
    let source=root.join("alias");
    fs::write(&source,"[Common]\nhello=echo hello\ncat=FirstAvailable(no-such-candidate, echo)\nsetv=SetEnv(ALPHA=one)\nclean=UnsetEnv(ALPHA)\n[Unix]\nunixonly=echo wrong\n").unwrap();
    let script=root.join("check.ps1");
    fs::write(&script,format!(
        ". '{}'\nInvoke-AliascFallbackLoad\nhello\ncat hello\nsetv\n$env:ALPHA\nclean\nWrite-Output \"[$env:ALPHA]\"\n",
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("alias-fallback.ps1").display()
    )).unwrap();
    let output=run_pwsh_with_retry(|| {
        let mut command=Command::new("pwsh");
        command.arg("-NoProfile").arg("-NonInteractive").arg("-File").arg(&script)
            .env("HOME",root).env("ALIAS_FILE",&source).env("ALIASC_LOCAL_FILE",root.join("alias.local"));
        command
    });
    assert!(output.status.success(),"pwsh exited with {:?}\nstdout:\n{}\nstderr:\n{}",output.status,String::from_utf8_lossy(&output.stdout),String::from_utf8_lossy(&output.stderr));
    let stdout=String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("hello"),"{stdout}");
    assert!(stdout.contains("one"),"SetEnv must export the variable: {stdout}");
    assert!(stdout.contains("[]"),"UnsetEnv must clear the variable: {stdout}");
    assert!(!stdout.contains("wrong"),"inactive sections must not be emitted: {stdout}");
}

#[cfg(unix)]
#[test]
fn fish_dispatcher_loads_through_init() {
    use std::process::Command;
    if Command::new("fish").arg("--version").output().map(|o|!o.status.success()).unwrap_or(true) { return; }
    let d=tempdir().unwrap(); let root=d.path(); let source=root.join("alias");
    fs::write(&source,"[Common]\nhello=echo hello\ncat=?(no-such-file, echo)\n").unwrap();
    let script=format!("source '{}'; hello; cat from-cat",
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("alias.fish").display().to_string().replace('\'',"\\'"));
    let output=Command::new("fish").arg("-c").arg(&script)
        .env("HOME",root).env("ALIAS_FILE",&source).env("ALIASC_BINARY",env!("CARGO_BIN_EXE_aliasc"))
        .env("ALIASC_CACHE_DIR",root.join("cache")).output().unwrap();
    assert!(output.status.success(),"{}",String::from_utf8_lossy(&output.stderr));
    assert_eq!(String::from_utf8_lossy(&output.stdout),"hello\nfrom-cat\n");
}

#[cfg(unix)]
#[test]
fn zsh_dispatcher_loads_through_init() {
    use std::process::Command;
    if Command::new("zsh").arg("--version").output().map(|o|!o.status.success()).unwrap_or(true) { return; }
    let d=tempdir().unwrap(); let root=d.path(); let source=root.join("alias");
    fs::write(&source,"[Common]\nhello=echo hello\ncat=?(no-such-file, echo)\n").unwrap();
    let script=format!(". '{}'; hello; cat from-cat",
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("alias.sh").display());
    let output=Command::new("zsh").arg("-f").arg("-c").arg(&script)
        .env("HOME",root).env("ALIAS_FILE",&source).env("ALIASC_BINARY",env!("CARGO_BIN_EXE_aliasc"))
        .env("ALIASC_CACHE_DIR",root.join("cache")).output().unwrap();
    assert!(output.status.success(),"{}",String::from_utf8_lossy(&output.stderr));
    assert_eq!(String::from_utf8_lossy(&output.stdout),"hello\nfrom-cat\n");
}

#[cfg(unix)]
#[test]
fn nushell_artifact_is_parseable() {
    use std::process::Command;
    if Command::new("nu").arg("--version").output().map(|o|!o.status.success()).unwrap_or(true) { return; }
    let d=tempdir().unwrap(); let root=d.path(); let source=root.join("alias");
    fs::write(&source,"[Common]\nhello=echo hello\ncat=?(no-such-file, printf)\nbypass=\\printf via-bypass\n").unwrap();
    let cache=root.join("cache");
    // `source` is parse-time in nushell, so the artifact has to exist first.
    let init=Command::new(env!("CARGO_BIN_EXE_aliasc")).arg("init").arg("nu")
        .arg("--source").arg(&source).arg("--cache-dir").arg(&cache).output().unwrap();
    assert!(init.status.success(),"{}",String::from_utf8_lossy(&init.stderr));
    let artifact=cache.join("alias.nu").display().to_string();
    // nushell only prints the output of the final pipeline in `-c`, so each
    // call gets its own invocation.
    let run=|call:&str| {
        let script=format!("source '{artifact}'; {call}");
        Command::new("nu").arg("-c").arg(&script).env("HOME",root).output().unwrap()
    };
    for (call,expected) in [("hello","hello"),("cat '%s\\n' from-cat","from-cat"),("bypass","via-bypass")] {
        let output=run(call);
        assert!(output.status.success(),"{call}: {}",String::from_utf8_lossy(&output.stderr));
        assert_eq!(String::from_utf8_lossy(&output.stdout).trim(),expected,"{call}");
    }
}

#[cfg(unix)]
#[test]
fn powershell_dispatcher_loads_through_init() {
    use std::process::Command;
    if Command::new("pwsh").arg("--version").output().map(|o|!o.status.success()).unwrap_or(true) { return; }
    let d=tempdir().unwrap(); let root=d.path(); let source=root.join("alias");
    fs::write(&source,"[Common]\nhello=echo hello\n").unwrap();
    let script=format!(". '{}'; hello",
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("alias.ps1").display());
    let output=run_pwsh_with_retry(|| {
        let mut command=Command::new("pwsh");
        command.arg("-NoProfile").arg("-NonInteractive").arg("-Command").arg(&script)
            .env("HOME",root).env("ALIAS_FILE",&source).env("ALIASC_BINARY",env!("CARGO_BIN_EXE_aliasc"))
            .env("ALIASC_CACHE_DIR",root.join("cache")).env("ALIASC_PLATFORM","windows");
        command
    });
    assert!(output.status.success(),"pwsh exited with {:?}\nstdout:\n{}\nstderr:\n{}",output.status,String::from_utf8_lossy(&output.stdout),String::from_utf8_lossy(&output.stderr));
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(),"hello");
}
