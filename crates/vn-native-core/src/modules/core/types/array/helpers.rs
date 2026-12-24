use super::*;

pub(super) fn vm_eq(ctx: &dyn NativeCtx, a: VmValue, b: VmValue) -> bool {
    ctx.same_value_zero(a, b)
}

pub(super) fn room_for(ctx: &mut dyn NativeCtx, array: &VnArray, extra: usize) -> Result<(), NativeError> {
    if array.len(ctx).saturating_add(extra) > vn_core::MAX_ARRAY_LEN {
        return Err(NativeError::range_error(format!(
            "an array cannot hold more than {} elements",
            vn_core::MAX_ARRAY_LEN
        )));
    }
    Ok(())
}

pub(super) fn element(ctx: &dyn NativeCtx, array: VnArray, index: usize) -> Result<VmValue, NativeError> {
    array.get(ctx, index).ok_or_else(|| {
        NativeError::range_error(format!(
            "index {index} is out of range: the callback shrank the array to {} elements",
            array.len(ctx)
        ))
    })
}

pub(super) fn reverse_in_place(ctx: &mut dyn NativeCtx, this: VnArray) {
    if ctx.array_reverse(this.raw()) {
        return;
    }
    let mut items = this.to_vec(ctx);
    items.reverse();
    for (i, v) in items.iter().enumerate() {
        this.set(ctx, i, *v);
    }
}

pub(super) fn sort_in_place(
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

pub(super) fn splice_in_place(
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

pub(super) fn join(ctx: &mut dyn NativeCtx, into: VnArray, from: VnArray, spare: usize) {
    if ctx.array_append(into.raw(), from.raw(), spare) {
        return;
    }
    for i in 0..from.len(ctx) {
        if let Some(item) = from.get(ctx, i) {
            into.push(ctx, item);
        }
    }
}

pub(super) fn copy_of(ctx: &mut dyn NativeCtx, this: VnArray) -> VnArray {
    let len = this.len(ctx);
    match ctx.array_slice(this.raw(), 0, len) {
        Some(copy) => VnArray(copy),
        None => {
            let items = this.to_vec(ctx);
            VnArray(ctx.alloc_array_inferred(items))
        }
    }
}
