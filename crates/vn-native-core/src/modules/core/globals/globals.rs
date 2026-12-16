use vn_macros::natives;
use vn_types::{NativeCtx, NativeError, VmValue};

/// The text `print` and `debug` show for one argument: the instance's own
/// `toString()` when its class defines one (the same rule as `${value}`),
/// otherwise the structural form.
fn shown(ctx: &mut dyn NativeCtx, value: VmValue) -> Result<String, NativeError> {
    if let Some(method) = ctx.user_to_string(value) {
        let text = ctx.call_vm(method, &[])?;
        return Ok(ctx.str_repr(text));
    }
    Ok(ctx.str_repr(value))
}

fn shown_all(ctx: &mut dyn NativeCtx, args: &[VmValue]) -> Result<String, NativeError> {
    let mut parts = Vec::with_capacity(args.len());
    for &value in args {
        parts.push(shown(ctx, value)?);
    }
    Ok(parts.join(" "))
}

natives! {
    sameValue(ctx, left, right) => ctx.same_value_zero(left, right),
    print(ctx, args) => {
        if !ctx.print_silent() {
            let mut line = shown_all(ctx, args)?;
            line.push('\n');
            let _ = ctx.write_stdout(&line);
        }
        Ok(())
    },
    debug(ctx, args) => {
        let s = shown_all(ctx, args)?;
        vn_core::term::terminal::tagged("debug", s);
        Ok(())
    },
    assertSummary(ctx) => {
        crate::modules::testing::summary(ctx, &[]).map_err(NativeError::failure)?;
        Ok(())
    },
    input(ctx, prompt) => {
        if let Some(p) = prompt
            && !ctx.print_silent() {
                let _ = ctx.write_stdout(&p.to_string());
            }
        let mut line = String::new();
        std::io::stdin()
            .read_line(&mut line)
            .map_err(|e| format!("input: {e}")).map_err(NativeError::failure)?;
        Ok(line.trim_end_matches(['\r', '\n']).to_string())
    },
}
