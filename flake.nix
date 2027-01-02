{
  description = "FD Shell — security-oriented shell with fd passing.";

  inputs = {
    nixpkgs.url = "github:nixos/nixpkgs/release-26.11";
    rust-overlay = {
      url = "github:oxalica/rust-overlay";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs = {
    self,
    nixpkgs,
    rust-overlay,
    ...
  }: let
    inherit (nixpkgs) lib;
    eachSystem = lib.genAttrs lib.systems.flakeExposed;
    version = (builtins.fromTOML (builtins.readFile ./safe/fdshell/Cargo.toml)).package.version;
    pkgsFor = eachSystem (system:
      import nixpkgs { localSystem.system = system; });
    # Only cargo-gamma and the devShell still use the pinned
    # rust-toolchain.toml toolchain; the fdshell build itself uses
    # nixpkgs Rust (pkgs.rustc / pkgs.cargo).
    pkgsWithRustOverlay = eachSystem (system:
      pkgsFor.${system}.appendOverlays [(import rust-overlay)]);
  in {
    packages = eachSystem (system: {
      default = pkgsFor.${system}.callPackage ./package.nix {
        inherit version;
        src = lib.cleanSource ./.;
      };
      coverage = pkgsFor.${system}.callPackage ./package.nix {
        inherit version;
        src = lib.cleanSource ./.;
        doCoverage = true;
      };
      cargo-gamma = pkgsWithRustOverlay.${system}.callPackage ./cargo-gamma.nix {
        src = lib.cleanSource ./.;
      };
    });

    checks = eachSystem (system: {
      default = pkgsFor.${system}.callPackage ./package.nix {
        inherit version;
        src = lib.cleanSource ./.;
        doFmt = true;
        doClippy = true;
        doComplexity = true;
        doLessons = true;
        doTests = true;
        doClients = true;
      };
    });

    # Use as a flake input: `nixpkgs.overlays = [ inputs.fdshell.overlays.default ];`
    # and install `pkgs.fdshell`. Built from the consumer's nixpkgs Rust
    # (`final.rustc` / `final.cargo`); no rust-overlay needed. Coverage
    # stays off here — the repo's own `.#coverage` sets `doCoverage = true`.
    overlays.default = final: prev: {
      fdshell = final.callPackage ./package.nix {
        inherit version;
        src = prev.lib.cleanSource self;
        doCoverage = false;
      };
    };

    # Use as a home-manager module: `imports = [ inputs.fdshell.homeManagerModules.default ];`
    homeManagerModules.default = import ./nix/home-manager.nix;

    # `nix develop` shell for running the gates by hand (task #895):
    # cargo-gamma lives here, on PATH, instead of being built with
    # `nix build .#cargo-gamma` and added via a `result/bin` PATH hack.
    devShells = eachSystem (system: {
      default = let
        pkgs = pkgsWithRustOverlay.${system};
        toolchain = pkgs.rust-bin.fromRustupToolchainFile (./. + "/rust-toolchain.toml");
      in
        pkgs.mkShell {
          nativeBuildInputs = [
            toolchain
            pkgs.cargo-nextest
            pkgs.python3
            # go and gcc: manual `go test` / C compilation of libs/
            # (tools/test-clients.sh; gated via doClients in checks).
            pkgs.go
            pkgs.gcc
            pkgs.rustfmt
            # util-linux: `prlimit` wrapping every test binary
            # (.config/nextest.toml); starship: the `starship_pty` rows
            # shell out to it (mirrors package.nix's doTests inputs).
            pkgs.util-linux
            pkgs.starship
            # git: the gate's --changed mode shells out to it.
            pkgs.git
            # stress-ng: load generator for the flaky-tests loop (#912),
            # started before `cargo nextest` and killed after it; not a test
            # dependency, so devshell only, not package.nix.
            pkgs.stress-ng
            self.packages.${system}.cargo-gamma
          ];
        };
    });
  };
}
