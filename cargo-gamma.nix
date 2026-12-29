# cargo-gamma 0.9.3 (MSRV Rust 1.97) is built with the pinned Rust
# 1.99.0 (rust-toolchain.toml); the 0.5.0+ MSRV floor is satisfied.
# Do not bump past the pinned toolchain's MSRV without raising it first.
{ lib, pkgs, src }: let
  toolchain = pkgs.rust-bin.fromRustupToolchainFile (src + "/rust-toolchain.toml");
  rustPlatform' = pkgs.makeRustPlatform { rustc = toolchain; cargo = toolchain; };
  version = "0.9.3";
  crateSrc = pkgs.fetchCrate {
    pname = "cargo-gamma";
    inherit version;
    hash = "sha256-bCZj+ILCDWLWn33kQmErbBiyRIHSYj63j9a6enXNbR4=";
  };
in
rustPlatform'.buildRustPackage {
  pname = "cargo-gamma";
  inherit version;
  src = crateSrc;
  cargoLock.lockFile = crateSrc + "/Cargo.lock";
  doCheck = false;
  meta = {
    description = "Fast mutation testing for Rust";
    homepage = "https://github.com/microsoft/ox-tools";
    license = lib.licenses.mit;
    mainProgram = "cargo-gamma";
  };
}
