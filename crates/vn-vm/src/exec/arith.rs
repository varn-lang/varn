use crate::error::{RuntimeError, VmResult};
use crate::heap::{Heap, HeapObj};
use crate::value::VmValue;
use bigdecimal::BigDecimal as Decimal;
use num_traits::Zero;
use vn_core::{
    add_int, mul_int, neg_int, pow_int, shl_int, shr_int, sub_int, ushr_int, INT_MAX, INT_MIN,
    SHIFT_MAX,
};

#[cold]
#[inline(never)]
fn overflow(op: &str, a: i64, b: i64) -> RuntimeError {
    RuntimeError::integer_overflow(format!(
        "integer overflow: {a} {op} {b} is outside int ({INT_MIN}..={INT_MAX})"
    ))
}

#[cold]
#[inline(never)]
fn overflow_neg(a: i64) -> RuntimeError {
    RuntimeError::integer_overflow(format!(
        "integer overflow: -({a}) is outside int ({INT_MIN}..={INT_MAX})"
    ))
}

#[cold]
#[inline(never)]
pub fn int_div_fault(fault: vn_core::IntDivFault, op: &str, a: i64, b: i64) -> RuntimeError {
    match fault {
        vn_core::IntDivFault::DivisionByZero => RuntimeError::division_by_zero(if op == "%" {
            "modulo by zero"
        } else {
            "division by zero"
        }),
        vn_core::IntDivFault::Overflow => overflow(op, a, b),
    }
}

#[cold]
pub fn u64_binary(
    op: vn_core::BinOp,
    a: VmValue,
    b: VmValue,
) -> Result<VmValue, vn_types::NativeError> {
    use vn_core::{U64Fault, U64Outcome};
    use vn_types::NativeError;
    let operand = |v: VmValue| {
        v.integral()
            .and_then(|n| u64::try_from(n).ok())
            .ok_or_else(|| NativeError::type_error(format!("'{}' takes u64 operands", op.symbol())))
    };
    if matches!(
        op,
        vn_core::BinOp::Shl | vn_core::BinOp::Shr | vn_core::BinOp::Ushr
    ) && b.is_int()
        && b.as_int() < 0
    {
        return Err(NativeError::range_error(format!(
            "{} {}: the shift amount must be within 0..={SHIFT_MAX}",
            op.symbol(),
            b.as_int()
        )));
    }
    let (a, b) = (operand(a)?, operand(b)?);
    let written = || format!("{a} {} {b}", op.symbol());
    match vn_core::u64_binary(op, a, b) {
        Ok(U64Outcome::Value(value)) => Ok(VmValue::from_u64(value)),
        Ok(U64Outcome::Test(holds)) => Ok(VmValue::from_bool(holds)),
        Err(U64Fault::DivisionByZero) => Err(NativeError::division_by_zero(format!(
            "{}: division by zero",
            written()
        ))),
        Err(U64Fault::Overflow) => Err(NativeError::integer_overflow(format!(
            "integer overflow: {} does not fit u64",
            written()
        ))),
        Err(U64Fault::ShiftAmount) => Err(NativeError::range_error(format!(
            "{}: the shift amount must be within 0..={SHIFT_MAX}",
            written()
        ))),
        Err(U64Fault::NotNumeric) => Err(NativeError::type_error(format!(
            "'{}' is not an operator on u64",
            op.symbol()
        ))),
    }
}

fn u64_arith(op: vn_core::BinOp, a: VmValue, b: VmValue) -> VmResult<VmValue> {
    u64_binary(op, a, b).map_err(RuntimeError::from)
}

#[inline(always)]
fn decimal_of(v: VmValue, heap: &Heap) -> Option<Decimal> {
    if !v.is_heap() {
        return None;
    }
    match heap.get(v.as_heap()) {
        Some(HeapObj::Decimal(d)) => Some((**d).clone()),
        Some(
            HeapObj::Str(_)
            | HeapObj::Array(_)
            | HeapObj::Tuple(_)
            | HeapObj::Object(_)
            | HeapObj::Buffer(_)
            | HeapObj::Module(_)
            | HeapObj::FrozenModule(_)
            | HeapObj::VmClosure(_)
            | HeapObj::Class(_)
            | HeapObj::NativeFn(..)
            | HeapObj::BoundMethod(_)
            | HeapObj::Map(_)
            | HeapObj::Set(_)
            | HeapObj::Task(_)
            | HeapObj::TaskHandle(_)
            | HeapObj::Range(_)
            | HeapObj::EnumVariant(_)
            | HeapObj::BigInt(_)
            | HeapObj::Generator(_)
            | HeapObj::Spread(_)
            | HeapObj::Upvalue(_),
        )
        | None => None,
    }
}

