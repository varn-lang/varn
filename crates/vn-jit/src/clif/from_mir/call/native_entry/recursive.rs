use cranelift_codegen::ir::{InstBuilder, Value};
use cranelift_frontend::FunctionBuilder;
use vn_jit_image::Activation;
use vn_types::register_meta::SlotKind;
use vn_types::ssa::ValueId;

use super::super::super::super::native_abi::{NativeClass, NativeShape};
use super::super::super::context::{FrameIo, SelfAbi};
use super::super::super::{props, stack_exit, Ctx, Out};
use super::frames::{enter_compiled, Compiled, Entry};
use super::marshal::{box_call_result, push_arg};

pub(crate) fn emit_self_call(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &[Option<Value>],
    args: &[ValueId],
    dest: Option<ValueId>,
) -> Result<Out, String> {
    if args.len() + 1 != ctx.proto.arity {
        return Err("from_mir: self-call arity mismatch".into());
    }
    let called = match (&ctx.self_abi, &ctx.frame) {
        (Some(abi), _) => bare(b, ctx, values, abi, args, dest)?,
        (None, Some(frame)) => return framed(b, ctx, values, frame, args, dest),
        (None, None) => return Err("from_mir: a self-call without a way to enter".into()),
    };
    Ok(Out::Native(called))
}

fn bare(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &[Option<Value>],
    abi: &SelfAbi,
    args: &[ValueId],
    dest: Option<ValueId>,
) -> Result<Value, String> {
    let next_depth = if ctx.redundant_self_guards.contains(&ctx.site_ip.get()) {
        b.ins().iadd_imm_u(abi.depth, 1)
    } else {
        stack_exit::guard_self_call(b, ctx, abi)
    };
    let shape = NativeShape::of_proto(ctx.proto);
    let mut argv = vec![ctx.exec_ctx, next_depth];
    for (arg, param) in args.iter().zip(&shape.params[1..]) {
        push_arg(b, ctx, values, &mut argv, *arg, *param)?;
    }
    let call = b.ins().call(ctx.self_ref, &argv);
    let returned = b.inst_results(call).to_vec();
    stack_exit::stop_if_self_call_failed(b, ctx, abi);
    let kind = received_as(ctx, dest);
    box_call_result(b, ctx, &returned, NativeClass::of(shape.ret), kind)
}

fn framed(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &[Option<Value>],
    frame: &FrameIo,
    args: &[ValueId],
    dest: Option<ValueId>,
) -> Result<Out, String> {
    let itself = props::emit_this(ctx)?;
    match ctx.activation {
        Activation::Framed => super::super::base::closure_call(b, ctx, values, itself, args, dest),
        Activation::Native => {
            let shape = NativeShape::of_proto(ctx.proto);
            let target = Compiled {
                entry: Entry::Itself,
                closure: frame.closure,
                receiver: itself,
                args,
                shape: &shape,
                rest: None,
            };
            let returned = enter_compiled(b, ctx, values, &target, received_as(ctx, dest))?;
            Ok(Out::Native(returned))
        }
    }
}

fn received_as(ctx: &Ctx<'_>, dest: Option<ValueId>) -> SlotKind {
    dest.map_or(SlotKind::Dynamic, |dest| ctx.mir.value_ty(dest))
}
