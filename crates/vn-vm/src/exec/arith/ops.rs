use super::*;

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
    Ok(VmValue::from_f64(vn_core::pow_float(
        heap.to_f64_val(a),
        heap.to_f64_val(b),
    )))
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