#[cold]
fn decimal_pair(a: VmValue, b: VmValue, heap: &Heap) -> Option<(Decimal, Decimal)> {
    match (decimal_of(a, heap), decimal_of(b, heap)) {
        (Some(x), Some(y)) => Some((x, y)),
        (Some(x), None) if heap.is_int(b) => Some((x, Decimal::from(heap.as_int(b)))),
        (None, Some(y)) if heap.is_int(a) => Some((Decimal::from(heap.as_int(a)), y)),
        _ => None,
    }
}

#[inline(always)]
pub fn add(a: VmValue, b: VmValue, heap: &mut Heap) -> VmResult<VmValue> {
    if heap.is_int(a) && heap.is_int(b) {
        let (x, y) = (heap.as_int(a), heap.as_int(b));
        return match add_int(x, y) {
            Some(r) => Ok(VmValue::from_int(r)),
            None => Err(overflow("+", x, y)),
        };
    }
    if a.is_u64() || b.is_u64() {
        return u64_arith(vn_core::BinOp::Add, a, b);
    }

    if (a.is_f64() || heap.is_int(a)) && (b.is_f64() || heap.is_int(b)) {
        return Ok(VmValue::from_f64(heap.to_f64_val(a) + heap.to_f64_val(b)));
    }

    if a.is_sso() || b.is_sso() {
        return crate::exec::strings::str_concat(a, b, heap);
    }
    if a.is_heap() || b.is_heap() {
        let a_is_str = a.is_heap() && matches!(heap.get(a.as_heap()), Some(HeapObj::Str(_)));
        let b_is_str = b.is_heap() && matches!(heap.get(b.as_heap()), Some(HeapObj::Str(_)));
        if a_is_str || b_is_str {
            return crate::exec::strings::str_concat(a, b, heap);
        }
        if let Some(r) =
            crate::exec::arith_big::binary(crate::exec::arith_big::BigOp::Add, a, b, heap)
        {
            return r;
        }

        if let Some((x, y)) = decimal_pair(a, b, heap) {
            return Ok(heap.alloc_decimal(x + y));
        }
    }
    Ok(VmValue::from_f64(heap.to_f64_val(a) + heap.to_f64_val(b)))
}

#[inline(always)]
pub fn sub(a: VmValue, b: VmValue, heap: &mut Heap) -> VmResult<VmValue> {
    if heap.is_int(a) && heap.is_int(b) {
        let (x, y) = (heap.as_int(a), heap.as_int(b));
        return match sub_int(x, y) {
            Some(r) => Ok(VmValue::from_int(r)),
            None => Err(overflow("-", x, y)),
        };
    }
    if a.is_u64() || b.is_u64() {
        return u64_arith(vn_core::BinOp::Sub, a, b);
    }
    if a.is_heap() || b.is_heap() {
        if let Some(r) =
            crate::exec::arith_big::binary(crate::exec::arith_big::BigOp::Sub, a, b, heap)
        {
            return r;
        }
        if let Some((x, y)) = decimal_pair(a, b, heap) {
            return Ok(heap.alloc_decimal(x - y));
        }
    }
    Ok(VmValue::from_f64(heap.to_f64_val(a) - heap.to_f64_val(b)))
}

