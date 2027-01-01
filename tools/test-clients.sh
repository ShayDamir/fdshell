#!/bin/sh
# Test the non-Rust client libraries in libs/ (C, Python, Go) against
# raw socketpair peers. The Rust client is covered by cargo nextest /
# coverage, so this script deliberately does not run cargo.
# Invoked from package.nix preCheck when doClients is set, and by hand
# inside `nix develop` (which provides go and gcc).
set -eu

root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT INT TERM

python3 -m unittest discover -s "$root/libs/python" -v

cc -std=c11 -Wall -Wextra -Werror -o "$tmp/fdshell-c-test" \
    "$root/libs/c/test_fdshell.c"
"$tmp/fdshell-c-test"

cd "$root/libs/go"
GOCACHE="$tmp/gocache" GOPATH="$tmp/gopath" GO111MODULE=on go test ./...
