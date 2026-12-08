use vn_core::StdErrorClass;
use vn_macros::natives;
use vn_types::NativeError;

fn delimiter_byte(delimiter: &str) -> Result<u8, NativeError> {
    match delimiter.as_bytes() {
        [byte] if byte.is_ascii() && !matches!(byte, b'"' | b'\r' | b'\n') => Ok(*byte),
        _ => Err(NativeError::range_error(format!(
            "CSV delimiter must be one ASCII character other than a quote or a line break, not {delimiter:?}"
        ))),
    }
}

natives! {
    parse(ctx, text, delimiter, has_header, trim) => {
        let delim_byte = delimiter_byte(&delimiter)?;
        (ctx.parse_csv(text, delim_byte, has_header, trim)).map_err(|e| NativeError::std(StdErrorClass::Parse, e))
    },
    stringify(ctx, data, delimiter) => {
        let delim_byte = delimiter_byte(&delimiter)?;
        (ctx.stringify_csv(data, delim_byte)).map_err(NativeError::range_error)
    },
}
