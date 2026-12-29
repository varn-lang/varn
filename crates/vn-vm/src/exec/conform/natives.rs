use super::*;

pub(super) fn descriptor_args(
    ctx: &mut dyn NativeCtx,
    args: &[VmValue],
) -> Result<(VmValue, String), NativeError> {
    let [value, desc, ..] = args else {
        return Err(mismatch("conform: missing type descriptor".to_string()));
    };
    let text = ctx
        .str_owned(*desc)
        .ok_or_else(|| mismatch("conform: type descriptor is not a string".to_string()))?;
    Ok((*value, text))
}

pub(crate) fn conform_native(ctx: &mut dyn NativeCtx, args: &[VmValue]) -> NativeFnResult {
    let (value, text) = descriptor_args(ctx, args)?;
    match ctx.boundary_mut() {
        Some(boundary) => boundary.conform(value, &text),
        None => Err(mismatch("conform: this context has no heap".to_string())),
    }
}

pub(crate) fn fits_native(ctx: &mut dyn NativeCtx, args: &[VmValue]) -> NativeFnResult {
    let [value, token] = args else {
        return Err(mismatch("fits: expected a value and a type".to_string()));
    };
    match ctx.boundary_mut() {
        Some(boundary) => boundary.fits_token(*value, *token).map(VmValue::from_bool),
        None => Err(mismatch("fits: this context has no heap".to_string())),
    }
}

pub(crate) fn fits_in_native(ctx: &mut dyn NativeCtx, args: &[VmValue]) -> NativeFnResult {
    let [value, desc, receiver, token] = args else {
        return Err(mismatch("fits-in: missing type descriptor".to_string()));
    };
    match ctx.boundary_mut() {
        Some(boundary) => {
            let text = boundary.close_type(*desc, [*receiver, *token])?;
            boundary.fits(*value, &text).map(VmValue::from_bool)
        }
        None => Err(mismatch("fits-in: this context has no heap".to_string())),
    }
}

pub(crate) fn reify_native(ctx: &mut dyn NativeCtx, args: &[VmValue]) -> NativeFnResult {
    let [value, desc] = args else {
        return Err(mismatch("reify: missing type descriptor".to_string()));
    };
    match ctx.boundary_mut() {
        Some(boundary) => boundary.reify(*value, *desc),
        None => Err(mismatch("reify: this context has no heap".to_string())),
    }
}

pub(crate) fn reify_in_native(ctx: &mut dyn NativeCtx, args: &[VmValue]) -> NativeFnResult {
    let [value, desc, receiver, token] = args else {
        return Err(mismatch("reify-in: missing type descriptor".to_string()));
    };
    match ctx.boundary_mut() {
        Some(boundary) => boundary.reify_in(*value, *desc, [*receiver, *token]),
        None => Err(mismatch("reify-in: this context has no heap".to_string())),
    }
}

pub(crate) fn stamp_native(ctx: &mut dyn NativeCtx, args: &[VmValue]) -> NativeFnResult {
    let [value, token] = args else {
        return Err(mismatch("stamp: expected a value and its type".to_string()));
    };
    match ctx.boundary_mut() {
        Some(boundary) => boundary.stamp(*value, *token),
        None => Err(mismatch("stamp: this context has no heap".to_string())),
    }
}

pub(crate) fn merge_type_args_native(ctx: &mut dyn NativeCtx, args: &[VmValue]) -> NativeFnResult {
    let [outer, own] = args else {
        return Err(mismatch("merge-type-args: expected two tokens".to_string()));
    };
    match ctx.boundary_mut() {
        Some(boundary) => boundary.merge_type_args(*outer, *own),
        None => Err(mismatch(
            "merge-type-args: this context has no heap".to_string(),
        )),
    }
}

pub(crate) fn type_args_native(ctx: &mut dyn NativeCtx, args: &[VmValue]) -> NativeFnResult {
    let [receiver, desc, token] = args else {
        return Err(mismatch("type-args: missing type descriptor".to_string()));
    };
    match ctx.boundary_mut() {
        Some(boundary) => boundary.type_args([*receiver, *token], *desc),
        None => Err(mismatch("type-args: this context has no heap".to_string())),
    }
}

pub(crate) fn decode_native(ctx: &mut dyn NativeCtx, args: &[VmValue]) -> NativeFnResult {
    let (value, text) = descriptor_args(ctx, args)?;
    match ctx.boundary_mut() {
        Some(boundary) => boundary.decode(value, &text),
        None => Err(mismatch("decode: this context has no heap".to_string())),
    }
}

pub(crate) fn decode_in_native(ctx: &mut dyn NativeCtx, args: &[VmValue]) -> NativeFnResult {
    let [value, desc, receiver, token] = args else {
        return Err(mismatch("decode-in: missing type descriptor".to_string()));
    };
    match ctx.boundary_mut() {
        Some(boundary) => {
            let text = boundary.close_type(*desc, [*receiver, *token])?;
            boundary.decode(*value, &text)
        }
        None => Err(mismatch("decode-in: this context has no heap".to_string())),
    }
}

pub(super) fn settled_type(
    ctx: &mut dyn NativeCtx,
    desc: VmValue,
    sources: [VmValue; 2],
) -> Result<String, NativeError> {
    let text = ctx
        .str_owned(desc)
        .ok_or_else(|| mismatch("parse: type descriptor is not a string".to_string()))?;
    if sources
        .iter()
        .all(|source| source.is_null() && source.token_type().is_none())
    {
        return Ok(text);
    }
    match ctx.boundary_mut() {
        Some(boundary) => boundary.close_type(desc, sources),
        None => Err(mismatch("parse: this context has no heap".to_string())),
    }
}

pub(crate) fn parse_typed_native(ctx: &mut dyn NativeCtx, args: &[VmValue]) -> NativeFnResult {
    let [source, desc, receiver, token] = args else {
        return Err(mismatch("parse: missing type descriptor".to_string()));
    };
    let text = settled_type(ctx, *desc, [*receiver, *token])?;
    match ctx.boundary_mut() {
        Some(boundary) => boundary.parse_typed(*source, &text),
        None => Err(mismatch("parse: this context has no heap".to_string())),
    }
}

pub(crate) fn parse_csv_typed_native(ctx: &mut dyn NativeCtx, args: &[VmValue]) -> NativeFnResult {
    let [source, delimiter, has_header, trim, desc, receiver, token] = args else {
        return Err(mismatch("parse: missing type descriptor".to_string()));
    };
    let delimiter = ctx
        .str_owned(*delimiter)
        .ok_or_else(|| mismatch("parse: the delimiter is not a string".to_string()))?;
    let syntax = vn_types::str_util::CsvSyntax {
        delimiter: vn_types::str_util::csv_delimiter(&delimiter)?,
        has_header: has_header.as_bool(),
        trim: trim.as_bool(),
    };
    let text = settled_type(ctx, *desc, [*receiver, *token])?;
    match ctx.boundary_mut() {
        Some(boundary) => boundary.parse_csv_typed(*source, syntax, &text),
        None => Err(mismatch("parse: this context has no heap".to_string())),
    }
}