#[inline(always)]
pub fn mul(a: VmValue, b: VmValue, heap: &mut Heap) -> VmResult<VmValue> {
    if heap.is_int(a) && heap.is_int(b) {
        let (x, y) = (heap.as_int(a), heap.as_int(b));
        return match mul_int(x, y) {
            Some(r) => Ok(VmValue::from_int(r)),
            None => Err(overflow("*", x, y)),
        };
    }
    if a.is_u64() || b.is_u64() {
        return u64_arith(vn_core::BinOp::Mul, a, b);
    }
    if a.is_heap() || b.is_heap() {
        if let Some(r) =
            crate::exec::arith_big::binary(crate::exec::arith_big::BigOp::Mul, a, b, heap)
        {
            return r;
        }
        if let Some((x, y)) = decimal_pair(a, b, heap) {
            return Ok(heap.alloc_decimal(vn_core::numeric_big::mul_decimal(&x, &y)));
        }
    }
    Ok(VmValue::from_f64(heap.to_f64_val(a) * heap.to_f64_val(b)))
}

#[inline(always)]
pub fn div(a: VmValue, b: VmValue, heap: &mut Heap) -> VmResult<VmValue> {
    if heap.is_int(a) && heap.is_int(b) {
        let (x, y) = (heap.as_int(a), heap.as_int(b));
        return vn_core::div_int(x, y)
            .map(VmValue::from_int)
            .map_err(|f| int_div_fault(f, "/", x, y));
    }
    if a.is_u64() || b.is_u64() {
        return u64_arith(vn_core::BinOp::Div, a, b);
    }
    if a.is_heap() || b.is_heap() {
        if let Some(r) =
            crate::exec::arith_big::binary(crate::exec::arith_big::BigOp::Div, a, b, heap)
        {
            return r;
        }
        if let Some((x, y)) = decimal_pair(a, b, heap) {
            if y.is_zero() {
                return Err(RuntimeError::division_by_zero("division by zero"));
            }
            let q = vn_core::numeric_big::div_decimal(&x, &y)
                .map_err(|f| int_div_fault(f, "/", 0, 0))?;
            return Ok(heap.alloc_decimal(q));
        }
    }
    Ok(VmValue::from_f64(heap.to_f64_val(a) / heap.to_f64_val(b)))
}

#[inline(always)]
pub fn modulo(a: VmValue, b: VmValue, heap: &mut Heap) -> VmResult<VmValue> {
    if heap.is_int(a) && heap.is_int(b) {
        let (x, y) = (heap.as_int(a), heap.as_int(b));
        return vn_core::rem_int(x, y)
            .map(|r| heap.make_int(r))
            .map_err(|f| int_div_fault(f, "%", x, y));
    }
    if a.is_u64() || b.is_u64() {
        return u64_arith(vn_core::BinOp::Mod, a, b);
    }
    if a.is_heap() || b.is_heap() {
        if let Some(r) =
            crate::exec::arith_big::binary(crate::exec::arith_big::BigOp::Rem, a, b, heap)
        {
            return r;
        }
        if let Some((x, y)) = decimal_pair(a, b, heap) {
            if y.is_zero() {
                return Err(RuntimeError::division_by_zero("modulo by zero"));
            }
            return Ok(heap.alloc_decimal(x % y));
        }
    }
    Ok(VmValue::from_f64(heap.to_f64_val(a) % heap.to_f64_val(b)))
}

#[inline(always)]
pub fn pow(a: VmValue, b: VmValue, heap: &mut Heap) -> VmResult<VmValue> {
    if heap.is_int(a) && heap.is_int(b) {
        let exp = heap.as_int(b);
        if exp < 0 {
            return Err(negative_exponent(exp));
        }
        let base = heap.as_int(a);
        return match pow_int(base, exp as u64) {
            Some(r) => Ok(VmValue::from_int(r)),
            None => Err(overflow("**", base, exp)),
        };
    }
    if a.is_u64() || b.is_u64() {
        return u64_arith(vn_core::BinOp::Pow, a, b);
    }
    if let Some(r) = crate::exec::arith_big::binary(crate::exec::arith_big::BigOp::Pow, a, b, heap)
    {
        return r;
    }
    if let Some((x, y)) = decimal_pair(a, b, heap) {
        return vn_core::numeric_big::pow_decimal(&x, &y)
            .map(|r| heap.alloc_decimal(r))
            .map_err(decimal_pow_fault);
    }
    Ok(VmValue::from_f64(
        heap.to_f64_val(a).powf(heap.to_f64_val(b)),
    ))
}

