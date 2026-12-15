use vn_macros::natives;
use vn_types::NativeError;

natives! {
    sameValue(ctx, left, right) => ctx.same_value_zero(left, right),
    print(ctx, args) => {
        if !ctx.print_silent() {
            let mut line = args
                .iter()
                .map(|&v| ctx.str_repr_borrowed(v).to_string())
                .collect::<Vec<_>>()
                .join(" ");
            line.push('\n');
            let _ = ctx.write_stdout(&line);
        }
        Ok(())
    },
    debug(ctx, args) => {
        let s = args
            .iter()
            .map(|&v| ctx.str_repr_borrowed(v))
            .collect::<Vec<_>>()
            .join(" ");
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
