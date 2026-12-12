use vn_core::{RuntimeErrorKind, StdErrorClass};
use vn_macros::natives;
use vn_types::NativeError;


fn range_error(message: String) -> NativeError {
    NativeError::rethrow(RuntimeErrorKind::RangeError, message, None)
}

natives! {
    errorCode(className) => {
        StdErrorClass::of(className)
            .map(|class| class.code().to_owned())
            .ok_or_else(|| range_error(format!("'{className}' is not a std error class")))
    },
}
