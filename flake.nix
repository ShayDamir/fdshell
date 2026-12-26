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
      import nixpkgs {
        localSystem.system = system;
        overlays = [(import rust-overlay)];
      });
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
      cargo-gamma = pkgsFor.${system}.callPackage ./cargo-gamma.nix {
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
      };
    });
  };
}
