mod copy;
mod fixed;
pub(crate) mod meta;

mod get_set;
mod intrinsic;
mod specialized;

pub use copy::copy_value;
pub use fixed::{get_fixed_field, get_fixed_field_at, set_fixed_field, set_fixed_field_at};
pub use get_set::{find_getter, find_setter, get_property, get_property_maybe, set_property};
pub use intrinsic::{bind_method_to_receiver, get_class};
