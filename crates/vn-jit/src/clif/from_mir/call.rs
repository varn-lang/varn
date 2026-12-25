mod base;
mod direct;
mod invoke;
mod method;
mod native;
mod native_entry;
mod scratch;
mod slow_note;

pub(super) use base::{emit_call, emit_self_call_framed};
pub(super) use direct::{entry_out_slot, run_awaited, run_entered_or};
pub(super) use invoke::{boxed_window, emit_invoke};
pub(super) use method::{emit_invoke_slot, emit_is_str, emit_method_call, InvokeTarget};
pub(super) use native::{emit_call_native_op, emit_map_get, emit_map_set};
pub(super) use native_entry::{emit_direct, DirectCall};
pub(crate) use scratch::ScratchWin;
pub(super) use scratch::{scratch_addr, scratch_max};
