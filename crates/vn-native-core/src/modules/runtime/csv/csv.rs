use vn_core::StdErrorClass;
use vn_macros::natives;
use vn_types::str_util::csv_delimiter;
use vn_types::NativeError;

natives! {
    parse(ctx, text, delimiter, has_header, trim) => {
        let delim_byte = csv_delimiter(&delimiter)?;
        (ctx.parse_csv(text, delim_byte, has_header, trim)).map_err(|e| NativeError::std(StdErrorClass::Parse, e))
    },
    stringify(ctx, data, delimiter) => {
        let delim_byte = csv_delimiter(&delimiter)?;
        (ctx.stringify_csv(data, delim_byte)).map_err(NativeError::range_error)
    },
}
