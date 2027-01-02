# FD Shell

A small, security-oriented shell where file descriptors are first-class values.

In bash and POSIX sh you mostly refer to files by path, and a path can be swapped between your check and your use (TOCTOU). An open descriptor keeps pointing at the same file. fdshell lets a script create, keep, pass and receive descriptors.

## Pin files and directories, not paths

`%name` holds a descriptor. Builtins operate relative to it, so renaming an ancestor directory doesn't redirect them.

```shell
builtin mkdirat --dirfd %CWD --mode 0755 foo %>%foo
builtin openat2 --dirfd %foo --flags O_CREAT --flags O_EXCL --flags O_RDWR --mode 0644 baz %>%baz
builtin renameat2 --olddirfd %foo --newdirfd %CWD baz qux
echo "test" >%baz          # still the same file, now named qux
```

## Hand descriptors to programs

```shell
prog <%input 2>%log        # as standard streams
prog --fd=%dir             # or as a number in an argument
```

The child gets only the descriptors you pass.

## Get descriptors back

A child that speaks the `FDSHELL_SOCKET` protocol (`SCM_RIGHTS`) can return open descriptors:

```shell
helper %>%result           # store what helper sends back
helper %>%files[8]         # or up to 8, as an array
fdsend m %m %m>%got        # any program returns fds with the fdsend helper
```

## Background jobs without PID races

Named tasks are tracked by pidfd, so a recycled PID can't be hit by mistake.

```shell
run_server &>&server
waitpid &server
```

## Built-in event loop

`wait` can poll descriptors, jobs and timeouts together:

```shell
wait
    readable %rd)
        read -u %? line ;;
    finished %&server)
        echo "server exited $?" ;;
    after 1000)
        echo "idle" ;;
done
```

## Strict mode

```shell
shopt -s strict
```

File builtins then require an explicit `--dirfd` and a relative path, file creation requires an explicit `--mode`, and redirects and program paths can't be absolute.

## Kernel features as builtins

Temporary data without a temporary file:

```shell
builtin memfd %>%tmp
echo "secret" >%tmp
builtin lseek %tmp 0
cat <%tmp
```

Passing an open file over a Unix socket:

```shell
builtin listen @srv %>%l
builtin accept %l %>%conn
sendmsg %conn --msg hello --fd %tmp
```

There are also builtins for pipes, eventfd, timerfd, file locks, fs-verity, zero-copy copies and executing a program by descriptor. Run `help` for the list.

## Build

Linux x86_64 only.

```shell
nix build && ./result/bin/fdshell
```

### Use as a flake input

```nix
{
  inputs.fdshell.url = "github:ShayDamir/fdshell";
  # Recommended: share one nixpkgs with the rest of your flake.
  inputs.fdshell.inputs.nixpkgs.follows = "nixpkgs";

  outputs = { nixpkgs, ... }:
    let
      pkgs = import nixpkgs { inherit system; overlays = [ inputs.fdshell.overlays.default ]; };
    in {
      # Then install `pkgs.fdshell`, e.g. in `environment.systemPackages`
      # or `home.packages`; or run it directly:
      #   nix run nixpkgs#fdshell
    };
}
```

The overlay builds fdshell from your nixpkgs' Rust, so no `rust-overlay` input is needed.

### Use with home-manager

```nix
{
  inputs = {
    nixpkgs.url = "github:nixos/nixpkgs/release-26.11";
    fdshell.url = "github:ShayDamir/fdshell";
    fdshell.inputs.nixpkgs.follows = "nixpkgs";
    home-manager.url = "github:nix-community/home-manager/release-26.11";
    home-manager.inputs.nixpkgs.follows = "nixpkgs";
  };

  outputs = { nixpkgs, home-manager, fdshell, ... }@inputs:
    let
      system = "x86_64-linux";
      pkgs = import nixpkgs {
        inherit system;
        overlays = [ fdshell.overlays.default ];
      };
    in {
      homeConfigurations."user@host" = home-manager.lib.homeManagerConfiguration {
        inherit pkgs;
        extraSpecialArgs = { inherit inputs; };
        modules = [
          fdshell.homeManagerModules.default
          {
            home.username = "user";
            home.homeDirectory = "/home/user";
            home.stateVersion = "26.11";
            home.sessionVariables.SHELL = "${pkgs.fdshell}/bin/fdshell";
            programs.fdshell = {
              enable = true;
              enableStarship = true; # the default
              extraConfig = ''
                PS1='[fdshell] '
                shopt -s histappend
              '';
            };
          }
        ];
      };
    };
}
```

With NixOS, import `fdshell.homeManagerModules.default` from your
`home-manager.users.<name>` configuration instead, and set the login
shell with `users.users.<name>.shell = pkgs.fdshell;`.

The module installs `pkgs.fdshell` (and `pkgs.starship` while
`enableStarship` is on, the default) and generates
`$XDG_CONFIG_HOME/fdshell/config.fdshell` from `extraConfig`, sourcing
the installed starship init last. `programs.starship` is separate and
only for starship settings; it has no fdshell integration.

The full manual lives in [docs/manual/README.md](docs/manual/README.md).

fdshell implements the POSIX shell language; see [POSIX_COMPATIBILITY.md](POSIX_COMPATIBILITY.md) for the deliberate deviations.
