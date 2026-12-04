use std::io::{Read, Write};

use crate::cli::{ViewArgs, ViewKind};
use crate::error::CliError;
use vn_debug::disasm::{render_machine_code, Listing};
use vn_debug::machine::{collect, render_clif, TierPolicy};
use vn_pipeline::{CachePolicy, Request, Session, Source};

pub fn execute(session: &Session, kind: ViewKind, args: ViewArgs) -> Result<(), CliError> {
    let text = if args.stdin {
        let mut text = String::new();
        std::io::stdin()
            .read_to_string(&mut text)
            .map_err(|e| CliError::fatal(format!("cannot read the source from stdin: {e}")))?;
        text
    } else {
        std::fs::read_to_string(&args.file)
            .map_err(|e| CliError::fatal(format!("cannot read '{}': {e}", args.file)))?
    };
    let source = if args.stdin {
        Source::virtual_source(&args.file, &text)
    } else {
        Source::file(&args.file)?
    };
    let executable = session
        .compile(source, Request::executable(CachePolicy::Bypass))
        .into_executable()?;

    let setup = vn_runtime::tier_setup();
    let policy = TierPolicy {
        calls_with_loops: setup.tier_loop,
        calls_without_loops: setup.tier_straight,
    };
    let functions = collect(&executable.entry_proto, &setup.helpers, policy);
    if functions.is_empty() {
        return Err(CliError::fatal("the host has no Cranelift target"));
    }
    let rendered = match kind {
        ViewKind::Machine => render_machine_code(
            &functions,
            &Listing {
                source: &text,
                helpers: &setup.helpers,
                with_wrapper: args.wrapper,
            },
        ),
        ViewKind::Clif => render_clif(&functions),
    };
    std::io::stdout()
        .write_all(rendered.as_bytes())
        .map_err(|e| CliError::fatal(format!("cannot write the view: {e}")))
}
