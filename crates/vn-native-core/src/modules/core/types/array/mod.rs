#![allow(non_upper_case_globals)]

mod ordering;

use vn_macros::natives;
use vn_types::vm_value::Found;
use vn_types::{NativeCtx, NativeError, VmValue, VnArray};


fn vm_eq(ctx: &dyn NativeCtx, a: VmValue, b: VmValue) -> bool {
    ctx.same_value_zero(a, b)
}

fn room_for(ctx: &mut dyn NativeCtx, array: &VnArray, extra: usize) -> Result<(), NativeError> {
    if array.len(ctx).saturating_add(extra) > vn_core::MAX_ARRAY_LEN {
        return Err(NativeError::range_error(format!(
            "an array cannot hold more than {} elements",
            vn_core::MAX_ARRAY_LEN
        )));
    }
    Ok(())
}

fn element(ctx: &dyn NativeCtx, array: VnArray, index: usize) -> Result<VmValue, NativeError> {
    array.get(ctx, index).ok_or_else(|| {
        NativeError::range_error(format!(
            "index {index} is out of range: the callback shrank the array to {} elements",
            array.len(ctx)
        ))
    })
}

fn reverse_in_place(ctx: &mut dyn NativeCtx, this: VnArray) {
    if ctx.array_reverse(this.raw()) {
        return;
    }
    let mut items = this.to_vec(ctx);
    items.reverse();
    for (i, v) in items.iter().enumerate() {
        this.set(ctx, i, *v);
    }
}

fn sort_in_place(
    ctx: &mut dyn NativeCtx,
    this: VnArray,
    compare: Option<VmValue>,
) -> Result<(), NativeError> {
    if compare.is_none_or(|v| v.is_null()) && ctx.array_sort_natural(this.raw()) {
        return Ok(());
    }
    let mut items = this.to_vec(ctx);
    match compare.filter(|v| !v.is_null()) {
        Some(cb) => {
            if items.len() > 1 {
                for &item in &items {
                    ctx.verify_callback(cb, &[item, item])?;
                }
            }
            ordering::merge_sort(&mut items, &mut |a, b| ordering::sign(ctx, cb, &[a, b]))?
        }
        None => ordering::merge_sort(&mut items, &mut |a, b| ordering::natural_cmp(ctx, a, b))?,
    }
    for (i, v) in items.iter().enumerate() {
        this.set(ctx, i, *v);
    }
    Ok(())
}

fn splice_in_place(
    ctx: &mut dyn NativeCtx,
    this: VnArray,
    start: i64,
    delete_count: Option<i64>,
    items: &[VmValue],
) -> Vec<VmValue> {
    let len = this.len(ctx) as i64;
    let st = if start < 0 { (len + start).max(0) as usize } else { (start as usize).min(len as usize) };
    let del = delete_count
        .map(|d| d.max(0) as usize)
        .unwrap_or((len as usize) - st)
        .min((len as usize) - st);

    let mut all = this.to_vec(ctx);
    let removed: Vec<VmValue> = all.drain(st..st + del).collect();
    for (i, &v) in items.iter().enumerate() {
        all.insert(st + i, v);
    }

    let new_len = all.len();
    let old_len = len as usize;
    for (i, v) in all.into_iter().enumerate() {
        if i < old_len {
            this.set(ctx, i, v);
        } else {
            this.push(ctx, v);
        }
    }
    for _ in new_len..old_len {
        this.pop(ctx);
    }
    removed
}

fn copy_of(ctx: &mut dyn NativeCtx, this: VnArray) -> VnArray {
    let len = this.len(ctx);
    match ctx.array_slice(this.raw(), 0, len) {
        Some(copy) => VnArray(copy),
        None => {
            let items = this.to_vec(ctx);
            VnArray(ctx.alloc_array_inferred(items))
        }
    }
}

