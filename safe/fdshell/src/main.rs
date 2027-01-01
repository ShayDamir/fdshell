// mutants: --include-test async --include-test busybox --include-test cli_args --include-test command --include-test positional --include-test quotes --include-test readme_example

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

use alloc::collections::VecDeque;
use alloc::vec::Vec;
use error_stack::{Report, ResultExt};
use fdshell::api::{AppError, ShellState, init_shellfd, install_debug_hooks, parse_cli_args, run};
use sys::ImportedStr;
use sys::Origin;
use sys::fcntl::O_DIRECTORY;
use sys::fork_cell::ForkCell;

fn main() -> ! {
    install_debug_hooks();
    match run_main() {
        Ok(()) => sys::exit(0),
        Err(report) => {
            let s = sys::format!("{report:?}\n").unwrap_or_else(|_| sys::ShortCStr::new());
            let _ = sys::ERR.write_str(&s);
            sys::exit(1);
        }
    }
}

fn run_main() -> Result<(), Report<AppError>> {
    sys::stdio::init().change_context(AppError::Init)?;
    let mode = init_shellfd().change_context(AppError::Init)?;
    sys::umask::init();

    let cmdline = sys::cmdline::read_cmdline().change_context(AppError::Init)?;
    let all_args: Vec<sys::ShortCStr> = cmdline.iter().skip(1).cloned().collect();

    // argv0 dispatch for the reference companion (task #946): the
    // launcher execs the configured path with argv[0] forced to
    // `fdshell-companion`, so the binary itself serves the protocol.
    if let Some(argv0) = cmdline.first()
        && fdshell::api::is_companion_invocation(argv0)
    {
        fdshell::api::run_companion();
    }

    if let Some(argv0) = cmdline.first()
        && let Some(name) = fdshell::busybox::builtin_name(argv0)
    {
        let sock = match mode {
            fdshell::api::FdShellMode::Nested(fd) => Some(fd),
            fdshell::api::FdShellMode::Standalone => None,
        };
        sys::exit(fdshell::busybox::run(name, &all_args, sock));
    }

    let mut state_inner = ShellState::new();
    match mode {
        fdshell::api::FdShellMode::Nested(fd) => {
            state_inner.set_shell_sock(fd);
        }
        fdshell::api::FdShellMode::Standalone => {}
    }
    let state = ForkCell::new(state_inner);
    {
        let mut state = state.borrow_mut().change_context(AppError::Borrow)?;
        let cwd = sys::openat2::open(c".", O_DIRECTORY).change_context(AppError::Cwd)?;
        state.insert_cwd(cwd);
    }

    if let Some(first) = all_args.first()
        && first.eq_bytes(b"-c")
    {
        return fdshell::main_cli::run_cmd_mode(&all_args, &state);
    }

    let parsed = parse_cli_args(&all_args)?;
    if parsed.dirfd.is_some() && parsed.positional.is_empty() {
        return Err(AppError::MissingScriptPath.into());
    }

    match fdshell::script_loader::load_script_source(&parsed) {
        Ok(Some((script_content, positional, origin))) => {
            seed_positionals(
                &mut *state.borrow_mut().change_context(AppError::Borrow)?,
                &origin,
                positional,
            );
            fdshell::main_cli::execute_script(script_content, origin, &state)
        }
        Ok(None) => run(&state),
        Err(e) => Err(e),
    }
}

fn seed_positionals(
    state: &mut ShellState,
    origin: &Origin,
    mut positional: VecDeque<ImportedStr>,
) {
    // bash: in file mode `$0` is the script path (argv[1]) and is
    // not a positional; `--fd` mode leaves the default `$0`.
    if matches!(origin, Origin::File(_))
        && let Some(path) = positional.pop_front()
    {
        state.set_program_name(path);
    }
    state.set_positional(positional);
}
