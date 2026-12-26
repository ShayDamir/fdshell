# cargo-gamma 0.4.0 is the latest release compatible with the pinned
# Rust 1.95.0 (rust-toolchain.toml); 0.5.0+ requires Rust 1.97 via
# cargo-gamma-rt. Do not bump past 0.4.0 without an MSRV raise.
{ lib, pkgs, src }: let
  toolchain = pkgs.rust-bin.fromRustupToolchainFile (src + "/rust-toolchain.toml");
  rustPlatform' = pkgs.makeRustPlatform { rustc = toolchain; cargo = toolchain; };
  version = "0.4.0";
  crateSrc = pkgs.fetchCrate {
    pname = "cargo-gamma";
    inherit version;
    hash = "sha256-03aPY1uafO+qCNSJgwZ39LU8oXaiUdKJow63nTORkiw=";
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
