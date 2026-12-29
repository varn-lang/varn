use cranelift_codegen::ir::{InstBuilder, Value};
use cranelift_frontend::FunctionBuilder;
use vn_types::register_meta::SlotKind;

use super::super::super::super::native_abi::{NativeClass, NativeShape};
use super::super::super::{heap, load_value, new_array, Ctx};
use vn_types::ssa::ValueId;

pub(super) fn stage_argv(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &[Option<Value>],
    ectx: Value,
    closure: Value,
    receiver: Value,
    args: &[ValueId],
    shape: &NativeShape,
    rest: Option<vn_types::mir::CallRest>,
) -> Result<Vec<Value>, String> {
    let (rtag, rpayload) = b.ins().isplit(receiver);
    let mut argv = vec![ectx, closure, rtag, rpayload];
    let fixed = rest.map_or(args.len(), |r| usize::from(r.fixed));
    for (v, class) in args[..fixed].iter().zip(&shape.params[1..]) {
        push_arg(b, ctx, values, &mut argv, *v, *class)?;
    }
    if let Some(rest) = rest {
        let bundled = new_array::emit(
            b,
            ctx,
            values,
            &args[fixed..],
            new_array::Shape::Array(rest.storage),
        )?;
        let (t, p) = b.ins().isplit(bundled);
        argv.push(t);
        argv.push(p);
    }
    Ok(argv)
}

pub(super) fn push_arg(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &[Option<Value>],
    argv: &mut Vec<Value>,
    arg: ValueId,
    param: SlotKind,
) -> Result<(), String> {
    match NativeClass::of(param) {
        NativeClass::Word | NativeClass::Float => argv.push(load_value(b, ctx, values, arg)?),
        NativeClass::Boxed => {
            let boxed = heap::boxed_value(b, ctx, values, arg)?;
            let (tag, payload) = b.ins().isplit(boxed);
            argv.push(tag);
            argv.push(payload);
        }
    }
    Ok(())
}

pub(super) struct Declared {
    pub(super) shape: NativeShape,
    pub(super) rest: Option<vn_types::mir::CallRest>,
}

pub(super) fn box_call_result(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    res: &[Value],
    shape_ret: NativeClass,
    dest_kind: SlotKind,
) -> Result<Value, String> {
    Ok(match shape_ret {
        NativeClass::Word | NativeClass::Float => res[0],
        NativeClass::Boxed => {
            let boxed = b.ins().iconcat(res[0], res[1]);
            if NativeClass::of(dest_kind) == NativeClass::Boxed {
                boxed
            } else {
                heap::unbox_checked(b, ctx, dest_kind, boxed)?
            }
        }
    })
}

pub(super) fn declared_shape(
    ctx: &Ctx<'_>,
    arg_kinds: &[SlotKind],
    dest_kind: SlotKind,
) -> Option<Declared> {
    let declared = ctx.mir.call_shape_at(ctx.site_ip.get())?;
    let passed_fixed = match declared.rest {
        Some(rest) => {
            let fixed = usize::from(rest.fixed);
            if arg_kinds.len() < fixed || declared.params.len() != fixed + 1 {
                return None;
            }
            fixed
        }
        None => {
            if declared.params.len() != arg_kinds.len() {
                return None;
            }
            arg_kinds.len()
        }
    };
    let same_class = |a: SlotKind, b: SlotKind| NativeClass::of(a) == NativeClass::of(b);
    let args_fit = declared.params[..passed_fixed]
        .iter()
        .zip(&arg_kinds[..passed_fixed])
        .all(|(param, arg)| {
            NativeClass::of(*param) == NativeClass::Boxed || same_class(*param, *arg)
        });
    let ret_fits =
        same_class(declared.ret, dest_kind) || NativeClass::of(declared.ret) == NativeClass::Boxed;
    (args_fit && ret_fits).then(|| {
        let shape = NativeShape::new(&declared.params, declared.ret);
        Declared {
            shape: if declared.rest.is_some() {
                shape.bundling_rest()
            } else {
                shape
            },
            rest: declared.rest,
        }
    })
}
