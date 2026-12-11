class Aliasc < Formula
  desc "Compile aliases once for bash, zsh, fish, nushell, PowerShell and cmd"
  homepage "https://github.com/dodorz/aliasc"
  version "0.3.0"
  license "MIT"

  livecheck do
    url :stable
    strategy :github_latest
  end

  # The release zips bundle the compiler together with the glue scripts, so
  # installing one archive is enough for a fully offline setup: the fetcher
  # finds the compiler beside itself and never downloads.
  # The class-level URL doubles as the fallback brew requires so the formula
  # parses on every platform combination; unsupported ones bail in #install.
  url "https://github.com/dodorz/aliasc/releases/download/#{version}/aliasc-x86_64-unknown-linux-gnu.zip"
  sha256 "53e0624ebfe565ff22ada3bce914cce429b76fc84c7bfaf4841f779187724af5"

  on_macos do
    on_arm do
      url "https://github.com/dodorz/aliasc/releases/download/#{version}/aliasc-aarch64-apple-darwin.zip"
      sha256 "a17d46d00cfc5253c26a21557b5110d488044a465d03b9d63497fb443f140eb3"
    end
    on_intel do
      url "https://github.com/dodorz/aliasc/releases/download/#{version}/aliasc-x86_64-apple-darwin.zip"
      sha256 "f5e91cc252756818221c996b02910f2442a229c71e642a47f29ba5aaa0d459ad"
    end
  end

  def install
    # No glibc aarch64 asset exists yet (upstream ships Android/Termux only);
    # fail here instead of installing an x86_64 binary that cannot exec.
    # Adding a linux-aarch64 target to build-release.yml removes this guard.
    if OS.linux? && Hardware::CPU.arm?
      odie "aliasc does not ship a Linux ARM64 build yet (see the release assets)"
    end

    # The glue must stay together in one directory: each dispatcher locates its
    # siblings beside itself (the compiler included, so a bundle install never
    # needs the network). libexec keeps these support scripts out of PATH while
    # opt_libexec gives profiles a path that survives upgrades.
    #
    # Install whatever the archive ships instead of a fixed list: releases
    # before alias-fallback.ps1 existed still need alias-core.sh, and later
    # releases add files. Pinning the list would make `brew install` fail while
    # the formula points at an older asset.
    #
    # The glob also matches the `aliasc` compiler ("alias" + "c"), so exclude it
    # here and install it explicitly below; otherwise Homebrew moves it twice
    # and fails with `Errno::ENOENT: No such file or directory - aliasc`.
    Dir["alias*"].reject { |f| f == "aliasc" }.each { |f| libexec.install f }

    libexec.install "aliasc"
    # Zip archives may lose the executable bit depending on the extractor.
    FileUtils.chmod 0o755, [libexec/"aliasc", libexec/"alias-fetch.sh"]
    bin.install_symlink "../libexec/aliasc"
  end

  def caveats
    <<~EOS
      aliasc reads one source file, ~/.config/alias (or $ALIAS_FILE), and
      compiles it into native startup code per shell. Optional extra inputs:
      alias.local beside the source (machine-local overrides) and
      ~/.config/ShortcutMap.yaml (paths, SSH port forwards, custom aliases).

      Create the source, then add ONE activation line to your profile. aliasc is
      on PATH, so the line never needs the libexec path:

        bash:        eval "$(aliasc init bash)"
        zsh:         eval "$(aliasc init zsh)"
        sh/dash:     eval "$(aliasc init posix)"
        fish:        aliasc init fish | source
        PowerShell:  Invoke-Expression (& aliasc init pwsh)
        cmd+Clink:   aliasc init cmd > "%LOCALAPPDATA%\clink\aliasc.lua"

      nushell resolves `source` at parse time, so it cannot eval generated
      code. Run `aliasc init nu` once, then in config.nu:
        source ~/.cache/aliasc/alias.nu

      The compiled artifact lives in the cache directory
      (${XDG_CACHE_HOME:-~/.cache}/aliasc) and is refreshed automatically when
      the source, the compiler, or the target context changes. Set
      ALIASC_CACHE_DIR to move it.

      The dispatcher scripts under #{opt_libexec} are for release-bundle
      installs; Homebrew users do not need them:
        . #{opt_libexec}/alias.sh
        source #{opt_libexec}/alias.fish
        source #{opt_libexec}/alias.nu
    EOS
  end

  test do
    assert_match version.to_s, shell_output("#{libexec}/aliasc --version")
    (testpath/"alias").write("[Common]\nhello=echo world\n")
    system libexec/"aliasc", "compile", "--shell", "posix",
           "--source", testpath/"alias", "--output", testpath/"out.sh"
    assert_match "hello()", (testpath/"out.sh").read
    # init must produce loadable shell code and a matching artifact.
    ENV["ALIASC_CACHE_DIR"] = (testpath/"cache").to_s
    out = shell_output("#{libexec}/aliasc init bash --source #{testpath}/alias")
    assert_match "__aliasc_artifact='#{testpath}/cache/alias.bash'", out
    assert_predicate (testpath/"cache/alias.bash"), :exist?
  end
end
