use vn_core::StdErrorClass;
use vn_macros::natives;
use vn_types::{NativeCtx, NativeError, VmValue};


fn byte_index(ctx: &mut dyn NativeCtx, this: VmValue, index: i64) -> Result<usize, NativeError> {
    let len = ctx.buffer_len(this);
    usize::try_from(index)
        .ok()
        .filter(|i| *i < len)
        .ok_or_else(|| NativeError::range_error(format!("index {index} is out of range for length {len}")))
}

natives! {
    class Bytes {
        length(ctx, this) => ctx.buffer_len(this) as i64,
        getByte(ctx, this, index) => {
            let at = byte_index(ctx, this, index)?;
            ctx.buffer_get_byte(this, at)
                .ok_or_else(|| NativeError::type_error("getByte: not a Bytes"))
        },
        setByte(ctx, this, index, value) => {
            let at = byte_index(ctx, this, index)?;
            ctx.buffer_set_byte(this, at, value);
            Ok(())
        },
        slice(ctx, this, start, end) => {
            let (from, to) = vn_core::slice_range(ctx.buffer_len(this), start, end).map_err(NativeError::range_error)?;
            ctx.buffer_slice(this, from, to)
                .ok_or_else(|| NativeError::type_error("slice: not a Bytes"))
        },
        toString(ctx, this) => {
            let bytes = ctx
                .buffer_to_bytes(this)
                .ok_or_else(|| NativeError::type_error("toString: not a Bytes"))?;
            String::from_utf8(bytes).map_err(|e| {
                NativeError::std(StdErrorClass::Parse, format!("toString: {}", e.utf8_error()))
            })
        },
        toStringLossy(ctx, this) => {
            let bytes = ctx.buffer_to_bytes(this).unwrap_or_default();
            String::from_utf8_lossy(&bytes).into_owned()
        },
        toHex(ctx, this) => {
            if let Some(bytes) = ctx.buffer_to_bytes(this) {
                let mut out = String::with_capacity(bytes.len() * 2);
                for b in bytes {
                    use std::fmt::Write;
                    let _ = write!(&mut out, "{:02x}", b);
                }
                out
            } else {
                String::new()
            }
        },
        toBase64(ctx, this) => {
            if let Some(bytes) = ctx.buffer_to_bytes(this) {
                use base64::Engine;
                base64::engine::general_purpose::STANDARD.encode(&bytes)
            } else {
                String::new()
            }
        },
        fill(ctx, this, value, start, end) => {
            let (from, to) = vn_core::slice_range(ctx.buffer_len(this), start, end).map_err(NativeError::range_error)?;
            ctx.buffer_fill(this, from, to, value);
            Ok(this)
        },
        copy(ctx, this, target, target_start, source_start, source_end) => {
            let target_len = ctx.buffer_len(target);
            let (from, to) = vn_core::slice_range(ctx.buffer_len(this), source_start, source_end).map_err(NativeError::range_error)?;
            let at = target_start.unwrap_or(0);
            let count = to - from;
            let at = usize::try_from(at)
                .ok()
                .filter(|at| *at <= target_len && count <= target_len - *at)
                .ok_or_else(|| NativeError::range_error(format!(
                    "copy: {count} bytes at {at} do not fit in a target of {target_len}"
                )))?;
            ctx.buffer_copy(this, from, target, at, count);
            Ok(count as i64)
        },
        alloc(ctx, size) => {
            let bytes = usize::try_from(size)
                .ok()
                .filter(|n| *n <= vn_core::MAX_ALLOC_BYTES)
                .ok_or_else(|| {
                    NativeError::range_error(format!(
                        "alloc: size {size} must be within 0..={}",
                        vn_core::MAX_ALLOC_BYTES
                    ))
                })?;
            Ok(ctx.alloc_buffer(bytes))
        },
        fromString(ctx, s) => ctx.alloc_buffer_from_bytes(s.as_bytes()),
        fromBytes(ctx, bytes) => ctx.alloc_buffer_from_bytes(&bytes),
    }
}