natives! {
    class Array {
        constructor(ctx, _this) => ctx.alloc_array(vn_core::ArrayStorage::Boxed, Vec::new()),
        filled(ctx, length, value) => {
            let len = usize::try_from(length)
                .ok()
                .filter(|&n| n <= vn_core::MAX_ARRAY_LEN)
                .ok_or_else(|| NativeError::range_error(format!(
                    "an array length must be between 0 and {}, got {length}",
                    vn_core::MAX_ARRAY_LEN
                )))?;
            Ok(ctx.alloc_array_filled(len, value))
        },
        length(ctx, this) => this.len(ctx) as i64,
        push(ctx, this, items) => {
            room_for(ctx, &this, items.len())?;
            for &item in items {
                this.push(ctx, item);
            }
            Ok(())
        },
        reserve(ctx, this, additional) => {
            let extra = usize::try_from(additional).map_err(|_| {
                NativeError::range_error(format!("cannot reserve {additional} elements"))
            })?;
            room_for(ctx, &this, extra)?;
            ctx.array_reserve(this.raw(), extra);
            Ok(())
        },
        pop(ctx, this) => this.pop(ctx),
        shift(ctx, this) => {
            let len = this.len(ctx);
            if len == 0 {
                return None;
            }
            let first = this.get(ctx, 0).unwrap_or_else(VmValue::null);
            for i in 1..len {
                let v = this.get(ctx, i).unwrap_or_else(VmValue::null);
                this.set(ctx, i - 1, v);
            }
            this.pop(ctx);
            Some(first)
        },
        unshift(ctx, this, items) => {
            room_for(ctx, &this, items.len())?;
            let len = this.len(ctx);
            let mut shifted = items.to_vec();
            shifted.reserve(len);
            for i in 0..len {
                shifted.push(this.get(ctx, i).unwrap_or_else(VmValue::null));
            }
            for _ in 0..items.len() {
                this.push(ctx, VmValue::null());
            }
            for (i, v) in shifted.into_iter().enumerate() {
                this.set(ctx, i, v);
            }
            Ok(())
        },
        join(ctx, this, separator) => {
            let sep = separator.unwrap_or(",");
            let len = this.len(ctx);
            if len == 0 {
                return String::new();
            }
            let mut out = String::with_capacity(len * (sep.len() + 8));
            let mut first = true;
            let mut buf = [0u8; vn_types::vm_value::SSO_MAX_LEN];
            for i in 0..len {
                if !first {
                    out.push_str(sep);
                } else {
                    first = false;
                }
                if let Some(v) = this.get(ctx, i) {
                    if v.is_sso() {
                        out.push_str(v.sso_as_str(&mut buf));
                    } else {
                        out.push_str(&ctx.str_repr_borrowed(v));
                    }
                }
            }
            out
        },
        toString(ctx, this) => {
            let len = this.len(ctx);
            let mut parts = Vec::with_capacity(len);
            for i in 0..len {
                let v = this.get(ctx, i).unwrap_or_else(VmValue::null);
                parts.push(ctx.str_repr(v));
            }
            parts.join(",")
        },
        slice(ctx, this, start, end) => {
            let (si, ei) = vn_core::slice_range(this.len(ctx), start, end)
                .map_err(NativeError::range_error)?;
            if let Some(copied) = ctx.array_slice(this.raw(), si, ei) {
                return Ok(copied);
            }
            let mut items = Vec::with_capacity(ei.saturating_sub(si));
            for i in si..ei {
                if let Some(v) = this.get(ctx, i) {
                    items.push(v);
                }
            }
            Ok(ctx.alloc_array_inferred(items))
        },
        at(ctx, this, index) => {
            let len = this.len(ctx) as i64;
            let idx = if index < 0 { len + index } else { index };
            if idx >= 0 && (idx as usize) < this.len(ctx) {
                this.get(ctx, idx as usize)
            } else {
                None
            }
        },
        entries(ctx, this) => {
            this.to_vec(ctx)
                .into_iter()
                .enumerate()
                .map(|(index, item)| {
                    let index = ctx.int_val(index as i64);
                    ctx.alloc_tuple(vec![index, item])
                })
                .collect::<Vec<_>>()
        },
        includes(ctx, this, search) => {
            match ctx.array_find(this.raw(), search, false) {
                Found::At(_) => return true,
                Found::Absent => return false,
                Found::Unsupported => {}
            }
            let len = this.len(ctx);
            for i in 0..len {
                if let Some(v) = this.get(ctx, i)
                    && vm_eq(ctx, v, search) {
                        return true;
                    }
            }
            false
        },
        indexOf(ctx, this, search) => {
            match ctx.array_find(this.raw(), search, false) {
                Found::At(at) => return Some(at as i64),
                Found::Absent => return None,
                Found::Unsupported => {}
            }
            let len = this.len(ctx);
            for i in 0..len {
                if let Some(v) = this.get(ctx, i)
                    && vm_eq(ctx, v, search) {
                        return Some(i as i64);
                    }
            }
            None
        },
        lastIndexOf(ctx, this, search) => {
            match ctx.array_find(this.raw(), search, true) {
                Found::At(at) => return Some(at as i64),
                Found::Absent => return None,
                Found::Unsupported => {}
            }
            let len = this.len(ctx);
            for i in (0..len).rev() {
                if let Some(v) = this.get(ctx, i)
                    && vm_eq(ctx, v, search) {
                        return Some(i as i64);
                    }
            }
            None
        },
        concat(ctx, this, items) => {
            let mut added = 0usize;
            for &other in items {
                added = added.saturating_add(if ctx.is_array(other) { ctx.array_len(other) } else { 1 });
            }
            room_for(ctx, &this, added)?;
            let mut out = this.to_vec(ctx);
            for &other in items {
                if ctx.is_array(other) {
                    let olen = ctx.array_len(other);
                    for j in 0..olen {
                        out.push(ctx.array_get(other, j).unwrap_or_else(VmValue::null));
                    }
                } else {
                    out.push(other);
                }
            }
            Ok(out)
        },
        fill(ctx, this, value, start, end) => {
            let (si, ei) = vn_core::slice_range(this.len(ctx), start, end)
                .map_err(NativeError::range_error)?;
            if si >= ei || ctx.array_fill_range(this.raw(), value, si, ei) {
                return Ok(());
            }
            for i in si..ei {
                this.set(ctx, i, value);
            }
            Ok(())
        },
        reverse(ctx, this) => {
            reverse_in_place(ctx, this);
        },
        toReversed(ctx, this) => {
            let copy = copy_of(ctx, this);
            reverse_in_place(ctx, copy);
            copy.raw()
        },
        map(ctx, this, callback) => {
            let arr = this.raw();
            let len = this.len(ctx);
            let mut out = Vec::with_capacity(len);
            for i in 0..len {
                let v = element(ctx, this, i)?;
                out.push(ctx.call_vm(callback, &[v, VmValue::from_int(i as i64), arr])?);
            }
            Ok(out)
        },
        filter(ctx, this, predicate) => {
            let arr = this.raw();
            let len = this.len(ctx);
            let mut out = Vec::new();
            for i in 0..len {
                let v = element(ctx, this, i)?;
                if ctx.call_vm(predicate, &[v, VmValue::from_int(i as i64), arr])?.as_bool() {
                    out.push(v);
                }
            }
            Ok(out)
        },
        find(ctx, this, predicate) => {
            let arr = this.raw();
            let len = this.len(ctx);
            for i in 0..len {
                let v = element(ctx, this, i)?;
                if ctx.call_vm(predicate, &[v, VmValue::from_int(i as i64), arr])?.as_bool() {
                    return Ok(Some(v));
                }
            }
            Ok(None)
        },
        findIndex(ctx, this, predicate) => {
            let arr = this.raw();
            let len = this.len(ctx);
            for i in 0..len {
                let v = element(ctx, this, i)?;
                if ctx.call_vm(predicate, &[v, VmValue::from_int(i as i64), arr])?.as_bool() {
                    return Ok(Some(i as i64));
                }
            }
            Ok(None)
        },
        forEach(ctx, this, callback) => {
            let arr = this.raw();
            let len = this.len(ctx);
            for i in 0..len {
                let v = element(ctx, this, i)?;
                ctx.call_vm(callback, &[v, VmValue::from_int(i as i64), arr])?;
            }
            Ok(())
        },
        flatMap(ctx, this, callback) => {
            let arr = this.raw();
            let len = this.len(ctx);
            let mut out = Vec::new();
            for i in 0..len {
                let v = element(ctx, this, i)?;
                let r = ctx.call_vm(callback, &[v, VmValue::from_int(i as i64), arr])?;
                if ctx.is_array(r) {
                    let rlen = ctx.array_len(r);
                    for j in 0..rlen {
                        out.push(ctx.array_get(r, j).unwrap_or_else(VmValue::null));
                    }
                } else {
                    out.push(r);
                }
            }
            Ok(out)
        },
        reduce(ctx, this, callback, initial) => {
            let arr = this.raw();
            let len = this.len(ctx);
            let (mut acc, start) = match initial {
                Some(init) => (init, 0usize),
                None if len > 0 => (this.get(ctx, 0).unwrap_or_else(VmValue::null), 1usize),
                None => return Err(NativeError::type_error("reduce of an empty array with no initial value")),
            };
            for i in start..len {
                let v = element(ctx, this, i)?;
                acc = ctx.call_vm(callback, &[acc, v, VmValue::from_int(i as i64), arr])?;
            }
            Ok(acc)
        },
        sort(ctx, this, compareFn) => {
            sort_in_place(ctx, this, compareFn)?;
            Ok(())
        },
        toSorted(ctx, this, compareFn) => {
            let copy = copy_of(ctx, this);
            sort_in_place(ctx, copy, compareFn)?;
            Ok(copy.raw())
        },
        splice(ctx, this, start, deleteCount, items) => {
            splice_in_place(ctx, this, start, deleteCount, items)
        },
        toSpliced(ctx, this, start, deleteCount, items) => {
            let copy = copy_of(ctx, this);
            splice_in_place(ctx, copy, start, deleteCount, items);
            copy.raw()
        },
        every(ctx, this, predicate) => {
            let arr = this.raw();
            let len = this.len(ctx);
            for i in 0..len {
                let v = element(ctx, this, i)?;
                if !ctx.call_vm(predicate, &[v, VmValue::from_int(i as i64), arr])?.as_bool() {
                    return Ok(false);
                }
            }
            Ok(true)
        },
        some(ctx, this, predicate) => {
            let arr = this.raw();
            let len = this.len(ctx);
            for i in 0..len {
                let v = element(ctx, this, i)?;
                if ctx.call_vm(predicate, &[v, VmValue::from_int(i as i64), arr])?.as_bool() {
                    return Ok(true);
                }
            }
            Ok(false)
        },
    }
}
