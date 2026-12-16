pub const DISPOSABLE: &str = "Disposable";
pub const ASYNC_DISPOSABLE: &str = "AsyncDisposable";

pub const DISPOSE_METHOD: &str = "dispose";
pub const ASYNC_DISPOSE_METHOD: &str = "disposeAsync";

pub const RUNTIME_RANGE: &str = "__range__";

pub const RECORD: &str = "Record";

pub const MAIN_SLOT: u32 = 0;

pub const WILDCARD_MODULE: &str = "*";
pub const ENUM_VARIANT_PREFIX: &str = "<enum>";
pub const CLOSURE_NAME: &str = "<closure>";
pub const BOUND_RECEIVER: &str = "<receiver>";

pub fn bound_param_name(index: usize) -> String {
    format!("<arg{index}>")
}
pub const WILDCARD_MEMBER_SEPARATOR: char = '#';

pub fn wildcard_member_key(local: &str, member: &str) -> String {
    format!("{local}{WILDCARD_MEMBER_SEPARATOR}{member}")
}
pub const ASSERTS: &str = "asserts";
