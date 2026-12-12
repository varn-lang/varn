use crate::error::{RuntimeError, VmResult};
use crate::value::VmValue;
use vn_core::intrinsic_ops::math::MathOp;

pub(crate) fn dispatch(op: u8, args: &[VmValue]) -> VmResult<VmValue> {
    let op = MathOp::of_wire(op)
        .ok_or_else(|| RuntimeError::new(format!("unknown math intrinsic {op:#x}")))?;
    let Some(arg1) = args.get(1) else {
        return Err(RuntimeError::type_error(format!(
            "{} needs an operand",
            op.name()
        )));
    };
    let x = arg1.to_f64();
    let rest: Vec<f64> = args
        .get(2..)
        .unwrap_or(&[])
        .iter()
        .map(|v| v.to_f64())
        .collect();
    Ok(VmValue::from_f64(op.apply(x, &rest)))
}
