use vn_core::StdErrorClass;
use vn_macros::natives;
use vn_types::NativeError;
use vn_types::{NativeCtx, VmValue};

fn joined(ctx: &mut dyn NativeCtx, args: &[VmValue]) -> String {
    args.iter()
        .map(|&v| ctx.str_repr_borrowed(v).to_string())
        .collect()
}

natives! {
    write(ctx, args) => {
        if !ctx.print_silent() {
            let text = joined(ctx, args);
            let _ = ctx.write_stdout(&text);
        }
        Ok(())
    },
    writeln(ctx, args) => {
        if !ctx.print_silent() {
            let mut text = joined(ctx, args);
            text.push('\n');
            let _ = ctx.write_stdout(&text);
        }
        Ok(())
    },
    flush(ctx) => {
        if !ctx.print_silent() {
            ctx.write_stdout("").map_err(|e| format!("E_IO_FLUSH|io.flush: {e}")).map_err(|e| NativeError::std(StdErrorClass::Io, e))?;
        }
        Ok(())
    },
    readLine(ctx, prompt) => {
        if let Some(p) = prompt
            && !ctx.print_silent() {
                let _ = ctx.write_stdout(&p.to_string());
            }
        let mut line = String::new();
        std::io::stdin()
            .read_line(&mut line)
            .map_err(|e| format!("E_IO_READ|io.read_line: {e}")).map_err(|e| NativeError::std(StdErrorClass::Io, e))?;
        Ok(line.trim_end_matches(['\r', '\n']).to_string())
    },
}

pub fn read_line(ctx: &mut dyn NativeCtx, args: &[VmValue]) -> Result<VmValue, String> {
    if let Some(&p) = args.first()
        && !p.is_null()
        && !ctx.print_silent()
    {
        let text = ctx.str_repr_borrowed(p).to_string();
        let _ = ctx.write_stdout(&text);
    }
    let mut line = String::new();
    std::io::stdin()
        .read_line(&mut line)
        .map_err(|e| format!("E_IO_READ|io.read_line: {e}"))?;
    Ok(ctx.alloc_str_owned(line.trim_end_matches(['\r', '\n']).to_string()))
}
