mod cache;
mod dispatch;
mod invoke;
pub(super) mod probe;

pub(crate) use dispatch::emit_method_call;
pub(crate) use invoke::{emit_invoke_slot, InvokeTarget};
pub(in crate::clif::from_mir) use probe::emit_is_str;
