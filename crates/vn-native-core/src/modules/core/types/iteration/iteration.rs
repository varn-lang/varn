use vn_macros::natives;
use vn_types::{NativeCtx, NativeError, VmValue};


fn resume(ctx: &mut dyn NativeCtx, this: VmValue) -> Result<VmValue, NativeError> {
    ctx.resume_generator(this, false)
}

natives! {
    class GeneratorCursor {
        next(ctx, this) => {
            let item = resume(ctx, this)?;
            let item = (!ctx.generator_done(this)).then_some(item);
            ctx.step_of(item)?
        },
        resume(ctx, this) => Some(resume(ctx, this)?).filter(|item| !item.is_null()),
        done(ctx, this) => ctx.generator_done(this),
        fresh(ctx, this) => ctx.fresh_cursor(this)?,
        close(ctx, this) => ctx.close_generator(this),
    }
    class AsyncGeneratorCursor {
        next(ctx, this) => {
            match resume(ctx, this) {
                Ok(task) => task,
                Err(error) => {
                    let thrown = match error.thrown {
                        Some(value) => value,
                        None => ctx.alloc_str_owned(error.message),
                    };
                    ctx.task_rejected(thrown)
                }
            }
        },
        fresh(ctx, this) => ctx.fresh_cursor(this)?,
        close(ctx, this) => ctx.close_async_generator(this),
    }
}
