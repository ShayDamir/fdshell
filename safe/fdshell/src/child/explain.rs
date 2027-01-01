// mutants: --include-test fdshell --include-test fdcontract --include-test cli_args --include-test envvars

use builtins::error::BuiltinError;
use error_stack::{Report, ResultExt, bail};
use sys::{ImportedStr, Origin, Trace};

use super::Ctx;

mod render;

use render::write_trace;

pub(super) use render::{origin_phrase, write_unset};

/// `explain NAME` / `explain N` — print the provenance of a variable or
/// positional parameter (`0` is the program name). Read-only; names held
/// only in the inherited environment report their environment provenance
/// instead of `unset`, and names absent from both stores report `unset`
/// with exit 0.
pub(super) fn handle_explain(ctx: &mut Ctx) -> Result<i32, Report<BuiltinError>> {
    if ctx.args.len() > 1 {
        bail!(BuiltinError::InvalidArgument("name"));
    }
    let name = ctx
        .args
        .first()
        .ok_or(BuiltinError::MissingArgument("var or index"))?;
    let bytes = name
        .as_bytes()
        .change_context(BuiltinError::InvalidArgument("name"))?;
    let (display, traced) = if is_all_digits(bytes) {
        let idx = parse_index(bytes).ok_or(BuiltinError::InvalidArgument("index"))?;
        let d = sys::format!("${idx}").change_context(BuiltinError::Io)?;
        // `0` is the program name; `1..` are the deque (`get(idx - 1)`).
        let traced = if idx == 0 {
            Some(&ctx.state.program_name)
        } else {
            ctx.state.positional.get(idx - 1)
        };
        (d, traced)
    } else {
        // Env-only names carry no trace, so synthesise the boundary one
        // `mark_exported` uses; `strings` wins when both stores hold the name.
        if let Some(v) = ctx.state.strings.get(name) {
            write_trace(name, v)?;
            return Ok(0);
        }
        if let Some((_, value)) = ctx.state.environ.iter().find(|(k, _)| k == name) {
            let imported =
                ImportedStr::new(value.clone(), Trace::boundary(Origin::EnvVar(name.clone())));
            write_trace(name, &imported)?;
            return Ok(0);
        }
        write_unset(name)?;
        return Ok(0);
    };
    match traced {
        Some(v) => write_trace(&display, v),
        None => write_unset(&display),
    }?;
    Ok(0)
}

fn is_all_digits(bytes: &[u8]) -> bool {
    !bytes.is_empty() && bytes.iter().all(|b| b.is_ascii_digit())
}

fn parse_index(bytes: &[u8]) -> Option<usize> {
    bytes.iter().try_fold(0usize, |acc, &d| {
        acc.checked_mul(10)
            .and_then(|a| a.checked_add((d - b'0') as usize))
    })
}
