{
  lib,
  pkgs,
  version,
  src,
  rustc,
  cargo,
  clippy,
  rustfmt,
  cargo-llvm-cov,
  cargo-nextest,
  doClippy ? false,
  doComplexity ? false,
  doLessons ? false,
  doTests ? false,
  doFmt ? false,
  doCoverage ? false,
  doClients ? false,
}: let
  rustPlatform' = pkgs.makeRustPlatform { inherit rustc cargo; };

  base = rustPlatform'.buildRustPackage {
    pname = "fdshell";
    inherit version src;
    cargoLock.lockFile = src + "/Cargo.lock";
    meta.mainProgram = "fdshell";

    useNextest = doTests || doCoverage;
    dontCargoCheck = !doTests && !doClippy && !doFmt && !doCoverage;
    cargoTestFlags = lib.optionals doTests [];
    nativeBuildInputs =
      lib.optionals doClippy [clippy]
      ++ lib.optionals doComplexity [pkgs.python3 pkgs.tokei]
      ++ lib.optionals doLessons [pkgs.python3]
      ++ lib.optionals doFmt [rustfmt]
      # prlimit: nextest wrapper script (.config/nextest.toml) caps test VA
      # starship: the installed decorator the pty rows of tests/starship_pty.rs run against
      ++ lib.optionals (doTests || doCoverage) [pkgs.util-linux pkgs.starship]
      # llvmPackages_23.llvm provides llvm-cov/llvm-profdata: the nixpkgs
      # rustc sysroot has no llvm-tools-preview component.
      ++ lib.optionals doCoverage [cargo-llvm-cov cargo-nextest pkgs.llvmPackages_23.llvm]
      ++ lib.optionals doClients [pkgs.python3 pkgs.go pkgs.gcc];
    postInstall = ''
      install -Dm444 safe/fdshell/init/starship.fdshell \
        $out/share/fdshell/starship.fdshell
      install -Dm444 safe/fdshell/init/prompt-decorator.fdshell \
        $out/share/fdshell/prompt-decorator.fdshell
    '';
    preCheck =
      lib.optionalString doFmt ''
        cargo fmt --check
      ''
      + lib.optionalString doClippy ''
        cargo clippy --all-targets -- -D warnings
      ''
      + lib.optionalString doComplexity ''
        # Line budget gate: no non-test Rust file over 90 tokei LoC (STYLE.md 2.2)
        python3 tools/complexity.py --check
      ''
      + lib.optionalString doLessons ''
        # Health gate: `LESSONS:` citations, `*.rs` references in
        # `docs/lessons/*.md` and in `*.rs` comments, and `path.rs::ident`
        # references in code comments must resolve
        python3 tools/lessons_check.py --check
      ''
      # Client libraries (libs/): Python, C and Go socketpair tests.
      # Only the checks build sets doClients; plain `nix build` and
      # `nix build .#coverage` leave it false, and the coverage
      # checkPhase replaces preCheck anyway.
      + lib.optionalString doClients ''
        tools/test-clients.sh
      '';
  };
in
  if doCoverage
  then
    base.overrideAttrs (old: {
      dontCargoCheck = true;
      LLVM_COV = "${pkgs.llvmPackages_23.llvm}/bin/llvm-cov";
      LLVM_PROFDATA = "${pkgs.llvmPackages_23.llvm}/bin/llvm-profdata";
      checkPhase = ''
        cargo llvm-cov nextest --html
        cargo llvm-cov report --text --output-path target/llvm-cov/coverage-report.txt
        mkdir -p "$out"
        cp -r target/llvm-cov/html/. "$out/"
        cp target/llvm-cov/coverage-report.txt "$out/"
      '';
    })
  else base