#[inline(always)]
pub fn negate(a: VmValue, heap: &mut Heap) -> VmResult<VmValue> {
    if heap.is_int(a) {
        let x = heap.as_int(a);
        return match neg_int(x) {
            Some(r) => Ok(VmValue::from_int(r)),
            None => Err(overflow_neg(x)),
        };
    }
    if a.is_f64() {
        return Ok(VmValue::from_f64(-a.as_f64()));
    }
    if let Some(d) = decimal_of(a, &*heap) {
        return Ok(heap.alloc_decimal(-d));
    }
    if let Some(r) = crate::exec::arith_big::negate(a, heap) {
        return Ok(r);
    }
    Ok(VmValue::from_f64(-heap.to_f64_val(a)))
}

#[inline(always)]
pub fn bit_and(a: VmValue, b: VmValue, heap: &mut Heap) -> VmValue {
    if a.is_u64() {
        return VmValue::from_u64(a.as_u64() & b.as_u64());
    }
    let r = heap.as_int(a) & heap.as_int(b);
    heap.make_int(r)
}

#[inline(always)]
pub fn bit_or(a: VmValue, b: VmValue, heap: &mut Heap) -> VmValue {
    if a.is_u64() {
        return VmValue::from_u64(a.as_u64() | b.as_u64());
    }
    let r = heap.as_int(a) | heap.as_int(b);
    heap.make_int(r)
}

#[inline(always)]
pub fn bit_xor(a: VmValue, b: VmValue, heap: &mut Heap) -> VmValue {
    if a.is_u64() {
        return VmValue::from_u64(a.as_u64() ^ b.as_u64());
    }
    let r = heap.as_int(a) ^ heap.as_int(b);
    heap.make_int(r)
}

#[cold]
#[inline(never)]
fn shift_out_of_range(op: &str, a: i64, n: i64) -> RuntimeError {
    RuntimeError::range_error(format!(
        "{a} {op} {n}: the shift amount must be within 0..={SHIFT_MAX}"
    ))
}

#[cold]
#[inline(never)]
pub(crate) fn negative_exponent_big(exp: &num_bigint::BigInt) -> RuntimeError {
    RuntimeError::range_error(format!(
        "the exponent of a bigint power must not be negative, got {exp}"
    ))
}

#[cold]
#[inline(never)]
fn decimal_pow_fault(fault: vn_core::numeric_big::DecimalPowFault) -> RuntimeError {
    use vn_core::numeric_big::DecimalPowFault;
    match fault {
        DecimalPowFault::NonIntegral => {
            RuntimeError::range_error("the exponent of a decimal power must be an integer")
        }
        DecimalPowFault::TooLarge => {
            RuntimeError::range_error("the result of this decimal power would have too many digits")
        }
        DecimalPowFault::ZeroToNegative => {
            RuntimeError::division_by_zero("zero cannot be raised to a negative power")
        }
    }
}

#[cold]
#[inline(never)]
pub fn negative_exponent(exp: i64) -> RuntimeError {
    RuntimeError::range_error(format!(
        "the exponent of an integer power must not be negative, got {exp}"
    ))
}

fn shift(
    a: VmValue,
    b: VmValue,
    heap: &mut Heap,
    op: vn_core::BinOp,
    apply: fn(i64, i64) -> Option<i64>,
) -> VmResult<VmValue> {
    if a.is_u64() {
        return u64_arith(op, a, b);
    }
    let (lhs, count) = (heap.as_int(a), heap.as_int(b));
    let r = apply(lhs, count).ok_or_else(|| shift_out_of_range(op.symbol(), lhs, count))?;
    Ok(VmValue::from_int_wrapping(r))
}

#[inline(always)]
pub fn shl(a: VmValue, b: VmValue, heap: &mut Heap) -> VmResult<VmValue> {
    shift(a, b, heap, vn_core::BinOp::Shl, shl_int)
}

#[inline(always)]
pub fn shr(a: VmValue, b: VmValue, heap: &mut Heap) -> VmResult<VmValue> {
    shift(a, b, heap, vn_core::BinOp::Shr, shr_int)
}

#[inline(always)]
pub fn ushr(a: VmValue, b: VmValue, heap: &mut Heap) -> VmResult<VmValue> {
    shift(a, b, heap, vn_core::BinOp::Ushr, ushr_int)
}
